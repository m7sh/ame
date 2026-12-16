use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use tokio::sync::{Mutex, mpsc};

use crate::audio_engine::{AudioEngine, AudioEvent, AudioSourceSpec};
use crate::equalizer::next_eq_preset_id;
use crate::models::{LoopMode, ResolvedStream, Track};
use crate::stream_resolver::StreamResolver;

pub const CROSSFADE_PRESETS: [u64; 3] = [0, 3, 6];
pub const SPEED_PRESETS: [f64; 5] = [1.0, 1.25, 1.5, 2.0, 0.75];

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
    VolumeChanged(u8),
    CrossfadeChanged(u64),
    SpeedChanged(f64),
    EqChanged(String),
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
    pub history: Vec<Track>,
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
    pub skip_silence: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            current_track: None,
            current_stream: None,
            queue: Vec::new(),
            history: Vec::new(),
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
            skip_silence: false,
        }
    }
}

#[derive(Clone)]
pub struct RustPlayer {
    pub state: Arc<Mutex<PlayerState>>,
    engine: Arc<AudioEngine>,
    active_deck: Arc<AtomicUsize>,
    crossfade_triggered_gen: Arc<AtomicU64>,
    resolver: StreamResolver,
    tx_ev: mpsc::UnboundedSender<PlayerEvent>,
    play_gen: Arc<AtomicU64>,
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
        {
            let vol = 80;
            engine.set_volume(vol);
        }

        let player = Self {
            state,
            engine,
            active_deck: Arc::new(AtomicUsize::new(0)),
            crossfade_triggered_gen: Arc::new(AtomicU64::new(0)),
            resolver,
            tx_ev,
            play_gen: Arc::new(AtomicU64::new(0)),
        };

        let me = player.clone();
        tokio::spawn(async move {
            while let Some(ev) = rx_audio.recv().await {
                me.handle_audio_event(ev).await;
            }
        });

