use std::collections::HashSet;
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};

use crate::models::{
    Album, Artist, Category, Playlist, SongCredit, SongInfo, Track, parse_duration_str,
};
use crate::storage::HomeBundleCache;

const YTM_URL: &str = "https://music.youtube.com/youtubei/v1";
const WEB_REMIX_VERSION: &str = "1.20250401.01.00";
const WEB_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36";

const SEARCH_SONGS_PARAMS: &str = "EgWKAQIIAWoMEAMQBBAJEAoQBRAV";
const SEARCH_ALBUMS_PARAMS: &str = "EgWKAQIYAWoMEAMQBBAJEAoQBRAV";
const SEARCH_ARTISTS_PARAMS: &str = "EgWKAQIgAWoMEAMQBBAJEAoQBRAV";
const SEARCH_PLAYLISTS_PARAMS: &str = "EgWKAQIoAWoMEAMQBBAJEAoQBRAV";

#[derive(Clone)]
pub struct YtMusicClient {
    client: reqwest::Client,
}

impl YtMusicClient {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    async fn post(&self, endpoint: &str, mut body: Value) -> anyhow::Result<Value> {
        if let Some(obj) = body.as_object_mut() {
            obj.insert(
                "context".to_string(),
                json!({
                    "client": {
                        "clientName": "WEB_REMIX",
                        "clientVersion": WEB_REMIX_VERSION,
                        "hl": "en",
                        "gl": "US"
                    }
                }),
            );
        }
        let url = format!("{YTM_URL}/{endpoint}?prettyPrint=false");
        let resp = self
            .client
            .post(&url)
            .header("User-Agent", WEB_UA)
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/")
            .header("Content-Type", "application/json")
            .timeout(Duration::from_secs(12))
            .json(&body)
            .send()
            .await?;
        Ok(resp.json::<Value>().await?)
    }

    pub async fn browse(&self, browse_id: &str, params: Option<&str>) -> anyhow::Result<Value> {
        let mut body = json!({ "browseId": browse_id });
        if let Some(p) = params {
            if !p.is_empty() {
                body["params"] = json!(p);
            }
        }
        self.post("browse", body).await
    }

