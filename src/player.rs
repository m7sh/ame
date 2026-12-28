use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use rand::seq::SliceRandom;
use tokio::sync::{Mutex, mpsc};

use crate::audio_engine::{AudioEngine, AudioEvent, AudioSourceSpec};
use crate::equalizer::{get_eq_preset, next_eq_preset_id};
use crate::models::{LoopMode, ResolvedStream, Track};
use crate::stream_resolver::StreamResolver;

pub const CROSSFADE_PRESETS: [u64; 3] = [0, 3, 6];
pub const SPEED_PRESETS: [f64; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];
const MAX_HISTORY: usize = 200;
const MAX_CONSECUTIVE_ERRORS: u32 = 3;

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    TrackChanged(Option<Track>, String),
    StreamInfo(ResolvedStream),
    StateChanged {
        is_playing: bool,
        is_paused: bool,
        is_buffering: bool,
    },
    Progress {
        pos: f64,
        duration: f64,
    },
    Meter {
        bands: Vec<f32>,
        left_db: f32,
        right_db: f32,
    },
    QueueChanged(Vec<Track>),
    ShuffleChanged(bool),
    VolumeChanged(u8),
    CrossfadeChanged(u64),
    SpeedChanged(f64),
    EqChanged(String, [f64; 7]),
    SkipSilenceChanged(bool),
    LoudnessChanged(bool),
    LoopChanged(LoopMode),
    AutoplayTrigger(Track),
    Message(String),
}

#[derive(Debug, Clone)]
pub struct PlayerState {
    pub current_track: Option<Track>,
    pub current_stream: Option<ResolvedStream>,
    pub queue: Vec<Track>,
    unshuffled_queue: Option<Vec<Track>>,
    pub shuffled: bool,
    pub history: VecDeque<Track>,
    pub is_playing: bool,
    pub is_paused: bool,
    pub is_buffering: bool,
    pub pos: f64,
    pub duration: f64,
    pub volume: u8,
    pub loop_mode: LoopMode,
    pub autoplay: bool,
    pub crossfade_seconds: u64,
    pub loudness_norm: bool,
    pub speed: f64,
    pub eq_preset: String,
    pub custom_eq_gains: [f64; 7],
    pub skip_silence: bool,
    /// True once a stream has actually been loaded into an audio deck for `current_track`.
    deck_loaded: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            current_track: None,
            current_stream: None,
            queue: Vec::new(),
            unshuffled_queue: None,
            shuffled: false,
            history: VecDeque::new(),
            is_playing: false,
            is_paused: false,
            is_buffering: false,
            pos: 0.0,
            duration: 0.0,
            volume: 80,
            loop_mode: LoopMode::Off,
            autoplay: true,
            crossfade_seconds: 0,
            loudness_norm: true,
            speed: 1.0,
            eq_preset: "flat".to_string(),
            custom_eq_gains: [0.0; 7],
            skip_silence: false,
            deck_loaded: false,
        }
    }
}

impl PlayerState {
    fn push_history(&mut self, tr: Track) {
        if self.history.back().map(|t| t.id.as_str()) == Some(tr.id.as_str()) {
            return;
        }
        self.history.push_back(tr);
        while self.history.len() > MAX_HISTORY {
            self.history.pop_front();
        }
    }

    fn effective_eq_gains(&self) -> [f64; 7] {
        if self.eq_preset == "custom" {
            self.custom_eq_gains
        } else {
            get_eq_preset(&self.eq_preset).gains_db
        }
    }
}

#[derive(Clone)]
pub struct RustPlayer {
    pub state: Arc<Mutex<PlayerState>>,
    engine: Arc<AudioEngine>,
    active_deck: Arc<AtomicUsize>,
    play_gen: Arc<AtomicU64>,
    crossfade_triggered_gen: Arc<AtomicU64>,
    /// Set to `play_gen` while a crossfade target stream is actively resolving,
    /// so an EOF on the outgoing deck does not dequeue a second track.
    crossfade_pending_gen: Arc<AtomicU64>,
    consecutive_errors: Arc<AtomicU32>,
    retried_gen: Arc<AtomicU64>,
    autoplay_in_flight: Arc<AtomicBool>,
    pub resolver: StreamResolver,
    tx_ev: mpsc::UnboundedSender<PlayerEvent>,
}

