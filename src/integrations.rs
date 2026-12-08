use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

use crate::models::Track;

#[derive(Clone)]
pub struct ListenBrainzClient {
    client: reqwest::Client,
    pub token: String,
    pub enabled: bool,
    last_scrobbled_id: String,
}

impl ListenBrainzClient {
    pub fn new(client: reqwest::Client, token: String, enabled: bool) -> Self {
        Self {
            client,
            token,
            enabled,
            last_scrobbled_id: String::new(),
        }
    }

    pub fn submit_playing_now(&self, track: &Track) {
        if !self.enabled || self.token.trim().is_empty() {
            return;
        }
        let client = self.client.clone();
        let token = self.token.clone();
        let tr = track.clone();
        tokio::spawn(async move {
            let body = json!({
                "listen_type": "playing_now",
                "payload": [{
                    "track_metadata": {
                        "artist_name": tr.artist,
                        "track_name": tr.title,
                        "release_name": tr.album,
                    }
                }]
            });
            let _ = client
                .post("https://api.listenbrainz.org/1/submit-listens")
                .header("Authorization", format!("Token {token}"))
                .timeout(Duration::from_secs(5))
                .json(&body)
                .send()
                .await;
        });
    }

    pub fn maybe_scrobble(&mut self, track: &Track, listened_sec: f64, dur_sec: f64) {
        if !self.enabled || self.token.trim().is_empty() || self.last_scrobbled_id == track.id {
            return;
        }
        let threshold = if dur_sec > 0.0 {
            (dur_sec * 0.5).min(240.0).max(30.0)
        } else {
            60.0
        };
        if listened_sec < threshold {
            return;
        }
        self.last_scrobbled_id = track.id.clone();
        let client = self.client.clone();
        let token = self.token.clone();
        let tr = track.clone();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        tokio::spawn(async move {
            let body = json!({
                "listen_type": "single",
                "payload": [{
                    "listened_at": ts,
                    "track_metadata": {
                        "artist_name": tr.artist,
                        "track_name": tr.title,
                        "release_name": tr.album,
                    }
                }]
            });
            let _ = client
                .post("https://api.listenbrainz.org/1/submit-listens")
                .header("Authorization", format!("Token {token}"))
                .timeout(Duration::from_secs(5))
                .json(&body)
                .send()
                .await;
        });
    }
}

pub fn update_discord_presence(enabled: bool, track: Option<Track>, is_playing: bool, is_paused: bool) {
    if !enabled {
        return;
    }
    tokio::spawn(async move {
        let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
        let sock_path = format!("{runtime_dir}/discord-ipc-0");
        let Ok(mut stream) = UnixStream::connect(&sock_path).await else {
            return;
        };
        let client_id = "1346251987447713933";
        let handshake = json!({ "v": 1, "client_id": client_id }).to_string();
        let mut frame = Vec::new();
        frame.extend_from_slice(&0u32.to_le_bytes());
        frame.extend_from_slice(&(handshake.len() as u32).to_le_bytes());
        frame.extend_from_slice(handshake.as_bytes());
        if stream.write_all(&frame).await.is_err() {
            return;
        }
        let pid = std::process::id();
        let activity = if let Some(tr) = track.filter(|_| is_playing) {
            let state_txt = if is_paused {
                format!("Paused · {}", tr.artist)
            } else {
                tr.artist.clone()
            };
            json!({
                "cmd": "SET_ACTIVITY",
                "args": {
                    "pid": pid,
                    "activity": {
                        "type": 2,
                        "details": tr.title,
                        "state": state_txt,
                    }
                },
                "nonce": "1"
            })
        } else {
            json!({ "cmd": "SET_ACTIVITY", "args": { "pid": pid }, "nonce": "1" })
        };
        let payload = activity.to_string();
        let mut pframe = Vec::new();
        pframe.extend_from_slice(&1u32.to_le_bytes());
        pframe.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        pframe.extend_from_slice(payload.as_bytes());
        let _ = stream.write_all(&pframe).await;
    });
}
