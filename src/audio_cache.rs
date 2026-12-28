use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::models::ResolvedStream;
use crate::storage::cache_dir;

pub const DEFAULT_CACHE_LIMIT_BYTES: u64 = 512 * 1024 * 1024;
const CHUNK_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct CachedAudio {
    pub path: PathBuf,
    pub quality: String,
    pub codec: String,
    pub kbps: u32,
    pub mime_type: String,
    pub loudness_db: Option<f64>,
    pub duration_seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AudioMeta {
    #[serde(default)]
    quality: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    kbps: u32,
    #[serde(default)]
    mime_type: String,
    #[serde(default)]
    loudness_db: Option<f64>,
    #[serde(default)]
    content_length: Option<u64>,
    #[serde(default)]
    duration_seconds: f64,
}

#[derive(Clone)]
pub struct AudioCache {
    dir: PathBuf,
    max_bytes: u64,
    client: reqwest::Client,
    in_flight: Arc<Mutex<HashSet<String>>>,
}

impl AudioCache {
    pub fn new(client: reqwest::Client) -> Self {
        let dir = cache_dir().join("audio");
        if let Ok(entries) = fs::read_dir(&dir) {
            for ent in entries.flatten() {
                if ent.path().extension().and_then(|s| s.to_str()) == Some("part") {
                    let _ = fs::remove_file(ent.path());
                }
            }
        }
        Self {
            dir,
            max_bytes: DEFAULT_CACHE_LIMIT_BYTES,
            client,
            in_flight: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn safe_id(video_id: &str) -> String {
        video_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect()
    }

    fn find_audio_file(&self, safe_id: &str) -> Option<PathBuf> {
        for ext in ["webm", "m4a", "opus", "mp3"] {
            let p = self.dir.join(format!("{safe_id}.{ext}"));
            if p.is_file() && fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false) {
                return Some(p);
            }
        }
        None
    }

    pub fn get(&self, video_id: &str) -> Option<CachedAudio> {
        if self.max_bytes == 0 {
            return None;
        }
        let safe_id = Self::safe_id(video_id);
        if safe_id.is_empty() {
            return None;
        }
        let audio_file = self.find_audio_file(&safe_id)?;
        let meta_path = self.dir.join(format!("{safe_id}.json"));
        let meta: AudioMeta = fs::read_to_string(&meta_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        let size = fs::metadata(&audio_file).ok()?.len();
        if let Some(expected) = meta.content_length {
            if expected > 0 && size != expected {
                let _ = fs::remove_file(&audio_file);
                let _ = fs::remove_file(&meta_path);
                return None;
            }
        }

        // Touch file mtime so eviction is true LRU rather than FIFO
        if let Ok(f) = File::options().write(true).open(&audio_file) {
            let _ = f.set_modified(SystemTime::now());
        }

        let ext = audio_file
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("webm")
            .to_string();

        Some(CachedAudio {
            path: audio_file,
            quality: if meta.quality.is_empty() {
                "Cached Audio".to_string()
            } else {
                meta.quality
            },
            codec: if meta.codec.is_empty() { ext } else { meta.codec },
            kbps: meta.kbps,
            mime_type: if meta.mime_type.is_empty() {
                "audio/webm".to_string()
            } else {
                meta.mime_type
            },
            loudness_db: meta.loudness_db,
            duration_seconds: meta.duration_seconds,
        })
    }

    pub fn cache_size_bytes(&self) -> (u64, usize) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return (0, 0);
        };
        let mut total = 0u64;
        let mut count = 0usize;
        for ent in entries.flatten() {
            let p = ent.path();
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
            if matches!(ext, "webm" | "m4a" | "opus" | "mp3") {
                if let Ok(m) = ent.metadata() {
                    total += m.len();
                    count += 1;
                }
            }
        }
        (total, count)
    }

    pub fn clear_cache(&self) -> u64 {
        let (sz, _) = self.cache_size_bytes();
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for ent in entries.flatten() {
                let _ = fs::remove_file(ent.path());
            }
        }
        sz
    }

    pub fn ensure_cached_async(&self, stream: ResolvedStream, protected_ids: Vec<String>) {
        if self.max_bytes == 0 || stream.is_live || stream.cached_path.is_some() {
            return;
        }
        if !stream.url.starts_with("http://") && !stream.url.starts_with("https://") {
            return;
        }
        let safe_id = Self::safe_id(&stream.video_id);
        if safe_id.is_empty() || self.find_audio_file(&safe_id).is_some() {
            return;
        }
        {
            let mut guard = self.in_flight.lock().unwrap();
            if guard.contains(&safe_id) {
                return;
            }
            guard.insert(safe_id.clone());
        }

        let me = self.clone();
        tokio::spawn(async move {
            let _ = me.download(&stream, &protected_ids).await;
            me.in_flight.lock().unwrap().remove(&safe_id);
        });
    }

    async fn download(&self, stream: &ResolvedStream, protected_ids: &[String]) -> anyhow::Result<()> {
        let safe_id = Self::safe_id(&stream.video_id);
        fs::create_dir_all(&self.dir)?;
        let ext = if stream.mime_type.contains("mp4") || stream.codec == "aac" {
            "m4a"
        } else {
            "webm"
        };
        let final_path = self.dir.join(format!("{safe_id}.{ext}"));
        let part_path = self.dir.join(format!("{safe_id}.{ext}.part"));
        let meta_path = self.dir.join(format!("{safe_id}.json"));

        let mut file = File::create(&part_path)?;
        let mut offset: u64 = 0;
        let mut total_expected = stream.content_length;
        let mut retries = 0u8;

        loop {
            let end = match total_expected {
                Some(t) if t > 0 => (offset + CHUNK_BYTES - 1).min(t - 1),
                _ => offset + CHUNK_BYTES - 1,
            };
            let mut req = self
                .client
                .get(&stream.url)
                .timeout(Duration::from_secs(12))
                .header("Range", format!("bytes={offset}-{end}"));
            for (k, v) in &stream.headers {
                req = req.header(k, v);
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    retries += 1;
                    if retries >= 2 {
                        let _ = fs::remove_file(&part_path);
                        return Err(e.into());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
            };
            let status = resp.status().as_u16();
            if status != 200 && status != 206 {
                let _ = fs::remove_file(&part_path);
                anyhow::bail!("HTTP {status}");
            }
            if status == 200 && offset > 0 {
                // Server ignored Range header; restart clean file write
                file = File::create(&part_path)?;
                offset = 0;
            }
            if total_expected.is_none() {
                if let Some(cr) = resp.headers().get("content-range").and_then(|v| v.to_str().ok()) {
                    if let Some((_, tot)) = cr.rsplit_once('/') {
                        if let Ok(n) = tot.parse::<u64>() {
                            total_expected = Some(n);
                        }
                    }
                }
            }
            let bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    retries += 1;
                    if retries >= 2 {
                        let _ = fs::remove_file(&part_path);
                        return Err(e.into());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
            };
            if bytes.is_empty() {
                break;
            }
            retries = 0;
            file.write_all(&bytes)?;
            offset += bytes.len() as u64;
            if status == 200 {
                break;
            }
            if let Some(tot) = total_expected {
                if offset >= tot {
                    break;
                }
            }
            if (bytes.len() as u64) < CHUNK_BYTES && total_expected.is_none() {
                break;
            }
        }
        file.flush()?;
        drop(file);

        if offset == 0 {
            let _ = fs::remove_file(&part_path);
            return Ok(());
        }
        fs::rename(&part_path, &final_path)?;

        let meta = AudioMeta {
            quality: stream.quality.clone(),
            codec: stream.codec.clone(),
            kbps: stream.kbps,
            mime_type: stream.mime_type.clone(),
            loudness_db: stream.loudness_db,
            content_length: Some(offset),
            duration_seconds: stream.duration_seconds,
        };
        if let Ok(json) = serde_json::to_string(&meta) {
            let _ = fs::write(&meta_path, json);
        }

        self.evict_lru(protected_ids);
        Ok(())
    }

    fn evict_lru(&self, protected_ids: &[String]) {
        let prot: HashSet<String> = protected_ids.iter().map(|s| Self::safe_id(s)).collect();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut items: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total: u64 = 0;
        for ent in entries.flatten() {
            let p = ent.path();
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
            if !matches!(ext, "webm" | "m4a" | "opus" | "mp3") {
                continue;
            }
            if let Ok(m) = ent.metadata() {
                let sz = m.len();
                total += sz;
                let mt = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                items.push((p, sz, mt));
            }
        }
        if total <= self.max_bytes {
            return;
        }
        items.sort_by_key(|x| x.2);
        for (p, sz, _) in items {
            if total <= self.max_bytes {
                break;
            }
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if prot.contains(stem) {
                continue;
            }
            let _ = fs::remove_file(&p);
            let _ = fs::remove_file(Path::new(&self.dir).join(format!("{stem}.json")));
            total = total.saturating_sub(sz);
        }
    }
}