impl RustPlayer {
    pub fn new(
        resolver: StreamResolver,
        http: reqwest::Client,
        tx_ev: mpsc::UnboundedSender<PlayerEvent>,
    ) -> Self {
        let (tx_audio, mut rx_audio) = mpsc::unbounded_channel::<AudioEvent>();
        let engine = Arc::new(AudioEngine::new(
            tx_audio,
            http,
            tokio::runtime::Handle::current(),
        ));
        let state = Arc::new(Mutex::new(PlayerState::default()));
        engine.set_volume(80);

        let player = Self {
            state,
            engine,
            active_deck: Arc::new(AtomicUsize::new(0)),
            play_gen: Arc::new(AtomicU64::new(0)),
            crossfade_triggered_gen: Arc::new(AtomicU64::new(u64::MAX)),
            crossfade_pending_gen: Arc::new(AtomicU64::new(u64::MAX)),
            consecutive_errors: Arc::new(AtomicU32::new(0)),
            retried_gen: Arc::new(AtomicU64::new(u64::MAX)),
            autoplay_in_flight: Arc::new(AtomicBool::new(false)),
            resolver,
            tx_ev,
        };

        let me = player.clone();
        tokio::spawn(async move {
            while let Some(ev) = rx_audio.recv().await {
                me.handle_audio_event(ev).await;
            }
        });

        player
    }

    pub async fn apply_settings(
        &self,
        volume: u8,
        autoplay: bool,
        crossfade_seconds: u64,
        loudness_norm: bool,
        speed: f64,
        eq_preset: String,
        custom_eq_gains: [f64; 7],
        skip_silence: bool,
    ) {
        let v = volume.min(100);
        let gains = {
            let mut st = self.state.lock().await;
            st.volume = v;
            st.autoplay = autoplay;
            st.crossfade_seconds = crossfade_seconds;
            st.loudness_norm = loudness_norm;
            st.speed = speed.clamp(0.5, 2.5);
            st.eq_preset = eq_preset;
            st.custom_eq_gains = custom_eq_gains;
            st.skip_silence = skip_silence;
            st.effective_eq_gains()
        };
        self.engine.set_volume(v);
        self.engine.set_speed(speed);
        self.engine.set_eq_gains(&gains);
        self.engine.set_loudness(loudness_norm);
        self.engine.set_skip_silence(skip_silence);
        let _ = self.tx_ev.send(PlayerEvent::VolumeChanged(v));
    }

