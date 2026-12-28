use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::mpsc;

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

/// Persistent Discord Rich Presence IPC client.
/// Keeps the Unix socket open (and reads Discord's ACK frames) so activity persists
/// instead of clearing immediately on disconnect.
#[derive(Clone)]
pub struct DiscordRpc {
    tx: mpsc::UnboundedSender<DiscordCmd>,
}

struct DiscordCmd {
    enabled: bool,
    track: Option<Track>,
    is_playing: bool,
    is_paused: bool,
}

impl DiscordRpc {
    pub fn spawn() -> Self {
        let (tx, mut rx) = mpsc::unbounded_channel::<DiscordCmd>();
        tokio::spawn(async move {
            let mut stream: Option<UnixStream> = None;
            let mut nonce: u64 = 1;
            let mut drain_buf = [0u8; 1024];
            let pid = std::process::id();

            while let Some(cmd) = rx.recv().await {
                if !cmd.enabled {
                    stream = None;
                    continue;
                }
                if stream.is_none() {
                    if let Some(s) = connect_discord().await {
                        stream = Some(s);
                    } else {
                        continue;
                    }
                }
                let activity = if let Some(tr) = cmd.track.filter(|_| cmd.is_playing) {
                    let state_txt = if cmd.is_paused {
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
                        "nonce": nonce.to_string(),
                    })
                } else {
                    json!({
                        "cmd": "SET_ACTIVITY",
                        "args": { "pid": pid },
                        "nonce": nonce.to_string(),
                    })
                };
                nonce += 1;

                if let Some(ref mut s) = stream {
                    let payload = activity.to_string();
                    let mut frame = Vec::with_capacity(8 + payload.len());
                    frame.extend_from_slice(&1u32.to_le_bytes());
                    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                    frame.extend_from_slice(payload.as_bytes());
                    if s.write_all(&frame).await.is_err() {
                        stream = None;
                    } else {
                        // Read ACK non-blockingly so socket buffer stays clear
                        let _ = tokio::time::timeout(
                            Duration::from_millis(120),
                            s.read(&mut drain_buf),
                        )
                        .await;
                    }
                }
            }
        });
        Self { tx }
    }

    pub fn update(&self, enabled: bool, track: Option<Track>, is_playing: bool, is_paused: bool) {
        let _ = self.tx.send(DiscordCmd {
            enabled,
            track,
            is_playing,
            is_paused,
        });
    }
}

async fn connect_discord() -> Option<UnixStream> {
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let mut stream = None;
    for i in 0..4 {
        let path = format!("{runtime_dir}/discord-ipc-{i}");
        if let Ok(s) = UnixStream::connect(&path).await {
            stream = Some(s);
            break;
        }
    }
    let mut s = stream?;
    let client_id = "1346251987447713933";
    let handshake = json!({ "v": 1, "client_id": client_id }).to_string();
    let mut frame = Vec::with_capacity(8 + handshake.len());
    frame.extend_from_slice(&0u32.to_le_bytes());
    frame.extend_from_slice(&(handshake.len() as u32).to_le_bytes());
    frame.extend_from_slice(handshake.as_bytes());
    s.write_all(&frame).await.ok()?;
    let mut ack = [0u8; 1024];
    let _ = tokio::time::timeout(Duration::from_millis(250), s.read(&mut ack)).await;
    Some(s)
}
