use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Track {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub album_id: String,
    #[serde(default)]
    pub artist_id: String,
    #[serde(default)]
    pub duration: String,
    #[serde(default)]
    pub duration_seconds: u64,
    #[serde(default)]
    pub thumbnail: String,
}

impl Track {
    pub fn display_duration(&self) -> String {
        if !self.duration.is_empty() {
            return self.duration.clone();
        }
        if self.duration_seconds > 0 {
            return format_seconds(self.duration_seconds as f64);
        }
        "--:--".to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub track_count: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub thumbnail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Album {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub track_count: String,
    #[serde(default)]
    pub thumbnail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Artist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub subscribers: String,
    #[serde(default)]
    pub thumbnail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Category {
    pub title: String,
    pub params: String,
    #[serde(default)]
    pub category_type: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedStream {
    pub video_id: String,
    pub url: String,
    pub quality: String,
    pub codec: String,
    pub kbps: u32,
    pub client_id: String,
    pub headers: Vec<(String, String)>,
    pub mime_type: String,
    pub content_length: Option<u64>,
    pub loudness_db: Option<f64>,
    pub duration_seconds: f64,
    pub is_live: bool,
    pub cached_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_ms: Option<u64>,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
    #[serde(default)]
    pub is_gap: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LyricsResult {
    #[serde(default)]
    pub lines: Vec<LyricLine>,
    #[serde(default)]
    pub synced: bool,
    #[serde(default)]
    pub source: String,
}

impl LyricsResult {
    pub fn word_synced(&self) -> bool {
        self.synced && self.lines.iter().any(|l| !l.words.is_empty())
    }
}

#[derive(Debug, Clone, Default)]
pub struct SongCredit {
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct SongInfo {
    pub album: String,
    pub release_date: String,
    pub views: String,
    pub likes: String,
    pub comments: String,
    pub codec_info: String,
    pub credits: Vec<SongCredit>,
    pub failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoopMode {
    #[default]
    Off,
    LoopOne,
    StopAfterOne,
}

impl LoopMode {
    pub fn next(self) -> Self {
        match self {
            LoopMode::Off => LoopMode::LoopOne,
            LoopMode::LoopOne => LoopMode::StopAfterOne,
            LoopMode::StopAfterOne => LoopMode::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            LoopMode::Off => "off",
            LoopMode::LoopOne => "loop_one",
            LoopMode::StopAfterOne => "stop_after_one",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub autoplay: bool,
    pub crossfade_seconds: u64,
    pub loudness_normalization: bool,
    pub speed: f64,
    pub eq_preset: String,
    pub skip_silence: bool,
    pub show_nerd_stats: bool,
    pub dynamic_art_tint: bool,
    pub show_sidebar: bool,
    pub visualizer_enabled: bool,
    pub theme_mode: String,
    pub discord_rpc: bool,
    pub mpris_enabled: bool,
    pub scrobble_enabled: bool,
    pub listenbrainz_token: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            autoplay: true,
            crossfade_seconds: 0,
            loudness_normalization: true,
            speed: 1.0,
            eq_preset: "flat".to_string(),
            skip_silence: false,
            show_nerd_stats: true,
            dynamic_art_tint: true,
            show_sidebar: true,
            visualizer_enabled: true,
            theme_mode: "beatline".to_string(),
            discord_rpc: true,
            mpris_enabled: true,
            scrobble_enabled: true,
            listenbrainz_token: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TrackStat {
    pub track: Track,
    pub play_count: u64,
    pub listen_seconds: f64,
}

#[derive(Debug, Clone)]
pub struct ArtistStat {
    pub name: String,
    pub play_count: u64,
    pub listen_seconds: f64,
}

#[derive(Debug, Clone, Default)]
pub struct StatsSummary {
    pub period: String,
    pub total_seconds: f64,
    pub total_plays: u64,
    pub unique_tracks: usize,
    pub unique_artists: usize,
    pub top_tracks: Vec<TrackStat>,
    pub top_artists: Vec<ArtistStat>,
    pub hourly_seconds: [f64; 24],
}

pub fn format_seconds(seconds: f64) -> String {
    let sec = seconds.max(0.0) as u64;
    let m = sec / 60;
    let s = sec % 60;
    let h = m / 60;
    let m = m % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn parse_duration_str(raw: &str) -> (String, u64) {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() == 2 {
        if let (Ok(m), Ok(s)) = (parts[0].parse::<u64>(), parts[1].parse::<u64>()) {
            return (format!("{m:02}:{s:02}"), m * 60 + s);
        }
    } else if parts.len() == 3 {
        if let (Ok(h), Ok(m), Ok(s)) = (
            parts[0].parse::<u64>(),
            parts[1].parse::<u64>(),
            parts[2].parse::<u64>(),
        ) {
            return (format!("{h:02}:{m:02}:{s:02}"), h * 3600 + m * 60 + s);
        }
    }
    ("--:--".to_string(), 0)
}