    pub async fn restore_queue(&self, current: Option<Track>, queue: Vec<Track>) {
        let q = {
            let mut st = self.state.lock().await;
            if st.current_track.is_none() {
                st.current_track = current.clone();
                if let Some(ref tr) = current {
                    st.duration = tr.duration_seconds as f64;
                }
            }
            if st.queue.is_empty() {
                st.queue = queue;
            }
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        if let Some(tr) = current {
            let _ = self.tx_ev.send(PlayerEvent::TrackChanged(Some(tr), String::new()));
        }
    }

    pub fn clear_autoplay_in_flight(&self) {
        self.autoplay_in_flight.store(false, Ordering::SeqCst);
    }

    async fn handle_audio_event(&self, ev: AudioEvent) {
        match ev {
            AudioEvent::Meter {
                bands,
                left_db,
                right_db,
            } => {
                let _ = self.tx_ev.send(PlayerEvent::Meter {
                    bands,
                    left_db,
                    right_db,
                });
            }
            AudioEvent::Buffering { deck_id, active } => {
                if deck_id != self.active_deck.load(Ordering::Relaxed) {
                    return;
                }
                let (playing, paused) = {
                    let mut st = self.state.lock().await;
                    if !st.is_playing || st.is_buffering == active {
                        return;
                    }
                    st.is_buffering = active;
                    (st.is_playing, st.is_paused)
                };
                if !active {
                    self.consecutive_errors.store(0, Ordering::Relaxed);
                }
                let _ = self.tx_ev.send(PlayerEvent::StateChanged {
                    is_playing: playing,
                    is_paused: paused,
                    is_buffering: active,
                });
            }
            AudioEvent::Duration { deck_id, duration } => {
                if deck_id != self.active_deck.load(Ordering::Relaxed) || duration <= 0.5 {
                    return;
                }
                let pos = {
                    let mut st = self.state.lock().await;
                    st.duration = duration;
                    st.pos
                };
                let _ = self.tx_ev.send(PlayerEvent::Progress { pos, duration });
            }
            AudioEvent::Position {
                deck_id,
                pos,
                duration,
            } => {
                if deck_id != self.active_deck.load(Ordering::Relaxed) {
                    return;
                }
                let cur_gen = self.play_gen.load(Ordering::SeqCst);
                let cf_pending = self.crossfade_pending_gen.load(Ordering::SeqCst) == cur_gen;
                let (maybe_crossfade, out_dur) = {
                    let mut st = self.state.lock().await;
                    if !st.is_playing {
                        return;
                    }
                    st.pos = pos;
                    if duration > 0.5 {
                        st.duration = duration;
                    }
                    let d = st.duration;
                    let cf = st.crossfade_seconds;
                    let can_cf = !cf_pending
                        && cf > 0
                        && matches!(st.loop_mode, LoopMode::Off | LoopMode::LoopAll)
                        && !st.queue.is_empty()
                        && d > (cf as f64 + 5.0)
                        && (d - pos) <= cf as f64
                        && (d - pos) > 0.5
                        && self.crossfade_triggered_gen.load(Ordering::SeqCst) != cur_gen;

                    let cf_info = if can_cf {
                        self.crossfade_triggered_gen.store(cur_gen, Ordering::SeqCst);
                        let next_tr = st.queue.remove(0);
                        if let Some(prev) = st.current_track.take() {
                            if st.loop_mode == LoopMode::LoopAll {
                                st.queue.push(prev.clone());
                            }
                            st.push_history(prev);
                        }
                        Some((next_tr, st.queue.clone(), cf))
                    } else {
                        None
                    };
                    (cf_info, st.duration)
                };

                let _ = self.tx_ev.send(PlayerEvent::Progress {
                    pos,
                    duration: out_dur,
                });

                if let Some((next_tr, q, cf_secs)) = maybe_crossfade {
                    let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
                    self.start_track_with_crossfade(next_tr, 0.0, Some(cf_secs as f64), false)
                        .await;
                }
            }
            AudioEvent::Ended { deck_id, generation } => {
                if deck_id != self.active_deck.load(Ordering::Relaxed) {
                    return;
                }
                let cur_gen = self.play_gen.load(Ordering::SeqCst);
                if self.crossfade_pending_gen.load(Ordering::SeqCst) == cur_gen {
                    // A crossfade successor is currently resolving and will take over momentarily.
                    return;
                }
                let _ = generation;
                self.on_track_eof().await;
            }
            AudioEvent::Error { deck_id, message } => {
                if deck_id != self.active_deck.load(Ordering::Relaxed) {
                    let _ = self.tx_ev.send(PlayerEvent::Message(message));
                    return;
                }
                let cur_gen = self.play_gen.load(Ordering::SeqCst);
                let (cur, bad_client, resume_pos, is_playing) = {
                    let st = self.state.lock().await;
                    (
                        st.current_track.clone(),
                        st.current_stream.as_ref().map(|s| s.client_id.clone()),
                        st.pos,
                        st.is_playing,
                    )
                };
                if !is_playing {
                    return;
                }
                if let Some(tr) = cur {
                    self.resolver.invalidate(&tr.id, bad_client.as_deref());
                    // Retry once with a fresh client before skipping to the next track
                    if self.retried_gen.load(Ordering::SeqCst) != cur_gen
                        && bad_client.as_deref() != Some("CACHE")
                    {
                        self.retried_gen.store(cur_gen, Ordering::SeqCst);
                        let _ = self
                            .tx_ev
                            .send(PlayerEvent::Message(format!("Retrying {}…", tr.title)));
                        self.start_track_with_crossfade(tr, resume_pos.max(0.0), None, true)
                            .await;
                        return;
                    }
                    let _ = self.tx_ev.send(PlayerEvent::Message(format!(
                        "{} — {}",
                        tr.title, message
                    )));
                    let errs = self.consecutive_errors.fetch_add(1, Ordering::SeqCst) + 1;
                    if errs >= MAX_CONSECUTIVE_ERRORS {
                        self.stop().await;
                        let _ = self.tx_ev.send(PlayerEvent::Message(
                            "Stopped after 3 consecutive playback errors".to_string(),
                        ));
                    } else {
                        let me = self.clone();
                        tokio::spawn(async move {
                            me.next_track_internal(false).await;
                        });
                    }
                } else {
                    let _ = self.tx_ev.send(PlayerEvent::Message(message));
                }
            }
        }
    }

    async fn on_track_eof(&self) {
        self.consecutive_errors.store(0, Ordering::Relaxed);
        let (loop_mode, cur, next_opt, autoplay, queue_snapshot) = {
            let mut st = self.state.lock().await;
            let lm = st.loop_mode;
            let cur = st.current_track.clone();
            match lm {
                LoopMode::LoopOne => (lm, cur, None, st.autoplay, st.queue.clone()),
                LoopMode::StopAfterOne => {
                    st.is_playing = false;
                    st.is_paused = false;
                    st.is_buffering = false;
                    st.deck_loaded = false;
                    (lm, cur, None, st.autoplay, st.queue.clone())
                }
                LoopMode::LoopAll => {
                    if let Some(ref c) = cur {
                        st.push_history(c.clone());
                    }
                    let next = if !st.queue.is_empty() {
                        let n = st.queue.remove(0);
                        if let Some(prev) = cur.clone() {
                            st.queue.push(prev);
                        }
                        Some(n)
                    } else {
                        cur.clone()
                    };
                    let q = st.queue.clone();
                    (lm, cur, next, st.autoplay, q)
                }
                LoopMode::Off => {
                    let next = if st.queue.is_empty() {
                        None
                    } else {
                        if let Some(prev) = cur.clone() {
                            st.push_history(prev);
                        }
                        Some(st.queue.remove(0))
                    };
                    let q = st.queue.clone();
                    (lm, cur, next, st.autoplay, q)
                }
            }
        };

        match loop_mode {
            LoopMode::LoopOne => {
                if let Some(tr) = cur {
                    let loaded = self.state.lock().await.deck_loaded;
                    if loaded {
                        self.state.lock().await.pos = 0.0;
                        self.engine.seek_to(0.0);
                    } else {
                        self.start_track(tr, 0.0).await;
                    }
                }
            }
            LoopMode::StopAfterOne => {
                self.engine.stop_all();
                let _ = self.tx_ev.send(PlayerEvent::StateChanged {
                    is_playing: false,
                    is_paused: false,
                    is_buffering: false,
                });
            }
            LoopMode::Off | LoopMode::LoopAll => {
                self.crossfade_pending_gen.store(u64::MAX, Ordering::SeqCst);
                let _ = self.tx_ev.send(PlayerEvent::QueueChanged(queue_snapshot));
                if let Some(next_tr) = next_opt {
                    self.start_track(next_tr, 0.0).await;
                } else {
                    self.engine.stop_all();
                    {
                        let mut st = self.state.lock().await;
                        st.is_playing = false;
                        st.is_paused = false;
                        st.is_buffering = false;
                        st.deck_loaded = false;
                    }
                    let _ = self.tx_ev.send(PlayerEvent::StateChanged {
                        is_playing: false,
                        is_paused: false,
                        is_buffering: false,
                    });
                    if autoplay && !self.autoplay_in_flight.swap(true, Ordering::SeqCst) {
                        if let Some(last) = cur {
                            let _ = self.tx_ev.send(PlayerEvent::AutoplayTrigger(last));
                        } else {
                            self.autoplay_in_flight.store(false, Ordering::SeqCst);
                        }
                    }
                }
            }
        }
    }

    pub async fn play_with_queue(&self, track: Track, queue: Vec<Track>) {
        self.consecutive_errors.store(0, Ordering::Relaxed);
        self.autoplay_in_flight.store(false, Ordering::SeqCst);
        {
            let mut st = self.state.lock().await;
            if let Some(prev) = st.current_track.take() {
                if prev.id != track.id {
                    st.push_history(prev);
                }
            }
            st.queue = queue.clone();
            st.unshuffled_queue = None;
            st.shuffled = false;
        }
        let _ = self.tx_ev.send(PlayerEvent::ShuffleChanged(false));
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(queue));
        self.start_track(track, 0.0).await;
    }

