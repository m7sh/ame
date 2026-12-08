use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::models::{LyricLine, LyricWord, LyricsResult, Track};
use crate::storage::cache_dir;
use crate::ytmusic::YtMusicClient;

const UA: &str = "ame/3.0 (https://github.com/m7sh/ame)";
const MIN_GAP_MS: u64 = 4000;

#[derive(Clone)]
pub struct LyricsManager {
    client: reqwest::Client,
    ytm: YtMusicClient,
    cache_dir: PathBuf,
}

impl LyricsManager {
    pub fn new(client: reqwest::Client, ytm: YtMusicClient) -> Self {
        Self {
            client,
            ytm,
            cache_dir: cache_dir().join("lyrics"),
        }
    }

    fn cache_key(track: &Track) -> String {
        let raw = format!("{}|{}|{}", track.id, track.title, track.artist);
        let mut h = Sha256::new();
        h.update(raw.as_bytes());
        format!("{:x}", h.finalize())[..24].to_string()
    }

    pub fn get_cached(&self, track: &Track) -> Option<LyricsResult> {
        let p = self.cache_dir.join(format!("{}.json", Self::cache_key(track)));
        let raw = fs::read_to_string(p).ok()?;
        serde_json::from_str::<LyricsResult>(&raw).ok()
    }

    fn store_disk(&self, track: &Track, res: &LyricsResult) {
        if res.lines.is_empty() {
            return;
        }
        let _ = fs::create_dir_all(&self.cache_dir);
        let p = self.cache_dir.join(format!("{}.json", Self::cache_key(track)));
        if let Ok(json) = serde_json::to_string(res) {
            let _ = fs::write(p, json);
        }
    }

