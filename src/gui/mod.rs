mod views;
mod widgets;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{ColorImage, CornerRadius, Stroke, TextureHandle, TextureOptions, Visuals};
use image::DynamicImage;
use tokio::sync::mpsc;

use crate::artwork::ArtworkCache;
use crate::audio_cache::AudioCache;
use crate::gui::widgets::TrackRowAction;
use crate::integrations::{DiscordRpc, ListenBrainzClient};
use crate::models::{
    Album, AppSettings, Artist, Category, LoopMode, Playlist, ResolvedStream, SongInfo,
    StatsSummary, Track,
};
use crate::mpris::{MprisCommand, MprisHandle, MprisSnapshot};
use crate::player::{PlayerEvent, RustPlayer};
use crate::storage::{
    FavouritesStore, HomeBundleCache, RecentHistoryStore, SavedQueue, SettingsStore, StatsStore,
};
use crate::stream_resolver::StreamResolver;
use crate::theme::{ThemeManager, c32};
use crate::ytmusic::{YtMusicClient, is_spotify_playlist_url};

const SLEEP_PRESETS_MIN: [u64; 5] = [0, 15, 30, 45, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewId {
    Home,
    Explore,
    MoodDetail,
    Radio,
    PlaylistDetail,
    ArtistDetail,
    Search,
    Library,
    Queue,
    Equalizer,
    Stats,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalMode {
    None,
    Help,
    SongInfo,
}

enum BgMsg {
    Player(PlayerEvent),
    Mpris(MprisCommand),
    HomeLoaded(Result<HomeBundleCache, String>),
    ExploreLoaded(Result<(Vec<Album>, Vec<Track>, Vec<Category>), String>),
    MoodLoaded(String, Result<Vec<Playlist>, String>),
    PlaylistLoaded(String, Result<(Playlist, Vec<Track>), String>),
    AlbumLoaded(String, Result<(Album, Vec<Track>), String>),
    ArtistLoaded(String, Result<(Artist, Vec<Track>, Vec<Album>), String>),
    SearchLoaded(u64, Result<(Vec<Track>, Vec<Album>, Vec<Artist>, Vec<Playlist>), String>),
    SpotifyImported(Result<(String, Vec<Track>), String>),
    RadioLoaded(Track, Result<Vec<Track>, String>, bool),
    AutoplayLoaded(Result<Vec<Track>, String>),
    ArtworkLoaded(String, Option<DynamicImage>),
    SongInfoLoaded(String, SongInfo),
}

pub struct AmeApp {
    rt: tokio::runtime::Handle,
    tx: mpsc::UnboundedSender<BgMsg>,
    rx: mpsc::UnboundedReceiver<BgMsg>,
    player: Arc<RustPlayer>,
    ytm: YtMusicClient,
    pub audio_cache: AudioCache,
    pub artwork_cache: ArtworkCache,
    settings_store: SettingsStore,
    fav_store: FavouritesStore,
    recent_store: RecentHistoryStore,
    stats_store: StatsStore,
    pub theme_mgr: ThemeManager,
    discord: DiscordRpc,
    mpris: MprisHandle,
    pub lb_client: ListenBrainzClient,

    pub active_view: ViewId,
    pub back_stack: Vec<ViewId>,
    pub forward_stack: Vec<ViewId>,
    pub modal: ModalMode,
    pub show_sidebar: bool,
    pub show_right_panel: bool,
    pub full_screen_player: bool,
    pub fullscreen_tab: usize,
    pub settings: AppSettings,
    pub toast: Option<(String, Instant)>,

    // Sub-tabs
    pub home_tab: usize,
    pub explore_tab: usize,
    pub search_tab: usize,
    pub library_tab: usize,
    pub artist_tab: usize,
    pub stats_period: usize,

    // Collections
    pub home_recs: Vec<Track>,
    pub home_recent: Vec<Track>,
    pub home_trending: Vec<Track>,
    pub home_playlists: Vec<Playlist>,
    pub home_loading: bool,

    pub explore_albums: Vec<Album>,
    pub explore_trending: Vec<Track>,
    pub explore_moods: Vec<Category>,
    pub explore_loading: bool,
    pub explore_loaded: bool,

    pub mood_title: String,
    pub mood_playlists: Vec<Playlist>,
    pub mood_loading: bool,

    pub radio_seed: Option<Track>,
    pub radio_tracks: Vec<Track>,
    pub radio_loading: bool,

    pub detail_title: String,
    pub detail_subtitle: String,
    pub detail_tracks: Vec<Track>,
    pub detail_loading: bool,

    pub artist_detail: Option<Artist>,
    pub artist_songs: Vec<Track>,
    pub artist_albums: Vec<Album>,
    pub artist_loading: bool,

    pub search_query: String,
    pub search_has_focus: bool,
    pub focus_search_next: bool,
    pub search_songs: Vec<Track>,
    pub search_albums: Vec<Album>,
    pub search_artists: Vec<Artist>,
    pub search_playlists: Vec<Playlist>,
    pub search_loading: bool,
    search_seq: u64,

    pub favourites: Vec<Track>,
    pub queue: Vec<Track>,
    pub stats_summary: StatsSummary,

    // Playback state mirror
    pub current_track: Option<Track>,
    pub current_stream: Option<ResolvedStream>,
    pub current_quality: String,
    pub is_playing: bool,
    pub is_paused: bool,
    pub is_buffering: bool,
    pub pos: f64,
    pub duration: f64,
    pub volume: u8,
    pre_mute_volume: Option<u8>,
    pub shuffled: bool,
    pub loop_mode: LoopMode,
    pub crossfade_seconds: u64,
    pub loudness_norm: bool,
    pub speed: f64,
    pub eq_preset: String,
    pub custom_eq_gains: [f64; 7],
    pub skip_silence: bool,

    // Visual meters & artwork textures
    pub spectrum_bands: Vec<f32>,
    pub spectrum_peaks: Vec<f32>,
    pub left_db: f32,
    pub right_db: f32,
    pub peak_left_db: f32,
    pub peak_right_db: f32,
    pub textures: HashMap<String, TextureHandle>,
    current_artwork: Option<DynamicImage>,
    pub song_info: Option<SongInfo>,

    // Timers & tracking
    last_tick: Instant,
    last_theme_poll: Instant,
    last_mpris_push: Instant,
    listen_accum_s: f64,
    pending_listen_s: f64,
    sleep_minutes: u64,
    sleep_deadline: Option<Instant>,
    pub sleep_remaining_s: u64,
    theme_dirty: bool,
    queue_dirty: bool,
    pub cached_audio_stats: (u64, usize),
    last_cache_stat_poll: Instant,
    pub dragging_seek_frac: Option<f64>,
    pub dragging_volume: Option<u8>,
}

impl AmeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: tokio::runtime::Handle) -> Self {
        let _guard = rt.enter();

        let settings_store = SettingsStore::load_default();
        let fav_store = FavouritesStore::load_default();
        let recent_store = RecentHistoryStore::load_default();
        let mut stats_store = StatsStore::load_default();
        let theme_mgr = ThemeManager::new(&settings_store.data.theme_mode);

        let http = reqwest::Client::builder()
            .pool_max_idle_per_host(8)
            .tcp_keepalive(Duration::from_secs(30))
            .build()
            .expect("http client");
        let audio_cache = AudioCache::new(http.clone());
        let resolver = StreamResolver::new(http.clone(), audio_cache.clone());
        let ytm = YtMusicClient::new(http.clone());
        let artwork_cache = ArtworkCache::new(http.clone());

        let (tx, rx) = mpsc::unbounded_channel::<BgMsg>();
        let (tx_player, mut rx_player) = mpsc::unbounded_channel::<PlayerEvent>();
        let player = Arc::new(RustPlayer::new(resolver, http.clone(), tx_player));

        let s = settings_store.data.clone();
        let player_init = player.clone();
        let saved_q = SavedQueue::load();
        rt.spawn(async move {
            player_init
                .apply_settings(
                    s.volume,
                    s.autoplay,
                    s.crossfade_seconds,
                    s.loudness_normalization,
                    s.speed,
                    s.eq_preset,
                    s.custom_eq_gains,
                    s.skip_silence,
                )
                .await;
            if let Some(sq) = saved_q {
                if sq.current.is_some() || !sq.queue.is_empty() {
                    player_init.restore_queue(sq.current, sq.queue).await;
                }
            }
        });

        let discord = DiscordRpc::spawn();
        let (mpris, mut mpris_rx) = MprisHandle::spawn(settings_store.data.mpris_enabled);
        let lb_client = ListenBrainzClient::new(
            http,
            settings_store.data.listenbrainz_token.clone(),
            settings_store.data.scrobble_enabled,
        );

        let ctx_p = cc.egui_ctx.clone();
        let tx_p = tx.clone();
        rt.spawn(async move {
            while let Some(ev) = rx_player.recv().await {
                if tx_p.send(BgMsg::Player(ev)).is_err() {
                    break;
                }
                ctx_p.request_repaint();
            }
        });

        let ctx_m = cc.egui_ctx.clone();
        let tx_m = tx.clone();
        rt.spawn(async move {
            while let Some(cmd) = mpris_rx.recv().await {
                if tx_m.send(BgMsg::Mpris(cmd)).is_err() {
                    break;
                }
                ctx_m.request_repaint();
            }
        });

        let cached_home = HomeBundleCache::load();
        let favs = fav_store.all();
        let recent = recent_store.all();
        let stats_summary = stats_store.summary("month");

        let mut app = Self {
            rt,
            tx,
            rx,
            player,
            ytm,
            audio_cache: audio_cache.clone(),
            artwork_cache,
            show_sidebar: settings_store.data.show_sidebar,
            show_right_panel: settings_store.data.show_right_panel,
            crossfade_seconds: settings_store.data.crossfade_seconds,
            loudness_norm: settings_store.data.loudness_normalization,
            speed: settings_store.data.speed,
            volume: settings_store.data.volume,
            eq_preset: settings_store.data.eq_preset.clone(),
            custom_eq_gains: settings_store.data.custom_eq_gains,
            skip_silence: settings_store.data.skip_silence,
            settings: settings_store.data.clone(),
            settings_store,
            fav_store,
            recent_store,
            stats_store,
            theme_mgr,
            discord,
            mpris,
            lb_client,
            active_view: ViewId::Home,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            modal: ModalMode::None,
            full_screen_player: false,
            fullscreen_tab: 0,
            toast: None,
            home_tab: 0,
            explore_tab: 0,
            search_tab: 0,
            library_tab: 0,
            artist_tab: 0,
            stats_period: 0,
            home_recs: cached_home.as_ref().map(|c| c.recs.clone()).unwrap_or_default(),
            home_recent: recent,
            home_trending: cached_home.as_ref().map(|c| c.trending.clone()).unwrap_or_default(),
            home_playlists: cached_home.as_ref().map(|c| c.playlists.clone()).unwrap_or_default(),
            home_loading: true,
            explore_albums: Vec::new(),
            explore_trending: Vec::new(),
            explore_moods: Vec::new(),
            explore_loading: false,
            explore_loaded: false,
            mood_title: String::new(),
            mood_playlists: Vec::new(),
            mood_loading: false,
            radio_seed: None,
            radio_tracks: Vec::new(),
            radio_loading: false,
            detail_title: String::new(),
            detail_subtitle: String::new(),
            detail_tracks: Vec::new(),
            detail_loading: false,
            artist_detail: None,
            artist_songs: Vec::new(),
            artist_albums: Vec::new(),
            artist_loading: false,
            search_query: String::new(),
            search_has_focus: false,
            focus_search_next: false,
            search_songs: Vec::new(),
            search_albums: Vec::new(),
            search_artists: Vec::new(),
            search_playlists: Vec::new(),
            search_loading: false,
            search_seq: 0,
            favourites: favs,
            queue: Vec::new(),
            stats_summary,
            current_track: None,
            current_stream: None,
            current_quality: String::new(),
            is_playing: false,
            is_paused: false,
            is_buffering: false,
            pos: 0.0,
            duration: 0.0,
            pre_mute_volume: None,
            shuffled: false,
            loop_mode: LoopMode::Off,
            spectrum_bands: vec![0.0; 32],
            spectrum_peaks: vec![0.0; 32],
            left_db: -60.0,
            right_db: -60.0,
            peak_left_db: -60.0,
            peak_right_db: -60.0,
            textures: HashMap::new(),
            current_artwork: None,
            song_info: None,
            last_tick: Instant::now(),
            last_theme_poll: Instant::now(),
            last_mpris_push: Instant::now(),
            listen_accum_s: 0.0,
            pending_listen_s: 0.0,
            sleep_minutes: 0,
            sleep_deadline: None,
            sleep_remaining_s: 0,
            theme_dirty: true,
            queue_dirty: false,
            cached_audio_stats: audio_cache.cache_size_bytes(),
            last_cache_stat_poll: Instant::now(),
            dragging_seek_frac: None,
            dragging_volume: None,
        };

        app.apply_egui_theme(&cc.egui_ctx);
        app.refresh_home();
        app
    }

    fn apply_egui_theme(&mut self, ctx: &egui::Context) {
        let t = &self.theme_mgr.current_theme;
        let mut vis = if t.mode == "light" {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        vis.panel_fill = c32(t.panel);
        vis.window_fill = c32(t.panel);
        vis.extreme_bg_color = c32(t.background);
        vis.faint_bg_color = c32(t.surface);
        vis.override_text_color = Some(c32(t.foreground));
        vis.selection.bg_fill = c32(t.accent);
        vis.selection.stroke = Stroke::new(1.0, c32(t.ink));
        vis.widgets.noninteractive.bg_fill = c32(t.panel);
        vis.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c32(t.border));
        vis.widgets.inactive.bg_fill = c32(t.surface);
        vis.widgets.inactive.corner_radius = CornerRadius::same(7);
        vis.widgets.hovered.bg_fill = c32(t.hover);
        vis.widgets.hovered.corner_radius = CornerRadius::same(7);
        vis.widgets.active.bg_fill = c32(t.accent);
        vis.widgets.active.fg_stroke = Stroke::new(1.0, c32(t.ink));
        ctx.set_visuals(vis);
        self.theme_dirty = false;
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMsg::Player(ev) => self.handle_player_event(ev, ctx),
                BgMsg::Mpris(cmd) => self.handle_mpris_command(cmd, ctx),
                BgMsg::HomeLoaded(res) => {
                    self.home_loading = false;
                    match res {
                        Ok(bundle) => {
                            bundle.save();
                            self.home_recs = bundle.recs;
                            self.home_trending = bundle.trending;
                            self.home_playlists = bundle.playlists;
                        }
                        Err(e) => self.notify(format!("Home load failed: {e}")),
                    }
                }
                BgMsg::ExploreLoaded(res) => {
                    self.explore_loading = false;
                    match res {
                        Ok((al, tr, md)) => {
                            self.explore_albums = al;
                            self.explore_trending = tr;
                            self.explore_moods = md;
                            self.explore_loaded = true;
                        }
                        Err(e) => self.notify(format!("Explore error: {e}")),
                    }
                }
                BgMsg::MoodLoaded(title, res) => {
                    self.mood_loading = false;
                    self.mood_title = title;
                    if let Ok(pls) = res {
                        self.mood_playlists = pls;
                    }
                }
                BgMsg::PlaylistLoaded(title, res) => {
                    self.detail_loading = false;
                    match res {
                        Ok((pl, tracks)) => {
                            self.detail_title = pl.title;
                            self.detail_subtitle = pl.author;
                            self.detail_tracks = tracks;
                        }
                        Err(e) => {
                            self.detail_title = title;
                            self.notify(format!("Playlist error: {e}"));
                        }
                    }
                }
                BgMsg::AlbumLoaded(title, res) => {
                    self.detail_loading = false;
                    match res {
                        Ok((al, tracks)) => {
                            self.detail_title = al.title;
                            self.detail_subtitle = al.artist;
                            self.detail_tracks = tracks;
                        }
                        Err(e) => {
                            self.detail_title = title;
                            self.notify(format!("Album error: {e}"));
                        }
                    }
                }
                BgMsg::ArtistLoaded(_name, res) => {
                    self.artist_loading = false;
                    if let Ok((ar, songs, albums)) = res {
                        self.artist_detail = Some(ar);
                        self.artist_songs = songs;
                        self.artist_albums = albums;
                    }
                }
                BgMsg::SearchLoaded(seq, res) => {
                    if seq == self.search_seq {
                        self.search_loading = false;
                        match res {
                            Ok((songs, albums, artists, playlists)) => {
                                self.search_songs = songs;
                                self.search_albums = albums;
                                self.search_artists = artists;
                                self.search_playlists = playlists;
                            }
                            Err(e) => self.notify(format!("Search error: {e}")),
                        }
                    }
                }
                BgMsg::SpotifyImported(res) => {
                    self.search_loading = false;
                    match res {
                        Ok((name, tracks)) => {
                            self.notify(format!("Imported {} tracks from {name}", tracks.len()));
                            self.search_songs = tracks;
                            self.search_tab = 0;
                        }
                        Err(e) => self.notify(format!("Spotify import failed: {e}")),
                    }
                }
                BgMsg::RadioLoaded(seed, res, autoplay_now) => {
                    self.radio_loading = false;
                    if let Ok(tracks) = res {
                        let filtered: Vec<Track> =
                            tracks.into_iter().filter(|t| t.id != seed.id).collect();
                        self.radio_seed = Some(seed.clone());
                        self.radio_tracks = filtered.clone();
                        if autoplay_now {
                            let p = self.player.clone();
                            self.rt.spawn(async move {
                                p.play_with_queue(seed, filtered).await;
                            });
                        }
                    }
                }
                BgMsg::AutoplayLoaded(res) => match res {
                    Ok(tracks) => {
                        let p = self.player.clone();
                        self.rt.spawn(async move {
                            p.append_autoplay_tracks(tracks).await;
                        });
                    }
                    Err(e) => {
                        self.player.clear_autoplay_in_flight();
                        self.notify(format!("Autoplay failed: {e}"));
                    }
                },
                BgMsg::ArtworkLoaded(id, img_opt) => {
                    self.artwork_cache.clear_in_flight(&id);
                    if let Some(img) = img_opt {
                        let color_img = dyn_to_color_image(&img);
                        let tex = ctx.load_texture(
                            format!("art_{id}"),
                            color_img,
                            TextureOptions::LINEAR,
                        );
                        self.textures.insert(id.clone(), tex);
                        // Keep texture map bounded to prevent unbounded GPU memory growth
                        if self.textures.len() > 220 {
                            let keep_id = self.current_track.as_ref().map(|t| t.id.clone());
                            let drop_key = self
                                .textures
                                .keys()
                                .find(|k| Some((*k).as_str()) != keep_id.as_deref())
                                .cloned();
                            if let Some(dk) = drop_key {
                                self.textures.remove(&dk);
                            }
                        }
                        if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(id.as_str()) {
                            self.current_artwork = Some(img);
                            if self.settings.dynamic_art_tint {
                                self.theme_mgr.apply_artwork_tint(self.current_artwork.as_ref());
                                self.theme_dirty = true;
                            }
                            self.push_mpris(true);
                        }
                    }
                }
                BgMsg::SongInfoLoaded(tid, info) => {
                    if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(tid.as_str()) {
                        self.song_info = Some(info);
                    }
                }
            }
        }
    }

    fn handle_player_event(&mut self, ev: PlayerEvent, _ctx: &egui::Context) {
        match ev {
            PlayerEvent::Meter {
                bands,
                left_db,
                right_db,
            } => {
                if self.spectrum_bands.len() != 32 {
                    self.spectrum_bands = vec![0.0; 32];
                    self.spectrum_peaks = vec![0.0; 32];
                }
                for (i, b) in bands.into_iter().take(32).enumerate() {
                    self.spectrum_bands[i] = b;
                    if b >= self.spectrum_peaks[i] {
                        self.spectrum_peaks[i] = b;
                    } else {
                        self.spectrum_peaks[i] = (self.spectrum_peaks[i] - 0.018).max(0.0);
                    }
                }
                self.left_db = left_db;
                self.right_db = right_db;
                if left_db >= self.peak_left_db {
                    self.peak_left_db = left_db;
                } else {
                    self.peak_left_db = (self.peak_left_db - 0.8).max(-60.0);
                }
                if right_db >= self.peak_right_db {
                    self.peak_right_db = right_db;
                } else {
                    self.peak_right_db = (self.peak_right_db - 0.8).max(-60.0);
                }
            }
            PlayerEvent::TrackChanged(tr_opt, qual) => {
                let same = self.current_track.as_ref().map(|t| &t.id)
                    == tr_opt.as_ref().map(|t| &t.id);
                if !same {
                    if let Some(prev) = &self.current_track {
                        if self.pending_listen_s >= 1.0 {
                            self.stats_store.record_listening(prev, self.pending_listen_s);
                            self.pending_listen_s = 0.0;
                        }
                    }
                    self.listen_accum_s = 0.0;
                    self.song_info = None;
                    self.current_artwork = None;
                    if let Some(ref tr) = tr_opt {
                        // Update UI memory immediately; flush JSON snapshots off the UI thread
                        let (sp, sb) = self.stats_store.record_play_in_memory(tr);
                        let (rp, rb) = self.recent_store.record_in_memory(tr);
                        self.home_recent = self.recent_store.all();
                        self.lb_client.submit_playing_now(tr);
                        self.ensure_artwork(tr);
                        self.rt.spawn_blocking(move || {
                            crate::storage::atomic_write_json_pub(&sp, &sb);
                            crate::storage::atomic_write_json_pub(&rp, &rb);
                        });
                    } else if self.settings.dynamic_art_tint {
                        self.theme_mgr.apply_artwork_tint(None);
                        self.theme_dirty = true;
                    }
                    self.queue_dirty = true;
                }
                self.current_track = tr_opt;
                if !qual.is_empty() {
                    self.current_quality = qual;
                } else if self.current_track.is_none() {
                    self.current_quality.clear();
                    self.current_stream = None;
                }
                self.sync_discord();
                self.push_mpris(true);
            }
            PlayerEvent::StreamInfo(s) => {
                self.current_stream = Some(s);
            }
            PlayerEvent::StateChanged {
                is_playing,
                is_paused,
                is_buffering,
            } => {
                self.is_playing = is_playing;
                self.is_paused = is_paused;
                self.is_buffering = is_buffering;
                self.sync_discord();
                self.push_mpris(true);
            }
            PlayerEvent::Progress { pos, duration } => {
                self.pos = pos;
                self.duration = duration;
                if self.last_mpris_push.elapsed() >= Duration::from_secs(1) {
                    self.push_mpris(false);
                }
            }
            PlayerEvent::QueueChanged(q) => {
                self.queue = q;
                self.queue_dirty = true;
            }
            PlayerEvent::ShuffleChanged(sh) => {
                self.shuffled = sh;
                self.push_mpris(true);
            }
            PlayerEvent::VolumeChanged(v) => {
                self.volume = v;
                self.settings.volume = v;
                self.push_mpris(true);
            }
            PlayerEvent::CrossfadeChanged(s) => {
                self.crossfade_seconds = s;
                self.settings.crossfade_seconds = s;
                self.save_settings();
            }
            PlayerEvent::SpeedChanged(sp) => {
                self.speed = sp;
                self.settings.speed = sp;
                self.save_settings();
            }
            PlayerEvent::EqChanged(id, gains) => {
                self.eq_preset = id.clone();
                self.custom_eq_gains = gains;
                self.settings.eq_preset = id;
                self.settings.custom_eq_gains = gains;
                self.save_settings();
            }
            PlayerEvent::SkipSilenceChanged(en) => {
                self.skip_silence = en;
                self.settings.skip_silence = en;
                self.save_settings();
            }
            PlayerEvent::LoudnessChanged(en) => {
                self.loudness_norm = en;
                self.settings.loudness_normalization = en;
                self.save_settings();
            }
            PlayerEvent::LoopChanged(lm) => {
                self.loop_mode = lm;
                self.push_mpris(true);
            }
            PlayerEvent::AutoplayTrigger(last) => {
                let y = self.ytm.clone();
                let tx = self.tx.clone();
                self.rt.spawn(async move {
                    let res = y.get_radio(&last.id, 25).await.map_err(|e| e.to_string());
                    let _ = tx.send(BgMsg::AutoplayLoaded(res));
                });
            }
            PlayerEvent::Message(m) => self.notify(m),
        }
    }

    fn handle_mpris_command(&mut self, cmd: MprisCommand, ctx: &egui::Context) {
        match cmd {
            MprisCommand::Play => {
                if !self.is_playing || self.is_paused {
                    self.toggle_pause();
                }
            }
            MprisCommand::Pause => {
                if self.is_playing && !self.is_paused {
                    self.toggle_pause();
                }
            }
            MprisCommand::PlayPause => self.toggle_pause(),
            MprisCommand::Stop => {
                let p = self.player.clone();
                self.rt.spawn(async move { p.stop().await });
            }
            MprisCommand::Next => self.next_track(),
            MprisCommand::Previous => self.prev_track(),
            MprisCommand::SeekRelative(d) => {
                let p = self.player.clone();
                self.rt.spawn(async move { p.seek_rel(d).await });
            }
            MprisCommand::SetPosition(s) => self.seek_to(s),
            MprisCommand::SetVolume(v) => self.set_volume(v),
            MprisCommand::SetShuffle(want) => {
                if want != self.shuffled {
                    self.toggle_shuffle();
                }
            }
            MprisCommand::SetLoop(m) => {
                let p = self.player.clone();
                self.rt.spawn(async move { p.set_loop_mode(m).await });
            }
            MprisCommand::Raise => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            MprisCommand::Quit => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let mut focus_search = false;
        let mut toggle_sidebar = false;
        let mut toggle_help = false;
        let mut toggle_play = false;
        let mut next = false;
        let mut prev = false;
        let mut seek_delta = 0.0f64;
        let mut vol_delta = 0i16;
        let mut mute = false;
        let mut shuffle = false;
        let mut cycle_loop = false;
        let mut cycle_cf = false;
        let mut cycle_eq = false;
        let mut cycle_theme = false;
        let mut close_modal = false;

        ctx.input(|i| {
            if i.modifiers.ctrl && i.key_pressed(egui::Key::K) {
                focus_search = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::B) {
                toggle_sidebar = true;
            }
            if i.key_pressed(egui::Key::Escape) {
                if self.modal != ModalMode::None {
                    close_modal = true;
                } else if self.full_screen_player {
                    self.full_screen_player = false;
                }
            }
            if self.search_has_focus {
                return;
            }
            if i.key_pressed(egui::Key::Q) {
                self.toggle_right_panel();
            }
            if i.key_pressed(egui::Key::F) && !i.modifiers.ctrl {
                self.full_screen_player = !self.full_screen_player;
            }
            if i.key_pressed(egui::Key::Space) {
                toggle_play = true;
            }
            if i.key_pressed(egui::Key::Slash) {
                focus_search = true;
            }
            if i.key_pressed(egui::Key::N) {
                next = true;
            }
            if i.key_pressed(egui::Key::P) {
                prev = true;
            }
            if i.key_pressed(egui::Key::ArrowLeft) {
                seek_delta = -5.0;
            }
            if i.key_pressed(egui::Key::ArrowRight) {
                seek_delta = 5.0;
            }
            if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) {
                vol_delta = 5;
            }
            if i.key_pressed(egui::Key::Minus) {
                vol_delta = -5;
            }
            if i.key_pressed(egui::Key::M) {
                mute = true;
            }
            if i.key_pressed(egui::Key::S) {
                shuffle = true;
            }
            if i.key_pressed(egui::Key::L) {
                cycle_loop = true;
            }
            if i.key_pressed(egui::Key::X) {
                cycle_cf = true;
            }
            if i.key_pressed(egui::Key::E) {
                cycle_eq = true;
            }
            if i.key_pressed(egui::Key::T) {
                cycle_theme = true;
            }
            if i.key_pressed(egui::Key::Questionmark) {
                toggle_help = true;
            }
        });

        if close_modal {
            self.modal = ModalMode::None;
        }
        if focus_search {
            self.focus_search_next = true;
        }
        if toggle_sidebar {
            self.toggle_sidebar();
        }
        if toggle_help {
            self.modal = if self.modal == ModalMode::Help {
                ModalMode::None
            } else {
                ModalMode::Help
            };
        }
        if toggle_play {
            self.toggle_pause();
        }
        if next {
            self.next_track();
        }
        if prev {
            self.prev_track();
        }
        if seek_delta != 0.0 {
            let p = self.player.clone();
            self.rt.spawn(async move { p.seek_rel(seek_delta).await });
        }
        if vol_delta != 0 {
            let nv = (self.volume as i16 + vol_delta).clamp(0, 100) as u8;
            self.set_volume(nv);
        }
        if mute {
            self.toggle_mute();
        }
        if shuffle {
            self.toggle_shuffle();
        }
        if cycle_loop {
            self.cycle_loop();
        }
        if cycle_cf {
            self.cycle_crossfade();
        }
        if cycle_eq {
            let p = self.player.clone();
            self.rt.spawn(async move {
                let _ = p.cycle_eq().await;
            });
        }
        if cycle_theme {
            self.cycle_theme();
        }
    }

    // ── Actions ─────────────────────────────────────────────────────────────

    pub fn navigate_to(&mut self, view: ViewId) {
        if self.active_view == view {
            return;
        }
        self.back_stack.push(self.active_view);
        self.forward_stack.clear();
        self.active_view = view;
        if view == ViewId::Explore && !self.explore_loaded && !self.explore_loading {
            self.explore_loading = true;
            let y = self.ytm.clone();
            let tx = self.tx.clone();
            self.rt.spawn(async move {
                let _ = tx.send(BgMsg::ExploreLoaded(
                    y.get_explore().await.map_err(|e| e.to_string()),
                ));
            });
        } else if view == ViewId::Library {
            self.favourites = self.fav_store.all();
            self.reload_stats();
        } else if view == ViewId::Stats {
            self.reload_stats();
        }
    }

    pub fn go_back(&mut self) {
        if let Some(prev) = self.back_stack.pop() {
            self.forward_stack.push(self.active_view);
            self.active_view = prev;
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(next) = self.forward_stack.pop() {
            self.back_stack.push(self.active_view);
            self.active_view = next;
        }
    }

    pub fn refresh_home(&mut self) {
        self.home_loading = true;
        let y = self.ytm.clone();
        let tx = self.tx.clone();
        let hist = self.home_recent.clone();
        let favs = self.favourites.clone();
        self.rt.spawn(async move {
            let res = y
                .get_home_bundle(&hist, &favs)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::HomeLoaded(res));
        });
    }

    pub fn trigger_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.navigate_to(ViewId::Search);
        self.search_loading = true;
        let y = self.ytm.clone();
        let tx = self.tx.clone();
        if is_spotify_playlist_url(&q) {
            self.rt.spawn(async move {
                let res = y.import_spotify_playlist(&q).await.map_err(|e| e.to_string());
                let _ = tx.send(BgMsg::SpotifyImported(res));
            });
        } else {
            self.search_seq += 1;
            let seq = self.search_seq;
            self.rt.spawn(async move {
                let res = y.search_all(&q).await.map_err(|e| e.to_string());
                let _ = tx.send(BgMsg::SearchLoaded(seq, res));
            });
        }
    }

    pub fn open_playlist(&mut self, id: &str, title: &str) {
        self.detail_loading = true;
        self.detail_title = title.to_string();
        self.detail_subtitle.clear();
        self.detail_tracks.clear();
        self.navigate_to(ViewId::PlaylistDetail);
        let y = self.ytm.clone();
        let tx = self.tx.clone();
        let id = id.to_string();
        let title = title.to_string();
        self.rt.spawn(async move {
            let res = y.get_playlist(&id).await.map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::PlaylistLoaded(title, res));
        });
    }

    pub fn open_album(&mut self, id: &str, title: &str) {
        self.detail_loading = true;
        self.detail_title = title.to_string();
        self.detail_subtitle.clear();
        self.detail_tracks.clear();
        self.navigate_to(ViewId::PlaylistDetail);
        let y = self.ytm.clone();
        let tx = self.tx.clone();
        let id = id.to_string();
        let title = title.to_string();
        self.rt.spawn(async move {
            let res = y.get_album(&id).await.map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::AlbumLoaded(title, res));
        });
    }

    pub fn open_artist(&mut self, id: &str, name: &str) {
        self.artist_loading = true;
        self.artist_detail = None;
        self.artist_songs.clear();
        self.artist_albums.clear();
        self.navigate_to(ViewId::ArtistDetail);
        let y = self.ytm.clone();
        let tx = self.tx.clone();
        let id = id.to_string();
        let name = name.to_string();
        self.rt.spawn(async move {
            let res = y.get_artist(&id).await.map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::ArtistLoaded(name, res));
        });
    }

    pub fn open_mood(&mut self, title: &str, params: &str) {
        self.mood_loading = true;
        self.mood_title = title.to_string();
        self.mood_playlists.clear();
        self.navigate_to(ViewId::MoodDetail);
        let y = self.ytm.clone();
        let tx = self.tx.clone();
        let title = title.to_string();
        let params = params.to_string();
        self.rt.spawn(async move {
            let res = y.get_mood_playlists(&params).await.map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::MoodLoaded(title, res));
        });
    }

    pub fn open_song_info(&mut self) {
        if let Some(tr) = self.current_track.clone() {
            self.modal = ModalMode::SongInfo;
            let y = self.ytm.clone();
            let tx = self.tx.clone();
            self.rt.spawn(async move {
                let info = y.get_song_info(&tr.id, &tr).await;
                let _ = tx.send(BgMsg::SongInfoLoaded(tr.id, info));
            });
        }
    }

    pub fn start_radio(&mut self, seed: &Track) {
        self.radio_loading = true;
        self.navigate_to(ViewId::Radio);
        let y = self.ytm.clone();
        let tx = self.tx.clone();
        let s = seed.clone();
        self.rt.spawn(async move {
            let res = y.get_radio(&s.id, 30).await.map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::RadioLoaded(s, res, true));
        });
    }

    pub fn handle_track_action(
        &mut self,
        act: TrackRowAction,
        tr: &Track,
        list: &[Track],
        idx: usize,
        is_queue: bool,
    ) {
        match act {
            TrackRowAction::Play => {
                if is_queue {
                    self.play_from_queue(idx);
                } else {
                    self.play_list_from(list.to_vec(), idx);
                }
            }
            TrackRowAction::PlayNext => {
                let p = self.player.clone();
                let t = tr.clone();
                self.rt.spawn(async move { p.play_next(t).await });
                self.notify(format!("Playing next: {}", tr.title));
            }
            TrackRowAction::AddToQueue => {
                let p = self.player.clone();
                let t = tr.clone();
                self.rt.spawn(async move { p.append_queue(t).await });
                self.notify(format!("Queued: {}", tr.title));
            }
            TrackRowAction::ToggleFav => self.toggle_fav(tr),
            TrackRowAction::StartRadio => self.start_radio(tr),
            TrackRowAction::OpenArtist => self.open_artist(&tr.artist_id, &tr.artist),
            TrackRowAction::OpenAlbum => self.open_album(&tr.album_id, &tr.album),
            TrackRowAction::MoveUp if idx > 0 => {
                let p = self.player.clone();
                self.rt.spawn(async move { p.move_queue_item(idx, idx - 1).await });
            }
            TrackRowAction::MoveDown if idx + 1 < list.len() => {
                let p = self.player.clone();
                self.rt.spawn(async move { p.move_queue_item(idx, idx + 1).await });
            }
            TrackRowAction::Remove => {
                let p = self.player.clone();
                self.rt.spawn(async move { p.remove_queue_item(idx).await });
            }
            _ => {}
        }
    }

    pub fn play_list_from(&mut self, list: Vec<Track>, idx: usize) {
        if idx >= list.len() {
            return;
        }
        let target = list[idx].clone();
        let rest: Vec<Track> = list.into_iter().skip(idx + 1).collect();
        let p = self.player.clone();
        self.rt.spawn(async move { p.play_with_queue(target, rest).await });
    }

    pub fn play_from_queue(&mut self, idx: usize) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.play_from_queue(idx).await });
    }

    pub fn append_many(&mut self, tracks: Vec<Track>) {
        let n = tracks.len();
        let p = self.player.clone();
        self.rt.spawn(async move { p.append_many(tracks).await });
        self.notify(format!("Queued {n} tracks"));
    }

    pub fn toggle_pause(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.toggle_pause().await });
    }

    pub fn next_track(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.next_track().await });
    }

    pub fn prev_track(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.prev_track().await });
    }

    pub fn seek_to(&mut self, secs: f64) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.seek_to(secs).await });
    }

    pub fn set_volume(&mut self, v: u8) {
        self.volume = v.min(100);
        self.settings.volume = self.volume;
        let p = self.player.clone();
        let vol = self.volume;
        self.rt.spawn(async move { p.set_volume(vol).await });
    }

    pub fn toggle_mute(&mut self) {
        if self.volume > 0 {
            self.pre_mute_volume = Some(self.volume);
            self.set_volume(0);
        } else {
            let restore = self.pre_mute_volume.take().unwrap_or(80);
            self.set_volume(restore);
        }
    }

    pub fn toggle_shuffle(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move {
            let _ = p.toggle_shuffle().await;
        });
    }

    pub fn clear_queue(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.clear_queue().await });
        self.notify("Queue cleared");
    }

    pub fn cycle_loop(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move {
            let _ = p.cycle_loop().await;
        });
    }

    pub fn cycle_crossfade(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move {
            let _ = p.cycle_crossfade().await;
        });
    }

    pub fn set_crossfade(&mut self, secs: u64) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.set_crossfade(secs).await });
    }

    pub fn cycle_speed(&mut self) {
        let p = self.player.clone();
        self.rt.spawn(async move {
            let _ = p.cycle_speed().await;
        });
    }

    pub fn set_speed(&mut self, sp: f64) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.set_speed(sp).await });
    }

    pub fn set_eq_preset(&mut self, id: &str) {
        let p = self.player.clone();
        let id = id.to_string();
        self.rt.spawn(async move {
            let _ = p.set_eq_preset_id(&id).await;
        });
    }

    pub fn set_custom_eq_gains(&mut self, gains: [f64; 7]) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.set_custom_eq_gains(gains).await });
    }

    pub fn set_loudness(&mut self, on: bool) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.set_loudness(on).await });
    }

    pub fn set_skip_silence(&mut self, on: bool) {
        let p = self.player.clone();
        self.rt.spawn(async move { p.set_skip_silence(on).await });
    }

    pub fn set_autoplay(&mut self, on: bool) {
        self.settings.autoplay = on;
        self.save_settings();
        let p = self.player.clone();
        self.rt.spawn(async move {
            p.state.lock().await.autoplay = on;
        });
    }

    pub fn set_dynamic_tint(&mut self, on: bool) {
        self.settings.dynamic_art_tint = on;
        self.save_settings();
        self.theme_mgr
            .apply_artwork_tint(if on { self.current_artwork.as_ref() } else { None });
        self.theme_dirty = true;
    }

    pub fn set_visualizer(&mut self, on: bool) {
        self.settings.visualizer_enabled = on;
        self.save_settings();
    }

    pub fn toggle_sidebar(&mut self) {
        self.show_sidebar = !self.show_sidebar;
        self.settings.show_sidebar = self.show_sidebar;
        self.save_settings();
    }

    pub fn toggle_right_panel(&mut self) {
        self.show_right_panel = !self.show_right_panel;
        self.settings.show_right_panel = self.show_right_panel;
        self.save_settings();
    }

    pub fn cycle_theme(&mut self) {
        self.theme_mgr.cycle_mode();
        self.settings.theme_mode = self.theme_mgr.theme_mode.clone();
        if self.settings.dynamic_art_tint {
            self.theme_mgr.apply_artwork_tint(self.current_artwork.as_ref());
        }
        self.save_settings();
        self.theme_dirty = true;
    }

    pub fn set_theme_mode(&mut self, mode: &str) {
        self.theme_mgr.set_mode(mode);
        self.settings.theme_mode = self.theme_mgr.theme_mode.clone();
        if self.settings.dynamic_art_tint {
            self.theme_mgr.apply_artwork_tint(self.current_artwork.as_ref());
        }
        self.save_settings();
        self.theme_dirty = true;
    }

    pub fn cycle_sleep_timer(&mut self) {
        let idx = SLEEP_PRESETS_MIN
            .iter()
            .position(|&m| m == self.sleep_minutes)
            .unwrap_or(0);
        self.sleep_minutes = SLEEP_PRESETS_MIN[(idx + 1) % SLEEP_PRESETS_MIN.len()];
        if self.sleep_minutes == 0 {
            self.sleep_deadline = None;
            self.sleep_remaining_s = 0;
            self.notify("Sleep timer off");
        } else {
            self.sleep_deadline =
                Some(Instant::now() + Duration::from_secs(self.sleep_minutes * 60));
            self.sleep_remaining_s = self.sleep_minutes * 60;
            self.notify(format!("Sleep timer: {}m", self.sleep_minutes));
        }
    }

    pub fn is_fav(&self, id: &str) -> bool {
        self.favourites.iter().any(|t| t.id == id)
    }

    pub fn toggle_fav(&mut self, tr: &Track) {
        let added = self.fav_store.toggle(tr);
        self.favourites = self.fav_store.all();
        self.notify(if added {
            format!("Saved to Liked: {}", tr.title)
        } else {
            format!("Removed from Liked: {}", tr.title)
        });
    }

    pub fn reload_stats(&mut self) {
        let p = match self.stats_period {
            1 => "today",
            2 => "all",
            _ => "month",
        };
        self.stats_summary = self.stats_store.summary(p);
    }

    pub fn ensure_artwork(&self, tr: &Track) {
        self.ensure_thumb_url(&tr.id, &tr.thumbnail);
    }

    pub fn ensure_thumb_url(&self, id: &str, url: &str) {
        if id.is_empty() || url.is_empty() || self.textures.contains_key(id) {
            return;
        }
        if !self.artwork_cache.mark_in_flight(id) {
            return;
        }
        let ac = self.artwork_cache.clone();
        let tx = self.tx.clone();
        let id = id.to_string();
        let url = url.to_string();
        self.rt.spawn(async move {
            let img = ac.fetch(&id, &url).await;
            let _ = tx.send(BgMsg::ArtworkLoaded(id, img));
        });
    }

    pub fn is_any_loading(&self) -> bool {
        self.home_loading
            || self.explore_loading
            || self.search_loading
            || self.radio_loading
            || self.detail_loading
            || self.artist_loading
            || self.mood_loading
    }

    pub fn format_nerd_stats(&self) -> String {
        if let Some(s) = &self.current_stream {
            let mut parts = vec![s.codec.to_ascii_uppercase()];
            if s.kbps > 0 {
                parts.push(format!("{} KBPS", s.kbps));
            }
            if s.cached_path.is_some() || s.client_id == "CACHE" {
                parts.push("CACHED".to_string());
            } else if !s.client_id.is_empty() {
                parts.push(s.client_id.clone());
            }
            if self.loudness_norm {
                if let Some(ldb) = s.loudness_db {
                    let gain = (-ldb).clamp(-12.0, 6.0);
                    parts.push(format!("GAIN {gain:+.1} dB"));
                }
            }
            return parts.join(" · ");
        }
        self.current_quality.to_ascii_uppercase()
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn save_settings(&mut self) {
        self.settings_store.data = self.settings.clone();
        self.settings_store.save();
    }

    pub fn sync_discord(&self) {
        self.discord.update(
            self.settings.discord_rpc,
            self.current_track.clone(),
            self.is_playing,
            self.is_paused,
        );
    }

    fn push_mpris(&mut self, emit_signal: bool) {
        self.last_mpris_push = Instant::now();
        let art_url = self
            .current_track
            .as_ref()
            .and_then(|tr| {
                self.artwork_cache
                    .existing_path(&tr.id)
                    .map(|p| format!("file://{}", p.display()))
                    .or_else(|| {
                        if tr.thumbnail.is_empty() {
                            None
                        } else {
                            Some(tr.thumbnail.clone())
                        }
                    })
            })
            .unwrap_or_default();
        self.mpris.update(
            MprisSnapshot {
                track: self.current_track.clone(),
                art_url,
                is_playing: self.is_playing,
                is_paused: self.is_paused,
                pos_us: (self.pos * 1_000_000.0) as i64,
                dur_us: (self.duration * 1_000_000.0) as i64,
                volume: (self.volume as f64) / 100.0,
                loop_mode: self.loop_mode,
                shuffled: self.shuffled,
            },
            emit_signal,
        );
    }
}

