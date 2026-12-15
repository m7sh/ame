use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyModifiers,
    MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use image::DynamicImage;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;

use crate::audio_cache::AudioCache;
use crate::equalizer::{EQ_PRESETS, get_eq_preset};
use crate::integrations::{ListenBrainzClient, update_discord_presence};
use crate::lyrics::{LyricsManager, active_lyric_index, active_word_index};
use crate::models::{Album, Artist, Category, LyricsResult, Playlist, SongInfo, Track};
use crate::player::{PlayerEvent, RustPlayer};
use crate::spectrum::ArtworkCache;
use crate::storage::{
    FavouritesStore, HomeBundleCache, LyricsOffsetStore, RecentHistoryStore, SettingsStore,
    StatsStore,
};
use crate::stream_resolver::StreamResolver;
use crate::theme::ThemeManager;
use crate::ui::render::draw_ui;
use crate::ui::{ClickAction, ModalMode, SidePanelMode, UiAppState, ViewId};
use crate::ytmusic::{YtMusicClient, is_spotify_playlist_url};

const SLEEP_PRESETS_MIN: [u64; 5] = [0, 15, 30, 45, 60];

enum BgMsg {
    Input(Event),
    Player(PlayerEvent),
    HomeLoaded(Result<HomeBundleCache, String>),
    ExploreLoaded(Result<(Vec<Album>, Vec<Track>, Vec<Category>), String>),
    MoodLoaded(String, Result<Vec<Playlist>, String>),
    PlaylistLoaded(String, Result<(Playlist, Vec<Track>), String>),
    AlbumLoaded(String, Result<(Album, Vec<Track>), String>),
    ArtistLoaded(String, Result<(Artist, Vec<Track>, Vec<Album>), String>),
    SearchLoaded(u64, Result<(Vec<Track>, Vec<Album>, Vec<Artist>, Vec<Playlist>), String>),
    SpotifyImported(Result<(String, Vec<Track>), String>),
    RadioLoaded(Track, Result<Vec<Track>, String>, bool),
    AutoplayLoaded(Result<Vec<Track>, String>),
    ArtworkLoaded(String, Option<DynamicImage>),
    LyricsLoaded(String, LyricsResult),
    SongInfoLoaded(String, SongInfo),
}