        player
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
                    if st.is_buffering == active {
                        return;
                    }
                    st.is_buffering = active;
                    (st.is_playing, st.is_paused)
                };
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
                let maybe_crossfade = {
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
                    if cf > 0
                        && st.loop_mode == LoopMode::Off
                        && !st.queue.is_empty()
                        && d > (cf as f64 + 4.0)
                        && (d - pos) <= cf as f64
                        && self.crossfade_triggered_gen.load(Ordering::SeqCst) != cur_gen
                    {
                        self.crossfade_triggered_gen.store(cur_gen, Ordering::SeqCst);
                        let next_tr = st.queue.remove(0);
                        if let Some(prev) = st.current_track.take() {
                            st.history.push(prev);
                        }
                        Some((next_tr, st.queue.clone(), cf))
                    } else {
                        None
                    }
                };

                let _ = self.tx_ev.send(PlayerEvent::Progress {
                    pos,
                    duration: if duration > 0.5 {
                        duration
                    } else {
                        self.state.lock().await.duration
                    },
                });

                if let Some((next_tr, q, cf_secs)) = maybe_crossfade {
                    let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
                    self.start_track_with_crossfade(next_tr, 0.0, Some(cf_secs as f64))
                        .await;
                }
            }
            AudioEvent::Ended { deck_id } => {
                if deck_id != self.active_deck.load(Ordering::Relaxed) {
                    return;
                }
                self.on_track_eof().await;
            }
            AudioEvent::Error { deck_id, message } => {
                if deck_id != self.active_deck.load(Ordering::Relaxed) {
                    let _ = self.tx_ev.send(PlayerEvent::Message(message));
                    return;
                }
                let (cur, bad_client) = {
                    let st = self.state.lock().await;
                    (
                        st.current_track.clone(),
                        st.current_stream.as_ref().map(|s| s.client_id.clone()),
                    )
                };
                if let Some(tr) = cur {
                    self.resolver.invalidate(&tr.id, bad_client.as_deref());
                    let _ = self.tx_ev.send(PlayerEvent::Message(format!(
                        "{} — {}",
                        tr.title, message
                    )));
                    let me = self.clone();
                    tokio::spawn(async move {
                        me.next_track().await;
                    });
                } else {
                    let _ = self.tx_ev.send(PlayerEvent::Message(message));
                }
            }
        }
    }

    async fn on_track_eof(&self) {
        let (loop_mode, cur, next_opt, autoplay) = {
            let mut st = self.state.lock().await;
            let lm = st.loop_mode;
            let cur = st.current_track.clone();
            if lm == LoopMode::LoopOne {
                (lm, cur, None, st.autoplay)
            } else if lm == LoopMode::StopAfterOne {
                st.is_playing = false;
                st.is_paused = false;
                st.is_buffering = false;
                (lm, cur, None, st.autoplay)
            } else {
                let next = if st.queue.is_empty() {
                    None
                } else {
                    Some(st.queue.remove(0))
                };
                (lm, cur, next, st.autoplay)
            }
        };

        match loop_mode {
            LoopMode::LoopOne => {
                if let Some(tr) = cur {
                    self.start_track(tr, 0.0).await;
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
            LoopMode::Off => {
                let q = self.state.lock().await.queue.clone();
                let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
                if let Some(next_tr) = next_opt {
                    self.start_track(next_tr, 0.0).await;
                } else {
                    self.engine.stop_all();
                    {
                        let mut st = self.state.lock().await;
                        st.is_playing = false;
                        st.is_paused = false;
                        st.is_buffering = false;
                    }
                    let _ = self.tx_ev.send(PlayerEvent::StateChanged {
                        is_playing: false,
                        is_paused: false,
                        is_buffering: false,
                    });
                    if autoplay {
                        if let Some(last) = cur {
                            let _ = self.tx_ev.send(PlayerEvent::AutoplayTrigger(last));
                        }
                    }
                }
            }
        }
    }

    pub async fn play_with_queue(&self, track: Track, queue: Vec<Track>) {
        {
            let mut st = self.state.lock().await;
            if let Some(prev) = st.current_track.take() {
                if prev.id != track.id {
                    st.history.push(prev);
                }
            }
            st.queue = queue.clone();
        }
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(queue));
        self.start_track(track, 0.0).await;
    }

    pub async fn play_from_queue(&self, index: usize) {
        let target = {
            let mut st = self.state.lock().await;
            if index >= st.queue.len() {
                return;
            }
            if let Some(prev) = st.current_track.take() {
                st.history.push(prev);
            }
            st.queue.remove(index)
        };
        let q = self.state.lock().await.queue.clone();
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        self.start_track(target, 0.0).await;
    }

    async fn start_track(&self, track: Track, start_pos: f64) {
        self.start_track_with_crossfade(track, start_pos, None).await;
    }

    fn start_track_with_crossfade<'a>(
        &'a self,
        track: Track,
        start_pos: f64,
        crossfade_secs: Option<f64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let play_id = self.play_gen.fetch_add(1, Ordering::SeqCst) + 1;
            if crossfade_secs.is_none() {
                self.engine.stop_all();
            }

            {
                let mut st = self.state.lock().await;
                st.current_track = Some(track.clone());
                st.current_stream = None;
                st.is_playing = true;
                st.is_paused = false;
                st.is_buffering = true;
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
                let stream = match me.resolver.resolve(&track.id, false).await {
                    Ok(s) => s,
                    Err(e) => {
                        if me.play_gen.load(Ordering::SeqCst) == play_id {
                            let mut st = me.state.lock().await;
                            st.is_playing = false;
                            st.is_buffering = false;
                            let _ = me
                                .tx_ev
                                .send(PlayerEvent::Message(format!("could not play {}: {e}", track.title)));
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

                let (speed, eq, norm, skip, vol, protected) = {
                    let mut st = me.state.lock().await;
                    if me.play_gen.load(Ordering::SeqCst) != play_id {
                        return;
                    }
                    st.current_stream = Some(stream.clone());
                    if stream.duration_seconds > 0.0 && st.duration <= 0.0 {
                        st.duration = stream.duration_seconds;
                    }
                    let mut prot = vec![track.id.clone()];
                    if let Some(n) = st.queue.first() {
                        prot.push(n.id.clone());
                    }
                    (
                        st.speed,
                        st.eq_preset.clone(),
                        st.loudness_norm,
                        st.skip_silence,
                        st.volume,
                        prot,
                    )
                };

                me.resolver
                    .audio_cache
                    .ensure_cached_async(stream.clone(), protected);

                let spec = AudioSourceSpec {
                    url: stream.url.clone(),
                    cached_path: stream.cached_path.clone(),
                    headers: stream.headers.clone(),
                    mime_type: stream.mime_type.clone(),
                    duration_hint: if stream.duration_seconds > 0.0 {
                        stream.duration_seconds
                    } else {
                        track.duration_seconds as f64
                    },
                    loudness_db: stream.loudness_db.unwrap_or(0.0),
                };

                me.engine.set_volume(vol);
                me.engine.set_speed(speed);
                me.engine.set_eq(&eq);
                me.engine.set_loudness(norm);
                me.engine.set_skip_silence(skip);

                let cur_deck = me.active_deck.load(Ordering::Relaxed);
                if let Some(cf) = crossfade_secs {
                    let target_deck = 1 - cur_deck;
                    me.engine.load_and_play(target_deck, spec, start_pos);
                    me.active_deck.store(target_deck, Ordering::Relaxed);
                    me.engine.start_crossfade(target_deck, cf);
                } else {
                    let target_deck = 0;
                    me.active_deck.store(target_deck, Ordering::Relaxed);
                    me.engine.load_and_play(target_deck, spec, start_pos);
                    me.engine.activate_deck(target_deck);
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
            if !st.is_playing && st.current_track.is_some() {
                let tr = st.current_track.clone().unwrap();
                let pos = st.pos;
                drop(st);
                self.start_track(tr, pos).await;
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
        let next_opt = {
            let mut st = self.state.lock().await;
            if let Some(cur) = st.current_track.take() {
                st.history.push(cur);
            }
            if st.queue.is_empty() {
                None
            } else {
                Some(st.queue.remove(0))
            }
        };
        let q = self.state.lock().await.queue.clone();
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        if let Some(tr) = next_opt {
            self.start_track(tr, 0.0).await;
        } else {
            self.stop().await;
        }
    }

    pub async fn prev_track(&self) {
        let prev_opt = {
            let mut st = self.state.lock().await;
            if st.pos > 4.0 {
                st.current_track.clone()
            } else if let Some(prev) = st.history.pop() {
                if let Some(cur) = st.current_track.take() {
                    st.queue.insert(0, cur);
                }
                Some(prev)
            } else {
                st.current_track.clone()
            }
        };
        let q = self.state.lock().await.queue.clone();
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
        if let Some(tr) = prev_opt {
            self.start_track(tr, 0.0).await;
        }
    }

    pub async fn stop(&self) {
        self.play_gen.fetch_add(1, Ordering::SeqCst);
        {
            let mut st = self.state.lock().await;
            st.is_playing = false;
            st.is_paused = false;
            st.is_buffering = false;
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
        self.engine.seek_to(seconds);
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
            st.queue.push(track);
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn play_next(&self, track: Track) {
        let q = {
            let mut st = self.state.lock().await;
            st.queue.insert(0, track);
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn append_many(&self, tracks: Vec<Track>) {
        let q = {
            let mut st = self.state.lock().await;
            st.queue.extend(tracks);
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn move_queue_item(&self, old_idx: usize, new_idx: usize) {
        let q = {
            let mut st = self.state.lock().await;
            if old_idx < st.queue.len() && new_idx < st.queue.len() {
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
                st.queue.remove(idx);
            }
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
    }

    pub async fn clear_queue(&self) {
        self.state.lock().await.queue.clear();
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(Vec::new()));
    }

    pub async fn shuffle_queue(&self) {
        let q = {
            let mut st = self.state.lock().await;
            let n = st.queue.len();
            if n > 1 {
                let mut seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1);
                for i in (1..n).rev() {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let j = (seed as usize) % (i + 1);
                    st.queue.swap(i, j);
                }
            }
            st.queue.clone()
        };
        let _ = self.tx_ev.send(PlayerEvent::QueueChanged(q));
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

    pub async fn cycle_speed(&self) -> f64 {
        let next = {
            let mut st = self.state.lock().await;
            let idx = SPEED_PRESETS
                .iter()
                .position(|&x| (x - st.speed).abs() < 0.01)
                .unwrap_or(0);
            st.speed = SPEED_PRESETS[(idx + 1) % SPEED_PRESETS.len()];
            st.speed
        };
        self.engine.set_speed(next);
        let _ = self.tx_ev.send(PlayerEvent::SpeedChanged(next));
        next
    }

    pub async fn cycle_eq(&self) -> String {
        let next = {
            let mut st = self.state.lock().await;
            st.eq_preset = next_eq_preset_id(&st.eq_preset).to_string();
            st.eq_preset.clone()
        };
        self.engine.set_eq(&next);
        let _ = self.tx_ev.send(PlayerEvent::EqChanged(next.clone()));
        next
    }

    pub async fn set_eq_preset_id(&self, id: &str) -> String {
        let valid = crate::equalizer::get_eq_preset(id).id.to_string();
        {
            let mut st = self.state.lock().await;
            st.eq_preset = valid.clone();
        }
        self.engine.set_eq(&valid);
        let _ = self.tx_ev.send(PlayerEvent::EqChanged(valid.clone()));
        valid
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