    pub async fn play_from_queue(&self, index: usize) {
        self.consecutive_errors.store(0, Ordering::Relaxed);
        let (target, q) = {
            let mut st = self.state.lock().await;
            if index >= st.queue.len() {
                return;
            }
            if let Some(prev) = st.current_track.take() {
                st.push_history(prev);
            }
            let tr = st.queue.remove(index);
            if let Some(ref mut orig) = st.unshuffled_queue {
                orig.retain(|t| t.id != tr.id);
            }
            (tr, st.queue.clone())
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        self.start_track(target, 0.0).await;
    }

    pub async fn append_autoplay_tracks(&self, tracks: Vec<Track>) {
        self.autoplay_in_flight.store(false, Ordering::SeqCst);
        let (first_to_play, q) = {
            let mut st = self.state.lock().await;
            let cur_id = st.current_track.as_ref().map(|t| t.id.as_str()).unwrap_or("");
            let mut list: Vec<Track> = tracks
                .into_iter()
                .filter(|t| t.id != cur_id && !st.queue.iter().any(|x| x.id == t.id))
                .collect();
            if list.is_empty() {
                return;
            }
            // Only auto-start playing if nothing started playing while autoplay was fetching
            if !st.is_playing && st.queue.is_empty() {
                let first = list.remove(0);
                st.queue = list;
                (Some(first), st.queue.clone())
            } else {
                st.queue.extend(list);
                (None, st.queue.clone())
            }
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        if let Some(tr) = first_to_play {
            self.start_track(tr, 0.0).await;
        }
    }

    async fn start_track(&self, track: Track, start_pos: f64) {
        self.start_track_with_crossfade(track, start_pos, None, false)
            .await;
    }

    fn start_track_with_crossfade<'a>(
        &'a self,
        track: Track,
        start_pos: f64,
        crossfade_secs: Option<f64>,
        force_refresh: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let play_id = self.play_gen.fetch_add(1, Ordering::SeqCst) + 1;
            let is_cf = crossfade_secs.is_some();
            if is_cf {
                self.crossfade_pending_gen.store(play_id, Ordering::SeqCst);
            } else {
                self.crossfade_pending_gen.store(u64::MAX, Ordering::SeqCst);
                self.engine.stop_all();
            }

            {
                let mut st = self.state.lock().await;
                st.current_track = Some(track.clone());
                st.current_stream = None;
                st.is_playing = true;
                st.is_paused = false;
                st.is_buffering = true;
                st.deck_loaded = false;
                st.pos = start_pos;
                st.duration = track.duration_seconds as f64;
            }
            let _ = self
                .tx_ev
                .send(PlayerEvent::TrackChanged(Some(track.clone()), String::new()));
            let _ = self.tx_ev.send(PlayerEvent::StateChanged {
                is_playing: true,
                is_paused: false,
                is_buffering: true,
            });

            // Resolve stream and start audio deck asynchronously so UI/event loops never freeze
            let me = self.clone();
            tokio::spawn(async move {
                let stream = match me.resolver.resolve(&track.id, force_refresh).await {
                    Ok(s) => s,
                    Err(e) => {
                        if me.play_gen.load(Ordering::SeqCst) != play_id {
                            return;
                        }
                        me.crossfade_pending_gen.store(u64::MAX, Ordering::SeqCst);
                        let errs = me.consecutive_errors.fetch_add(1, Ordering::SeqCst) + 1;
                        let has_next = !me.state.lock().await.queue.is_empty();
                        let _ = me
                            .tx_ev
                            .send(PlayerEvent::Message(format!("Could not play {}: {e}", track.title)));
                        if has_next && errs < MAX_CONSECUTIVE_ERRORS {
                            me.next_track_internal(false).await;
                        } else {
                            let mut st = me.state.lock().await;
                            st.is_playing = false;
                            st.is_buffering = false;
                            st.deck_loaded = false;
                            drop(st);
                            let _ = me.tx_ev.send(PlayerEvent::StateChanged {
                                is_playing: false,
                                is_paused: false,
                                is_buffering: false,
                            });
                        }
                        return;
                    }
                };

                if me.play_gen.load(Ordering::SeqCst) != play_id {
                    return;
                }

                let (speed, gains, norm, skip, vol, protected) = {
                    let mut st = me.state.lock().await;
                    if me.play_gen.load(Ordering::SeqCst) != play_id {
                        return;
                    }
                    st.current_stream = Some(stream.clone());
                    st.deck_loaded = true;
                    if stream.duration_seconds > 0.5 && st.duration <= 0.5 {
                        st.duration = stream.duration_seconds;
                    }
                    let mut prot = vec![track.id.clone()];
                    if let Some(n) = st.queue.first() {
                        prot.push(n.id.clone());
                    }
                    (
                        st.speed,
                        st.effective_eq_gains(),
                        st.loudness_norm,
                        st.skip_silence,
                        st.volume,
                        prot,
                    )
                };

                // Prefetch current track to disk LRU cache
                me.resolver
                    .audio_cache
                    .ensure_cached_async(stream.clone(), protected.clone());

                // Pre-resolve the next track in queue in background for instant gapless transitions
                if let Some(next_id) = protected.get(1).cloned() {
                    let res_bg = me.resolver.clone();
                    tokio::spawn(async move {
                        if let Ok(ns) = res_bg.resolve(&next_id, false).await {
                            res_bg.audio_cache.ensure_cached_async(ns, vec![next_id]);
                        }
                    });
                }

                let spec = AudioSourceSpec {
                    url: stream.url.clone(),
                    cached_path: stream.cached_path.clone(),
                    headers: stream.headers.clone(),
                    mime_type: stream.mime_type.clone(),
                    duration_hint: if stream.duration_seconds > 0.5 {
                        stream.duration_seconds
                    } else {
                        track.duration_seconds as f64
                    },
                    loudness_db: stream.loudness_db.unwrap_or(0.0),
                };

                me.engine.set_volume(vol);
                me.engine.set_speed(speed);
                me.engine.set_eq_gains(&gains);
                me.engine.set_loudness(norm);
                me.engine.set_skip_silence(skip);

                let cur_deck = me.active_deck.load(Ordering::Relaxed);
                if let Some(cf) = crossfade_secs {
                    let target_deck = 1 - cur_deck;
                    me.engine.load_and_play(target_deck, spec, start_pos);
                    me.active_deck.store(target_deck, Ordering::Relaxed);
                    me.engine.start_crossfade(target_deck, cf);
                    me.crossfade_pending_gen.store(u64::MAX, Ordering::SeqCst);
                } else {
                    let target_deck = 0;
                    me.active_deck.store(target_deck, Ordering::Relaxed);
                    me.engine.load_and_play(target_deck, spec, start_pos);
                    me.engine.activate_deck(target_deck);
                    me.crossfade_pending_gen.store(u64::MAX, Ordering::SeqCst);
                }

                let qual = stream.quality.clone();
                let _ = me.tx_ev.send(PlayerEvent::StreamInfo(stream));
                let _ = me
                    .tx_ev
                    .send(PlayerEvent::TrackChanged(Some(track), qual));
            });
        })
    }

    pub async fn toggle_pause(&self) {
        let (paused, playing, buffering) = {
            let mut st = self.state.lock().await;
            if (!st.is_playing || !st.deck_loaded) && st.current_track.is_some() {
                if st.is_playing && st.is_buffering {
                    st.is_paused = !st.is_paused;
                    let res = (st.is_paused, st.is_playing, st.is_buffering);
                    drop(st);
                    self.engine.set_paused(res.0);
                    let _ = self.tx_ev.send(PlayerEvent::StateChanged {
                        is_playing: res.1,
                        is_paused: res.0,
                        is_buffering: res.2,
                    });
                    return;
                }
                let tr = st.current_track.clone().unwrap();
                let pos = st.pos;
                drop(st);
                self.start_track(tr, pos).await;
                return;
            }
            if st.current_track.is_none() {
                return;
            }
            st.is_paused = !st.is_paused;
            (st.is_paused, st.is_playing, st.is_buffering)
        };
        self.engine.set_paused(paused);
        let _ = self.tx_ev.send(PlayerEvent::StateChanged {
            is_playing: playing,
            is_paused: paused,
            is_buffering: buffering,
        });
    }

    pub async fn next_track(&self) {
        self.next_track_internal(true).await;
    }

    async fn next_track_internal(&self, reset_errors: bool) {
        if reset_errors {
            self.consecutive_errors.store(0, Ordering::Relaxed);
        }
        let (next_opt, q) = {
            let mut st = self.state.lock().await;
            let cur = st.current_track.take();
            if let Some(ref c) = cur {
                st.push_history(c.clone());
            }
            let next = if !st.queue.is_empty() {
                let n = st.queue.remove(0);
                if st.loop_mode == LoopMode::LoopAll {
                    if let Some(c) = cur {
                        st.queue.push(c);
                    }
                }
                Some(n)
            } else if st.loop_mode == LoopMode::LoopAll {
                cur
            } else {
                if let Some(c) = cur {
                    st.current_track = Some(c);
                }
                None
            };
            (next, st.queue.clone())
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        if let Some(tr) = next_opt {
            self.start_track(tr, 0.0).await;
        } else {
            let (autoplay, cur) = {
                let st = self.state.lock().await;
                (st.autoplay, st.current_track.clone())
            };
            self.stop().await;
            if autoplay && !self.autoplay_in_flight.swap(true, Ordering::SeqCst) {
                if let Some(last) = cur {
                    let _ = self.tx_ev.send(PlayerEvent::AutoplayTrigger(last));
                } else {
                    self.autoplay_in_flight.store(false, Ordering::SeqCst);
                }
            }
        }
    }

    pub async fn prev_track(&self) {
        self.consecutive_errors.store(0, Ordering::Relaxed);
        let action = {
            let mut st = self.state.lock().await;
            if st.pos > 4.0 && st.deck_loaded && st.is_playing {
                st.pos = 0.0;
                None // fast seek to 0.0 without re-resolving stream!
            } else if let Some(prev) = st.history.pop_back() {
                if let Some(cur) = st.current_track.take() {
                    st.queue.insert(0, cur);
                }
                Some((prev, st.queue.clone()))
            } else if let Some(cur) = st.current_track.clone() {
                if st.deck_loaded && st.is_playing {
                    st.pos = 0.0;
                    None
                } else {
                    Some((cur, st.queue.clone()))
                }
            } else {
                return;
            }
        };
        if let Some((tr, q)) = action {
            let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
            self.start_track(tr, 0.0).await;
        } else {
            self.engine.seek_to(0.0);
            let dur = self.state.lock().await.duration;
            let _ = self.tx_ev.send(PlayerEvent::Progress {
                pos: 0.0,
                duration: dur,
            });
        }
    }

    pub async fn stop(&self) {
        self.play_gen.fetch_add(1, Ordering::SeqCst);
        self.crossfade_pending_gen.store(u64::MAX, Ordering::SeqCst);
        {
            let mut st = self.state.lock().await;
            st.is_playing = false;
            st.is_paused = false;
            st.is_buffering = false;
            st.deck_loaded = false;
            st.pos = 0.0;
        }
        self.engine.stop_all();
        let _ = self.tx_ev.send(PlayerEvent::StateChanged {
            is_playing: false,
            is_paused: false,
            is_buffering: false,
        });
    }

    pub async fn seek_rel(&self, delta_sec: f64) {
        self.engine.seek_rel(delta_sec);
    }

    pub async fn seek_to(&self, seconds: f64) {
        let clamped = {
            let mut st = self.state.lock().await;
            let max_s = if st.duration > 0.5 {
                (st.duration - 0.5).max(0.0)
            } else {
                seconds.max(0.0)
            };
            let t = seconds.clamp(0.0, max_s);
            st.pos = t;
            t
        };
        self.engine.seek_to(clamped);
        let dur = self.state.lock().await.duration;
        let _ = self.tx_ev.send(PlayerEvent::Progress {
            pos: clamped,
            duration: dur,
        });
    }

    pub async fn seek_percent(&self, pct: f64) {
        let dur = self.state.lock().await.duration;
        if dur > 0.0 {
            self.seek_to((pct.clamp(0.0, 100.0) / 100.0) * dur).await;
        }
    }

    pub async fn set_volume(&self, volume: u8) {
        let v = volume.min(100);
        self.state.lock().await.volume = v;
        self.engine.set_volume(v);
        let _ = self.tx_ev.send(PlayerEvent::VolumeChanged(v));
    }

    pub async fn append_queue(&self, track: Track) {
        let q = {
            let mut st = self.state.lock().await;
            if let Some(ref mut orig) = st.unshuffled_queue {
                orig.push(track.clone());
            }
            st.queue.push(track);
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn play_next(&self, track: Track) {
        let q = {
            let mut st = self.state.lock().await;
            if let Some(ref mut orig) = st.unshuffled_queue {
                orig.insert(0, track.clone());
            }
            st.queue.insert(0, track);
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn append_many(&self, tracks: Vec<Track>) {
        let q = {
            let mut st = self.state.lock().await;
            if let Some(ref mut orig) = st.unshuffled_queue {
                orig.extend(tracks.iter().cloned());
            }
            st.queue.extend(tracks);
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn move_queue_item(&self, old_idx: usize, new_idx: usize) {
        let q = {
            let mut st = self.state.lock().await;
            if old_idx < st.queue.len() && new_idx < st.queue.len() && old_idx != new_idx {
                let item = st.queue.remove(old_idx);
                st.queue.insert(new_idx, item);
            }
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn remove_queue_item(&self, idx: usize) {
        let q = {
            let mut st = self.state.lock().await;
            if idx < st.queue.len() {
                let removed = st.queue.remove(idx);
                if let Some(ref mut orig) = st.unshuffled_queue {
                    if let Some(pos) = orig.iter().position(|t| t.id == removed.id) {
                        orig.remove(pos);
                    }
                }
            }
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn clear_queue(&self) {
        {
            let mut st = self.state.lock().await;
            st.queue.clear();
            st.unshuffled_queue = None;
            st.shuffled = false;
        }
        let _ = self.tx_ev.send(PlayerEvent::ShuffleChanged(false));
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(Vec::new()));
    }

    pub async fn toggle_shuffle(&self) -> bool {
        let (shuffled, q) = {
            let mut st = self.state.lock().await;
            if st.shuffled {
                if let Some(orig) = st.unshuffled_queue.take() {
                    st.queue = orig;
                }
                st.shuffled = false;
            } else {
                st.unshuffled_queue = Some(st.queue.clone());
                let mut rng = rand::rng();
                st.queue.shuffle(&mut rng);
                st.shuffled = true;
            }
            (st.shuffled, st.queue.clone())
        };
        let _ = self.tx_ev.send(PlayerEvent::ShuffleChanged(shuffled));
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        shuffled
    }

    pub async fn shuffle_queue(&self) {
        let q = {
            let mut st = self.state.lock().await;
            if !st.shuffled {
                st.unshuffled_queue = Some(st.queue.clone());
                st.shuffled = true;
            }
            let mut rng = rand::rng();
            st.queue.shuffle(&mut rng);
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::ShuffleChanged(true));
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn set_loop_mode(&self, mode: LoopMode) {
        self.state.lock().await.loop_mode = mode;
        let _ = self.tx_ev.send(PlayerEvent::LoopChanged(mode));
    }

    pub async fn cycle_loop(&self) -> LoopMode {
        let next = {
            let mut st = self.state.lock().await;
            st.loop_mode = st.loop_mode.next();
            st.loop_mode
        };
        let _ = self.tx_ev.send(PlayerEvent::LoopChanged(next));
        next
    }

    pub async fn set_crossfade(&self, secs: u64) {
        self.state.lock().await.crossfade_seconds = secs;
        let _ = self.tx_ev.send(PlayerEvent::CrossfadeChanged(secs));
    }

    pub async fn cycle_crossfade(&self) -> u64 {
        let next = {
            let mut st = self.state.lock().await;
            let idx = CROSSFADE_PRESETS
                .iter()
                .position(|&x| x == st.crossfade_seconds)
                .unwrap_or(0);
            st.crossfade_seconds = CROSSFADE_PRESETS[(idx + 1) % CROSSFADE_PRESETS.len()];
            st.crossfade_seconds
        };
        let _ = self.tx_ev.send(PlayerEvent::CrossfadeChanged(next));
        next
    }

    pub async fn set_speed(&self, speed: f64) {
        let clamped = speed.clamp(0.5, 2.5);
        self.state.lock().await.speed = clamped;
        self.engine.set_speed(clamped);
        let _ = self.tx_ev.send(PlayerEvent::SpeedChanged(clamped));
    }

    pub async fn cycle_speed(&self) -> f64 {
        let next = {
            let mut st = self.state.lock().await;
            let idx = SPEED_PRESETS
                .iter()
                .position(|&x| (x - st.speed).abs() < 0.01)
                .unwrap_or(1);
            st.speed = SPEED_PRESETS[(idx + 1) % SPEED_PRESETS.len()];
            st.speed
        };
        self.engine.set_speed(next);
        let _ = self.tx_ev.send(PlayerEvent::SpeedChanged(next));
        next
    }

    pub async fn cycle_eq(&self) -> String {
        let (next, gains) = {
            let mut st = self.state.lock().await;
            let base = if st.eq_preset == "custom" {
                "flat"
            } else {
                &st.eq_preset
            };
            st.eq_preset = next_eq_preset_id(base).to_string();
            let g = get_eq_preset(&st.eq_preset).gains_db;
            st.custom_eq_gains = g;
            (st.eq_preset.clone(), g)
        };
        self.engine.set_eq_gains(&gains);
        let _ = self.tx_ev.send(PlayerEvent::EqChanged(next.clone(), gains));
        next
    }

    pub async fn set_eq_preset_id(&self, id: &str) -> String {
        let preset = get_eq_preset(id);
        let valid = preset.id.to_string();
        let gains = preset.gains_db;
        {
            let mut st = self.state.lock().await;
            st.eq_preset = valid.clone();
            st.custom_eq_gains = gains;
        }
        self.engine.set_eq_gains(&gains);
        let _ = self.tx_ev.send(PlayerEvent::EqChanged(valid.clone(), gains));
        valid
    }

    pub async fn set_custom_eq_gains(&self, gains: [f64; 7]) {
        {
            let mut st = self.state.lock().await;
            st.eq_preset = "custom".to_string();
            st.custom_eq_gains = gains;
        }
        self.engine.set_eq_gains(&gains);
        let _ = self
            .tx_ev
            .send(PlayerEvent::EqChanged("custom".to_string(), gains));
    }

    pub async fn set_loudness(&self, enabled: bool) {
        self.state.lock().await.loudness_norm = enabled;
        self.engine.set_loudness(enabled);
        let _ = self.tx_ev.send(PlayerEvent::LoudnessChanged(enabled));
    }

    pub async fn toggle_loudness(&self) -> bool {
        let next = {
            let mut st = self.state.lock().await;
            st.loudness_norm = !st.loudness_norm;
            st.loudness_norm
        };
        self.engine.set_loudness(next);
        let _ = self.tx_ev.send(PlayerEvent::LoudnessChanged(next));
        next
    }

    pub async fn set_skip_silence(&self, enabled: bool) {
        self.state.lock().await.skip_silence = enabled;
        self.engine.set_skip_silence(enabled);
        let _ = self.tx_ev.send(PlayerEvent::SkipSilenceChanged(enabled));
    }

    pub async fn toggle_skip_silence(&self) -> bool {
        let next = {
            let mut st = self.state.lock().await;
            st.skip_silence = !st.skip_silence;
            st.skip_silence
        };
        self.engine.set_skip_silence(next);
        let _ = self.tx_ev.send(PlayerEvent::SkipSilenceChanged(next));
        next
    }

    pub async fn shutdown(&self) {
        self.engine.shutdown();
    }
}