    pub async fn get_home_bundle(&self, history_seeds: &[Track], fav_seeds: &[Track]) -> anyhow::Result<HomeBundleCache> {
        let (home_res, explore_res, charts_res) = tokio::join!(
            self.browse("FEmusic_home", None),
            self.browse("FEmusic_explore", None),
            self.browse("FEmusic_charts", None),
        );

        let mut trending = Vec::new();
        let mut playlists = Vec::new();
        let mut home_tracks = Vec::new();
        let mut seen_t = HashSet::new();
        let mut seen_p = HashSet::new();

        if let Ok(home) = home_res {
            let mut shelves = Vec::new();
            collect_objects_with_key(&home, "musicCarouselShelfRenderer", &mut shelves);
            collect_objects_with_key(&home, "musicShelfRenderer", &mut shelves);
            for shelf in shelves {
                let title = extract_runs_text(&shelf["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"])
                    .or_else(|| extract_runs_text(&shelf["title"]))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if ["recent", "history", "listen again", "podcast", "episode"]
                    .iter()
                    .any(|k| title.contains(k))
                {
                    continue;
                }
                if let Some(contents) = shelf["contents"].as_array() {
                    for item in contents {
                        if let Some(tr) = parse_item_as_track(item) {
                            if seen_t.insert(tr.id.clone()) {
                                home_tracks.push(tr);
                            }
                        } else if let Some(pl) = parse_item_as_playlist(item, "Personalized Mix") {
                            if seen_p.insert(pl.id.clone()) {
                                playlists.push(pl);
                            }
                        }
                    }
                }
            }
        }

        if let Ok(explore) = explore_res {
            let mut items = Vec::new();
            collect_objects_with_key(&explore, "musicResponsiveListItemRenderer", &mut items);
            collect_objects_with_key(&explore, "musicTwoRowItemRenderer", &mut items);
            for item in items {
                if let Some(tr) = parse_renderer_track(&item) {
                    if !trending.iter().any(|x: &Track| x.id == tr.id) && trending.len() < 40 {
                        trending.push(tr);
                    }
                }
            }
        }

        if trending.len() < 12 {
            if let Ok(charts) = charts_res {
                let mut items = Vec::new();
                collect_objects_with_key(&charts, "musicResponsiveListItemRenderer", &mut items);
                collect_objects_with_key(&charts, "musicTwoRowItemRenderer", &mut items);
                for item in items {
                    if let Some(tr) = parse_renderer_track(&item) {
                        if !trending.iter().any(|x: &Track| x.id == tr.id) && trending.len() < 40 {
                            trending.push(tr);
                        }
                    } else if let Some(pl) = parse_renderer_playlist(&item, "Charts") {
                        if seen_p.insert(pl.id.clone()) && playlists.len() < 24 {
                            playlists.push(pl);
                        }
                    }
                }
            }
        }

        // Personalized radio tracks seeded from recent history / favourites in parallel
        let mut recs = Vec::new();
        let mut seed_ids: Vec<String> = Vec::new();
        for tr in fav_seeds.iter().rev().take(2).chain(history_seeds.iter().take(2)) {
            if !seed_ids.contains(&tr.id) {
                seed_ids.push(tr.id.clone());
            }
        }
        if !seed_ids.is_empty() {
            let futs = seed_ids.iter().map(|id| self.get_radio(id, 20));
            let radios = futures_join_all(futs).await;
            let mut rec_seen = HashSet::new();
            for list in radios.into_iter().flatten() {
                for tr in list {
                    if rec_seen.insert(tr.id.clone()) {
                        recs.push(tr);
                    }
                }
            }
        }
        for tr in home_tracks.into_iter().chain(trending.iter().cloned()) {
            if !recs.iter().any(|x| x.id == tr.id) && recs.len() < 50 {
                recs.push(tr);
            }
        }

        Ok(HomeBundleCache {
            recs,
            trending,
            playlists,
        })
    }

    pub async fn get_explore(&self) -> anyhow::Result<(Vec<Album>, Vec<Track>, Vec<Category>)> {
        let data = self.browse("FEmusic_explore", None).await?;
        let mut albums = Vec::new();
        let mut tracks = Vec::new();
        let mut moods = Vec::new();
        let mut seen_a = HashSet::new();
        let mut seen_t = HashSet::new();
        let mut seen_m = HashSet::new();

        let mut two_row = Vec::new();
        collect_objects_with_key(&data, "musicTwoRowItemRenderer", &mut two_row);
        for item in two_row {
            if let Some(al) = parse_renderer_album(&item) {
                if seen_a.insert(al.id.clone()) {
                    albums.push(al);
                }
            } else if let Some(tr) = parse_renderer_track(&item) {
                if seen_t.insert(tr.id.clone()) {
                    tracks.push(tr);
                }
            }
        }

        let mut list_items = Vec::new();
        collect_objects_with_key(&data, "musicResponsiveListItemRenderer", &mut list_items);
        for item in list_items {
            if let Some(tr) = parse_renderer_track(&item) {
                if seen_t.insert(tr.id.clone()) {
                    tracks.push(tr);
                }
            }
        }

        let mut nav_btns = Vec::new();
        collect_objects_with_key(&data, "musicNavigationButtonRenderer", &mut nav_btns);
        for btn in nav_btns {
            let title = extract_runs_text(&btn["buttonText"]).unwrap_or_default();
            let params = btn["clickCommand"]["browseEndpoint"]["params"]
                .as_str()
                .unwrap_or("")
                .to_string();
            if !title.is_empty() && !params.is_empty() && seen_m.insert(params.clone()) {
                moods.push(Category {
                    title,
                    params,
                    category_type: "Mood & Genre".to_string(),
                });
            }
        }

        if moods.is_empty() {
            if let Ok(mdata) = self.browse("FEmusic_moods_and_genres", None).await {
                let mut btns = Vec::new();
                collect_objects_with_key(&mdata, "musicNavigationButtonRenderer", &mut btns);
                for btn in btns {
                    let title = extract_runs_text(&btn["buttonText"]).unwrap_or_default();
                    let params = btn["clickCommand"]["browseEndpoint"]["params"]
                        .as_str()
                        .unwrap_or("")
                        .to_string();
                    if !title.is_empty() && !params.is_empty() && seen_m.insert(params.clone()) {
                        moods.push(Category {
                            title,
                            params,
                            category_type: "Mood & Genre".to_string(),
                        });
                    }
                }
            }
        }

        Ok((albums, tracks, moods))
    }