pub async fn run_app() -> anyhow::Result<()> {
    let mut settings_store = SettingsStore::load_default();
    let mut fav_store = FavouritesStore::load_default();
    let mut recent_store = RecentHistoryStore::load_default();
    let mut stats_store = StatsStore::load_default();
    let mut offsets_store = LyricsOffsetStore::load_default();
    let mut theme_mgr = ThemeManager::new(&settings_store.data.theme_mode);

    let http = reqwest::Client::builder()
        .pool_max_idle_per_host(8)
        .tcp_keepalive(Duration::from_secs(30))
        .build()?;
    let audio_cache = AudioCache::new(http.clone());
    let resolver = StreamResolver::new(http.clone(), audio_cache);
    let ytm = YtMusicClient::new(http.clone());
    let lyrics_mgr = LyricsManager::new(http.clone(), ytm.clone());
    let artwork_cache = ArtworkCache::new(http.clone());

    let (tx, mut rx) = mpsc::unbounded_channel::<BgMsg>();
    let (tx_player, mut rx_player) = mpsc::unbounded_channel::<PlayerEvent>();
    let player = Arc::new(RustPlayer::new(resolver, tx_player));
    {
        let mut pst = player.state.lock().await;
        pst.autoplay = settings_store.data.autoplay;
        pst.crossfade_seconds = settings_store.data.crossfade_seconds;
        pst.loudness_norm = settings_store.data.loudness_normalization;
        pst.speed = settings_store.data.speed;
        pst.eq_preset = settings_store.data.eq_preset.clone();
        pst.skip_silence = settings_store.data.skip_silence;
    }

    let mut lb_client = ListenBrainzClient::new(
        http.clone(),
        settings_store.data.listenbrainz_token.clone(),
        settings_store.data.scrobble_enabled,
    );

    // Forward player events into main channel
    let tx_p_fwd = tx.clone();
    tokio::spawn(async move {
        while let Some(ev) = rx_player.recv().await {
            if tx_p_fwd.send(BgMsg::Player(ev)).is_err() {
                break;
            }
        }
    });

    // Dedicated input thread for zero-latency key/mouse events
    let tx_in = tx.clone();
    std::thread::spawn(move || loop {
        if event::poll(Duration::from_millis(50)).unwrap_or(false) {
            if let Ok(ev) = event::read() {
                if tx_in.send(BgMsg::Input(ev)).is_err() {
                    break;
                }
            }
        }
    });

    let mut ui = UiAppState::new(settings_store.data.clone());
    ui.favourites = fav_store.all();
    ui.home_recent = recent_store.all();
    ui.stats_summary = stats_store.summary("month");

    // Instant cached Home populate (~0ms)
    if let Some(cached) = HomeBundleCache::load() {
        ui.home_recs = cached.recs;
        ui.home_trending = cached.trending;
        ui.home_playlists = cached.playlists;
        ui.home_loading = false;
    }

    // Background fresh Home fetch
    {
        let tx_h = tx.clone();
        let ytm_h = ytm.clone();
        let hist = ui.home_recent.clone();
        let favs = ui.favourites.clone();
        ui.status_text = "syncing picks…".to_string();
        tokio::spawn(async move {
            let res = ytm_h
                .get_home_bundle(&hist, &favs)
                .await
                .map_err(|e| e.to_string());
            let _ = tx_h.send(BgMsg::HomeLoaded(res));
        });
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut anim_interval = tokio::time::interval(Duration::from_millis(75));
    let mut last_tick = Instant::now();
    let mut last_theme_poll = Instant::now();
    let mut listen_accum_s = 0.0f64;
    let mut pending_listen_s = 0.0f64;
    let mut sleep_minutes: u64 = 0;
    let mut sleep_deadline: Option<Instant> = None;
    let mut search_seq: u64 = 0;
    let mut should_quit = false;

    while !should_quit {
        terminal.draw(|f| draw_ui(f, &mut ui, &theme_mgr.current_theme))?;

        tokio::select! {
            _ = anim_interval.tick() => {
                let dt = last_tick.elapsed().as_secs_f64().clamp(0.0, 0.5);
                last_tick = Instant::now();
                ui.anim.tick(ui.is_playing, ui.is_paused, ui.pos, ui.duration, ui.speed);

                if ui.is_playing && !ui.is_paused {
                    if let Some(tr) = &ui.current_track {
                        pending_listen_s += dt;
                        listen_accum_s += dt;
                        if pending_listen_s >= 5.0 {
                            stats_store.record_listening(tr, pending_listen_s);
                            pending_listen_s = 0.0;
                        }
                        lb_client.maybe_scrobble(tr, listen_accum_s, ui.duration);
                    }
                }

                if let Some(dl) = sleep_deadline {
                    if Instant::now() >= dl {
                        sleep_deadline = None;
                        sleep_minutes = 0;
                        ui.sleep_remaining_s = 0;
                        if ui.is_playing && !ui.is_paused {
                            player.toggle_pause().await;
                        }
                        ui.notify("sleep timer ended · paused");
                    } else {
                        ui.sleep_remaining_s = dl.saturating_duration_since(Instant::now()).as_secs();
                    }
                }

                if last_theme_poll.elapsed() >= Duration::from_secs(2) {
                    last_theme_poll = Instant::now();
                    if theme_mgr.poll_omarchy_reload() && ui.dynamic_tint {
                        theme_mgr.apply_artwork_tint(ui.artwork.as_ref());
                    }
                }
            }
            Some(msg) = rx.recv() => {
                match msg {
                    BgMsg::Input(ev) => {
                        match ev {
                            Event::Key(k) => {
                                if handle_key(
                                    k,
                                    &mut ui,
                                    &player,
                                    &ytm,
                                    &tx,
                                    &mut settings_store,
                                    &mut fav_store,
                                    &mut stats_store,
                                    &mut offsets_store,
                                    &mut theme_mgr,
                                    &mut sleep_minutes,
                                    &mut sleep_deadline,
                                    &mut search_seq,
                                ).await {
                                    should_quit = true;
                                }
                            }
                            Event::Mouse(m) => {
                                handle_mouse(
                                    m,
                                    &mut ui,
                                    &player,
                                    &ytm,
                                    &tx,
                                    &mut settings_store,
                                    &mut fav_store,
                                    &mut stats_store,
                                    &mut theme_mgr,
                                    &mut sleep_minutes,
                                    &mut sleep_deadline,
                                ).await;
                            }
                            Event::Resize(_, _) => {}
                            _ => {}
                        }
                    }
                    BgMsg::Player(pev) => match pev {
                        PlayerEvent::Spectrum(bands) => {
                            if ui.visualizer_on && ui.is_playing && !ui.is_paused {
                                ui.anim.push_bands(bands);
                            } else {
                                ui.anim.latest_bands.clear();
                            }
                        }
                        PlayerEvent::Levels { left_db, right_db } => {
                            if ui.is_playing && !ui.is_paused {
                                ui.anim.push_levels(left_db, right_db);
                            } else {
                                ui.anim.push_levels(-60.0, -60.0);
                            }
                        }
                        PlayerEvent::TrackChanged(tr_opt, qual) => {
                            let same = ui.current_track.as_ref().map(|t| &t.id)
                                == tr_opt.as_ref().map(|t| &t.id);
                            if !same {
                                if let Some(prev) = &ui.current_track {
                                    if pending_listen_s >= 1.0 {
                                        stats_store.record_listening(prev, pending_listen_s);
                                        pending_listen_s = 0.0;
                                    }
                                }
                                listen_accum_s = 0.0;
                                ui.artwork = None;
                                ui.lyrics = LyricsResult::default();
                                ui.active_lyric_idx = None;
                                ui.active_word_idx = None;
                                ui.word_lit_ts.clear();
                                ui.song_info = None;

                                if let Some(tr) = &tr_opt {
                                    stats_store.record_play(tr);
                                    recent_store.record(tr);
                                    ui.home_recent = recent_store.all();
                                    lb_client.submit_playing_now(tr);
                                    ui.lyrics_offset_ms = offsets_store.get(&tr.id);

                                    if let Some(cached_art) = artwork_cache.get_cached(&tr.id) {
                                        if ui.dynamic_tint {
                                            theme_mgr.apply_artwork_tint(Some(&cached_art));
                                        }
                                        ui.artwork = Some(cached_art);
                                    } else if !tr.thumbnail.is_empty() {
                                        let ac = artwork_cache.clone();
                                        let tx_a = tx.clone();
                                        let tid = tr.id.clone();
                                        let url = tr.thumbnail.clone();
                                        tokio::spawn(async move {
                                            let img = ac.fetch(&tid, &url).await;
                                            let _ = tx_a.send(BgMsg::ArtworkLoaded(tid, img));
                                        });
                                    } else if ui.dynamic_tint {
                                        theme_mgr.apply_artwork_tint(None);
                                    }

                                    // Fetch lyrics quietly in background (lyrics panel stays closed by default)
                                    if let Some(cached_l) = lyrics_mgr.get_cached(tr) {
                                        ui.lyrics = cached_l;
                                        ui.lyrics_loading = false;
                                    } else {
                                        ui.lyrics_loading = true;
                                        let lm = lyrics_mgr.clone();
                                        let tx_l = tx.clone();
                                        let tr_c = tr.clone();
                                        tokio::spawn(async move {
                                            let res = lm.fetch(&tr_c).await;
                                            let _ = tx_l.send(BgMsg::LyricsLoaded(tr_c.id, res));
                                        });
                                    }
                                } else if ui.dynamic_tint {
                                    theme_mgr.apply_artwork_tint(None);
                                }
                            }
                            ui.current_track = tr_opt;
                            if !qual.is_empty() {
                                ui.current_quality = qual;
                            } else if ui.current_track.is_none() {
                                ui.current_quality.clear();
                                ui.current_stream = None;
                            }
                            update_discord_presence(
                                settings_store.data.discord_rpc,
                                ui.current_track.clone(),
                                ui.is_playing,
                                ui.is_paused,
                            );
                        }
                        PlayerEvent::StreamInfo(s) => {
                            ui.current_stream = Some(s);
                        }
                        PlayerEvent::StateChanged { is_playing, is_paused, is_buffering } => {
                            ui.is_playing = is_playing;
                            ui.is_paused = is_paused;
                            ui.is_buffering = is_buffering;
                            if !ui.visualizer_on || !is_playing || is_paused {
                                ui.anim.latest_bands.clear();
                            }
                            update_discord_presence(
                                settings_store.data.discord_rpc,
                                ui.current_track.clone(),
                                is_playing,
                                is_paused,
                            );
                        }
                        PlayerEvent::Progress { pos, duration } => {
                            ui.pos = pos;
                            ui.duration = duration;
                            ui.anim.last_progress_ts = Instant::now();
                            if ui.lyrics.synced && !ui.lyrics.lines.is_empty() {
                                let new_l = active_lyric_index(&ui.lyrics.lines, pos, ui.lyrics_offset_ms);
                                let new_w = new_l.and_then(|li| {
                                    active_word_index(&ui.lyrics.lines[li], pos, ui.lyrics_offset_ms)
                                });
                                if new_l != ui.active_lyric_idx || new_w != ui.active_word_idx {
                                    if let (Some(li), Some(wi)) = (ui.active_lyric_idx, ui.active_word_idx) {
                                        ui.word_lit_ts.insert((li, wi), Instant::now());
                                    }
                                    ui.active_lyric_idx = new_l;
                                    ui.active_word_idx = new_w;
                                }
                            }
                        }
                        PlayerEvent::QueueChanged(q) => {
                            ui.queue = q;
                        }
                        PlayerEvent::VolumeChanged(v) => {
                            ui.volume = v;
                        }
                        PlayerEvent::CrossfadeChanged(s) => {
                            ui.crossfade_seconds = s;
                            settings_store.data.crossfade_seconds = s;
                            settings_store.save();
                        }
                        PlayerEvent::SpeedChanged(sp) => {
                            ui.speed = sp;
                            settings_store.data.speed = sp;
                            settings_store.save();
                        }
                        PlayerEvent::EqChanged(id) => {
                            ui.eq_preset = id.clone();
                            settings_store.data.eq_preset = id;
                            settings_store.save();
                        }
                        PlayerEvent::SkipSilenceChanged(en) => {
                            ui.skip_silence = en;
                            settings_store.data.skip_silence = en;
                            settings_store.save();
                        }
                        PlayerEvent::LoudnessChanged(en) => {
                            ui.loudness_norm = en;
                            settings_store.data.loudness_normalization = en;
                            settings_store.save();
                        }
                        PlayerEvent::LoopChanged(lm) => {
                            ui.loop_mode = lm;
                        }
                        PlayerEvent::AutoplayTrigger(last) => {
                            let ytm_r = ytm.clone();
                            let tx_r = tx.clone();
                            tokio::spawn(async move {
                                let res = ytm_r.get_radio(&last.id, 25).await.map_err(|e| e.to_string());
                                let _ = tx_r.send(BgMsg::AutoplayLoaded(res));
                            });
                        }
                        PlayerEvent::Message(m) => ui.notify(m),
                    },
                    BgMsg::HomeLoaded(res) => {
                        ui.home_loading = false;
                        ui.status_text.clear();
                        if let Ok(bundle) = res {
                            bundle.save();
                            ui.home_recs = bundle.recs;
                            ui.home_trending = bundle.trending;
                            ui.home_playlists = bundle.playlists;
                        }
                    }
                    BgMsg::ExploreLoaded(res) => {
                        ui.explore_loading = false;
                        ui.status_text.clear();
                        match res {
                            Ok((al, tr, md)) => {
                                ui.explore_albums = al;
                                ui.explore_trending = tr;
                                ui.explore_moods = md;
                                ui.explore_loaded = true;
                            }
                            Err(e) => ui.notify(format!("explore error: {e}")),
                        }
                    }
                    BgMsg::MoodLoaded(title, res) => {
                        ui.mood_loading = false;
                        ui.status_text.clear();
                        ui.mood_title = title;
                        if let Ok(pls) = res {
                            ui.mood_playlists = pls;
                        }
                    }
                    BgMsg::PlaylistLoaded(title, res) => {
                        ui.detail_loading = false;
                        ui.status_text.clear();
                        match res {
                            Ok((pl, tracks)) => {
                                ui.detail_title = pl.title;
                                ui.detail_subtitle = pl.author;
                                ui.detail_tracks = tracks;
                            }
                            Err(e) => {
                                ui.detail_title = title;
                                ui.notify(format!("playlist error: {e}"));
                            }
                        }
                    }
                    BgMsg::AlbumLoaded(title, res) => {
                        ui.detail_loading = false;
                        ui.status_text.clear();
                        match res {
                            Ok((al, tracks)) => {
                                ui.detail_title = al.title;
                                ui.detail_subtitle = al.artist;
                                ui.detail_tracks = tracks;
                            }
                            Err(e) => {
                                ui.detail_title = title;
                                ui.notify(format!("album error: {e}"));
                            }
                        }
                    }
                    BgMsg::ArtistLoaded(_name, res) => {
                        ui.artist_loading = false;
                        ui.status_text.clear();
                        if let Ok((ar, songs, albums)) = res {
                            ui.artist_detail = Some(ar);
                            ui.artist_songs = songs;
                            ui.artist_albums = albums;
                        }
                    }
                    BgMsg::SearchLoaded(seq, res) => {
                        if seq == search_seq {
                            ui.search_loading = false;
                            ui.status_text.clear();
                            if let Ok((songs, albums, artists, playlists)) = res {
                                ui.search_songs = songs;
                                ui.search_albums = albums;
                                ui.search_artists = artists;
                                ui.search_playlists = playlists;
                            }
                        }
                    }
                    BgMsg::SpotifyImported(res) => {
                        ui.search_loading = false;
                        ui.status_text.clear();
                        match res {
                            Ok((name, tracks)) => {
                                ui.notify(format!("imported {} tracks from {name}", tracks.len()));
                                ui.search_songs = tracks;
                                ui.search_tab = 0;
                            }
                            Err(e) => ui.notify(format!("spotify import failed: {e}")),
                        }
                    }
                    BgMsg::RadioLoaded(seed, res, autoplay_now) => {
                        ui.radio_loading = false;
                        ui.status_text.clear();
                        if let Ok(tracks) = res {
                            let filtered: Vec<Track> =
                                tracks.into_iter().filter(|t| t.id != seed.id).collect();
                            ui.radio_seed = Some(seed.clone());
                            ui.radio_tracks = filtered.clone();
                            if autoplay_now {
                                player.play_with_queue(seed, filtered).await;
                                ui.switch_view(ViewId::NowPlaying);
                            }
                        }
                    }
                    BgMsg::AutoplayLoaded(res) => {
                        if let Ok(tracks) = res {
                            let cur_id = ui.current_track.as_ref().map(|t| t.id.clone()).unwrap_or_default();
                            let mut list: Vec<Track> = tracks.into_iter().filter(|t| t.id != cur_id).collect();
                            if let Some(first) = list.first().cloned() {
                                list.remove(0);
                                player.play_with_queue(first, list).await;
                            }
                        }
                    }
                    BgMsg::ArtworkLoaded(tid, img_opt) => {
                        if ui.current_track.as_ref().map(|t| t.id.as_str()) == Some(tid.as_str()) {
                            if ui.dynamic_tint {
                                theme_mgr.apply_artwork_tint(img_opt.as_ref());
                            }
                            ui.artwork = img_opt;
                        }
                    }
                    BgMsg::LyricsLoaded(tid, res) => {
                        if ui.current_track.as_ref().map(|t| t.id.as_str()) == Some(tid.as_str()) {
                            ui.lyrics_loading = false;
                            ui.lyrics = res;
                        }
                    }
                    BgMsg::SongInfoLoaded(tid, info) => {
                        if ui.current_track.as_ref().map(|t| t.id.as_str()) == Some(tid.as_str()) {
                            ui.song_info = Some(info);
                        }
                    }
                }
            }
        }
    }

    if let Some(tr) = &ui.current_track {
        if pending_listen_s >= 1.0 {
            stats_store.record_listening(tr, pending_listen_s);
        }
    }
    player.shutdown().await;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn handle_key(
    key: KeyEvent,
    ui: &mut UiAppState,
    player: &RustPlayer,
    ytm: &YtMusicClient,
    tx: &mpsc::UnboundedSender<BgMsg>,
    settings_store: &mut SettingsStore,
    fav_store: &mut FavouritesStore,
    stats_store: &mut StatsStore,
    offsets_store: &mut LyricsOffsetStore,
    theme_mgr: &mut ThemeManager,
    sleep_minutes: &mut u64,
    sleep_deadline: &mut Option<Instant>,
    search_seq: &mut u64,
) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return true;
    }

    // Modal handling
    if ui.modal != ModalMode::None {
        match key.code {
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Char('I') => {
                ui.modal = ModalMode::None;
            }
            _ => {}
        }
        return false;
    }

    // Search typing mode
    if ui.active_view == ViewId::Search && ui.search_focused {
        match key.code {
            KeyCode::Esc => {
                ui.search_focused = false;
            }
            KeyCode::Enter => {
                ui.search_focused = false;
                trigger_search(ui, ytm, tx, search_seq);
            }
            KeyCode::Backspace => {
                ui.search_query.pop();
            }
            KeyCode::Char(ch) => {
                ui.search_query.push(ch);
            }
            _ => {}
        }
        return false;
    }

    match key.code {
        KeyCode::Char('Q') => return true,
        KeyCode::Char('?') => ui.modal = ModalMode::Help,
        KeyCode::Char(' ') => player.toggle_pause().await,
        KeyCode::Char('n') => player.next_track().await,
        KeyCode::Char('p') => player.prev_track().await,
        KeyCode::Left => player.seek_rel(-5.0).await,
        KeyCode::Right => player.seek_rel(5.0).await,
        KeyCode::Char('+') | KeyCode::Char('=') => {
            player.set_volume(ui.volume.saturating_add(5).min(100)).await;
        }
        KeyCode::Char('-') | KeyCode::Char('_') => {
            player.set_volume(ui.volume.saturating_sub(5)).await;
        }
        KeyCode::Char('l') => {
            let m = player.cycle_loop().await;
            ui.notify(format!("loop · {}", m.as_str()));
        }
        KeyCode::Char('x') => {
            let s = player.cycle_crossfade().await;
            ui.notify(if s > 0 { format!("crossfade · {s}s") } else { "crossfade · off".into() });
        }
        KeyCode::Char('N') => {
            let on = player.toggle_loudness().await;
            ui.notify(format!("loudness · {}", if on { "on" } else { "off" }));
        }
        KeyCode::Char('C') => {
            let sp = player.cycle_speed().await;
            ui.notify(format!("speed · {sp:.2}×"));
        }
        KeyCode::Char('E') => {
            let id = player.cycle_eq().await;
            ui.notify(format!("eq · {}", get_eq_preset(&id).label));
        }
        KeyCode::Char('M') => {
            let on = player.toggle_skip_silence().await;
            ui.notify(format!("skip silence · {}", if on { "on" } else { "off" }));
        }
        KeyCode::Char('Z') => {
            let idx = SLEEP_PRESETS_MIN.iter().position(|&m| m == *sleep_minutes).unwrap_or(0);
            *sleep_minutes = SLEEP_PRESETS_MIN[(idx + 1) % SLEEP_PRESETS_MIN.len()];
            if *sleep_minutes == 0 {
                *sleep_deadline = None;
                ui.sleep_remaining_s = 0;
                ui.notify("sleep timer · off");
            } else {
                *sleep_deadline = Some(Instant::now() + Duration::from_secs(*sleep_minutes * 60));
                ui.sleep_remaining_s = *sleep_minutes * 60;
                ui.notify(format!("sleep timer · {}m", *sleep_minutes));
            }
        }
        KeyCode::Char('<') => {
            if let Some(tr) = &ui.current_track {
                ui.lyrics_offset_ms = offsets_store.adjust(&tr.id, -250);
                ui.notify(format!("lyrics offset · {:+.2}s", ui.lyrics_offset_ms as f64 / 1000.0));
            }
        }
        KeyCode::Char('>') => {
            if let Some(tr) = &ui.current_track {
                ui.lyrics_offset_ms = offsets_store.adjust(&tr.id, 250);
                ui.notify(format!("lyrics offset · {:+.2}s", ui.lyrics_offset_ms as f64 / 1000.0));
            }
        }
        KeyCode::Char('L') => {
            ui.side_panel = if ui.side_panel == SidePanelMode::Lyrics {
                SidePanelMode::None
            } else {
                SidePanelMode::Lyrics
            };
        }
        KeyCode::Char('O') => {
            ui.side_panel = if ui.side_panel == SidePanelMode::Queue {
                SidePanelMode::None
            } else {
                SidePanelMode::Queue
            };
        }
        KeyCode::Char('D') => {
            ui.dynamic_tint = !ui.dynamic_tint;
            settings_store.data.dynamic_art_tint = ui.dynamic_tint;
            settings_store.save();
            if ui.dynamic_tint {
                theme_mgr.apply_artwork_tint(ui.artwork.as_ref());
            } else {
                theme_mgr.apply_artwork_tint(None);
            }
            ui.notify(format!("dynamic tint · {}", if ui.dynamic_tint { "on" } else { "off" }));
        }
        KeyCode::Char('T') => {
            theme_mgr.cycle_mode();
            settings_store.data.theme_mode = theme_mgr.theme_mode.clone();
            settings_store.save();
            ui.settings.theme_mode = theme_mgr.theme_mode.clone();
            if ui.dynamic_tint {
                theme_mgr.apply_artwork_tint(ui.artwork.as_ref());
            }
            ui.notify(format!("theme · {}", theme_mgr.base_theme.name));
        }
        KeyCode::Char('b') => {
            ui.show_sidebar = !ui.show_sidebar;
            settings_store.data.show_sidebar = ui.show_sidebar;
            settings_store.save();
        }
        KeyCode::Char('v') => {
            ui.visualizer_on = !ui.visualizer_on;
            settings_store.data.visualizer_enabled = ui.visualizer_on;
            settings_store.save();
            if !ui.visualizer_on {
                ui.anim.latest_bands.clear();
            }
        }
        KeyCode::F(1) => {
            ui.center_focus_recs = false;
            ui.switch_view(ViewId::Home);
        }
        KeyCode::F(2) => {
            ui.center_focus_recs = false;
            ui.switch_view(ViewId::Explore);
            if !ui.explore_loaded && !ui.explore_loading {
                ui.explore_loading = true;
                let y = ytm.clone();
                let txc = tx.clone();
                tokio::spawn(async move {
                    let _ = txc.send(BgMsg::ExploreLoaded(y.get_explore().await.map_err(|e| e.to_string())));
                });
            }
        }
        KeyCode::F(3) => {
            ui.center_focus_recs = false;
            ui.switch_view(ViewId::Search);
        }
        KeyCode::F(4) => {
            ui.center_focus_recs = false;
            ui.favourites = fav_store.all();
            ui.switch_view(ViewId::Library);
        }
        KeyCode::F(5) => {
            ui.center_focus_recs = false;
            ui.switch_view(ViewId::Queue);
        }
        KeyCode::F(6) => {
            ui.center_focus_recs = false;
            ui.switch_view(ViewId::Lyrics);
        }
        KeyCode::F(7) | KeyCode::Char('w') => {
            if ui.active_view == ViewId::NowPlaying {
                let prev = ui.prev_browse_view;
                ui.switch_view(prev);
            } else {
                ui.switch_view(ViewId::NowPlaying);
            }
        }
        KeyCode::F(8) => {
            ui.center_focus_recs = false;
            ui.switch_view(ViewId::Equalizer);
        }
        KeyCode::F(9) => {
            ui.center_focus_recs = false;
            ui.switch_view(ViewId::Settings);
        }
        KeyCode::Tab => {
            if matches!(
                ui.active_view,
                ViewId::Search | ViewId::Home | ViewId::PlaylistDetail | ViewId::Radio | ViewId::Queue
            ) && !ui.recommendation_tracks().is_empty()
            {
                ui.center_focus_recs = !ui.center_focus_recs;
            }
        }
        KeyCode::Char('m') => {
            if ui.volume > 0 {
                ui.pre_mute_volume = Some(ui.volume);
                player.set_volume(0).await;
                ui.notify("muted");
            } else {
                let restore = ui.pre_mute_volume.take().unwrap_or(80);
                player.set_volume(restore).await;
                ui.notify(format!("volume · {restore}%"));
            }
        }
        KeyCode::Char('s') if ui.active_view != ViewId::Home && ui.active_view != ViewId::Search => {
            player.stop().await;
            ui.notify("stopped");
        }
        KeyCode::Esc => {
            if ui.active_view == ViewId::NowPlaying {
                if ui.side_panel != SidePanelMode::None {
                    ui.side_panel = SidePanelMode::None;
                } else {
                    let prev = ui.prev_browse_view;
                    ui.switch_view(prev);
                }
            } else if matches!(ui.active_view, ViewId::PlaylistDetail | ViewId::ArtistDetail | ViewId::MoodDetail) {
                ui.switch_view(ViewId::Home);
            }
        }
        KeyCode::Char('/') => {
            ui.switch_view(ViewId::Search);
            ui.search_focused = true;
        }
        KeyCode::Char('h') | KeyCode::Char('t') => ui.switch_view(ViewId::Home),
        KeyCode::Char('e') => {
            ui.switch_view(ViewId::Explore);
            if !ui.explore_loaded && !ui.explore_loading {
                ui.explore_loading = true;
                let y = ytm.clone();
                let txc = tx.clone();
                tokio::spawn(async move {
                    let _ = txc.send(BgMsg::ExploreLoaded(y.get_explore().await.map_err(|e| e.to_string())));
                });
            }
        }
        KeyCode::Char('s') => ui.switch_view(ViewId::Search),
        KeyCode::Char('r') => ui.switch_view(ViewId::Radio),
        KeyCode::Char('F') => {
            ui.favourites = fav_store.all();
            ui.switch_view(ViewId::Library);
        }
        KeyCode::Char('q') => ui.switch_view(ViewId::Queue),
        KeyCode::Char('Y') => {
            let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
            ui.stats_summary = stats_store.summary(p);
            ui.switch_view(ViewId::Stats);
        }
        KeyCode::Char(',') => ui.switch_view(ViewId::Settings),
        KeyCode::Char('u') => {
            ui.home_loading = true;
            ui.status_text = "refreshing picks…".into();
            let y = ytm.clone();
            let txc = tx.clone();
            let hist = ui.home_recent.clone();
            let favs = ui.favourites.clone();
            tokio::spawn(async move {
                let _ = txc.send(BgMsg::HomeLoaded(y.get_home_bundle(&hist, &favs).await.map_err(|e| e.to_string())));
            });
        }
        KeyCode::Char('[') => {
            let st = ui.active_subtab();
            let n = match ui.active_view {
                ViewId::Home | ViewId::Search => 4,
                ViewId::Explore | ViewId::Library | ViewId::Stats => 3,
                ViewId::ArtistDetail => 2,
                _ => 1,
            };
            ui.set_subtab((st + n - 1) % n);
            if ui.active_view == ViewId::Stats {
                let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
                ui.stats_summary = stats_store.summary(p);
            }
        }
        KeyCode::Char(']') => {
            let st = ui.active_subtab();
            ui.set_subtab(st + 1);
            if ui.active_view == ViewId::Stats {
                let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
                ui.stats_summary = stats_store.summary(p);
            }
        }
        KeyCode::Char('j') | KeyCode::Down => {
            if ui.center_focus_recs {
                let len = ui.recommendation_tracks().len();
                if len > 0 {
                    ui.rec_cursor = (ui.rec_cursor + 1).min(len - 1);
                }
            } else {
                let len = ui.active_list_len();
                if len > 0 {
                    let cur = ui.current_cursor();
                    ui.set_cursor((cur + 1).min(len - 1));
                }
            }
        }
        KeyCode::Char('k') | KeyCode::Up => {
            if ui.center_focus_recs {
                ui.rec_cursor = ui.rec_cursor.saturating_sub(1);
            } else {
                let cur = ui.current_cursor();
                ui.set_cursor(cur.saturating_sub(1));
            }
        }
        KeyCode::Char('J') => {
            if ui.active_view == ViewId::Queue {
                let cur = ui.current_cursor();
                if cur + 1 < ui.queue.len() {
                    player.move_queue_item(cur, cur + 1).await;
                    ui.set_cursor(cur + 1);
                }
            }
        }
        KeyCode::Char('K') => {
            if ui.active_view == ViewId::Queue {
                let cur = ui.current_cursor();
                if cur > 0 {
                    player.move_queue_item(cur, cur - 1).await;
                    ui.set_cursor(cur - 1);
                }
            }
        }
        KeyCode::Enter => {
            activate_selected_row(
                ui, player, ytm, tx, settings_store, fav_store, theme_mgr,
            ).await;
        }
        KeyCode::Char('a') => {
            if let Some(tr) = ui.selected_track() {
                player.append_queue(tr.clone()).await;
                ui.notify(format!("queued · {}", tr.title));
            }
        }
        KeyCode::Char('i') => {
            if let Some(tr) = ui.selected_track() {
                player.play_next(tr.clone()).await;
                ui.notify(format!("play next · {}", tr.title));
            }
        }
        KeyCode::Char('A') => {
            let list = ui.active_tracks().to_vec();
            if !list.is_empty() {
                let n = list.len();
                player.append_many(list).await;
                ui.notify(format!("queued {n} tracks"));
            }
        }
        KeyCode::Char('P') => {
            let mut list = ui.active_tracks().to_vec();
            if !list.is_empty() {
                let first = list.remove(0);
                player.play_with_queue(first, list).await;
                ui.switch_view(ViewId::NowPlaying);
            }
        }
        KeyCode::Char('R') => {
            if let Some(seed) = ui.selected_track().or_else(|| ui.current_track.clone()) {
                ui.radio_loading = true;
                ui.switch_view(ViewId::Radio);
                let y = ytm.clone();
                let txc = tx.clone();
                tokio::spawn(async move {
                    let res = y.get_radio(&seed.id, 30).await.map_err(|e| e.to_string());
                    let _ = txc.send(BgMsg::RadioLoaded(seed, res, true));
                });
            }
        }
        KeyCode::Char('f') => {
            if let Some(tr) = ui.selected_track().or_else(|| ui.current_track.clone()) {
                let added = fav_store.toggle(&tr);
                ui.favourites = fav_store.all();
                ui.notify(if added { format!("♥ saved · {}", tr.title) } else { format!("♡ removed · {}", tr.title) });
            }
        }
        KeyCode::Char('d') => {
            let cur = ui.current_cursor();
            if ui.active_view == ViewId::Queue {
                player.remove_queue_item(cur).await;
            } else if ui.active_view == ViewId::Library && ui.library_tab == 0 {
                if let Some(tr) = ui.favourites.get(cur).cloned() {
                    fav_store.remove(&tr.id);
                    ui.favourites = fav_store.all();
                }
            }
        }
        KeyCode::Char('S') => {
            player.shuffle_queue().await;
            ui.notify("shuffled queue");
        }
        KeyCode::Char('c') => {
            player.clear_queue().await;
            ui.notify("cleared queue");
        }
        KeyCode::Char('g') => open_current_artist(ui, ytm, tx),
        KeyCode::Char('G') => open_current_album(ui, ytm, tx),
        KeyCode::Char('I') => open_song_info(ui, ytm, tx),
        _ => {}
    }
    false
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
async fn handle_mouse(
    m: MouseEvent,
    ui: &mut UiAppState,
    player: &RustPlayer,
    ytm: &YtMusicClient,
    tx: &mpsc::UnboundedSender<BgMsg>,
    settings_store: &mut SettingsStore,
    fav_store: &mut FavouritesStore,
    stats_store: &mut StatsStore,
    theme_mgr: &mut ThemeManager,
    _sleep_minutes: &mut u64,
    _sleep_deadline: &mut Option<Instant>,
) {
    if m.kind != MouseEventKind::Down(MouseButton::Left) {
        return;
    }
    let hit = ui.clicks.iter().rev().find(|c| {
        m.column >= c.rect.x
            && m.column < c.rect.x + c.rect.width
            && m.row >= c.rect.y
            && m.row < c.rect.y + c.rect.height
    });
    let Some(target) = hit.cloned() else {
        return;
    };

    match target.action {
        ClickAction::SwitchView(v) => {
            ui.center_focus_recs = false;
            if v == ViewId::Explore && !ui.explore_loaded && !ui.explore_loading {
                ui.explore_loading = true;
                let y = ytm.clone();
                let txc = tx.clone();
                tokio::spawn(async move {
                    let _ = txc.send(BgMsg::ExploreLoaded(y.get_explore().await.map_err(|e| e.to_string())));
                });
            } else if v == ViewId::Stats {
                let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
                ui.stats_summary = stats_store.summary(p);
            } else if v == ViewId::Library {
                ui.favourites = fav_store.all();
            }
            ui.switch_view(v);
        }
        ClickAction::SwitchViewTab(v, sub) => {
            ui.center_focus_recs = false;
            if v == ViewId::Explore && !ui.explore_loaded && !ui.explore_loading {
                ui.explore_loading = true;
                let y = ytm.clone();
                let txc = tx.clone();
                tokio::spawn(async move {
                    let _ = txc.send(BgMsg::ExploreLoaded(y.get_explore().await.map_err(|e| e.to_string())));
                });
            } else if v == ViewId::Stats {
                let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
                ui.stats_summary = stats_store.summary(p);
            } else if v == ViewId::Library {
                ui.favourites = fav_store.all();
            }
            ui.switch_view(v);
            ui.set_subtab(sub);
        }
        ClickAction::SubTab(idx) => {
            ui.center_focus_recs = false;
            ui.set_subtab(idx);
            if ui.active_view == ViewId::Stats {
                let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
                ui.stats_summary = stats_store.summary(p);
            }
        }
        ClickAction::TogglePlay => player.toggle_pause().await,
        ClickAction::StopTrack => {
            player.stop().await;
            ui.notify("stopped");
        }
        ClickAction::PrevTrack => player.prev_track().await,
        ClickAction::NextTrack => player.next_track().await,
        ClickAction::ToggleMute => {
            if ui.volume > 0 {
                ui.pre_mute_volume = Some(ui.volume);
                player.set_volume(0).await;
                ui.notify("muted");
            } else {
                let restore = ui.pre_mute_volume.take().unwrap_or(80);
                player.set_volume(restore).await;
                ui.notify(format!("volume · {restore}%"));
            }
        }
        ClickAction::ToggleFav => {
            if let Some(tr) = ui.current_track.clone() {
                let added = fav_store.toggle(&tr);
                ui.favourites = fav_store.all();
                ui.notify(if added { "♥ saved" } else { "♡ removed" });
            }
        }
        ClickAction::CycleLoop => {
            player.cycle_loop().await;
        }
        ClickAction::CycleCrossfade => {
            player.cycle_crossfade().await;
        }
        ClickAction::ToggleLoudness => {
            player.toggle_loudness().await;
        }
        ClickAction::CycleSpeed => {
            player.cycle_speed().await;
        }
        ClickAction::CycleEq => {
            player.cycle_eq().await;
        }
        ClickAction::SelectEqPreset(idx) => {
            if let Some(p) = EQ_PRESETS.get(idx) {
                ui.eq_cursor = idx;
                player.set_eq_preset_id(p.id).await;
                ui.notify(format!("eq · {}", p.label));
            }
        }
        ClickAction::ToggleSkipSilence => {
            player.toggle_skip_silence().await;
        }
        ClickAction::ToggleTint => {
            ui.dynamic_tint = !ui.dynamic_tint;
            settings_store.data.dynamic_art_tint = ui.dynamic_tint;
            settings_store.save();
            theme_mgr.apply_artwork_tint(if ui.dynamic_tint { ui.artwork.as_ref() } else { None });
        }
        ClickAction::MaximizeNowPlaying => ui.switch_view(ViewId::NowPlaying),
        ClickAction::MinimizeNowPlaying => {
            let prev = ui.prev_browse_view;
            ui.switch_view(prev);
        }
        ClickAction::OpenArtist => open_current_artist(ui, ytm, tx),
        ClickAction::OpenAlbum => open_current_album(ui, ytm, tx),
        ClickAction::OpenSongInfo => open_song_info(ui, ytm, tx),
        ClickAction::SeekAt => {
            let frac = (m.column - target.rect.x) as f64 / target.rect.width.max(1) as f64;
            player.seek_percent((frac * 100.0).clamp(0.0, 100.0)).await;
        }
        ClickAction::SetVolume => {
            let frac = (m.column - target.rect.x) as f64 / target.rect.width.max(1) as f64;
            let vol = (frac * 100.0).round().clamp(0.0, 100.0) as u8;
            player.set_volume(vol).await;
        }
        ClickAction::SeekToSec(sec) => player.seek_to(sec).await,
        ClickAction::SelectTableRow(idx) => {
            ui.center_focus_recs = false;
            ui.set_cursor(idx);
            activate_selected_row(
                ui, player, ytm, tx, settings_store, fav_store, theme_mgr,
            ).await;
        }
        ClickAction::SelectRecRow(idx) => {
            ui.center_focus_recs = true;
            ui.rec_cursor = idx;
            let recs = ui.recommendation_tracks().to_vec();
            if idx < recs.len() {
                let tr = recs[idx].clone();
                let rest: Vec<Track> = recs.into_iter().skip(idx + 1).collect();
                player.play_with_queue(tr, rest).await;
            }
        }
        ClickAction::CloseModal => ui.modal = ModalMode::None,
        ClickAction::FocusSearch => ui.search_focused = true,
        ClickAction::OpenHelp => ui.modal = ModalMode::Help,
    }
}

#[allow(clippy::too_many_arguments)]
async fn activate_selected_row(
    ui: &mut UiAppState,
    player: &RustPlayer,
    ytm: &YtMusicClient,
    tx: &mpsc::UnboundedSender<BgMsg>,
    settings_store: &mut SettingsStore,
    _fav_store: &mut FavouritesStore,
    theme_mgr: &mut ThemeManager,
) {
    if ui.center_focus_recs {
        let recs = ui.recommendation_tracks().to_vec();
        let rcur = ui.rec_cursor;
        if rcur < recs.len() {
            let tr = recs[rcur].clone();
            let rest: Vec<Track> = recs.into_iter().skip(rcur + 1).collect();
            player.play_with_queue(tr, rest).await;
        }
        return;
    }

    let cur = ui.current_cursor();

    if ui.active_view == ViewId::Equalizer {
        if let Some(p) = EQ_PRESETS.get(cur) {
            player.set_eq_preset_id(p.id).await;
            ui.notify(format!("eq · {}", p.label));
        }
        return;
    }

    if ui.active_view == ViewId::Settings {
        match cur {
            0 => {
                settings_store.data.autoplay = !settings_store.data.autoplay;
                player.state.lock().await.autoplay = settings_store.data.autoplay;
                settings_store.save();
            }
            1 => { player.cycle_crossfade().await; }
            2 => { player.toggle_loudness().await; }
            3 => { player.cycle_speed().await; }
            4 => { player.cycle_eq().await; }
            5 => { player.toggle_skip_silence().await; }
            6 => {
                ui.show_nerd_stats = !ui.show_nerd_stats;
                settings_store.data.show_nerd_stats = ui.show_nerd_stats;
                settings_store.save();
            }
            7 => {
                ui.dynamic_tint = !ui.dynamic_tint;
                settings_store.data.dynamic_art_tint = ui.dynamic_tint;
                settings_store.save();
                theme_mgr.apply_artwork_tint(if ui.dynamic_tint { ui.artwork.as_ref() } else { None });
            }
            8 => {
                ui.show_sidebar = !ui.show_sidebar;
                settings_store.data.show_sidebar = ui.show_sidebar;
                settings_store.save();
            }
            9 => {
                ui.visualizer_on = !ui.visualizer_on;
                settings_store.data.visualizer_enabled = ui.visualizer_on;
                settings_store.save();
                if !ui.visualizer_on {
                    ui.anim.latest_bands.clear();
                }
            }
            10 => {
                theme_mgr.cycle_mode();
                settings_store.data.theme_mode = theme_mgr.theme_mode.clone();
                settings_store.save();
                ui.settings.theme_mode = theme_mgr.theme_mode.clone();
            }
            11 => {
                settings_store.data.discord_rpc = !settings_store.data.discord_rpc;
                settings_store.save();
            }
            12 => {
                settings_store.data.mpris_enabled = !settings_store.data.mpris_enabled;
                settings_store.save();
            }
            13 => {
                settings_store.data.scrobble_enabled = !settings_store.data.scrobble_enabled;
                settings_store.save();
            }
            _ => {}
        }
        ui.settings = settings_store.data.clone();
        return;
    }

    if ui.active_view == ViewId::Queue {
        player.play_from_queue(cur).await;
        ui.switch_view(ViewId::NowPlaying);
        return;
    }

    let tracks = ui.active_tracks().to_vec();
    if !tracks.is_empty() && cur < tracks.len() {
        let tr = tracks[cur].clone();
        let rest: Vec<Track> = tracks.into_iter().skip(cur + 1).collect();
        player.play_with_queue(tr, rest).await;
        ui.switch_view(ViewId::NowPlaying);
        return;
    }

    // Playlist / Album / Artist / Mood drill-down
    if (ui.active_view == ViewId::Home && ui.home_tab == 3)
        || ui.active_view == ViewId::MoodDetail
        || (ui.active_view == ViewId::Search && ui.search_tab == 3)
    {
        let pl_opt = match ui.active_view {
            ViewId::Home => ui.home_playlists.get(cur).cloned(),
            ViewId::MoodDetail => ui.mood_playlists.get(cur).cloned(),
            _ => ui.search_playlists.get(cur).cloned(),
        };
        if let Some(pl) = pl_opt {
            ui.detail_loading = true;
            ui.detail_title = pl.title.clone();
            ui.switch_view(ViewId::PlaylistDetail);
            let y = ytm.clone();
            let txc = tx.clone();
            tokio::spawn(async move {
                let res = y.get_playlist(&pl.id).await.map_err(|e| e.to_string());
                let _ = txc.send(BgMsg::PlaylistLoaded(pl.title, res));
            });
        }
    } else if (ui.active_view == ViewId::Explore && ui.explore_tab == 0)
        || (ui.active_view == ViewId::Search && ui.search_tab == 1)
        || (ui.active_view == ViewId::ArtistDetail && ui.artist_tab == 1)
    {
        let al_opt = match ui.active_view {
            ViewId::Explore => ui.explore_albums.get(cur).cloned(),
            ViewId::ArtistDetail => ui.artist_albums.get(cur).cloned(),
            _ => ui.search_albums.get(cur).cloned(),
        };
        if let Some(al) = al_opt {
            ui.detail_loading = true;
            ui.detail_title = al.title.clone();
            ui.switch_view(ViewId::PlaylistDetail);
            let y = ytm.clone();
            let txc = tx.clone();
            tokio::spawn(async move {
                let res = y.get_album(&al.id).await.map_err(|e| e.to_string());
                let _ = txc.send(BgMsg::AlbumLoaded(al.title, res));
            });
        }
    } else if ui.active_view == ViewId::Explore && ui.explore_tab == 2 {
        if let Some(cat) = ui.explore_moods.get(cur).cloned() {
            ui.mood_loading = true;
            ui.mood_title = cat.title.clone();
            ui.switch_view(ViewId::MoodDetail);
            let y = ytm.clone();
            let txc = tx.clone();
            tokio::spawn(async move {
                let res = y.get_mood_playlists(&cat.params).await.map_err(|e| e.to_string());
                let _ = txc.send(BgMsg::MoodLoaded(cat.title, res));
            });
        }
    } else if ui.active_view == ViewId::Search && ui.search_tab == 2 {
        if let Some(ar) = ui.search_artists.get(cur).cloned() {
            ui.artist_loading = true;
            ui.switch_view(ViewId::ArtistDetail);
            let y = ytm.clone();
            let txc = tx.clone();
            tokio::spawn(async move {
                let res = y.get_artist(&ar.id).await.map_err(|e| e.to_string());
                let _ = txc.send(BgMsg::ArtistLoaded(ar.name, res));
            });
        }
    }
}

fn trigger_search(
    ui: &mut UiAppState,
    ytm: &YtMusicClient,
    tx: &mpsc::UnboundedSender<BgMsg>,
    search_seq: &mut u64,
) {
    let q = ui.search_query.trim().to_string();
    if q.is_empty() {
        return;
    }
    ui.search_loading = true;
    ui.status_text = format!("searching {q}…");
    let y = ytm.clone();
    let txc = tx.clone();
    if is_spotify_playlist_url(&q) {
        tokio::spawn(async move {
            let res = y.import_spotify_playlist(&q).await.map_err(|e| e.to_string());
            let _ = txc.send(BgMsg::SpotifyImported(res));
        });
    } else {
        *search_seq += 1;
        let seq = *search_seq;
        tokio::spawn(async move {
            let res = y.search_all(&q).await.map_err(|e| e.to_string());
            let _ = txc.send(BgMsg::SearchLoaded(seq, res));
        });
    }
}

fn open_current_artist(ui: &mut UiAppState, ytm: &YtMusicClient, tx: &mpsc::UnboundedSender<BgMsg>) {
    let tr = ui.selected_track().or_else(|| ui.current_track.clone());
    if let Some(t) = tr {
        if !t.artist_id.is_empty() {
            ui.artist_loading = true;
            ui.switch_view(ViewId::ArtistDetail);
            let y = ytm.clone();
            let txc = tx.clone();
            tokio::spawn(async move {
                let res = y.get_artist(&t.artist_id).await.map_err(|e| e.to_string());
                let _ = txc.send(BgMsg::ArtistLoaded(t.artist, res));
            });
        }
    }
}

fn open_current_album(ui: &mut UiAppState, ytm: &YtMusicClient, tx: &mpsc::UnboundedSender<BgMsg>) {
    let tr = ui.selected_track().or_else(|| ui.current_track.clone());
    if let Some(t) = tr {
        if !t.album_id.is_empty() {
            ui.detail_loading = true;
            ui.detail_title = t.album.clone();
            ui.switch_view(ViewId::PlaylistDetail);
            let y = ytm.clone();
            let txc = tx.clone();
            tokio::spawn(async move {
                let res = y.get_album(&t.album_id).await.map_err(|e| e.to_string());
                let _ = txc.send(BgMsg::AlbumLoaded(t.album, res));
            });
        }
    }
}

fn open_song_info(ui: &mut UiAppState, ytm: &YtMusicClient, tx: &mpsc::UnboundedSender<BgMsg>) {
    if let Some(tr) = ui.current_track.clone() {
        ui.modal = ModalMode::SongInfo;
        let y = ytm.clone();
        let txc = tx.clone();
        tokio::spawn(async move {
            let info = y.get_song_info(&tr.id, &tr).await;
            let _ = txc.send(BgMsg::SongInfoLoaded(tr.id, info));
        });
    }
}