    pub async fn fetch(&self, track: &Track) -> LyricsResult {
        if let Some(cached) = self.get_cached(track) {
            return cached;
        }

        let (simp, better, plus, lrclib, ytm_res) = tokio::join!(
            self.fetch_simpmusic(&track.id, track.duration_seconds),
            self.fetch_betterlyrics(track),
            self.fetch_lyricsplus(track),
            self.fetch_lrclib(track),
            self.fetch_ytm(&track.id),
        );

        let candidates = [simp, better, plus, lrclib, ytm_res];
        let mut best = candidates
            .iter()
            .filter(|r| !r.lines.is_empty() && r.word_synced())
            .cloned()
            .next()
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|r| !r.lines.is_empty() && r.synced)
                    .cloned()
                    .next()
            })
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|r| !r.lines.is_empty())
                    .cloned()
                    .next()
            })
            .unwrap_or_default();

        if best.synced && !best.lines.is_empty() {
            best.lines = add_instrumental_gaps(&best.lines);
        }
        self.store_disk(track, &best);
        best
    }

    async fn fetch_simpmusic(&self, video_id: &str, dur_s: u64) -> LyricsResult {
        let url = format!("https://api-lyrics.simpmusic.org/v1/{video_id}");
        let Ok(resp) = self
            .client
            .get(&url)
            .header("User-Agent", UA)
            .timeout(Duration::from_secs(5))
            .send()
            .await
        else {
            return LyricsResult::default();
        };
        let Ok(data) = resp.json::<Value>().await else {
            return LyricsResult::default();
        };
        let Some(arr) = data["data"].as_array() else {
            return LyricsResult::default();
        };
        for item in arr {
            if dur_s > 0 {
                if let Some(d) = item["duration"].as_u64() {
                    if d.abs_diff(dur_s) > 12 {
                        continue;
                    }
                }
            }
            if let Some(rich) = item["richSyncLyrics"].as_str() {
                let lines = parse_enhanced_lrc(rich);
                if !lines.is_empty() {
                    return LyricsResult {
                        lines,
                        synced: true,
                        source: "SimpMusic".to_string(),
                    };
                }
            }
            if let Some(synced) = item["syncedLyrics"].as_str() {
                let lines = parse_lrc(synced);
                if !lines.is_empty() {
                    return LyricsResult {
                        lines,
                        synced: true,
                        source: "SimpMusic".to_string(),
                    };
                }
            }
        }
        LyricsResult::default()
    }

    async fn fetch_betterlyrics(&self, track: &Track) -> LyricsResult {
        let mut url = format!(
            "https://lyrics-api.boidu.dev/getLyrics?s={}&a={}",
            urlencoding::encode(&track.title),
            urlencoding::encode(&track.artist)
        );
        if track.duration_seconds > 0 {
            url.push_str(&format!("&d={}", track.duration_seconds));
        }
        let Ok(resp) = self
            .client
            .get(&url)
            .header("User-Agent", UA)
            .timeout(Duration::from_secs(5))
            .send()
            .await
        else {
            return LyricsResult::default();
        };
        let Ok(data) = resp.json::<Value>().await else {
            return LyricsResult::default();
        };
        if let Some(ttml) = data["ttml"].as_str() {
            let lines = parse_ttml(ttml);
            if !lines.is_empty() {
                return LyricsResult {
                    lines,
                    synced: true,
                    source: "BetterLyrics".to_string(),
                };
            }
        }
        LyricsResult::default()
    }

    async fn fetch_lyricsplus(&self, track: &Track) -> LyricsResult {
        let url = format!(
            "https://lyricsplus.prjktla.my.id/v2/lyrics/get?title={}&artist={}&duration={}",
            urlencoding::encode(&track.title),
            urlencoding::encode(&track.artist),
            track.duration_seconds
        );
        let Ok(resp) = self
            .client
            .get(&url)
            .header("User-Agent", UA)
            .timeout(Duration::from_secs(5))
            .send()
            .await
        else {
            return LyricsResult::default();
        };
        let Ok(data) = resp.json::<Value>().await else {
            return LyricsResult::default();
        };
        let Some(arr) = data["lyrics"].as_array() else {
            return LyricsResult::default();
        };
        let mut lines = Vec::new();
        for item in arr {
            let text = item["text"].as_str().unwrap_or("").trim().to_string();
            let time_ms = item["time"].as_u64();
            let mut words = Vec::new();
            if let Some(syllables) = item["syllabus"].as_array() {
                for syl in syllables {
                    let st = syl["time"].as_u64().unwrap_or(0);
                    let dur = syl["duration"].as_u64().unwrap_or(300);
                    let wtxt = syl["text"].as_str().unwrap_or("").trim().to_string();
                    if !wtxt.is_empty() {
                        words.push(LyricWord {
                            start_ms: st,
                            end_ms: st + dur,
                            text: wtxt,
                        });
                    }
                }
            }
            if !text.is_empty() || !words.is_empty() {
                lines.push(LyricLine {
                    time_ms,
                    text: if text.is_empty() {
                        words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
                    } else {
                        text
                    },
                    words,
                    is_gap: false,
                });
            }
        }
        if lines.is_empty() {
            LyricsResult::default()
        } else {
            let synced = lines.iter().any(|l| l.time_ms.is_some());
            LyricsResult {
                lines,
                synced,
                source: "LyricsPlus".to_string(),
            }
        }
    }

    async fn fetch_lrclib(&self, track: &Track) -> LyricsResult {
        let mut url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            urlencoding::encode(&track.title),
            urlencoding::encode(&track.artist),
        );
        if !track.album.is_empty() {
            url.push_str(&format!("&album_name={}", urlencoding::encode(&track.album)));
        }
        if track.duration_seconds > 0 {
            url.push_str(&format!("&duration={}", track.duration_seconds));
        }
        let Ok(resp) = self
            .client
            .get(&url)
            .header("User-Agent", UA)
            .timeout(Duration::from_secs(5))
            .send()
            .await
        else {
            return LyricsResult::default();
        };
        let Ok(data) = resp.json::<Value>().await else {
            return LyricsResult::default();
        };
        if let Some(synced) = data["syncedLyrics"].as_str() {
            let lines = parse_lrc(synced);
            if !lines.is_empty() {
                return LyricsResult {
                    lines,
                    synced: true,
                    source: "LRCLIB".to_string(),
                };
            }
        }
        if let Some(plain) = data["plainLyrics"].as_str() {
            let lines = parse_plain(plain);
            if !lines.is_empty() {
                return LyricsResult {
                    lines,
                    synced: false,
                    source: "LRCLIB".to_string(),
                };
            }
        }
        LyricsResult::default()
    }

    async fn fetch_ytm(&self, video_id: &str) -> LyricsResult {
        let Some((plain, timed)) = self.ytm.get_ytm_lyrics_text(video_id).await else {
            return LyricsResult::default();
        };
        if !timed.is_empty() {
            let lines = timed
                .into_iter()
                .map(|(s, _e, text)| LyricLine {
                    time_ms: Some(s),
                    text,
                    words: Vec::new(),
                    is_gap: false,
                })
                .collect();
            return LyricsResult {
                lines,
                synced: true,
                source: "YouTube Music".to_string(),
            };
        }
        let lines = parse_plain(&plain);
        if lines.is_empty() {
            LyricsResult::default()
        } else {
            LyricsResult {
                lines,
                synced: false,
                source: "YouTube Music".to_string(),
            }
        }
    }
}

