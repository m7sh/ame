use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use image::DynamicImage;

use crate::storage::cache_dir;

#[derive(Clone)]
pub struct ArtworkCache {
    client: reqwest::Client,
    dir: PathBuf,
}

impl ArtworkCache {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            dir: cache_dir().join("artwork"),
        }
    }

    fn path_for(&self, track_id: &str) -> PathBuf {
        let safe: String = track_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        self.dir.join(format!("{safe}_art.jpg"))
    }

    pub fn get_cached(&self, track_id: &str) -> Option<DynamicImage> {
        let p = self.path_for(track_id);
        let bytes = fs::read(p).ok()?;
        image::load_from_memory(&bytes).ok()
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
        Some(img)
    }
}

fn upgrade_artwork_url(url: &str) -> String {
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
