use std::io::{self, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyModifiers,
    MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode, window_size,
};
use image::DynamicImage;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use tokio::sync::mpsc;

use crate::audio_cache::AudioCache;
use crate::equalizer::{EQ_PRESETS, get_eq_preset};
use crate::integrations::{ListenBrainzClient, update_discord_presence};
use crate::models::{Album, Artist, Category, Playlist, SongInfo, Track};
use crate::player::{PlayerEvent, RustPlayer};
use crate::spectrum::ArtworkCache;
use crate::storage::{
    FavouritesStore, HomeBundleCache, RecentHistoryStore, SettingsStore, StatsStore,
};
use crate::stream_resolver::StreamResolver;
use crate::theme::ThemeManager;
use crate::ui::render::draw_ui;
use crate::ui::walzer::{ImageProtocol, encode_kitty_tgp, encode_sixel};
use crate::ui::{ClickAction, FocusPane, ModalMode, UiAppState, ViewId};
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
    SongInfoLoaded(String, SongInfo),
}

pub async fn run_app() -> anyhow::Result<()> {
    let mut settings_store = SettingsStore::load_default();
    let mut fav_store = FavouritesStore::load_default();
    let mut recent_store = RecentHistoryStore::load_default();
    let mut stats_store = StatsStore::load_default();
    let mut theme_mgr = ThemeManager::new(&settings_store.data.theme_mode);

    let http = reqwest::Client::builder()
        .pool_max_idle_per_host(8)
        .tcp_keepalive(Duration::from_secs(30))
        .build()?;
    let audio_cache = AudioCache::new(http.clone());
    let resolver = StreamResolver::new(http.clone(), audio_cache);
    let ytm = YtMusicClient::new(http.clone());
    let artwork_cache = ArtworkCache::new(http.clone());

    let (tx, mut rx) = mpsc::unbounded_channel::<BgMsg>();
    let (tx_player, mut rx_player) = mpsc::unbounded_channel::<PlayerEvent>();
    let player = Arc::new(RustPlayer::new(resolver, http.clone(), tx_player));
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

    let mut ui = UiAppState::new(settings_store.data.clone());
    ui.favourites = fav_store.all();
    ui.home_recent = recent_store.all();
    ui.stats_summary = stats_store.summary("month");

    // Dedicated input thread for zero-latency key/mouse events (spawned after terminal probe)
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

    let mut anim_interval = tokio::time::interval(Duration::from_millis(250));
    let mut last_tick = Instant::now();
    let mut last_theme_poll = Instant::now();
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    let mut needs_redraw = true;
    let mut immediate_redraw = true;
    let mut listen_accum_s = 0.0f64;
    let mut pending_listen_s = 0.0f64;
    let mut sleep_minutes: u64 = 0;
    let mut sleep_deadline: Option<Instant> = None;
    let mut search_seq: u64 = 0;
    let mut should_quit = false;
    let mut last_art_key: Option<(String, Rect)> = None;

    while !should_quit {
        if needs_redraw && (immediate_redraw || last_draw.elapsed() >= Duration::from_millis(40)) {
            terminal.draw(|f| draw_ui(f, &mut ui, &theme_mgr.current_theme))?;
            last_draw = Instant::now();
            needs_redraw = false;
            immediate_redraw = false;

            if ui.image_protocol != ImageProtocol::Halfblock {
                if ui.modal == ModalMode::None {
                    if let (Some(rect), Some(img), Some(tr)) =
                        (ui.art_render_rect, &ui.artwork, &ui.current_track)
                    {
                        let key = (tr.id.clone(), rect);
                        if last_art_key.as_ref() != Some(&key) {
                            let (cell_w, cell_h) = window_size()
                                .ok()
                                .filter(|ws| ws.columns > 0 && ws.rows > 0 && ws.width > 0 && ws.height > 0)
                                .map(|ws| {
                                    (
                                        (ws.width as u32 / ws.columns as u32).max(6),
                                        (ws.height as u32 / ws.rows as u32).max(12),
                                    )
                                })
                                .unwrap_or((10, 20));
                            let sq_px = (rect.width as u32 * cell_w)
                                .min(rect.height as u32 * cell_h)
                                .clamp(64, 420);
                            let payload = match ui.image_protocol {
                                ImageProtocol::Kitty => {
                                    format!(
                                        "\x1b_Ga=d,d=A\x1b\\\x1b[{};{}H{}",
                                        rect.y + 1,
                                        rect.x + 1,
                                        encode_kitty_tgp(img, rect.width, rect.height, sq_px, sq_px)
                                    )
                                }
                                ImageProtocol::Sixel => {
                                    format!(
                                        "\x1b[{};{}H{}",
                                        rect.y + 1,
                                        rect.x + 1,
                                        encode_sixel(img, sq_px, sq_px)
                                    )
                                }
                                ImageProtocol::Halfblock => String::new(),
                            };
                            if !payload.is_empty() {
                                let mut out = io::stdout().lock();
                                let _ = out.write_all(payload.as_bytes());
                                let _ = out.flush();
                            }
                            last_art_key = Some(key);
                        }
                    } else if last_art_key.take().is_some() && ui.image_protocol == ImageProtocol::Kitty {
                        let mut out = io::stdout().lock();
                        let _ = out.write_all(b"\x1b_Ga=d,d=A\x1b\\");
                        let _ = out.flush();
                    }
                } else if last_art_key.take().is_some() && ui.image_protocol == ImageProtocol::Kitty {
                    let mut out = io::stdout().lock();
                    let _ = out.write_all(b"\x1b_Ga=d,d=A\x1b\\");
                    let _ = out.flush();
                }
            }
        }

        tokio::select! {
            _ = anim_interval.tick() => {
                let dt = last_tick.elapsed().as_secs_f64().clamp(0.0, 0.5);
                last_tick = Instant::now();
                let is_loading = ui.home_loading
                    || ui.explore_loading
                    || ui.search_loading
                    || ui.radio_loading
                    || ui.detail_loading
                    || ui.artist_loading
                    || ui.mood_loading;
                if ui.is_playing || is_loading || ui.toast.is_some() {
                    ui.anim.tick(ui.is_playing, ui.is_paused, ui.pos, ui.duration, ui.speed);
                    needs_redraw = true;
                }
                if let Some((_, ts)) = &ui.toast {
                    if ts.elapsed().as_secs_f32() >= 3.0 {
                        ui.toast = None;
                        needs_redraw = true;
                    }
                }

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
                        immediate_redraw = true;
                    } else {
                        ui.sleep_remaining_s = dl.saturating_duration_since(Instant::now()).as_secs();
                    }
                    needs_redraw = true;
                }

                if last_theme_poll.elapsed() >= Duration::from_secs(2) {
                    last_theme_poll = Instant::now();
                    if theme_mgr.poll_omarchy_reload() {
                        if ui.dynamic_tint {
                            theme_mgr.apply_artwork_tint(ui.artwork.as_ref());
                        }
                        needs_redraw = true;
                        immediate_redraw = true;
                    }
                }
            }
            Some(first_msg) = rx.recv() => {
                let mut batch = vec![first_msg];
                while let Ok(m) = rx.try_recv() {
                    batch.push(m);
                }
                for msg in batch {
                    match msg {
                    BgMsg::Input(ev) => {
                        needs_redraw = true;
                        immediate_redraw = true;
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
                    BgMsg::Player(pev) => {
                        needs_redraw = true;
                        match pev {
                        PlayerEvent::Meter {
                            bands,
                            left_db,
                            right_db,
                        } => {
                            if ui.visualizer_on && ui.is_playing && !ui.is_paused {
                                ui.anim.push_bands(bands);
                            } else {
                                ui.anim.latest_bands.clear();
                            }
                            if ui.is_playing && !ui.is_paused {
                                ui.anim.push_levels(left_db, right_db);
                            } else {
                                ui.anim.push_levels(-60.0, -60.0);
                            }
                        }
                        PlayerEvent::TrackChanged(tr_opt, qual) => {
                            immediate_redraw = true;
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
                                ui.song_info = None;

                                if let Some(tr) = &tr_opt {
                                    stats_store.record_play(tr);
                                    recent_store.record(tr);
                                    ui.home_recent = recent_store.all();
                                    lb_client.submit_playing_now(tr);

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
                    }
                    }
                    BgMsg::HomeLoaded(res) => {
                        needs_redraw = true;
                        immediate_redraw = true;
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
                        needs_redraw = true;
                        immediate_redraw = true;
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
                        needs_redraw = true;
                        immediate_redraw = true;
                        ui.mood_loading = false;
                        ui.status_text.clear();
                        ui.mood_title = title;
                        if let Ok(pls) = res {
                            ui.mood_playlists = pls;
                        }
                    }
                    BgMsg::PlaylistLoaded(title, res) => {
                        needs_redraw = true;
                        immediate_redraw = true;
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
                        needs_redraw = true;
                        immediate_redraw = true;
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
                        needs_redraw = true;
                        immediate_redraw = true;
                        ui.artist_loading = false;
                        ui.status_text.clear();
                        if let Ok((ar, songs, albums)) = res {
                            ui.artist_detail = Some(ar);
                            ui.artist_songs = songs;
                            ui.artist_albums = albums;
                        }
                    }
                    BgMsg::SearchLoaded(seq, res) => {
                        needs_redraw = true;
                        immediate_redraw = true;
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
                        needs_redraw = true;
                        immediate_redraw = true;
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
                        needs_redraw = true;
                        immediate_redraw = true;
                        ui.radio_loading = false;
                        ui.status_text.clear();
                        if let Ok(tracks) = res {
                            let filtered: Vec<Track> =
                                tracks.into_iter().filter(|t| t.id != seed.id).collect();
                            ui.radio_seed = Some(seed.clone());
                            ui.radio_tracks = filtered.clone();
                            if autoplay_now {
                                player.play_with_queue(seed, filtered).await;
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
                            needs_redraw = true;
                            immediate_redraw = true;
                        }
                    }
                    BgMsg::SongInfoLoaded(tid, info) => {
                        if ui.current_track.as_ref().map(|t| t.id.as_str()) == Some(tid.as_str()) {
                            ui.song_info = Some(info);
                            needs_redraw = true;
                            immediate_redraw = true;
                        }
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
            ui.focus_pane = FocusPane::CenterMain;
            ui.switch_view(ViewId::Home);
        }
        KeyCode::F(2) => {
            ui.focus_pane = FocusPane::CenterMain;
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
            ui.focus_pane = FocusPane::CenterMain;
            ui.switch_view(ViewId::Search);
        }
        KeyCode::F(4) => {
            ui.focus_pane = FocusPane::CenterMain;
            ui.favourites = fav_store.all();
            ui.switch_view(ViewId::Library);
        }
        KeyCode::F(5) => {
            ui.focus_pane = FocusPane::CenterMain;
            ui.switch_view(ViewId::Queue);
        }
        KeyCode::F(6) => {
            ui.focus_pane = FocusPane::CenterMain;
            ui.switch_view(ViewId::Radio);
        }
        KeyCode::F(7) => {
            ui.focus_pane = FocusPane::CenterMain;
            let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
            ui.stats_summary = stats_store.summary(p);
            ui.switch_view(ViewId::Stats);
        }
        KeyCode::F(8) => {
            ui.focus_pane = FocusPane::CenterMain;
            ui.switch_view(ViewId::Equalizer);
        }
        KeyCode::F(9) => {
            ui.focus_pane = FocusPane::CenterMain;
            ui.switch_view(ViewId::Settings);
        }
        KeyCode::Tab | KeyCode::BackTab => {
            let (cols, _) = crossterm::terminal::size().unwrap_or((120, 36));
            let has_recs = matches!(
                ui.active_view,
                ViewId::Search | ViewId::Home | ViewId::PlaylistDetail | ViewId::Radio | ViewId::Queue
            ) && !ui.recommendation_tracks().is_empty();
            let has_right = cols >= 112;
            let has_left = ui.show_sidebar && cols >= 92;

            let mut order = vec![FocusPane::CenterMain];
            if has_recs {
                order.push(FocusPane::CenterRecs);
            }
            if has_right {
                order.push(FocusPane::RightRail);
            }
            if has_left {
                order.push(FocusPane::LeftRail);
            }
            let idx = order.iter().position(|&p| p == ui.focus_pane).unwrap_or(0);
            let next_idx = if key.code == KeyCode::BackTab {
                (idx + order.len() - 1) % order.len()
            } else {
                (idx + 1) % order.len()
            };
            ui.focus_pane = order[next_idx];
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
            if matches!(ui.active_view, ViewId::PlaylistDetail | ViewId::ArtistDetail | ViewId::MoodDetail) {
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
            match ui.focus_pane {
                FocusPane::CenterRecs => {
                    let len = ui.recommendation_tracks().len();
                    if len > 0 {
                        ui.rec_cursor = (ui.rec_cursor + 1).min(len - 1);
                    }
                }
                FocusPane::LeftRail => {
                    ui.left_cursor = (ui.left_cursor + 1).min(10);
                }
                FocusPane::RightRail => {
                    ui.right_cursor = (ui.right_cursor + 1).min(2);
                }
                FocusPane::CenterMain => {
                    let len = ui.active_list_len();
                    if len > 0 {
                        let cur = ui.current_cursor();
                        ui.set_cursor((cur + 1).min(len - 1));
                    }
                }
            }
        }
        KeyCode::Char('k') | KeyCode::Up => {
            match ui.focus_pane {
                FocusPane::CenterRecs => {
                    ui.rec_cursor = ui.rec_cursor.saturating_sub(1);
                }
                FocusPane::LeftRail => {
                    ui.left_cursor = ui.left_cursor.saturating_sub(1);
                }
                FocusPane::RightRail => {
                    ui.right_cursor = ui.right_cursor.saturating_sub(1);
                }
                FocusPane::CenterMain => {
                    let cur = ui.current_cursor();
                    ui.set_cursor(cur.saturating_sub(1));
                }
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
            ui.focus_pane = FocusPane::CenterMain;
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
            ui.focus_pane = FocusPane::CenterMain;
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
            ui.focus_pane = FocusPane::CenterMain;
            ui.set_subtab(idx);
            if ui.active_view == ViewId::Stats {
                let p = match ui.stats_period { 1 => "today", 2 => "all", _ => "month" };
                ui.stats_summary = stats_store.summary(p);
            }
        }
        ClickAction::TogglePlay => player.toggle_pause().await,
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
        ClickAction::SelectTableRow(idx) => {
            ui.focus_pane = FocusPane::CenterMain;
            ui.set_cursor(idx);
            activate_selected_row(
                ui, player, ytm, tx, settings_store, fav_store, theme_mgr,
            ).await;
        }
        ClickAction::SelectRecRow(idx) => {
            ui.focus_pane = FocusPane::CenterRecs;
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
    fav_store: &mut FavouritesStore,
    theme_mgr: &mut ThemeManager,
) {
    match ui.focus_pane {
        FocusPane::CenterRecs => {
            let recs = ui.recommendation_tracks().to_vec();
            let rcur = ui.rec_cursor;
            if rcur < recs.len() {
                let tr = recs[rcur].clone();
                let rest: Vec<Track> = recs.into_iter().skip(rcur + 1).collect();
                player.play_with_queue(tr, rest).await;
            }
            return;
        }
        FocusPane::RightRail => {
            match ui.right_cursor {
                0 => open_song_info(ui, ytm, tx),
                1 => open_current_artist(ui, ytm, tx),
                _ => open_current_album(ui, ytm, tx),
            }
            return;
        }
        FocusPane::LeftRail => {
            let targets = [
                (ViewId::Search, 0),
                (ViewId::Home, 0),
                (ViewId::Home, 2),
                (ViewId::Explore, 0),
                (ViewId::Explore, 1),
                (ViewId::Explore, 2),
                (ViewId::Radio, 0),
                (ViewId::Library, 0),
                (ViewId::Library, 1),
                (ViewId::Library, 2),
                (ViewId::Stats, 0),
            ];
            let (vid, sub) = targets[ui.left_cursor.min(targets.len() - 1)];
            if vid == ViewId::Explore && !ui.explore_loaded && !ui.explore_loading {
                ui.explore_loading = true;
                let y = ytm.clone();
                let txc = tx.clone();
                tokio::spawn(async move {
                    let _ = txc.send(BgMsg::ExploreLoaded(y.get_explore().await.map_err(|e| e.to_string())));
                });
            } else if vid == ViewId::Library {
                ui.favourites = fav_store.all();
            }
            ui.focus_pane = FocusPane::CenterMain;
            ui.switch_view(vid);
            ui.set_subtab(sub);
            if vid == ViewId::Search {
                ui.search_focused = true;
            }
            return;
        }
        FocusPane::CenterMain => {}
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
        return;
    }

    let tracks = ui.active_tracks().to_vec();
    if !tracks.is_empty() && cur < tracks.len() {
        let tr = tracks[cur].clone();
        let rest: Vec<Track> = tracks.into_iter().skip(cur + 1).collect();
        player.play_with_queue(tr, rest).await;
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