fn stamp_to_ms(min: &str, sec: &str, frac: Option<&str>) -> u64 {
    let m: u64 = min.parse().unwrap_or(0);
    let s: u64 = sec.parse().unwrap_or(0);
    let ms: u64 = match frac {
        Some(f) if f.len() == 1 => f.parse::<u64>().unwrap_or(0) * 100,
        Some(f) if f.len() == 2 => f.parse::<u64>().unwrap_or(0) * 10,
        Some(f) => f[..f.len().min(3)].parse::<u64>().unwrap_or(0),
        None => 0,
    };
    (m * 60 + s) * 1000 + ms
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let re = Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").unwrap();
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut stamps = Vec::new();
        for cap in re.captures_iter(line) {
            stamps.push(stamp_to_ms(&cap[1], &cap[2], cap.get(3).map(|m| m.as_str())));
        }
        let text = re.replace_all(line, "").trim().to_string();
        if text.is_empty() || stamps.is_empty() {
            continue;
        }
        for ts in stamps {
            lines.push(LyricLine {
                time_ms: Some(ts),
                text: text.clone(),
                words: Vec::new(),
                is_gap: false,
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms.unwrap_or(0));
    lines
}

pub fn parse_enhanced_lrc(raw: &str) -> Vec<LyricLine> {
    let line_re = Regex::new(r"^\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\](.*)$").unwrap();
    let word_re = Regex::new(r"<(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?>([^<]*)").unwrap();
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let Some(cap) = line_re.captures(raw_line.trim()) else {
            continue;
        };
        let line_ms = stamp_to_ms(&cap[1], &cap[2], cap.get(3).map(|m| m.as_str()));
        let rest = &cap[4];
        let mut words = Vec::new();
        for wcap in word_re.captures_iter(rest) {
            let wms = stamp_to_ms(&wcap[1], &wcap[2], wcap.get(3).map(|m| m.as_str()));
            let wtxt = wcap[4].trim().to_string();
            if !wtxt.is_empty() {
                words.push(LyricWord {
                    start_ms: wms,
                    end_ms: wms + 400,
                    text: wtxt,
                });
            }
        }
        for i in 0..words.len().saturating_sub(1) {
            words[i].end_ms = words[i + 1].start_ms.max(words[i].start_ms + 80);
        }
        let text = if words.is_empty() {
            rest.trim().to_string()
        } else {
            words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
        };
        if !text.is_empty() {
            lines.push(LyricLine {
                time_ms: Some(line_ms),
                text,
                words,
                is_gap: false,
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms.unwrap_or(0));
    lines
}

fn parse_ttml_time(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if let Some(secs) = s.strip_suffix('s') {
        return secs.parse::<f64>().ok().map(|v| (v * 1000.0) as u64);
    }
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        1 => parts[0].parse::<f64>().ok().map(|v| (v * 1000.0) as u64),
        2 => {
            let m = parts[0].parse::<f64>().ok()?;
            let sec = parts[1].parse::<f64>().ok()?;
            Some(((m * 60.0 + sec) * 1000.0) as u64)
        }
        3 => {
            let h = parts[0].parse::<f64>().ok()?;
            let m = parts[1].parse::<f64>().ok()?;
            let sec = parts[2].parse::<f64>().ok()?;
            Some(((h * 3600.0 + m * 60.0 + sec) * 1000.0) as u64)
        }
        _ => None,
    }
}

pub fn parse_ttml(ttml: &str) -> Vec<LyricLine> {
    let Ok(doc) = roxmltree::Document::parse(ttml) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for p in doc.descendants().filter(|n| n.tag_name().name() == "p") {
        let p_begin = p.attribute("begin").and_then(parse_ttml_time);
        let mut words = Vec::new();
        for span in p.children().filter(|n| n.tag_name().name() == "span") {
            let text = span.text().unwrap_or("").trim().to_string();
            if text.is_empty() {
                continue;
            }
            if let Some(b) = span.attribute("begin").and_then(parse_ttml_time) {
                let e = span
                    .attribute("end")
                    .and_then(parse_ttml_time)
                    .unwrap_or(b + 350);
                words.push(LyricWord {
                    start_ms: b,
                    end_ms: e,
                    text,
                });
            }
        }
        let full_text = if words.is_empty() {
            p.descendants()
                .filter_map(|n| n.text())
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
        };
        if full_text.is_empty() {
            continue;
        }
        let time_ms = p_begin.or_else(|| words.first().map(|w| w.start_ms));
        lines.push(LyricLine {
            time_ms,
            text: full_text,
            words,
            is_gap: false,
        });
    }
    lines.sort_by_key(|l| l.time_ms.unwrap_or(0));
    lines
}

pub fn parse_plain(raw: &str) -> Vec<LyricLine> {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| LyricLine {
            time_ms: None,
            text: l.to_string(),
            words: Vec::new(),
            is_gap: false,
        })
        .collect()
}

pub fn add_instrumental_gaps(lines: &[LyricLine]) -> Vec<LyricLine> {
    let mut out = Vec::with_capacity(lines.len() + 4);
    for (i, line) in lines.iter().enumerate() {
        out.push(line.clone());
        if let (Some(cur_t), Some(next_t)) = (
            line.time_ms,
            lines.get(i + 1).and_then(|l| l.time_ms),
        ) {
            let tail = line.words.last().map(|w| w.end_ms).unwrap_or(cur_t + 2500);
            if next_t > tail + MIN_GAP_MS {
                out.push(LyricLine {
                    time_ms: Some(tail + 400),
                    text: "•••".to_string(),
                    words: Vec::new(),
                    is_gap: true,
                });
            }
        }
    }
    out
}

pub fn active_lyric_index(lines: &[LyricLine], pos_sec: f64, offset_ms: i64) -> Option<usize> {
    let cur_ms = (pos_sec * 1000.0) as i64 + offset_ms;
    let mut best = None;
    for (i, line) in lines.iter().enumerate() {
        if let Some(t) = line.time_ms {
            if (t as i64) <= cur_ms {
                best = Some(i);
            } else {
                break;
            }
        }
    }
    best
}

pub fn active_word_index(line: &LyricLine, pos_sec: f64, offset_ms: i64) -> Option<usize> {
    if line.words.is_empty() {
        return None;
    }
    let cur_ms = (pos_sec * 1000.0) as i64 + offset_ms;
    let mut best = None;
    for (i, w) in line.words.iter().enumerate() {
        if (w.start_ms as i64) <= cur_ms {
            best = Some(i);
        } else {
            break;
        }
    }
    best
}
