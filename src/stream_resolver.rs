use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::sync::Notify;

use crate::audio_cache::AudioCache;
use crate::models::ResolvedStream;

const URL_TTL: Duration = Duration::from_secs(20 * 60);
const EXCLUDE_TTL: Duration = Duration::from_secs(10 * 60);
const UNPLAYABLE_TTL: Duration = Duration::from_secs(10 * 60);
const PROBE_RANGE_END: u64 = 1024 * 1024 + 16 * 1024 - 1;

#[derive(Clone, Copy)]
struct ClientProfile {
    id: &'static str,
    name: &'static str,
    version: &'static str,
    ua: &'static str,
    os_name: Option<&'static str>,
    os_version: Option<&'static str>,
    device_make: Option<&'static str>,
    device_model: Option<&'static str>,
    android_sdk: Option<u32>,
    platform: Option<&'static str>,
}

const PROFILES: &[ClientProfile] = &[
    ClientProfile {
        id: "VISIONOS_0_1",
        name: "VISIONOS",
        version: "0.1",
        ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15",
        os_name: Some("VISION_OS"),
        os_version: Some("1.3"),
        device_make: Some("Apple"),
        device_model: Some("RealityDevice14,1"),
        android_sdk: None,
        platform: Some("MOBILE"),
    },
    ClientProfile {
        id: "VISIONOS_1_02",
        name: "VISIONOS",
        version: "1.02",
        ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
        os_name: Some("visionOS"),
        os_version: Some("26.5.23O471"),
        device_make: Some("Apple"),
        device_model: Some("RealityDevice17,1"),
        android_sdk: None,
        platform: None,
    },
    ClientProfile {
        id: "ANDROID_VR_1_43",
        name: "ANDROID_VR",
        version: "1.43.32",
        ua: "com.google.android.apps.youtube.vr.oculus/1.43.32 (Linux; U; Android 12; en_US; Quest 3; Build/SQ3A.220605.009.A1; Cronet/107.0.5284.2)",
        os_name: Some("Android"),
        os_version: Some("12"),
        device_make: Some("Oculus"),
        device_model: Some("Quest 3"),
        android_sdk: Some(32),
        platform: None,
    },
    ClientProfile {
        id: "IOS_21_26",
        name: "IOS",
        version: "21.26.2",
        ua: "com.google.ios.youtube/21.26.2 (iPhone16,2; U; CPU iOS 18_5 like Mac OS X;)",
        os_name: Some("iPhone"),
        os_version: Some("18.5.22F76"),
        device_make: Some("Apple"),
        device_model: Some("iPhone16,2"),
        android_sdk: None,
        platform: None,
    },
];

#[derive(Default)]
struct ResolverState {
    visitor_data: Option<String>,
    url_cache: HashMap<String, (Instant, ResolvedStream)>,
    excluded_clients: HashMap<(String, String), Instant>,
    unplayable: HashMap<String, (Instant, String)>,
    in_flight: HashMap<String, Arc<Notify>>,
}

#[derive(Clone)]
pub struct StreamResolver {
    client: reqwest::Client,
    pub audio_cache: AudioCache,
    state: Arc<Mutex<ResolverState>>,
}

impl StreamResolver {
    pub fn new(client: reqwest::Client, audio_cache: AudioCache) -> Self {
        Self {
            client,
            audio_cache,
            state: Arc::new(Mutex::new(ResolverState::default())),
        }
    }

    pub fn get_cached_fast(&self, video_id: &str) -> Option<ResolvedStream> {
        if let Some(ca) = self.audio_cache.get(video_id) {
            return Some(ResolvedStream {
                video_id: video_id.to_string(),
                url: ca.path.to_string_lossy().to_string(),
                quality: ca.quality,
                codec: ca.codec,
                kbps: ca.kbps,
                client_id: "CACHE".to_string(),
                headers: Vec::new(),
                mime_type: ca.mime_type,
                content_length: None,
                loudness_db: ca.loudness_db,
                duration_seconds: ca.duration_seconds,
                is_live: false,
                cached_path: Some(ca.path.to_string_lossy().to_string()),
            });
        }
        let guard = self.state.lock().unwrap();
        if let Some((ts, stream)) = guard.url_cache.get(video_id) {
            if ts.elapsed() < URL_TTL {
                return Some(stream.clone());
            }
        }
        None
    }

