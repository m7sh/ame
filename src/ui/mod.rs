pub mod render;
pub mod walzer;

use std::collections::HashMap;
use std::time::Instant;

use image::DynamicImage;
use ratatui::layout::Rect;

use crate::models::{
    Album, AppSettings, Artist, Category, LoopMode, LyricsResult, Playlist, ResolvedStream,
    SongInfo, StatsSummary, Track,
};
use crate::ui::walzer::AnimState;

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
    Lyrics,
    NowPlaying,
    Equalizer,
    Stats,
    Settings,
}

impl ViewId {
    pub const TOP_TABS: [(&'static str, &'static str, ViewId); 9] = [
        ("F1", "Home", ViewId::Home),
        ("F2", "Explore", ViewId::Explore),
        ("F3", "Search & Explore", ViewId::Search),
        ("F4", "Your Library", ViewId::Library),
        ("F5", "Queue", ViewId::Queue),
        ("F6", "Lyrics", ViewId::Lyrics),
        ("F7", "Spectrum", ViewId::NowPlaying),
        ("F8", "Equalizer", ViewId::Equalizer),
        ("F9", "Settings", ViewId::Settings),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidePanelMode {
    None,
    Lyrics,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalMode {
    None,
    Help,
    SongInfo,
}

#[derive(Debug, Clone)]
pub enum ClickAction {
    SwitchView(ViewId),
    SubTab(usize),
    SwitchViewTab(ViewId, usize),
    TogglePlay,
    StopTrack,
    PrevTrack,
    NextTrack,
    ToggleMute,
    ToggleFav,
    CycleLoop,
    CycleCrossfade,
    ToggleLoudness,
    CycleSpeed,
    CycleEq,
    SelectEqPreset(usize),
    ToggleSkipSilence,
    ToggleTint,
    MaximizeNowPlaying,
    MinimizeNowPlaying,
    OpenArtist,
    OpenAlbum,
    OpenSongInfo,
    SeekAt,
    SetVolume,
    SelectTableRow(usize),
    SelectRecRow(usize),
    SeekToSec(f64),
    CloseModal,
    FocusSearch,
    OpenHelp,
}

#[derive(Debug, Clone)]
pub struct ClickTarget {
    pub rect: Rect,
    pub action: ClickAction,
}

pub struct UiAppState {
    pub active_view: ViewId,
    pub prev_browse_view: ViewId,
    pub side_panel: SidePanelMode,
    pub modal: ModalMode,
    pub show_sidebar: bool,
    pub visualizer_on: bool,
    pub dynamic_tint: bool,
    pub show_nerd_stats: bool,
    pub status_text: String,
    pub toast: Option<(String, Instant)>,

    // Sub-tabs per view
    pub home_tab: usize,    // 0: For You, 1: Recent, 2: Quick Picks, 3: Mixes
    pub explore_tab: usize, // 0: New Releases, 1: Trending, 2: Moods
    pub search_tab: usize,  // 0: Songs, 1: Albums, 2: Artists, 3: Playlists
    pub library_tab: usize, // 0: Liked, 1: Recent, 2: Top Artists
    pub artist_tab: usize,  // 0: Top Songs, 1: Albums
    pub stats_period: usize, // 0: Month, 1: Today, 2: All

    // Data collections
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
    pub search_focused: bool,
    pub search_songs: Vec<Track>,
    pub search_albums: Vec<Album>,
    pub search_artists: Vec<Artist>,
    pub search_playlists: Vec<Playlist>,
    pub search_loading: bool,

    pub favourites: Vec<Track>,
    pub queue: Vec<Track>,

    pub stats_summary: StatsSummary,
    pub settings: AppSettings,
    pub settings_cursor: usize,
    pub eq_cursor: usize,
    pub rec_cursor: usize,
    pub center_focus_recs: bool,
    pub pre_mute_volume: Option<u8>,

    // Cursor indices per view
    pub cursors: HashMap<(ViewId, usize), usize>,

    // Active playback state
    pub current_track: Option<Track>,
    pub current_stream: Option<ResolvedStream>,
    pub current_quality: String,
    pub is_playing: bool,
    pub is_paused: bool,
    pub is_buffering: bool,
    pub pos: f64,
    pub duration: f64,
    pub volume: u8,
    pub loop_mode: LoopMode,
    pub crossfade_seconds: u64,
    pub loudness_norm: bool,
    pub speed: f64,
    pub eq_preset: String,
    pub skip_silence: bool,
    pub sleep_remaining_s: u64,

    pub artwork: Option<DynamicImage>,
    pub lyrics: LyricsResult,
    pub lyrics_loading: bool,
    pub lyrics_offset_ms: i64,
    pub active_lyric_idx: Option<usize>,
    pub active_word_idx: Option<usize>,
    pub word_lit_ts: HashMap<(usize, usize), Instant>,

    pub song_info: Option<SongInfo>,
    pub anim: AnimState,
    pub clicks: Vec<ClickTarget>,
}

impl UiAppState {
    pub fn new(settings: AppSettings) -> Self {
        Self {
            active_view: ViewId::Home,
            prev_browse_view: ViewId::Home,
            // Lyrics panel is CLOSED by default as requested
            side_panel: SidePanelMode::None,
            modal: ModalMode::None,
            show_sidebar: settings.show_sidebar,
            visualizer_on: settings.visualizer_enabled,
            dynamic_tint: settings.dynamic_art_tint,
            show_nerd_stats: settings.show_nerd_stats,
            status_text: String::new(),
            toast: None,
            home_tab: 0,
            explore_tab: 0,
            search_tab: 0,
            library_tab: 0,
            artist_tab: 0,
            stats_period: 0,
            home_recs: Vec::new(),
            home_recent: Vec::new(),
            home_trending: Vec::new(),
            home_playlists: Vec::new(),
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
            search_focused: false,
            search_songs: Vec::new(),
            search_albums: Vec::new(),
            search_artists: Vec::new(),
            search_playlists: Vec::new(),
            search_loading: false,
            favourites: Vec::new(),
            queue: Vec::new(),
            stats_summary: StatsSummary::default(),
            crossfade_seconds: settings.crossfade_seconds,
            loudness_norm: settings.loudness_normalization,
            speed: settings.speed,
            eq_preset: settings.eq_preset.clone(),
            skip_silence: settings.skip_silence,
            settings,
            settings_cursor: 0,
            eq_cursor: 0,
            rec_cursor: 0,
            center_focus_recs: false,
            pre_mute_volume: None,
            cursors: HashMap::new(),
            current_track: None,
            current_stream: None,
            current_quality: String::new(),
            is_playing: false,
            is_paused: false,
            is_buffering: false,
            pos: 0.0,
            duration: 0.0,
            volume: 80,
            loop_mode: LoopMode::Off,
            sleep_remaining_s: 0,
            artwork: None,
            lyrics: LyricsResult::default(),
            lyrics_loading: false,
            lyrics_offset_ms: 0,
            active_lyric_idx: None,
            active_word_idx: None,
            word_lit_ts: HashMap::new(),
            song_info: None,
            anim: AnimState::default(),
            clicks: Vec::new(),
        }
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn active_subtab(&self) -> usize {
        match self.active_view {
            ViewId::Home => self.home_tab,
            ViewId::Explore => self.explore_tab,
            ViewId::Search => self.search_tab,
            ViewId::Library => self.library_tab,
            ViewId::ArtistDetail => self.artist_tab,
            ViewId::Stats => self.stats_period,
            _ => 0,
        }
    }

    pub fn set_subtab(&mut self, tab: usize) {
        match self.active_view {
            ViewId::Home => self.home_tab = tab % 4,
            ViewId::Explore => self.explore_tab = tab % 3,
            ViewId::Search => self.search_tab = tab % 4,
            ViewId::Library => self.library_tab = tab % 3,
            ViewId::ArtistDetail => self.artist_tab = tab % 2,
            ViewId::Stats => self.stats_period = tab % 3,
            _ => {}
        }
    }

    pub fn current_cursor(&self) -> usize {
        if self.active_view == ViewId::Settings {
            return self.settings_cursor;
        }
        if self.active_view == ViewId::Equalizer {
            return self.eq_cursor;
        }
        *self
            .cursors
            .get(&(self.active_view, self.active_subtab()))
            .unwrap_or(&0)
    }

    pub fn set_cursor(&mut self, val: usize) {
        if self.active_view == ViewId::Settings {
            self.settings_cursor = val;
        } else if self.active_view == ViewId::Equalizer {
            self.eq_cursor = val;
        } else {
            self.cursors
                .insert((self.active_view, self.active_subtab()), val);
        }
    }

    pub fn active_list_len(&self) -> usize {
        match self.active_view {
            ViewId::Home => match self.home_tab {
                0 => self.home_recs.len(),
                1 => self.home_recent.len(),
                2 => self.home_trending.len(),
                _ => self.home_playlists.len(),
            },
            ViewId::Explore => match self.explore_tab {
                0 => self.explore_albums.len(),
                1 => self.explore_trending.len(),
                _ => self.explore_moods.len(),
            },
            ViewId::MoodDetail => self.mood_playlists.len(),
            ViewId::Radio => self.radio_tracks.len(),
            ViewId::PlaylistDetail => self.detail_tracks.len(),
            ViewId::ArtistDetail => match self.artist_tab {
                0 => self.artist_songs.len(),
                _ => self.artist_albums.len(),
            },
            ViewId::Search => match self.search_tab {
                0 => self.search_songs.len(),
                1 => self.search_albums.len(),
                2 => self.search_artists.len(),
                _ => self.search_playlists.len(),
            },
            ViewId::Library => match self.library_tab {
                0 => self.favourites.len(),
                1 => self.home_recent.len(),
                _ => self.stats_summary.top_artists.len(),
            },
            ViewId::Queue => self.queue.len(),
            ViewId::Lyrics => self.lyrics.lines.len(),
            ViewId::Equalizer => crate::equalizer::EQ_PRESETS.len(),
            ViewId::Stats => self.stats_summary.top_tracks.len(),
            ViewId::Settings => 14,
            ViewId::NowPlaying => 0,
        }
    }

    pub fn recommendation_tracks(&self) -> &[Track] {
        if !self.radio_tracks.is_empty() {
            &self.radio_tracks
        } else if !self.home_recs.is_empty() {
            &self.home_recs
        } else {
            &self.home_trending
        }
    }

    pub fn active_tracks(&self) -> &[Track] {
        match self.active_view {
            ViewId::Home => match self.home_tab {
                0 => &self.home_recs,
                1 => &self.home_recent,
                2 => &self.home_trending,
                _ => &[],
            },
            ViewId::Explore if self.explore_tab == 1 => &self.explore_trending,
            ViewId::Radio => &self.radio_tracks,
            ViewId::PlaylistDetail => &self.detail_tracks,
            ViewId::ArtistDetail if self.artist_tab == 0 => &self.artist_songs,
            ViewId::Search if self.search_tab == 0 => &self.search_songs,
            ViewId::Library => match self.library_tab {
                0 => &self.favourites,
                1 => &self.home_recent,
                _ => &[],
            },
            ViewId::Queue => &self.queue,
            _ => &[],
        }
    }

    pub fn selected_track(&self) -> Option<Track> {
        let cur = self.current_cursor();
        let list = self.active_tracks();
        list.get(cur).cloned()
    }

    pub fn switch_view(&mut self, view: ViewId) {
        if view != ViewId::NowPlaying {
            self.prev_browse_view = view;
        }
        self.active_view = view;
        self.search_focused = false;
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
            } else {
                parts.push("NORM OFF".to_string());
            }
            return parts.join(" · ");
        }
        self.current_quality.to_ascii_uppercase()
    }
}