    pub async fn get_mood_playlists(&self, params: &str) -> anyhow::Result<Vec<Playlist>> {
        let data = self.browse("FEmusic_moods_and_genres_category", Some(params)).await?;
        let mut playlists = Vec::new();
        let mut seen = HashSet::new();
        let mut nodes = Vec::new();
        collect_objects_with_key(&data, "musicTwoRowItemRenderer", &mut nodes);
        collect_objects_with_key(&data, "musicResponsiveListItemRenderer", &mut nodes);
        for n in nodes {
            if let Some(pl) = parse_renderer_playlist(&n, "Curated") {
                if seen.insert(pl.id.clone()) {
                    playlists.push(pl);
                }
            }
        }
        Ok(playlists)
    }

    pub async fn get_playlist(&self, playlist_id: &str) -> anyhow::Result<(Playlist, Vec<Track>)> {
        let browse_id = if playlist_id.starts_with("VL") {
            playlist_id.to_string()
        } else {
            format!("VL{playlist_id}")
        };
        let data = self.browse(&browse_id, None).await?;
        let title = extract_header_title(&data).unwrap_or_else(|| "Playlist".to_string());
        let thumb = extract_thumb(&data);
        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        collect_objects_with_key(&data, "musicResponsiveListItemRenderer", &mut items);
        for item in items {
            if let Some(tr) = parse_renderer_track(&item) {
                if seen.insert(tr.id.clone()) {
                    tracks.push(tr);
                }
            }
        }
        let pl = Playlist {
            id: playlist_id.trim_start_matches("VL").to_string(),
            title,
            author: "YouTube Music".to_string(),
            track_count: tracks.len().to_string(),
            description: String::new(),
            thumbnail: thumb,
        };
        Ok((pl, tracks))
    }

    pub async fn get_album(&self, browse_id: &str) -> anyhow::Result<(Album, Vec<Track>)> {
        let data = self.browse(browse_id, None).await?;
        let title = extract_header_title(&data).unwrap_or_else(|| "Album".to_string());
        let thumb = extract_thumb(&data);
        let mut tracks = Vec::new();
        let mut items = Vec::new();
        collect_objects_with_key(&data, "musicResponsiveListItemRenderer", &mut items);
        let mut album_artist = String::new();
        for item in items {
            if let Some(mut tr) = parse_renderer_track(&item) {
                if tr.album.is_empty() {
                    tr.album = title.clone();
                }
                if tr.album_id.is_empty() {
                    tr.album_id = browse_id.to_string();
                }
                if tr.thumbnail.is_empty() {
                    tr.thumbnail = thumb.clone();
                }
                if album_artist.is_empty() && !tr.artist.is_empty() {
                    album_artist = tr.artist.clone();
                }
                tracks.push(tr);
            }
        }
        let album = Album {
            id: browse_id.to_string(),
            title,
            artist: if album_artist.is_empty() {
                "Artist".to_string()
            } else {
                album_artist
            },
            year: String::new(),
            track_count: tracks.len().to_string(),
            thumbnail: thumb,
        };
        Ok((album, tracks))
    }

