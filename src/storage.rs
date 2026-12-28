use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};

use crate::models::{AppSettings, ArtistStat, Playlist, StatsSummary, Track, TrackStat};

pub fn data_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".local/share/ame")
}

pub fn cache_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".cache/ame")
}

fn atomic_write_json<T: Serialize>(path: &Path, val: &T) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    if let Ok(json) = serde_json::to_string_pretty(val) {
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

pub fn atomic_write_json_pub<T: Serialize>(path: &Path, val: &T) {
    atomic_write_json(path, val);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TracksPayload {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    tracks: Vec<Track>,
}

fn default_version() -> u32 {
    1
}

pub struct SettingsStore {
    path: PathBuf,
    pub data: AppSettings,
}

impl SettingsStore {
    pub fn load_default() -> Self {
        Self::load_at(data_dir().join("settings.json"))
    }

    pub fn load_at(path: PathBuf) -> Self {
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
            .unwrap_or_default();
        Self { path, data }
    }

    pub fn save(&self) {
        atomic_write_json(&self.path, &self.data);
    }
}

pub struct FavouritesStore {
    path: PathBuf,
    tracks: Vec<Track>,
}

impl FavouritesStore {
    pub fn load_default() -> Self {
        Self::load_at(data_dir().join("favourites.json"))
    }

    pub fn load_at(path: PathBuf) -> Self {
        let tracks = fs::read_to_string(&path)
            .ok()
            .and_then(|s| {
                serde_json::from_str::<TracksPayload>(&s)
                    .map(|p| p.tracks)
                    .or_else(|_| serde_json::from_str::<Vec<Track>>(&s))
                    .ok()
            })
            .unwrap_or_default();
        Self { path, tracks }
    }

    pub fn all(&self) -> Vec<Track> {
        self.tracks.clone()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.tracks.iter().any(|t| t.id == id)
    }

    pub fn toggle(&mut self, track: &Track) -> bool {
        if self.contains(&track.id) {
            self.tracks.retain(|t| t.id != track.id);
            self.save();
            false
        } else {
            self.tracks.push(track.clone());
            self.save();
            true
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.tracks.len();
        self.tracks.retain(|t| t.id != id);
        if self.tracks.len() != before {
            self.save();
            true
        } else {
            false
        }
    }

    fn save(&self) {
        atomic_write_json(
            &self.path,
            &TracksPayload {
                version: 1,
                tracks: self.tracks.clone(),
            },
        );
    }
}

#[derive(Clone)]
pub struct RecentHistoryStore {
    path: PathBuf,
    tracks: Vec<Track>,
}

impl RecentHistoryStore {
    pub fn clone_bg(&self) -> Self {
        self.clone()
    }
    pub fn load_default() -> Self {
        Self::load_at(data_dir().join("recent.json"))
    }

    pub fn load_at(path: PathBuf) -> Self {
        let tracks = fs::read_to_string(&path)
            .ok()
            .and_then(|s| {
                serde_json::from_str::<TracksPayload>(&s)
                    .map(|p| p.tracks)
                    .or_else(|_| serde_json::from_str::<Vec<Track>>(&s))
                    .ok()
            })
            .unwrap_or_default();
        Self { path, tracks }
    }

    pub fn all(&self) -> Vec<Track> {
        self.tracks.clone()
    }

    pub fn record_in_memory(&mut self, track: &Track) -> (PathBuf, TracksPayload) {
        self.tracks.retain(|t| t.id != track.id);
        self.tracks.insert(0, track.clone());
        self.tracks.truncate(50);
        (
            self.path.clone(),
            TracksPayload {
                version: 1,
                tracks: self.tracks.clone(),
            },
        )
    }

    pub fn record(&mut self, track: &Track) {
        let (p, payload) = self.record_in_memory(track);
        atomic_write_json(&p, &payload);
    }
    pub fn write_payload(path: &Path, payload: &TracksPayload) {
        atomic_write_json(path, payload);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredTrackBucket {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    duration: String,
    #[serde(default)]
    duration_seconds: u64,
    #[serde(default)]
    thumbnail: String,
    #[serde(default)]
    plays: u64,
    #[serde(default)]
    seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredArtistBucket {
    #[serde(default)]
    plays: u64,
    #[serde(default)]
    seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredDayBucket {
    #[serde(default)]
    plays: u64,
    #[serde(default)]
    seconds: f64,
    #[serde(default)]
    hours: Vec<f64>,
    #[serde(default)]
    tracks: HashMap<String, StoredTrackBucket>,
    #[serde(default)]
    artists: HashMap<String, StoredArtistBucket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonthStatsBucket {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    tracks: HashMap<String, StoredTrackBucket>,
    #[serde(default)]
    artists: HashMap<String, StoredArtistBucket>,
    #[serde(default)]
    days: HashMap<String, StoredDayBucket>,
    #[serde(default = "default_hours")]
    hours: Vec<f64>,
    #[serde(default)]
    total_seconds: f64,
    #[serde(default)]
    total_plays: u64,
}

fn default_hours() -> Vec<f64> {
    vec![0.0; 24]
}

impl Default for MonthStatsBucket {
    fn default() -> Self {
        Self {
            version: 1,
            tracks: HashMap::new(),
            artists: HashMap::new(),
            days: HashMap::new(),
            hours: default_hours(),
            total_seconds: 0.0,
            total_plays: 0,
        }
    }
}

#[derive(Clone)]
pub struct StatsStore {
    dir: PathBuf,
    buckets: HashMap<String, MonthStatsBucket>,
}

impl StatsStore {
    pub fn clone_bg(&self) -> Self {
        self.clone()
    }
    pub fn load_default() -> Self {
        Self {
            dir: data_dir().join("stats"),
            buckets: HashMap::new(),
        }
    }

    fn load_bucket(&mut self, ym: &str) -> &mut MonthStatsBucket {
        if !self.buckets.contains_key(ym) {
            let p = self.dir.join(format!("{ym}.json"));
            let mut b = fs::read_to_string(p)
                .ok()
                .and_then(|s| serde_json::from_str::<MonthStatsBucket>(&s).ok())
                .unwrap_or_default();
            if b.hours.len() != 24 {
                b.hours = vec![0.0; 24];
            }
            self.buckets.insert(ym.to_string(), b);
        }
        self.buckets.get_mut(ym).unwrap()
    }

    fn save_bucket(&self, ym: &str) {
        if let Some(b) = self.buckets.get(ym) {
            atomic_write_json(&self.dir.join(format!("{ym}.json")), b);
        }
    }

    pub fn record_play_in_memory(&mut self, track: &Track) -> (PathBuf, MonthStatsBucket) {
        let now = Local::now();
        let ym = format!("{:04}-{:02}", now.year(), now.month());
        let day = format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day());
        let artist = if track.artist.is_empty() {
            "Unknown Artist".to_string()
        } else {
            track.artist.clone()
        };
        let b = self.load_bucket(&ym);
        b.total_plays += 1;
        let db = b.days.entry(day).or_default();
        db.plays += 1;
        db.artists.entry(artist.clone()).or_default().plays += 1;
        let dte = db.tracks.entry(track.id.clone()).or_insert_with(|| StoredTrackBucket {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: artist.clone(),
            album: track.album.clone(),
            duration: track.duration.clone(),
            duration_seconds: track.duration_seconds,
            thumbnail: track.thumbnail.clone(),
            plays: 0,
            seconds: 0.0,
        });
        dte.plays += 1;
        let te = b.tracks.entry(track.id.clone()).or_insert_with(|| StoredTrackBucket {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: artist.clone(),
            album: track.album.clone(),
            duration: track.duration.clone(),
            duration_seconds: track.duration_seconds,
            thumbnail: track.thumbnail.clone(),
            plays: 0,
            seconds: 0.0,
        });
        te.plays += 1;
        b.artists.entry(artist).or_default().plays += 1;
        let snap = b.clone();
        (self.dir.join(format!("{ym}.json")), snap)
    }

    pub fn record_play(&mut self, track: &Track) {
        let (p, b) = self.record_play_in_memory(track);
        atomic_write_json(&p, &b);
    }

    pub fn record_listening(&mut self, track: &Track, seconds: f64) {
        if seconds <= 0.25 {
            return;
        }
        let now = Local::now();
        let ym = format!("{:04}-{:02}", now.year(), now.month());
        let day = format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day());
        let hour = (now.hour() as usize).min(23);
        let artist = if track.artist.is_empty() {
            "Unknown Artist".to_string()
        } else {
            track.artist.clone()
        };
        let b = self.load_bucket(&ym);
        b.total_seconds += seconds;
        b.hours[hour] += seconds;
        let db = b.days.entry(day).or_default();
        db.seconds += seconds;
        if db.hours.len() != 24 {
            db.hours = vec![0.0; 24];
        }
        db.hours[hour] += seconds;
        db.artists.entry(artist.clone()).or_default().seconds += seconds;
        let dte = db.tracks.entry(track.id.clone()).or_insert_with(|| StoredTrackBucket {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: artist.clone(),
            album: track.album.clone(),
            duration: track.duration.clone(),
            duration_seconds: track.duration_seconds,
            thumbnail: track.thumbnail.clone(),
            plays: 0,
            seconds: 0.0,
        });
        dte.seconds += seconds;
        let te = b.tracks.entry(track.id.clone()).or_insert_with(|| StoredTrackBucket {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: artist.clone(),
            album: track.album.clone(),
            duration: track.duration.clone(),
            duration_seconds: track.duration_seconds,
            thumbnail: track.thumbnail.clone(),
            plays: 0,
            seconds: 0.0,
        });
        te.seconds += seconds;
        b.artists.entry(artist).or_default().seconds += seconds;
        self.save_bucket(&ym);
    }

    pub fn summary(&mut self, period: &str) -> StatsSummary {
        let today: NaiveDate = Local::now().date_naive();
        let cur_ym = format!("{:04}-{:02}", today.year(), today.month());
        let today_str = format!("{:04}-{:02}-{:02}", today.year(), today.month(), today.day());

        let mut months: Vec<String> = vec![cur_ym.clone()];
        if period == "all" {
            if let Ok(entries) = fs::read_dir(&self.dir) {
                let mut set: HashSet<String> = months.into_iter().collect();
                for ent in entries.flatten() {
                    if let Some(stem) = ent.path().file_stem().and_then(|s| s.to_str()) {
                        if stem.len() == 7 && stem.chars().nth(4) == Some('-') {
                            set.insert(stem.to_string());
                        }
                    }
                }
                months = set.into_iter().collect();
                months.sort();
            }
        }

        let mut summary = StatsSummary {
            period: period.to_string(),
            ..Default::default()
        };
        let mut track_acc: HashMap<String, TrackStat> = HashMap::new();
        let mut artist_acc: HashMap<String, ArtistStat> = HashMap::new();

        for ym in months {
            let b = self.load_bucket(&ym).clone();
            if period == "today" {
                if let Some(d) = b.days.get(&today_str) {
                    summary.total_plays += d.plays;
                    summary.total_seconds += d.seconds;
                    for (i, v) in d.hours.iter().take(24).enumerate() {
                        summary.hourly_seconds[i] += *v;
                    }
                    for (tid, tb) in &d.tracks {
                        let e = track_acc.entry(tid.clone()).or_insert_with(|| TrackStat {
                            track: Track {
                                id: tid.clone(),
                                title: tb.title.clone(),
                                artist: tb.artist.clone(),
                                album: tb.album.clone(),
                                duration: tb.duration.clone(),
                                duration_seconds: tb.duration_seconds,
                                thumbnail: tb.thumbnail.clone(),
                                ..Default::default()
                            },
                            play_count: 0,
                            listen_seconds: 0.0,
                        });
                        e.play_count += tb.plays;
                        e.listen_seconds += tb.seconds;
                    }
                    for (name, ab) in &d.artists {
                        let e = artist_acc.entry(name.clone()).or_insert_with(|| ArtistStat {
                            name: name.clone(),
                            play_count: 0,
                            listen_seconds: 0.0,
                        });
                        e.play_count += ab.plays;
                        e.listen_seconds += ab.seconds;
                    }
                }
                continue;
            }
            summary.total_plays += b.total_plays;
            summary.total_seconds += b.total_seconds;
            for (i, v) in b.hours.iter().take(24).enumerate() {
                summary.hourly_seconds[i] += *v;
            }
            for (tid, tb) in b.tracks {
                let e = track_acc.entry(tid.clone()).or_insert_with(|| TrackStat {
                    track: Track {
                        id: tid,
                        title: tb.title,
                        artist: tb.artist,
                        album: tb.album,
                        duration: tb.duration,
                        duration_seconds: tb.duration_seconds,
                        thumbnail: tb.thumbnail,
                        ..Default::default()
                    },
                    play_count: 0,
                    listen_seconds: 0.0,
                });
                e.play_count += tb.plays;
                e.listen_seconds += tb.seconds;
            }
            for (name, ab) in b.artists {
                let e = artist_acc.entry(name.clone()).or_insert_with(|| ArtistStat {
                    name,
                    play_count: 0,
                    listen_seconds: 0.0,
                });
                e.play_count += ab.plays;
                e.listen_seconds += ab.seconds;
            }
        }

        summary.unique_tracks = track_acc.len();
        summary.unique_artists = artist_acc.len();
        let mut tracks: Vec<TrackStat> = track_acc.into_values().collect();
        tracks.sort_by(|a, b| {
            b.listen_seconds
                .partial_cmp(&a.listen_seconds)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.play_count.cmp(&a.play_count))
        });
        tracks.truncate(20);
        summary.top_tracks = tracks;

        let mut artists: Vec<ArtistStat> = artist_acc.into_values().collect();
        artists.sort_by(|a, b| {
            b.listen_seconds
                .partial_cmp(&a.listen_seconds)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.play_count.cmp(&a.play_count))
        });
        artists.truncate(20);
        summary.top_artists = artists;
        summary
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HomeBundleCache {
    pub recs: Vec<Track>,
    pub trending: Vec<Track>,
    pub playlists: Vec<Playlist>,
}

impl HomeBundleCache {
    fn path() -> PathBuf {
        cache_dir().join("home_cache.json")
    }

    pub fn load() -> Option<Self> {
        let raw = fs::read_to_string(Self::path()).ok()?;
        serde_json::from_str::<Self>(&raw).ok()
    }

    pub fn save(&self) {
        atomic_write_json(&Self::path(), self);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SavedQueue {
    #[serde(default)]
    pub current: Option<Track>,
    #[serde(default)]
    pub queue: Vec<Track>,
}

impl SavedQueue {
    fn path() -> PathBuf {
        data_dir().join("queue.json")
    }

    pub fn load() -> Option<Self> {
        let raw = fs::read_to_string(Self::path()).ok()?;
        serde_json::from_str::<Self>(&raw).ok()
    }

    pub fn save(&self) {
        atomic_write_json(&Self::path(), self);
    }
}