impl eframe::App for AmeApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_messages(ctx);
        self.handle_shortcuts(ctx);

        let dt = self.last_tick.elapsed().as_secs_f64().clamp(0.0, 0.5);
        self.last_tick = Instant::now();

        if self.is_playing && !self.is_paused {
            if let Some(tr) = self.current_track.clone() {
                self.pending_listen_s += dt;
                self.listen_accum_s += dt;
                if self.pending_listen_s >= 5.0 {
                    self.stats_store.record_listening(&tr, self.pending_listen_s);
                    self.pending_listen_s = 0.0;
                }
                self.lb_client
                    .maybe_scrobble(&tr, self.listen_accum_s, self.duration);
            }
            if self.settings.visualizer_enabled {
                ctx.request_repaint_after(Duration::from_millis(33));
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        } else if self.toast.is_some()
            || self.sleep_deadline.is_some()
            || self.is_any_loading()
            || self.full_screen_player
            || self.spectrum_bands.iter().any(|&v| v > 0.01)
            || self.left_db > -59.0
            || self.right_db > -59.0
        {
            ctx.request_repaint_after(Duration::from_millis(if self.full_screen_player { 33 } else { 50 }));
        }

        if let Some((_, ts)) = &self.toast {
            if ts.elapsed().as_secs_f32() >= 3.2 {
                self.toast = None;
            }
        }

        if let Some(dl) = self.sleep_deadline {
            if Instant::now() >= dl {
                self.sleep_deadline = None;
                self.sleep_minutes = 0;
                self.sleep_remaining_s = 0;
                if self.is_playing && !self.is_paused {
                    self.toggle_pause();
                }
                self.notify("Sleep timer ended · paused");
            } else {
                self.sleep_remaining_s = dl.saturating_duration_since(Instant::now()).as_secs();
            }
        }

        if self.last_theme_poll.elapsed() >= Duration::from_secs(2) {
            self.last_theme_poll = Instant::now();
            if self.theme_mgr.poll_omarchy_reload() {
                if self.settings.dynamic_art_tint {
                    self.theme_mgr.apply_artwork_tint(self.current_artwork.as_ref());
                }
                self.theme_dirty = true;
            }
        }

        if self.queue_dirty {
            self.queue_dirty = false;
            let sq = SavedQueue {
                current: self.current_track.clone(),
                queue: self.queue.clone(),
            };
            self.rt.spawn_blocking(move || sq.save());
        }

        if self.active_view == ViewId::Settings
            && self.last_cache_stat_poll.elapsed() >= Duration::from_secs(3)
        {
            self.last_cache_stat_poll = Instant::now();
            self.cached_audio_stats = self.audio_cache.cache_size_bytes();
        }

        if self.theme_dirty {
            self.apply_egui_theme(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.full_screen_player {
            views::draw_fullscreen_player(self, ui, &ctx);
            views::draw_modals(self, &ctx);
            views::draw_toast(self, &ctx);
            return;
        }
        // BitChord-PC shell layering: Sidebar -> SidePanel (optional) -> TopBar -> Central canvas -> Floating Glass Pill
        if self.show_sidebar {
            views::draw_sidebar(self, ui);
        }
        if self.show_right_panel {
            views::draw_right_panel(self, ui);
        }
        views::draw_top_bar(self, ui);
        views::draw_main_content(self, ui);
        views::draw_floating_player_pill(self, &ctx);
        views::draw_modals(self, &ctx);
        views::draw_toast(self, &ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(tr) = &self.current_track {
            if self.pending_listen_s >= 1.0 {
                self.stats_store.record_listening(tr, self.pending_listen_s);
            }
        }
        self.save_settings();
        SavedQueue {
            current: self.current_track.clone(),
            queue: self.queue.clone(),
        }
        .save();
        let p = self.player.clone();
        self.rt.block_on(async move {
            p.shutdown().await;
        });
    }
}

fn dyn_to_color_image(img: &DynamicImage) -> ColorImage {
    let resized = img.resize_to_fill(512, 512, image::imageops::FilterType::Triangle);
    let rgba = resized.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}