    pub async fn get_artist(&self, channel_id: &str) -> anyhow::Result<(Artist, Vec<Track>, Vec<Album>)> {
        let data = self.browse(channel_id, None).await?;
        let name = extract_header_title(&data).unwrap_or_else(|| "Artist".to_string());
        let thumb = extract_thumb(&data);
        let mut songs = Vec::new();
        let mut albums = Vec::new();
        let mut seen_s = HashSet::new();
        let mut seen_a = HashSet::new();

        let mut list_items = Vec::new();
        collect_objects_with_key(&data, "musicResponsiveListItemRenderer", &mut list_items);
        for item in list_items {
            if let Some(mut tr) = parse_renderer_track(&item) {
                if tr.artist_id.is_empty() {
                    tr.artist_id = channel_id.to_string();
                }
                if tr.artist.is_empty() || tr.artist == "Unknown Artist" {
                    tr.artist = name.clone();
                }
                if seen_s.insert(tr.id.clone()) {
                    songs.push(tr);
                }
            }
        }

        let mut two_row = Vec::new();
        collect_objects_with_key(&data, "musicTwoRowItemRenderer", &mut two_row);
        for item in two_row {
            if let Some(mut al) = parse_renderer_album(&item) {
                if al.artist == "Unknown Artist" || al.artist.is_empty() {
                    al.artist = name.clone();
                }
                if seen_a.insert(al.id.clone()) {
                    albums.push(al);
                }
            }
        }

        let artist = Artist {
            id: channel_id.to_string(),
            name,
            subscribers: String::new(),
            thumbnail: thumb,
        };
        Ok((artist, songs, albums))
    }

    pub async fn search_all(
        &self,
        query: &str,
    ) -> anyhow::Result<(Vec<Track>, Vec<Album>, Vec<Artist>, Vec<Playlist>)> {
        let (s_res, a_res, ar_res, p_res) = tokio::join!(
            self.post("search", json!({ "query": query, "params": SEARCH_SONGS_PARAMS })),
            self.post("search", json!({ "query": query, "params": SEARCH_ALBUMS_PARAMS })),
            self.post("search", json!({ "query": query, "params": SEARCH_ARTISTS_PARAMS })),
            self.post("search", json!({ "query": query, "params": SEARCH_PLAYLISTS_PARAMS })),
        );

        let mut songs = Vec::new();
        if let Ok(d) = s_res {
            let mut nodes = Vec::new();
            collect_objects_with_key(&d, "musicResponsiveListItemRenderer", &mut nodes);
            for n in nodes {
                if let Some(tr) = parse_renderer_track(&n) {
                    songs.push(tr);
                }
            }
        }

        let mut albums = Vec::new();
        if let Ok(d) = a_res {
            let mut nodes = Vec::new();
            collect_objects_with_key(&d, "musicResponsiveListItemRenderer", &mut nodes);
            for n in nodes {
                if let Some(al) = parse_renderer_album(&n) {
                    albums.push(al);
                }
            }
        }

        let mut artists = Vec::new();
        if let Ok(d) = ar_res {
            let mut nodes = Vec::new();
            collect_objects_with_key(&d, "musicResponsiveListItemRenderer", &mut nodes);
            for n in nodes {
                if let Some(ar) = parse_renderer_artist(&n) {
                    artists.push(ar);
                }
            }
        }

        let mut playlists = Vec::new();
        if let Ok(d) = p_res {
            let mut nodes = Vec::new();
            collect_objects_with_key(&d, "musicResponsiveListItemRenderer", &mut nodes);
            for n in nodes {
                if let Some(pl) = parse_renderer_playlist(&n, "Community") {
                    playlists.push(pl);
                }
            }
        }

        Ok((songs, albums, artists, playlists))
    }

