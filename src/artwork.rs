use std::collections::HashSet;
use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use image::DynamicImage;
use lru::LruCache;

use crate::storage::cache_dir;

#[derive(Clone)]
pub struct ArtworkCache {
    client: reqwest::Client,
    dir: PathBuf,
    mem: Arc<Mutex<LruCache<String, DynamicImage>>>,
    in_flight: Arc<Mutex<HashSet<String>>>,
}

impl ArtworkCache {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            dir: cache_dir().join("artwork"),
            mem: Arc::new(Mutex::new(LruCache::new(NonZeroUsize::new(96).unwrap()))),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn path_for(&self, track_id: &str) -> PathBuf {
        let safe: String = track_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        self.dir.join(format!("{safe}_art.jpg"))
    }

    pub fn existing_path(&self, track_id: &str) -> Option<PathBuf> {
        let p = self.path_for(track_id);
        if p.is_file() { Some(p) } else { None }
    }

    pub fn get_cached(&self, track_id: &str) -> Option<DynamicImage> {
        if let Some(img) = self.mem.lock().unwrap().get(track_id).cloned() {
            return Some(img);
        }
        let p = self.path_for(track_id);
        let bytes = fs::read(p).ok()?;
        let img = image::load_from_memory(&bytes).ok()?;
        self.mem.lock().unwrap().put(track_id.to_string(), img.clone());
        Some(img)
    }

    pub fn mark_in_flight(&self, key: &str) -> bool {
        self.in_flight.lock().unwrap().insert(key.to_string())
    }

    pub fn clear_in_flight(&self, key: &str) {
        self.in_flight.lock().unwrap().remove(key);
    }

    pub async fn fetch(&self, track_id: &str, url: &str) -> Option<DynamicImage> {
        if let Some(img) = self.get_cached(track_id) {
            return Some(img);
        }
        if url.is_empty() {
            return None;
        }
        let upgraded = upgrade_artwork_url(url);
        let resp = self
            .client
            .get(&upgraded)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        let img = image::load_from_memory(&bytes).ok()?;
        let _ = fs::create_dir_all(&self.dir);
        let _ = fs::write(self.path_for(track_id), &bytes);
        self.mem.lock().unwrap().put(track_id.to_string(), img.clone());
        Some(img)
    }

    pub fn clear_cache(&self) {
        self.mem.lock().unwrap().clear();
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for ent in entries.flatten() {
                let _ = fs::remove_file(ent.path());
            }
        }
    }
}

pub fn upgrade_artwork_url(url: &str) -> String {
    if url.contains("lh3.googleusercontent.com") {
        if let Some((base, _)) = url.split_once('=') {
            return format!("{base}=w544-h544-l90-rj");
        }
        return format!("{url}=w544-h544-l90-rj");
    }
    if url.contains("i.ytimg.com/vi/") {
        if let Some((base, _)) = url.rsplit_once('/') {
            return format!("{base}/hqdefault.jpg");
        }
    }
    url.to_string()
}