    pub fn invalidate(&self, video_id: &str, bad_client_id: Option<&str>) {
        let mut guard = self.state.lock().unwrap();
        guard.url_cache.remove(video_id);
        if let Some(cid) = bad_client_id {
            if cid != "CACHE" && cid != "YTDLP" {
                guard
                    .excluded_clients
                    .insert((video_id.to_string(), cid.to_string()), Instant::now());
            }
        }
    }

    async fn get_visitor_data(&self) -> Option<String> {
        if let Some(v) = self.state.lock().unwrap().visitor_data.clone() {
            return Some(v);
        }
        let resp = self
            .client
            .get("https://www.youtube.com/sw.js_data")
            .header("User-Agent", PROFILES[0].ua)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?;
        let text = resp.text().await.ok()?;
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| Regex::new(r"Cg[A-Za-z0-9_%-]{40,}").unwrap());
        let found = re.find(&text)?.as_str().to_string();
        self.state.lock().unwrap().visitor_data = Some(found.clone());
        Some(found)
    }

    pub async fn resolve(&self, video_id: &str, force_refresh: bool) -> anyhow::Result<ResolvedStream> {
        if !force_refresh {
            if let Some(fast) = self.get_cached_fast(video_id) {
                return Ok(fast);
            }
        }
        // Coalesce concurrent requests for the same video_id
        loop {
            let wait_notify = {
                let mut guard = self.state.lock().unwrap();
                if !force_refresh {
                    if let Some((ts, stream)) = guard.url_cache.get(video_id) {
                        if ts.elapsed() < URL_TTL {
                            return Ok(stream.clone());
                        }
                    }
                }
                if let Some(existing) = guard.in_flight.get(video_id) {
                    Some(existing.clone())
                } else {
                    guard.in_flight.insert(video_id.to_string(), Arc::new(Notify::new()));
                    None
                }
            };
            if let Some(notify) = wait_notify {
                notify.notified().await;
                if let Some(fast) = self.get_cached_fast(video_id) {
                    return Ok(fast);
                }
                continue;
            }
            break;
        }

        let res = self.resolve_inner(video_id, force_refresh).await;

        let notify = self.state.lock().unwrap().in_flight.remove(video_id);
        if let Some(n) = notify {
            n.notify_waiters();
        }
        res
    }

    async fn resolve_inner(&self, video_id: &str, force_refresh: bool) -> anyhow::Result<ResolvedStream> {
        if !force_refresh {
            if let Some(fast) = self.get_cached_fast(video_id) {
                return Ok(fast);
            }
        }
        if !force_refresh {
            if let Some((ts, reason)) = self.state.lock().unwrap().unplayable.get(video_id).cloned() {
                if ts.elapsed() < UNPLAYABLE_TTL {
                    anyhow::bail!("{reason}");
                }
            }
        }

        let visitor = self.get_visitor_data().await;
        let excluded: HashSet<String> = {
            let guard = self.state.lock().unwrap();
            PROFILES
                .iter()
                .filter(|p| {
                    guard
                        .excluded_clients
                        .get(&(video_id.to_string(), p.id.to_string()))
                        .map(|ts| ts.elapsed() < EXCLUDE_TTL)
                        .unwrap_or(false)
                })
                .map(|p| p.id.to_string())
                .collect()
        };

        let mut last_err: Option<String> = None;
        for prof in PROFILES {
            if excluded.contains(prof.id) {
                continue;
            }
            match self.try_innertube_profile(video_id, prof, visitor.as_deref()).await {
                Ok(Some(stream)) => {
                    self.state
                        .lock()
                        .unwrap()
                        .url_cache
                        .insert(video_id.to_string(), (Instant::now(), stream.clone()));
                    return Ok(stream);
                }
                Ok(None) => continue,
                Err(reason) => {
                    // Remember the error, but keep trying other clients + yt-dlp fallback!
                    last_err = Some(reason);
                    continue;
                }
            }
        }

        // Failsafe: yt-dlp subprocess when direct InnerTube clients are blocked/ciphered
        match self.yt_dlp_fallback(video_id).await {
            Ok(stream) => {
                self.state
                    .lock()
                    .unwrap()
                    .url_cache
                    .insert(video_id.to_string(), (Instant::now(), stream.clone()));
                Ok(stream)
            }
            Err(e) => {
                let reason = last_err.unwrap_or_else(|| e.to_string());
                self.state
                    .lock()
                    .unwrap()
                    .unplayable
                    .insert(video_id.to_string(), (Instant::now(), reason.clone()));
                anyhow::bail!("{reason}")
            }
        }
    }

    async fn try_innertube_profile(
        &self,
        video_id: &str,
        prof: &ClientProfile,
        visitor_data: Option<&str>,
    ) -> Result<Option<ResolvedStream>, String> {
        let mut client_ctx = json!({
            "clientName": prof.name,
            "clientVersion": prof.version,
            "hl": "en",
            "gl": "US",
        });
        if let Some(v) = visitor_data {
            client_ctx["visitorData"] = json!(v);
        }
        if let Some(v) = prof.os_name {
            client_ctx["osName"] = json!(v);
        }
        if let Some(v) = prof.os_version {
            client_ctx["osVersion"] = json!(v);
        }
        if let Some(v) = prof.device_make {
            client_ctx["deviceMake"] = json!(v);
        }
        if let Some(v) = prof.device_model {
            client_ctx["deviceModel"] = json!(v);
        }
        if let Some(v) = prof.android_sdk {
            client_ctx["androidSdkVersion"] = json!(v);
        }
        if let Some(v) = prof.platform {
            client_ctx["platform"] = json!(v);
        }

        let body = json!({
            "context": { "client": client_ctx },
            "videoId": video_id,
            "contentCheckOk": true,
            "racyOk": true,
        });

        let mut req = self
            .client
            .post("https://music.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("User-Agent", prof.ua)
            .header("Content-Type", "application/json")
            .header("Accept-Language", "en-US,en;q=0.9")
            .timeout(Duration::from_secs(8))
            .json(&body);
        if let Some(v) = visitor_data {
            req = req.header("X-Goog-Visitor-Id", v);
        }

        let Ok(resp) = req.send().await else {
            return Ok(None);
        };
        let Ok(data) = resp.json::<Value>().await else {
            return Ok(None);
        };

        let status = data["playabilityStatus"]["status"].as_str().unwrap_or("");
        if matches!(status, "ERROR" | "UNPLAYABLE" | "CONTENT_CHECK_REQUIRED") {
            let reason = data["playabilityStatus"]["reason"]
                .as_str()
                .unwrap_or("Track unavailable")
                .to_string();
            let low = reason.to_ascii_lowercase();
            if low.contains("age") || low.contains("confirm") || low.contains("not available") {
                return Err(reason);
            }
            return Ok(None);
        }

        let loudness_db = data["playerConfig"]["audioConfig"]["loudnessDb"].as_f64();
        let dur_s = data["videoDetails"]["lengthSeconds"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);

        let mut best: Option<(u32, Value)> = None;
        if let Some(arr) = data["streamingData"]["adaptiveFormats"].as_array() {
            for fmt in arr {
                let mime = fmt["mimeType"].as_str().unwrap_or("");
                if !mime.starts_with("audio/") || fmt["url"].as_str().is_none() {
                    continue;
                }
                let bitrate = fmt["bitrate"].as_u64().unwrap_or(0) as u32;
                let opus_bonus = if mime.contains("opus") { 50_000 } else { 0 };
                let score = bitrate + opus_bonus;
                if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                    best = Some((score, fmt.clone()));
                }
            }
        }
        let Some((_, fmt)) = best else {
            return Ok(None);
        };

        let url = fmt["url"].as_str().unwrap_or("").to_string();
        if url.is_empty() {
            return Ok(None);
        }
        let mime = fmt["mimeType"].as_str().unwrap_or("audio/webm").to_string();
        let codec = if mime.contains("opus") {
            "opus".to_string()
        } else if mime.contains("mp4") {
            "aac".to_string()
        } else {
            "audio".to_string()
        };
        let kbps = ((fmt["bitrate"].as_u64().unwrap_or(0) / 1000) as u32).max(64);
        let content_length = fmt["contentLength"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok());
        let headers = vec![("User-Agent".to_string(), prof.ua.to_string())];

        // 1 MiB byte-range probe to catch 403-after-1MiB CDNs before playback
        if let Some(len) = content_length {
            if len > 1024 * 1024 {
                let probe_end = PROBE_RANGE_END.min(len - 1);
                let probe_start = 1024 * 1024;
                let probe = self
                    .client
                    .get(&url)
                    .header("User-Agent", prof.ua)
                    .header("Range", format!("bytes={probe_start}-{probe_end}"))
                    .timeout(Duration::from_secs(6))
                    .send()
                    .await;
                match probe {
                    Ok(r) if r.status().as_u16() == 200 || r.status().as_u16() == 206 => {}
                    _ => return Ok(None),
                }
            }
        }

        Ok(Some(ResolvedStream {
            video_id: video_id.to_string(),
            url,
            quality: format!("{} {kbps}kbps", codec.to_uppercase()),
            codec,
            kbps,
            client_id: prof.id.to_string(),
            headers,
            mime_type: mime,
            content_length,
            loudness_db,
            duration_seconds: dur_s,
            is_live: false,
            cached_path: None,
        }))
    }

    async fn yt_dlp_fallback(&self, video_id: &str) -> anyhow::Result<ResolvedStream> {
        let url = format!("https://music.youtube.com/watch?v={video_id}");
        let mut cmd = Command::new("yt-dlp");
        cmd.args([
            "-f",
            "bestaudio[acodec^=opus]/bestaudio/best",
            "-J",
            "--no-playlist",
            "--no-warnings",
            &url,
        ])
        .kill_on_drop(true);
        let out = tokio::time::timeout(Duration::from_secs(15), cmd.output())
            .await
            .map_err(|_| anyhow::anyhow!("yt-dlp timed out for {video_id}"))??;
        if !out.status.success() {
            anyhow::bail!("yt-dlp failed for {video_id}");
        }
        let data: Value = serde_json::from_slice(&out.stdout)?;
        let fmt_node = if data["url"].as_str().is_some() {
            &data
        } else if let Some(req_fmts) = data["requested_formats"].as_array() {
            req_fmts
                .iter()
                .find(|f| f["acodec"].as_str().map(|a| a != "none").unwrap_or(false)
                    && f["vcodec"].as_str().map(|v| v == "none").unwrap_or(true))
                .or_else(|| req_fmts.iter().find(|f| f["url"].as_str().is_some()))
                .unwrap_or(&data)
        } else {
            &data
        };
        let stream_url = fmt_node["url"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| anyhow::anyhow!("No stream url in yt-dlp output"))?;
        let codec = fmt_node["acodec"]
            .as_str()
            .or_else(|| data["acodec"].as_str())
            .unwrap_or("opus")
            .to_string();
        let kbps = fmt_node["abr"]
            .as_f64()
            .or_else(|| data["abr"].as_f64())
            .unwrap_or(128.0) as u32;
        let mime = if codec.contains("opus") {
            "audio/webm".to_string()
        } else {
            "audio/mp4".to_string()
        };
        let mut headers = Vec::new();
        if let Some(obj) = fmt_node["http_headers"]
            .as_object()
            .or_else(|| data["http_headers"].as_object())
        {
            for (k, v) in obj {
                if let Some(vs) = v.as_str() {
                    headers.push((k.clone(), vs.to_string()));
                }
            }
        }
        let content_length = fmt_node["filesize"]
            .as_u64()
            .or_else(|| fmt_node["filesize_approx"].as_u64());
        Ok(ResolvedStream {
            video_id: video_id.to_string(),
            url: stream_url,
            quality: format!("{} {kbps}kbps", codec.to_uppercase()),
            codec,
            kbps,
            client_id: "YTDLP".to_string(),
            headers,
            mime_type: mime,
            content_length,
            loudness_db: None,
            duration_seconds: data["duration"].as_f64().unwrap_or(0.0),
            is_live: data["is_live"].as_bool().unwrap_or(false),
            cached_path: None,
        })
    }
}