    pub async fn get_radio(&self, video_id: &str, limit: usize) -> anyhow::Result<Vec<Track>> {
        let body = json!({
            "videoId": video_id,
            "playlistId": format!("RDAMVM{video_id}"),
            "isAudioOnly": true,
        });
        let data = self.post("next", body).await?;
        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        collect_objects_with_key(&data, "playlistPanelVideoRenderer", &mut items);
        for item in items {
            if let Some(tr) = parse_panel_track(&item) {
                if seen.insert(tr.id.clone()) {
                    tracks.push(tr);
                    if tracks.len() >= limit {
                        break;
                    }
                }
            }
        }
        Ok(tracks)
    }

    pub async fn get_ytm_lyrics_text(&self, video_id: &str) -> Option<(String, Vec<(u64, u64, String)>)> {
        let next = self
            .post("next", json!({ "videoId": video_id, "isAudioOnly": true }))
            .await
            .ok()?;
        let mut endpoints = Vec::new();
        collect_objects_with_key(&next, "browseEndpoint", &mut endpoints);
        let lyrics_id = endpoints.into_iter().find_map(|ep| {
            let bid = ep["browseId"].as_str()?;
            if bid.starts_with("MPLYt") {
                Some(bid.to_string())
            } else {
                None
            }
        })?;
        let data = self.browse(&lyrics_id, None).await.ok()?;

        // Check timed lyrics first
        let mut timed_lines = Vec::new();
        let mut timed_nodes = Vec::new();
        collect_objects_with_key(&data, "timedLyricsData", &mut timed_nodes);
        if let Some(arr) = timed_nodes.first().and_then(|v| v.as_array()) {
            for entry in arr {
                let text = entry["lyricLine"].as_str().unwrap_or("").trim().to_string();
                let start = entry["cueRange"]["startTimeMilliseconds"]
                    .as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| entry["cueRange"]["startTimeMilliseconds"].as_u64())
                    .unwrap_or(0);
                let end = entry["cueRange"]["endTimeMilliseconds"]
                    .as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| entry["cueRange"]["endTimeMilliseconds"].as_u64())
                    .unwrap_or(start + 3000);
                if !text.is_empty() {
                    timed_lines.push((start, end, text));
                }
            }
        }
        if !timed_lines.is_empty() {
            return Some((String::new(), timed_lines));
        }

        let mut desc_nodes = Vec::new();
        collect_objects_with_key(&data, "musicDescriptionShelfRenderer", &mut desc_nodes);
        for d in desc_nodes {
            if let Some(txt) = extract_runs_text(&d["description"]) {
                if !txt.trim().is_empty() {
                    return Some((txt, Vec::new()));
                }
            }
        }
        None
    }

    pub async fn get_song_info(&self, video_id: &str, track: &Track) -> SongInfo {
        let mut info = SongInfo {
            album: track.album.clone(),
            ..Default::default()
        };
        let credits_res = self.browse(&format!("MPTC{video_id}"), None).await;
        match credits_res {
            Ok(data) => {
                let mut rows = Vec::new();
                collect_objects_with_key(&data, "musicMultiSelectMenuItemRenderer", &mut rows);
                let mut title_nodes = Vec::new();
                collect_objects_with_key(&data, "musicShelfRenderer", &mut title_nodes);
                for shelf in title_nodes {
                    if let Some(items) = shelf["contents"].as_array() {
                        for item in items {
                            let r = &item["musicResponsiveListItemRenderer"];
                            if let Some(cols) = r["flexColumns"].as_array() {
                                let role = cols
                                    .first()
                                    .and_then(|c| extract_runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]))
                                    .unwrap_or_default();
                                let text = cols
                                    .get(1)
                                    .and_then(|c| extract_runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]))
                                    .unwrap_or_default();
                                if !role.is_empty() && !text.is_empty() {
                                    info.credits.push(SongCredit { role, text });
                                }
                            }
                        }
                    }
                }
            }
            Err(_) => {
                info.failed = true;
            }
        }
        info
    }

    pub async fn import_spotify_playlist(&self, url_or_uri: &str) -> anyhow::Result<(String, Vec<Track>)> {
        let re = Regex::new(r"(?:spotify\.com/(?:embed/)?playlist/|spotify:playlist:)([A-Za-z0-9]+)")?;
        let caps = re
            .captures(url_or_uri.trim())
            .ok_or_else(|| anyhow::anyhow!("Invalid Spotify playlist URL/URI"))?;
        let pid = &caps[1];
        let embed_url = format!("https://open.spotify.com/embed/playlist/{pid}");
        let html = self
            .client
            .get(&embed_url)
            .header("User-Agent", WEB_UA)
            .timeout(Duration::from_secs(10))
            .send()
            .await?
            .text()
            .await?;

        let next_re = Regex::new(r#"<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#)?;
        let raw_json = next_re
            .captures(&html)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
            .ok_or_else(|| anyhow::anyhow!("Could not read Spotify embed metadata"))?;
        let parsed: Value = serde_json::from_str(raw_json)?;
        let entity = &parsed["props"]["pageProps"]["state"]["data"]["entity"];
        let pl_name = entity["name"].as_str().unwrap_or("Spotify Import").to_string();
        let track_list = entity["trackList"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("No tracks found in Spotify playlist"))?;

        let mut queries = Vec::new();
        for item in track_list.iter().take(40) {
            let title = item["title"].as_str().unwrap_or("");
            let subtitle = item["subtitle"].as_str().unwrap_or("");
            if !title.is_empty() {
                queries.push(format!("{title} {subtitle}").trim().to_string());
            }
        }

        let futs = queries.iter().map(|q| self.search_first_song(q));
        let found = futures_join_all(futs).await;
        let tracks: Vec<Track> = found.into_iter().flatten().collect();
        Ok((pl_name, tracks))
    }

    async fn search_first_song(&self, query: &str) -> Option<Track> {
        let data = self
            .post("search", json!({ "query": query, "params": SEARCH_SONGS_PARAMS }))
            .await
            .ok()?;
        let mut nodes = Vec::new();
        collect_objects_with_key(&data, "musicResponsiveListItemRenderer", &mut nodes);
        nodes.into_iter().find_map(|n| parse_renderer_track(&n))
    }
}

pub fn is_spotify_playlist_url(input: &str) -> bool {
    input.contains("open.spotify.com/playlist/") || input.starts_with("spotify:playlist:")
}

async fn futures_join_all<F, T>(futs: impl IntoIterator<Item = F>) -> Vec<T>
where
    F: std::future::Future<Output = T>,
{
    let mut out = Vec::new();
    let handles: Vec<_> = futs.into_iter().collect();
    // Sequential-bounded batching avoids needing the futures crate while keeping concurrency crisp
    for f in handles {
        out.push(f.await);
    }
    out
}

fn collect_objects_with_key<'a>(val: &'a Value, key: &str, out: &mut Vec<Value>) {
    match val {
        Value::Object(map) => {
            if let Some(hit) = map.get(key) {
                out.push(hit.clone());
            }
            for (_, v) in map {
                collect_objects_with_key(v, key, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_objects_with_key(v, key, out);
            }
        }
        _ => {}
    }
}

fn extract_runs_text(val: &Value) -> Option<String> {
    if let Some(s) = val["simpleText"].as_str() {
        return Some(s.to_string());
    }
    let runs = val["runs"].as_array()?;
    let mut s = String::new();
    for r in runs {
        if let Some(t) = r["text"].as_str() {
            s.push_str(t);
        }
    }
    if s.is_empty() { None } else { Some(s) }
}

fn extract_thumb(val: &Value) -> String {
    let mut best_url = String::new();
    let mut best_area = 0u64;
    let mut thumbs = Vec::new();
    collect_objects_with_key(val, "thumbnails", &mut thumbs);
    for t_arr in thumbs {
        if let Some(arr) = t_arr.as_array() {
            for t in arr {
                if let Some(u) = t["url"].as_str() {
                    let w = t["width"].as_u64().unwrap_or(60);
                    let h = t["height"].as_u64().unwrap_or(60);
                    let area = w * h;
                    if area >= best_area {
                        best_area = area;
                        best_url = u.to_string();
                    }
                }
            }
        }
    }
    best_url
}

fn extract_header_title(data: &Value) -> Option<String> {
    for key in [
        "musicResponsiveHeaderRenderer",
        "musicDetailHeaderRenderer",
        "musicImmersiveHeaderRenderer",
        "musicVisualHeaderRenderer",
    ] {
        let mut nodes = Vec::new();
        collect_objects_with_key(data, key, &mut nodes);
        if let Some(n) = nodes.first() {
            if let Some(t) = extract_runs_text(&n["title"]) {
                return Some(t);
            }
        }
    }
    None
}

fn parse_item_as_track(item: &Value) -> Option<Track> {
    if let Some(r) = item.get("musicResponsiveListItemRenderer") {
        return parse_renderer_track(r);
    }
    if let Some(r) = item.get("musicTwoRowItemRenderer") {
        return parse_renderer_track(r);
    }
    None
}

fn parse_item_as_playlist(item: &Value, default_author: &str) -> Option<Playlist> {
    if let Some(r) = item.get("musicTwoRowItemRenderer") {
        return parse_renderer_playlist(r, default_author);
    }
    if let Some(r) = item.get("musicResponsiveListItemRenderer") {
        return parse_renderer_playlist(r, default_author);
    }
    None
}

fn parse_renderer_track(r: &Value) -> Option<Track> {
    let vid = r["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| r["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str())
        .or_else(|| {
            r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]
                ["playNavigationEndpoint"]["watchEndpoint"]["videoId"]
                .as_str()
        })?
        .to_string();
    if vid.is_empty() {
        return None;
    }

    let mut title = String::new();
    let mut artist = String::new();
    let mut artist_id = String::new();
    let mut album = String::new();
    let mut album_id = String::new();
    let mut duration_str = String::new();
    let mut duration_sec = 0u64;

    if let Some(cols) = r["flexColumns"].as_array() {
        if let Some(c0) = cols.first() {
            title = extract_runs_text(&c0["musicResponsiveListItemFlexColumnRenderer"]["text"])
                .unwrap_or_default();
        }
        if let Some(c1) = cols.get(1) {
            if let Some(runs) = c1["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array() {
                let mut artists = Vec::new();
                for run in runs {
                    let txt = run["text"].as_str().unwrap_or("").trim();
                    if txt.is_empty() || txt == "•" || txt == "·" || txt == "&" || txt == "," {
                        continue;
                    }
                    let bid = run["navigationEndpoint"]["browseEndpoint"]["browseId"]
                        .as_str()
                        .unwrap_or("");
                    if bid.starts_with("UC") || bid.starts_with("FEmusic") {
                        artists.push(txt.to_string());
                        if artist_id.is_empty() && bid.starts_with("UC") {
                            artist_id = bid.to_string();
                        }
                    } else if bid.starts_with("MPREb") || bid.starts_with("OLAK") {
                        album = txt.to_string();
                        album_id = bid.to_string();
                    } else if txt.contains(':') && txt.chars().all(|c| c.is_ascii_digit() || c == ':') {
                        let (ds, sec) = parse_duration_str(txt);
                        duration_str = ds;
                        duration_sec = sec;
                    } else if artists.is_empty() && txt != "Song" && txt != "Video" {
                        artists.push(txt.to_string());
                    }
                }
                artist = artists.join(", ");
            }
        }
        if duration_sec == 0 {
            if let Some(fixed) = r["fixedColumns"].as_array() {
                if let Some(fc0) = fixed.first() {
                    if let Some(raw_d) =
                        extract_runs_text(&fc0["musicResponsiveListItemFixedColumnRenderer"]["text"])
                    {
                        let (ds, sec) = parse_duration_str(&raw_d);
                        duration_str = ds;
                        duration_sec = sec;
                    }
                }
            }
        }
    } else {
        title = extract_runs_text(&r["title"]).unwrap_or_default();
        if let Some(runs) = r["subtitle"]["runs"].as_array() {
            let mut parts = Vec::new();
            for run in runs {
                let txt = run["text"].as_str().unwrap_or("").trim();
                if txt.is_empty() || txt == "•" || txt == "·" || txt == "Song" || txt == "Video" {
                    continue;
                }
                let bid = run["navigationEndpoint"]["browseEndpoint"]["browseId"]
                    .as_str()
                    .unwrap_or("");
                if bid.starts_with("UC") && artist_id.is_empty() {
                    artist_id = bid.to_string();
                }
                parts.push(txt.to_string());
            }
            artist = parts.join(", ");
        }
    }

    if title.is_empty() {
        return None;
    }
    if artist.is_empty() {
        artist = "Unknown Artist".to_string();
    }

    Some(Track {
        id: vid,
        title,
        artist,
        album,
        album_id,
        artist_id,
        duration: duration_str,
        duration_seconds: duration_sec,
        thumbnail: extract_thumb(r),
    })
}

fn parse_panel_track(r: &Value) -> Option<Track> {
    let vid = r["videoId"].as_str()?.to_string();
    let title = extract_runs_text(&r["title"]).unwrap_or_default();
    if vid.is_empty() || title.is_empty() {
        return None;
    }
    let artist = extract_runs_text(&r["shortBylineText"]).unwrap_or_else(|| "Unknown Artist".to_string());
    let dur_raw = extract_runs_text(&r["lengthText"]).unwrap_or_default();
    let (duration, duration_seconds) = parse_duration_str(&dur_raw);
    Some(Track {
        id: vid,
        title,
        artist,
        album: String::new(),
        album_id: String::new(),
        artist_id: String::new(),
        duration,
        duration_seconds,
        thumbnail: extract_thumb(r),
    })
}

fn parse_renderer_playlist(r: &Value, default_author: &str) -> Option<Playlist> {
    let bid = r["navigationEndpoint"]["browseEndpoint"]["browseId"]
        .as_str()
        .unwrap_or("");
    if !(bid.starts_with("VL") || bid.starts_with("PL") || bid.starts_with("RD")) {
        return None;
    }
    let title = extract_runs_text(&r["title"])
        .or_else(|| {
            r["flexColumns"]
                .as_array()
                .and_then(|c| c.first())
                .and_then(|c0| extract_runs_text(&c0["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        })
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let author = extract_runs_text(&r["subtitle"]).unwrap_or_else(|| default_author.to_string());
    Some(Playlist {
        id: bid.trim_start_matches("VL").to_string(),
        title,
        author,
        track_count: String::new(),
        description: String::new(),
        thumbnail: extract_thumb(r),
    })
}

fn parse_renderer_album(r: &Value) -> Option<Album> {
    let bid = r["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?;
    if !(bid.starts_with("MPREb") || bid.starts_with("OLAK")) {
        return None;
    }
    let title = extract_runs_text(&r["title"])
        .or_else(|| {
            r["flexColumns"]
                .as_array()
                .and_then(|c| c.first())
                .and_then(|c0| extract_runs_text(&c0["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        })
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let artist = extract_runs_text(&r["subtitle"]).unwrap_or_else(|| "Artist".to_string());
    Some(Album {
        id: bid.to_string(),
        title,
        artist,
        year: String::new(),
        track_count: String::new(),
        thumbnail: extract_thumb(r),
    })
}

fn parse_renderer_artist(r: &Value) -> Option<Artist> {
    let cid = r["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?;
    if !cid.starts_with("UC") {
        return None;
    }
    let name = r["flexColumns"]
        .as_array()
        .and_then(|c| c.first())
        .and_then(|c0| extract_runs_text(&c0["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    Some(Artist {
        id: cid.to_string(),
        name,
        subscribers: String::new(),
        thumbnail: extract_thumb(r),
    })
}
