use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Row, Table, TableState};

use crate::equalizer::{EQ_BANDS_HZ, EQ_PRESETS, get_eq_preset};
use crate::models::{LoopMode, Track, format_seconds};
use crate::theme::{ThemeColors, lerp_rgb, rgb};
use crate::ui::walzer::{ImageProtocol, render_halfblock_art};
use crate::ui::{ClickAction, ClickTarget, FocusPane, ModalMode, UiAppState, ViewId};
use crate::ytmusic::is_spotify_playlist_url;

fn c(rgb_t: (u8, u8, u8)) -> Color {
    rgb(rgb_t.0, rgb_t.1, rgb_t.2)
}

fn push_click(st: &mut UiAppState, rect: Rect, action: ClickAction) {
    if rect.width > 0 && rect.height > 0 {
        st.clicks.push(ClickTarget { rect, action });
    }
}

fn panel_block<'a>(title: impl Into<String>, t: &ThemeColors, active: bool) -> Block<'a> {
    let border_col = if active { c(t.accent) } else { c(t.border) };
    let title_col = if active { c(t.accent) } else { c(t.foreground) };
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_col).bg(c(t.panel)))
        .style(Style::default().bg(c(t.panel)))
        .title(Span::styled(
            format!(" {} ", title.into()),
            Style::default().fg(title_col).bg(c(t.panel)).add_modifier(Modifier::BOLD),
        ))
}

pub fn draw_ui(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors) {
    st.clicks.clear();
    st.art_render_rect = None;
    let area = f.area();
    f.render_widget(Block::default().style(Style::default().bg(c(t.background))), area);

    if area.width < 32 || area.height < 14 {
        return;
    }

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // Framed Top Header + F1..F9 Tabs
            Constraint::Min(10),   // 3-Pane Studio Workspace
            Constraint::Length(5), // Framed Bottom Transport Deck
            Constraint::Length(1), // Function Key Hint Strip
        ])
        .split(area);

    draw_top_frame(f, st, t, root[0]);

    let body = root[1];
    let show_left = st.show_sidebar && body.width >= 92;
    let show_right = body.width >= 112;

    if show_left && show_right {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(31),
                Constraint::Min(44),
                Constraint::Length(34),
            ])
            .split(body);
        draw_left_rail(f, st, t, cols[0]);
        draw_center_pane(f, st, t, cols[1]);
        draw_right_rail(f, st, t, cols[2]);
    } else if show_left {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(27), Constraint::Min(32)])
            .split(body);
        draw_left_rail(f, st, t, cols[0]);
        draw_center_pane(f, st, t, cols[1]);
    } else if show_right {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(40), Constraint::Length(32)])
            .split(body);
        draw_center_pane(f, st, t, cols[0]);
        draw_right_rail(f, st, t, cols[1]);
    } else {
        draw_center_pane(f, st, t, body);
    }

    draw_bottom_transport(f, st, t, root[2]);
    draw_bottom_fn_strip(f, st, t, root[3]);

    // Floating toast notification
    if let Some((msg, ts)) = &st.toast {
        if ts.elapsed().as_secs_f32() < 3.0 && area.width > 24 && area.height > 6 {
            let w = (msg.chars().count() as u16 + 4).min(area.width - 2);
            let rect = Rect::new(area.width - w - 2, 4, w, 1);
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!(" {msg} "),
                    Style::default()
                        .fg(c(t.ink))
                        .bg(c(t.accent))
                        .add_modifier(Modifier::BOLD),
                ))),
                rect,
            );
        }
    }

    match st.modal {
        ModalMode::Help => draw_help_modal(f, st, t, area),
        ModalMode::SongInfo => draw_song_info_modal(f, st, t, area),
        ModalMode::None => {}
    }
}

// ── Top Framed Header + F1..F9 Tab Bar ───────────────────────────────────────

fn draw_top_frame(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let blk = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(c(t.border)).bg(bg_c))
        .style(Style::default().bg(bg_c));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    if inner.height < 2 || inner.width < 20 {
        return;
    }

    let r0 = Rect::new(inner.x, inner.y, inner.width, 1);
    let r1 = Rect::new(inner.x, inner.y + 1, inner.width, 1);

    // Row 0: Wordmark + Engine Status + Telemetry Pills
    let mut left_spans = vec![
        Span::styled(
            format!(" AME v{}", env!("CARGO_PKG_VERSION")),
            Style::default()
                .fg(c(t.foreground))
                .bg(bg_c)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" [Engine: ", Style::default().fg(c(t.subtext)).bg(bg_c)),
        Span::styled(
            if st.is_buffering {
                "BUFFER"
            } else if st.is_playing {
                "RUST-PCM"
            } else {
                "ONLINE"
            },
            Style::default()
                .fg(c(if st.is_buffering { t.warning } else { t.success }))
                .bg(bg_c)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("]", Style::default().fg(c(t.subtext)).bg(bg_c)),
    ];
    if !st.status_text.is_empty() && r0.width > 90 {
        let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let sp = frames[st.anim.loader_frame % frames.len()];
        let clipped: String = st.status_text.chars().take(20).collect();
        left_spans.push(Span::styled(
            format!("  {sp} {clipped}"),
            Style::default().fg(c(t.accent)).bg(bg_c),
        ));
    }

    let ctx_pill = if !st.search_query.is_empty() && st.active_view == ViewId::Search {
        format!("[Search: '{}']", st.search_query.chars().take(16).collect::<String>())
    } else {
        format!("[View: {}]", view_label(st.active_view))
    };
    let loop_lbl = match st.loop_mode {
        LoopMode::Off => "OFF",
        LoopMode::LoopOne => "TRACK",
        LoopMode::StopAfterOne => "ONCE",
    };
    let mut right_items = vec![
        (ctx_pill, c(t.foreground), None),
        (format!("[Vol: {}%]", st.volume), c(t.foreground), Some(ClickAction::SetVolume)),
        (format!("[XF: {}s]", st.crossfade_seconds), c(if st.crossfade_seconds > 0 { t.accent } else { t.subtext }), Some(ClickAction::CycleCrossfade)),
        (format!("[Repeat: {loop_lbl}]"), c(if st.loop_mode != LoopMode::Off { t.success } else { t.subtext }), Some(ClickAction::CycleLoop)),
        (format!("[{}]", t.name), c(t.success), None),
    ];
    if st.sleep_remaining_s > 0 {
        let m = st.sleep_remaining_s / 60;
        let s = st.sleep_remaining_s % 60;
        right_items.insert(0, (format!("[☾ {m:02}:{s:02}]"), c(t.warning), None));
    }

    let left_len: usize = left_spans.iter().map(|s| s.content.chars().count()).sum();
    let total_w = r0.width as usize;

    // Trim optional items if terminal is narrow so key telemetry never disappears
    while right_items.len() > 2 {
        let rlen: usize = right_items
            .iter()
            .enumerate()
            .map(|(i, (txt, _, _))| txt.chars().count() + if i > 0 { 4 } else { 0 })
            .sum();
        if left_len + rlen + 3 <= total_w {
            break;
        }
        right_items.remove(0);
    }

    let right_len: usize = right_items
        .iter()
        .enumerate()
        .map(|(i, (txt, _, _))| txt.chars().count() + if i > 0 { 4 } else { 0 })
        .sum();
    let mut cur_x = r0.x + left_len as u16;
    if left_len + right_len + 2 <= total_w {
        let gap = total_w - left_len - right_len - 1;
        let rule_len = gap.saturating_sub(1);
        left_spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        if rule_len > 0 {
            left_spans.push(Span::styled(
                "─".repeat(rule_len),
                Style::default().fg(c(t.border)).bg(bg_c),
            ));
        }
        left_spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        cur_x += 2 + rule_len as u16;
        for (idx, (txt, col, act_opt)) in right_items.into_iter().enumerate() {
            if idx > 0 {
                left_spans.push(Span::styled(" ── ", Style::default().fg(c(t.border)).bg(bg_c)));
                cur_x += 4;
            }
            let w = txt.chars().count() as u16;
            left_spans.push(Span::styled(
                txt,
                Style::default().fg(col).bg(bg_c).add_modifier(Modifier::BOLD),
            ));
            if let Some(act) = act_opt {
                push_click(st, Rect::new(cur_x, r0.y, w, 1), act);
            }
            cur_x += w;
        }
    }
    f.render_widget(Paragraph::new(Line::from(left_spans)), r0);

    // Row 1: Compact [F1]..[F9] tabs with clean inverted highlight pill
    let mut tab_spans = vec![Span::styled(" ", Style::default().bg(bg_c))];
    let mut tx = r1.x + 1;
    for (i, &(fkey, label, view_id)) in ViewId::TOP_TABS.iter().enumerate() {
        let active = st.active_view == view_id
            || (view_id == ViewId::Explore
                && matches!(st.active_view, ViewId::MoodDetail | ViewId::Radio | ViewId::PlaylistDetail | ViewId::ArtistDetail))
            || (view_id == ViewId::Library && st.active_view == ViewId::Stats);
        let txt = format!(" [{fkey}] {label} ");
        let w = txt.chars().count() as u16;
        if tx + w > r1.x + r1.width {
            break;
        }
        if i > 0 {
            tab_spans.push(Span::styled(" ", Style::default().bg(bg_c)));
            tx += 1;
        }
        tab_spans.push(Span::styled(
            txt,
            if active {
                Style::default()
                    .fg(c(t.ink))
                    .bg(c(t.accent))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(c(t.subtext)).bg(c(t.chip))
            },
        ));
        push_click(st, Rect::new(tx, r1.y, w, 1), ClickAction::SwitchView(view_id));
        tx += w;
    }
    f.render_widget(Paragraph::new(Line::from(tab_spans)), r1);
}

// ── Left Sidebar Panel (Search & Discover + Your Library + Engine Info) ──────

fn draw_left_rail(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let rail_focused = st.focus_pane == FocusPane::LeftRail;
    let blk = panel_block("Search & Discover", t, rail_focused);
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    if inner.height < 8 || inner.width < 16 {
        return;
    }

    let w = inner.width as usize;
    let mut y = inner.y;
    let mut item_idx = 0usize;

    let discover_items: Vec<(&str, &str, ViewId, usize, bool)> = vec![
        ("🔍", "Search (/ to focus)", ViewId::Search, 0, st.active_view == ViewId::Search),
        ("✨", "Home · For You", ViewId::Home, 0, st.active_view == ViewId::Home && st.home_tab == 0),
        ("🔥", "Quick Picks", ViewId::Home, 2, st.active_view == ViewId::Home && st.home_tab == 2),
        ("💿", "New Releases", ViewId::Explore, 0, st.active_view == ViewId::Explore && st.explore_tab == 0),
        ("📈", "Trending Charts", ViewId::Explore, 1, st.active_view == ViewId::Explore && st.explore_tab == 1),
        ("🎚", "Moods & Genres", ViewId::Explore, 2, st.active_view == ViewId::Explore && st.explore_tab == 2),
        ("🌐", "Song Radio", ViewId::Radio, 0, st.active_view == ViewId::Radio),
    ];

    for (icon, lbl, vid, subtab, active) in discover_items {
        if y >= inner.y + inner.height {
            break;
        }
        let is_sel = rail_focused && st.left_cursor == item_idx;
        let row_bg = if is_sel { c(t.accent) } else { bg_c };
        let tag = if active { " [Active]" } else { "" };
        let max_l = w.saturating_sub(3 + tag.len());
        let clipped: String = lbl.chars().take(max_l).collect();
        let pad_r = w.saturating_sub(3 + clipped.chars().count() + tag.len());
        let line = Line::from(vec![
            Span::styled(
                format!(" {icon} "),
                Style::default().fg(if is_sel { c(t.ink) } else { c(if active { t.accent } else { t.primary }) }).bg(row_bg),
            ),
            Span::styled(
                clipped,
                Style::default()
                    .fg(if is_sel { c(t.ink) } else { c(if active { t.foreground } else { t.subtext }) })
                    .bg(row_bg)
                    .add_modifier(if active || is_sel { Modifier::BOLD } else { Modifier::empty() }),
            ),
            Span::styled(
                tag,
                Style::default()
                    .fg(if is_sel { c(t.ink) } else { c(t.accent) })
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ".repeat(pad_r), Style::default().bg(row_bg)),
        ]);
        f.render_widget(Paragraph::new(line), Rect::new(inner.x, y, inner.width, 1));
        push_click(st, Rect::new(inner.x, y, inner.width, 1), ClickAction::SwitchViewTab(vid, subtab));
        y += 1;
        item_idx += 1;
    }

    if y + 2 < inner.y + inner.height {
        y += 1;
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "─".repeat(w),
                Style::default().fg(c(t.border)).bg(bg_c),
            ))),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y += 1;
    }

    // Your Library section
    if y < inner.y + inner.height {
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" ◉ ", Style::default().fg(c(t.accent)).bg(bg_c)),
                Span::styled("Your Library", Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD)),
            ])),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y += 1;
    }

    let lib_items: Vec<(&str, String, Color, ViewId, usize, bool)> = vec![
        (
            "♥",
            format!("Liked Songs ({})", st.favourites.len()),
            c(t.success),
            ViewId::Library,
            0,
            st.active_view == ViewId::Library && st.library_tab == 0,
        ),
        (
            "📁",
            format!("Recently Played ({})", st.home_recent.len()),
            c(t.accent),
            ViewId::Library,
            1,
            st.active_view == ViewId::Library && st.library_tab == 1,
        ),
        (
            "💿",
            format!("Top Artists ({})", st.stats_summary.top_artists.len()),
            c(t.primary),
            ViewId::Library,
            2,
            st.active_view == ViewId::Library && st.library_tab == 2,
        ),
        (
            "📊",
            format!("Replay Stats ({} plays)", st.stats_summary.total_plays),
            c(t.subtext),
            ViewId::Stats,
            0,
            st.active_view == ViewId::Stats,
        ),
    ];

    for (icon, lbl, ic_col, vid, subtab, active) in lib_items {
        if y >= inner.y + inner.height {
            break;
        }
        let is_sel = rail_focused && st.left_cursor == item_idx;
        let row_bg = if is_sel { c(t.accent) } else { bg_c };
        let clipped: String = lbl.chars().take(w.saturating_sub(4)).collect();
        let pad_r = w.saturating_sub(3 + clipped.chars().count());
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(format!(" {icon} "), Style::default().fg(if is_sel { c(t.ink) } else { ic_col }).bg(row_bg)),
                Span::styled(
                    clipped,
                    Style::default()
                        .fg(if is_sel { c(t.ink) } else { c(if active { t.accent } else { t.subtext }) })
                        .bg(row_bg)
                        .add_modifier(if active || is_sel { Modifier::BOLD } else { Modifier::empty() }),
                ),
                Span::styled(" ".repeat(pad_r), Style::default().bg(row_bg)),
            ])),
            Rect::new(inner.x, y, inner.width, 1),
        );
        push_click(st, Rect::new(inner.x, y, inner.width, 1), ClickAction::SwitchViewTab(vid, subtab));
        y += 1;
        item_idx += 1;
    }

    // Engine Status Telemetry pinned at bottom of Left Rail
    let eng_rows = 6u16;
    if inner.y + inner.height >= y + eng_rows + 1 {
        let ey = inner.y + inner.height - eng_rows;
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "─".repeat(w),
                Style::default().fg(c(t.border)).bg(bg_c),
            ))),
            Rect::new(inner.x, ey, inner.width, 1),
        );
        let (codec, src_mode) = if let Some(s) = &st.current_stream {
            let tag = if s.cached_path.is_some() || s.client_id == "CACHE" {
                "Cached"
            } else {
                "Stream"
            };
            let kbps = if s.kbps > 0 { format!("{} kbps ", s.kbps) } else { String::new() };
            (format!("{kbps}{}", s.codec.to_ascii_uppercase()), tag)
        } else {
            ("Opus/AAC PCM".to_string(), "Ready")
        };
        let status_txt = if st.is_buffering {
            ("Buffering...", t.warning)
        } else if st.is_playing && !st.is_paused {
            ("Connected (Playing)", t.success)
        } else if st.is_paused {
            ("Connected (Paused)", t.warning)
        } else {
            ("Connected (Online)", t.success)
        };
        let eq_lbl = get_eq_preset(&st.eq_preset).label;
        let eng_lines = vec![
            Line::from(Span::styled(
                " [ ENGINE: rust-dsp ]",
                Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                format!(" Core: cpal + symphonia"),
                Style::default().fg(c(t.subtext)).bg(bg_c),
            )),
            Line::from(Span::styled(
                format!(" Format: {codec}"),
                Style::default().fg(c(t.subtext)).bg(bg_c),
            )),
            Line::from(Span::styled(
                format!(" DSP: {eq_lbl} · {:.2}× · {src_mode}", st.speed),
                Style::default().fg(c(t.subtext)).bg(bg_c),
            )),
            Line::from(vec![
                Span::styled(" Status: ", Style::default().fg(c(t.subtext)).bg(bg_c)),
                Span::styled(status_txt.0, Style::default().fg(c(status_txt.1)).bg(bg_c).add_modifier(Modifier::BOLD)),
            ]),
        ];
        f.render_widget(
            Paragraph::new(eng_lines),
            Rect::new(inner.x, ey + 1, inner.width, eng_rows - 1),
        );
    }
}

// ── Center Main Workspace ────────────────────────────────────────────────────

fn draw_center_pane(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let pane_title = match st.active_view {
        ViewId::Home => "Home · Picks & Mixes".to_string(),
        ViewId::Explore => "Explore · Releases & Moods".to_string(),
        ViewId::MoodDetail => format!("Mood: {}", st.mood_title),
        ViewId::Radio => "Song Radio".to_string(),
        ViewId::PlaylistDetail => st.detail_title.clone(),
        ViewId::ArtistDetail => st
            .artist_detail
            .as_ref()
            .map(|a| format!("Artist: {}", a.name))
            .unwrap_or_else(|| "Artist".to_string()),
        ViewId::Search => {
            if st.search_query.is_empty() {
                "Search & Explore".to_string()
            } else {
                format!("Search & Explore: '{}'", st.search_query)
            }
        }
        ViewId::Library => "Your Library".to_string(),
        ViewId::Queue => "Playback Queue".to_string(),
        ViewId::Equalizer => "Equalizer · 7-Band Parametric DSP".to_string(),
        ViewId::Stats => "Replay Stats & Listening Telemetry".to_string(),
        ViewId::Settings => "Settings · Console Control Bay".to_string(),
    };

    let center_focused = matches!(st.focus_pane, FocusPane::CenterMain | FocusPane::CenterRecs);
    let blk = panel_block(pane_title, t, center_focused);
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    if inner.height < 4 || inner.width < 20 {
        return;
    }

    if st.active_view == ViewId::Equalizer {
        draw_equalizer_view(f, st, t, inner);
        return;
    }

    // Search bar or subtab header strip inside Center Pane
    let top_h = match st.active_view {
        ViewId::Search => 3u16,
        ViewId::Stats => 4u16,
        _ => 2u16,
    }
    .min(inner.height.saturating_sub(2));

    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(top_h), Constraint::Min(3)])
        .split(inner);

    draw_center_header(f, st, t, split[0]);

    let body = split[1];
    let loading = match st.active_view {
        ViewId::Home => st.home_loading && st.active_tracks().is_empty() && st.home_playlists.is_empty(),
        ViewId::Explore => st.explore_loading,
        ViewId::MoodDetail => st.mood_loading,
        ViewId::Radio => st.radio_loading,
        ViewId::PlaylistDetail => st.detail_loading,
        ViewId::ArtistDetail => st.artist_loading,
        ViewId::Search => st.search_loading,
        _ => false,
    };

    if loading {
        draw_loader(f, st, t, body);
        return;
    }

    if st.active_view == ViewId::Stats && body.width >= 66 && !st.stats_summary.top_artists.is_empty() {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(60), Constraint::Length(1), Constraint::Min(24)])
            .split(body);
        draw_primary_table(f, st, t, cols[0]);
        draw_top_artists_card(f, st, t, cols[2]);
        return;
    }

    // Split Center Workspace (Primary Results Table + Lower EXPLORE RECOMMENDATIONS Table)
    let show_recs_split = matches!(
        st.active_view,
        ViewId::Search | ViewId::Home | ViewId::PlaylistDetail | ViewId::Radio | ViewId::Queue
    ) && body.height >= 16
        && !st.recommendation_tracks().is_empty();

    if show_recs_split {
        let panes = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Min(7)])
            .split(body);
        draw_primary_table(f, st, t, panes[0]);
        draw_recommendations_split(f, st, t, panes[1]);
    } else {
        draw_primary_table(f, st, t, body);
    }
}

fn draw_center_header(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    if st.active_view == ViewId::Search && area.height >= 2 {
        let srow = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1);
        let is_sp = is_spotify_playlist_url(&st.search_query);
        let res_count = match st.search_tab {
            0 => st.search_songs.len(),
            1 => st.search_albums.len(),
            2 => st.search_artists.len(),
            _ => st.search_playlists.len(),
        };
        let prompt = if st.search_query.is_empty() && !st.search_focused {
            "type / to search songs, albums, artists, or paste Spotify URL".to_string()
        } else {
            st.search_query.clone()
        };
        let q_w = srow.width.saturating_sub(28) as usize;
        let shown: String = prompt.chars().take(q_w).collect();
        let pad_q = q_w.saturating_sub(shown.chars().count() + usize::from(st.search_focused));
        let line = Line::from(vec![
            Span::styled(" 🔍 Search: ", Style::default().fg(c(t.primary)).bg(bg_c).add_modifier(Modifier::BOLD)),
            Span::styled("[ ", Style::default().fg(c(t.border)).bg(bg_c)),
            Span::styled(
                shown,
                Style::default().fg(c(if st.search_query.is_empty() && !st.search_focused {
                    t.muted
                } else if is_sp {
                    t.success
                } else {
                    t.foreground
                })).bg(bg_c),
            ),
            if st.search_focused {
                Span::styled("█", Style::default().fg(c(t.accent)).bg(bg_c))
            } else {
                Span::styled("", Style::default().bg(bg_c))
            },
            Span::styled(" ".repeat(pad_q), Style::default().bg(bg_c)),
            Span::styled(" ] ", Style::default().fg(c(t.border)).bg(bg_c)),
            Span::styled(format!("({res_count} results)"), Style::default().fg(c(t.subtext)).bg(bg_c)),
        ]);
        f.render_widget(Paragraph::new(line), srow);
        push_click(st, srow, ClickAction::FocusSearch);

        // Search category filter subtabs on row 1
        let tab_y = area.y + 1;
        let tabs = ["Tracks", "Albums", "Artists", "Playlists"];
        draw_subtab_row(f, st, t, Rect::new(area.x + 1, tab_y, area.width.saturating_sub(2), 1), &tabs);

        if area.height >= 3 {
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    "─".repeat(area.width.saturating_sub(2) as usize),
                    Style::default().fg(c(t.border)).bg(bg_c),
                ))),
                Rect::new(area.x + 1, area.y + 2, area.width.saturating_sub(2), 1),
            );
        }
        return;
    }

    if st.active_view == ViewId::Stats && area.height >= 3 {
        draw_subtab_row(
            f,
            st,
            t,
            Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1),
            &["This Month", "Today", "All Time"],
        );
        let hrs = st.stats_summary.total_seconds / 3600.0;
        let mins = (st.stats_summary.total_seconds % 3600.0) / 60.0;
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!(" {} ", st.stats_summary.period.to_ascii_uppercase()),
                    Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  {} plays  ·  {:.0}h {:.0}m  ·  {} tracks  ·  {} artists",
                        st.stats_summary.total_plays,
                        hrs.floor(),
                        mins,
                        st.stats_summary.unique_tracks,
                        st.stats_summary.unique_artists),
                    Style::default().fg(c(t.foreground)).bg(bg_c),
                ),
            ])),
            Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), 1),
        );
        let peak_h = st.stats_summary.hourly_seconds.iter().copied().fold(1.0f64, f64::max);
        let glyphs = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        let mut hspans = vec![Span::styled(" 24H ", Style::default().fg(c(t.muted)).bg(bg_c))];
        for (hr, &sec) in st.stats_summary.hourly_seconds.iter().enumerate() {
            let r = (sec / peak_h) as f32;
            let gi = ((r * 7.0).round() as usize).min(7);
            let col = if sec <= 0.1 { t.border } else { lerp_rgb(t.success, t.accent, r) };
            hspans.push(Span::styled(format!("{}", glyphs[gi]), Style::default().fg(c(col)).bg(bg_c)));
            if hr < 23 {
                hspans.push(Span::styled(if hr % 6 == 5 { "│" } else { " " }, Style::default().fg(c(t.chip)).bg(bg_c)));
            }
        }
        f.render_widget(
            Paragraph::new(Line::from(hspans)),
            Rect::new(area.x + 1, area.y + 2, area.width.saturating_sub(2), 1),
        );
        return;
    }

    // Standard subtab + divider header
    let tabs: Vec<&str> = match st.active_view {
        ViewId::Home => vec!["For You", "Recent", "Quick Picks", "Charts & Mixes"],
        ViewId::Explore => vec!["New Releases", "Trending", "Moods & Genres"],
        ViewId::ArtistDetail => vec!["Top Songs", "Albums & Singles"],
        ViewId::Library => vec!["Liked Songs", "Recently Played", "Top Artists"],
        _ => vec![],
    };
    if !tabs.is_empty() {
        draw_subtab_row(f, st, t, Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1), &tabs);
    } else {
        let info = match st.active_view {
            ViewId::Queue => format!(" {} queued tracks · J/K reorder · S shuffle · c clear", st.queue.len()),
            ViewId::Radio => st.radio_seed.as_ref().map(|s| format!(" Radio seeded from: {} — {}", s.title, s.artist)).unwrap_or_else(|| " Spin endless radio from any track with [R]".into()),
            ViewId::Settings => " Control Bay · enter toggle/cycle · F8 Full EQ Console".into(),
            _ => format!(" {} items", st.active_list_len()),
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(info, Style::default().fg(c(t.subtext)).bg(bg_c)))),
            Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1),
        );
    }

    if area.height >= 2 {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "─".repeat(area.width.saturating_sub(2) as usize),
                Style::default().fg(c(t.border)).bg(bg_c),
            ))),
            Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), 1),
        );
    }
}

fn draw_subtab_row(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect, tabs: &[&str]) {
    let bg_c = c(t.panel);
    let act = st.active_subtab();
    let mut spans = Vec::new();
    let mut tx = area.x;
    for (ti, lbl) in tabs.iter().enumerate() {
        let is_act = ti == act;
        let pill = format!(" {lbl} ");
        let w = pill.chars().count() as u16;
        if tx + w > area.x + area.width {
            break;
        }
        spans.push(Span::styled(
            pill,
            if is_act {
                Style::default()
                    .fg(c(t.ink))
                    .bg(c(t.accent))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(c(t.subtext)).bg(c(t.chip))
            },
        ));
        push_click(st, Rect::new(tx, area.y, w, 1), ClickAction::SubTab(ti));
        spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        tx += w + 1;
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn gauge_bar(pct: u8, width: usize) -> String {
    let filled = ((pct as f32 / 100.0) * width as f32).round() as usize;
    let filled = filled.min(width);
    format!("[{}{}]", "█".repeat(filled), "░".repeat(width - filled))
}

fn track_popularity_pct(i: usize, len: usize, title: &str) -> u8 {
    let hash_nudge = (title.len() % 5) as i32 - 2;
    let base = 99 - ((i as f32 / len.max(1) as f32) * 26.0) as i32;
    (base + hash_nudge).clamp(62, 99) as u8
}

fn draw_primary_table(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    if area.height < 3 || area.width < 20 {
        return;
    }
    let section_title = match st.active_view {
        ViewId::Search => match st.search_tab {
            0 => "SEARCH RESULTS: Tracks",
            1 => "SEARCH RESULTS: Albums",
            2 => "SEARCH RESULTS: Artists",
            _ => "SEARCH RESULTS: Playlists",
        },
        ViewId::Home => match st.home_tab {
            0 => "FOR YOU: Recommended Tracks",
            1 => "RECENTLY PLAYED",
            2 => "QUICK PICKS",
            _ => "CHARTS & MIXES",
        },
        ViewId::Explore => match st.explore_tab {
            0 => "NEW RELEASES",
            1 => "TRENDING SINGLES",
            _ => "MOODS & GENRES",
        },
        ViewId::Library => match st.library_tab {
            0 => "LIKED SONGS",
            1 => "RECENT HISTORY",
            _ => "TOP ARTISTS",
        },
        ViewId::Queue => "UP NEXT IN QUEUE",
        ViewId::Radio => "SONG RADIO STATION",
        ViewId::PlaylistDetail | ViewId::MoodDetail => "COLLECTION TRACKS",
        ViewId::ArtistDetail => if st.artist_tab == 0 { "TOP SONGS" } else { "DISCOGRAPHY" },
        ViewId::Stats => "TOP PLAYED TRACKS",
        ViewId::Settings => "SYSTEM & DSP CONTROLS",
        _ => "ITEMS",
    };

    let focus_active = st.focus_pane == FocusPane::CenterMain;
    let hdr_box = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!("[ {section_title} ]"),
                Style::default()
                    .fg(c(if focus_active { t.foreground } else { t.muted }))
                    .bg(bg_c)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if matches!(st.active_view, ViewId::Search | ViewId::Home | ViewId::Queue) {
                    "  ·  Tab switches pane"
                } else {
                    ""
                },
                Style::default().fg(c(t.muted)).bg(bg_c),
            ),
        ])),
        hdr_box,
    );

    let tbl_area = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), area.height.saturating_sub(1));
    let cursor = st.current_cursor();
    let cur_id = st.current_track.as_ref().map(|tr| tr.id.as_str()).unwrap_or("");
    let tracks = st.active_tracks();

    let mut headers: Vec<&str> = vec!["#", "Status", "Title", "Artist", "Album", "Dur", "Match", "Popularity"];
    let mut widths: Vec<Constraint> = vec![
        Constraint::Length(3),
        Constraint::Length(6),
        Constraint::Percentage(28),
        Constraint::Percentage(18),
        Constraint::Percentage(22),
        Constraint::Length(6),
        Constraint::Length(5),
        Constraint::Length(11),
    ];
    let mut rows: Vec<Row> = Vec::new();

    if !tracks.is_empty()
        || matches!(st.active_view, ViewId::Queue | ViewId::Radio | ViewId::PlaylistDetail)
        || (st.active_view == ViewId::Home && st.home_tab != 3)
        || (st.active_view == ViewId::Library && st.library_tab != 2)
        || (st.active_view == ViewId::Explore && st.explore_tab == 1)
        || (st.active_view == ViewId::Search && st.search_tab == 0)
        || (st.active_view == ViewId::ArtistDetail && st.artist_tab == 0)
    {
        let total = tracks.len();
        for (i, tr) in tracks.iter().enumerate() {
            let is_cur = !cur_id.is_empty() && tr.id == cur_id;
            let is_fav = st.favourites.iter().any(|f| f.id == tr.id);
            let is_sel = focus_active && i == cursor.min(total.saturating_sub(1));
            let pop = track_popularity_pct(i, total, &tr.title);
            let status_txt = match (is_cur, is_fav) {
                (true, true) => "▶▶♥",
                (true, false) => "▶▶ ",
                (false, true) => " ♥ ",
                (false, false) => "   ",
            };
            let status_style = if is_sel {
                Style::default().fg(c(t.ink))
            } else if is_cur {
                Style::default().fg(c(t.success)).add_modifier(Modifier::BOLD)
            } else if is_fav {
                Style::default().fg(c(t.secondary))
            } else {
                Style::default().fg(c(t.muted))
            };
            let bar_style = if is_sel {
                Style::default().fg(c(t.ink))
            } else {
                Style::default().fg(c(t.secondary))
            };
            let album_s = if tr.album.is_empty() { "Single / Mix" } else { tr.album.as_str() };
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(Span::styled(status_txt, status_style)),
                Line::from(tr.title.clone()),
                Line::from(tr.artist.clone()),
                Line::from(album_s.to_string()),
                Line::from(tr.display_duration()),
                Line::from(format!("{pop}%")),
                Line::from(Span::styled(gauge_bar(pop, 8), bar_style)),
            ]));
        }
    } else if (st.active_view == ViewId::Home && st.home_tab == 3)
        || st.active_view == ViewId::MoodDetail
        || (st.active_view == ViewId::Search && st.search_tab == 3)
    {
        headers = vec!["#", "Status", "Playlist", "Curator", "Type"];
        widths = vec![
            Constraint::Length(3),
            Constraint::Length(6),
            Constraint::Percentage(52),
            Constraint::Percentage(30),
            Constraint::Length(10),
        ];
        let list = match st.active_view {
            ViewId::Home => &st.home_playlists,
            ViewId::MoodDetail => &st.mood_playlists,
            _ => &st.search_playlists,
        };
        for (i, pl) in list.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(" 📁 "),
                Line::from(pl.title.clone()),
                Line::from(pl.author.clone()),
                Line::from("Playlist"),
            ]));
        }
    } else if (st.active_view == ViewId::Explore && st.explore_tab == 0)
        || (st.active_view == ViewId::Search && st.search_tab == 1)
        || (st.active_view == ViewId::ArtistDetail && st.artist_tab == 1)
    {
        headers = vec!["#", "Type", "Album", "Artist", "Year"];
        widths = vec![
            Constraint::Length(3),
            Constraint::Length(6),
            Constraint::Percentage(52),
            Constraint::Percentage(30),
            Constraint::Length(8),
        ];
        let list = match st.active_view {
            ViewId::Explore => &st.explore_albums,
            ViewId::ArtistDetail => &st.artist_albums,
            _ => &st.search_albums,
        };
        for (i, al) in list.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(" 💿 "),
                Line::from(al.title.clone()),
                Line::from(al.artist.clone()),
                Line::from(if al.year.is_empty() { "—".into() } else { al.year.clone() }),
            ]));
        }
    } else if st.active_view == ViewId::Explore && st.explore_tab == 2 {
        headers = vec!["#", "Type", "Mood / Genre", "Station"];
        widths = vec![
            Constraint::Length(3),
            Constraint::Length(6),
            Constraint::Percentage(62),
            Constraint::Percentage(26),
        ];
        for (i, m) in st.explore_moods.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(" 🎚 "),
                Line::from(m.title.clone()),
                Line::from(m.category_type.clone()),
            ]));
        }
    } else if st.active_view == ViewId::Search && st.search_tab == 2 {
        headers = vec!["#", "Type", "Artist", "Role"];
        widths = vec![
            Constraint::Length(3),
            Constraint::Length(6),
            Constraint::Percentage(64),
            Constraint::Percentage(24),
        ];
        for (i, ar) in st.search_artists.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(" 🎙 "),
                Line::from(ar.name.clone()),
                Line::from("Artist"),
            ]));
        }
    } else if st.active_view == ViewId::Library && st.library_tab == 2 {
        headers = vec!["#", "Artist", "Plays", "Time"];
        widths = vec![
            Constraint::Length(3),
            Constraint::Percentage(60),
            Constraint::Length(10),
            Constraint::Length(12),
        ];
        for (i, ar) in st.stats_summary.top_artists.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(ar.name.clone()),
                Line::from(format!("{}×", ar.play_count)),
                Line::from(format!("{:.0}m", ar.listen_seconds / 60.0)),
            ]));
        }
    } else if st.active_view == ViewId::Stats {
        headers = vec!["#", "Track", "Artist", "Plays", "Listened"];
        widths = vec![
            Constraint::Length(3),
            Constraint::Percentage(42),
            Constraint::Percentage(28),
            Constraint::Length(8),
            Constraint::Length(10),
        ];
        for (i, ts) in st.stats_summary.top_tracks.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(ts.track.title.clone()),
                Line::from(ts.track.artist.clone()),
                Line::from(format!("{}×", ts.play_count)),
                Line::from(format!("{:.0}m", ts.listen_seconds / 60.0)),
            ]));
        }
    } else if st.active_view == ViewId::Settings {
        headers = vec!["#", "Control", "State", "Shortcut / Detail"];
        widths = vec![
            Constraint::Length(3),
            Constraint::Percentage(38),
            Constraint::Length(16),
            Constraint::Percentage(38),
        ];
        let s = &st.settings;
        let items = [
            ("Autoplay related tracks", if s.autoplay { "ON" } else { "OFF" }, "Radio auto-queues when dry"),
            ("Crossfade duration", if st.crossfade_seconds > 0 { "ACTIVE" } else { "GAPLESS" }, "[x] cycle 0 / 3 / 6s"),
            ("Loudness normalization", if st.loudness_norm { "ON" } else { "OFF" }, "[N] target replay gain"),
            ("Playback speed", "ADJUST", "[C] cycle 0.75× .. 2.0×"),
            ("Equalizer preset", get_eq_preset(&st.eq_preset).label, "[E] / [F8] 7-band RBJ EQ"),
            ("Skip silence", if st.skip_silence { "ON" } else { "OFF" }, "[M] -42dBFS RMS detector"),
            ("Nerd stats (codec/cache)", if st.show_nerd_stats { "ON" } else { "OFF" }, "Audio telemetry in status"),
            ("Dynamic album accent tint", if st.dynamic_tint { "ON" } else { "OFF" }, "[D] cover-art palette tint"),
            ("Navigation sidebar", if st.show_sidebar { "ON" } else { "OFF" }, "[b] toggle left rail"),
            ("Spectrum visualizer", if st.visualizer_on { "ON" } else { "OFF" }, "[v] live realfft spectrum"),
            ("Visual theme", match s.theme_mode.as_str() { "omarchy" => "OMARCHY", "walzer" => "WALZER", "oxide" => "OXIDE 26", _ => "BEATLINE" }, "[T] cycle theme"),
            ("Discord rich presence", if s.discord_rpc { "ON" } else { "OFF" }, "Local Unix IPC presence"),
            ("MPRIS2 desktop bridge", if s.mpris_enabled { "ON" } else { "OFF" }, "Media keys / Waybar"),
            ("ListenBrainz scrobbling", if s.scrobble_enabled { "ON" } else { "OFF" }, "Scrobble after 50%"),
        ];
        for (i, (lbl, val, note)) in items.iter().enumerate() {
            let vcol = if *val == "ON" || *val == "ACTIVE" {
                t.success
            } else if *val == "OFF" {
                t.muted
            } else {
                t.accent
            };
            rows.push(Row::new(vec![
                Line::from(format!("{:02}", i + 1)),
                Line::from(*lbl),
                Line::from(Span::styled(val.to_string(), Style::default().fg(c(vcol)).add_modifier(Modifier::BOLD))),
                Line::from(*note),
            ]));
        }
    }

    if rows.is_empty() {
        let empty_msg = match st.active_view {
            ViewId::Search => "Press / to search songs, albums, artists, or paste a Spotify URL",
            ViewId::Queue => "Queue is empty — press a or i on any track to queue next",
            ViewId::Radio => "Press R on any track to spin endless radio",
            _ => "No items yet — press u to refresh or / to search",
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(empty_msg, Style::default().fg(c(t.muted)))))
                .centered(),
            tbl_area,
        );
        return;
    }

    let total_rows = rows.len();
    let sel = cursor.min(total_rows.saturating_sub(1));
    let header_cells: Vec<Span> = headers
        .into_iter()
        .map(|h| Span::styled(h, Style::default().fg(c(t.subtext)).add_modifier(Modifier::BOLD)))
        .collect();
    let header_row = Row::new(header_cells).height(1);

    let highlight = if focus_active {
        Style::default()
            .bg(c(t.accent))
            .fg(c(t.ink))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(c(t.hover)).fg(c(t.foreground))
    };

    let table = Table::new(rows, widths)
        .header(header_row)
        .column_spacing(1)
        .style(Style::default().bg(bg_c).fg(c(t.foreground)))
        .row_highlight_style(highlight);

    let mut tstate = TableState::default().with_selected(Some(sel));
    f.render_stateful_widget(table, tbl_area, &mut tstate);

    let offset = tstate.offset();
    for vi in 0..(tbl_area.height.saturating_sub(1) as usize) {
        let r_idx = offset + vi;
        if r_idx >= total_rows {
            break;
        }
        push_click(
            st,
            Rect::new(tbl_area.x, tbl_area.y + 1 + vi as u16, tbl_area.width, 1),
            ClickAction::SelectTableRow(r_idx),
        );
    }
}

fn draw_recommendations_split(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    if area.height < 4 || area.width < 20 {
        return;
    }

    let seed_label = st
        .current_track
        .as_ref()
        .map(|tr| format!("Based on listening to {}", tr.artist))
        .unwrap_or_else(|| "Personalized Picks & Discovery".to_string());

    let top_rule = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1);
    let hdr_txt = format!("── EXPLORE RECOMMENDATIONS ({seed_label}) ");
    let fill = (top_rule.width as usize).saturating_sub(hdr_txt.chars().count());
    let focus_active = st.focus_pane == FocusPane::CenterRecs;
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                hdr_txt,
                Style::default()
                    .fg(c(if focus_active { t.accent } else { t.foreground }))
                    .bg(bg_c)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("─".repeat(fill), Style::default().fg(c(t.border)).bg(bg_c)),
        ])),
        top_rule,
    );

    let tbl_area = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), area.height.saturating_sub(1));
    let recs: Vec<Track> = st.recommendation_tracks().to_vec();
    let total = recs.len();
    let sel = st.rec_cursor.min(total.saturating_sub(1));
    let cur_id = st.current_track.as_ref().map(|tr| tr.id.as_str()).unwrap_or("");
    let reasons = [
        "Similar Sound Signature",
        "Top Daily Mix Match",
        "Inspired by Listening",
        "Heavy Rotation",
        "Recommended for You",
        "Trending Now",
        "Quick Pick Discovery",
    ];

    let mut rows = Vec::with_capacity(total);
    for (i, tr) in recs.iter().enumerate() {
        let is_cur = !cur_id.is_empty() && tr.id == cur_id;
        let is_sel = focus_active && i == sel;
        let pop = track_popularity_pct(i, total, &tr.title);
        let reason = if !tr.album.is_empty() {
            tr.album.as_str()
        } else {
            reasons[i % reasons.len()]
        };
        let bar_col = if is_sel { t.ink } else { t.secondary };
        rows.push(Row::new(vec![
            Line::from(if is_cur { "▶▶".to_string() } else { format!("{:02}", i + 1) }),
            Line::from(tr.title.clone()),
            Line::from(tr.artist.clone()),
            Line::from(reason.to_string()),
            Line::from(tr.display_duration()),
            Line::from(format!("{pop}%")),
            Line::from(Span::styled(gauge_bar(pop, 8), Style::default().fg(c(bar_col)))),
        ]));
    }

    let widths = [
        Constraint::Length(3),
        Constraint::Percentage(26),
        Constraint::Percentage(20),
        Constraint::Percentage(28),
        Constraint::Length(6),
        Constraint::Length(5),
        Constraint::Length(11),
    ];
    let header = Row::new(
        ["#", "Recommendation", "Artist", "Reason / Album", "Dur", "Match", "Popularity"]
            .into_iter()
            .map(|h| Span::styled(h, Style::default().fg(c(t.subtext)).add_modifier(Modifier::BOLD))),
    );
    let highlight = if focus_active {
        Style::default()
            .bg(c(t.accent))
            .fg(c(t.ink))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(c(t.hover)).fg(c(t.foreground))
    };

    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(1)
        .style(Style::default().bg(bg_c).fg(c(t.foreground)))
        .row_highlight_style(highlight);

    let mut tstate = TableState::default().with_selected(Some(sel));
    f.render_stateful_widget(table, tbl_area, &mut tstate);

    let offset = tstate.offset();
    for vi in 0..(tbl_area.height.saturating_sub(1) as usize) {
        let r_idx = offset + vi;
        if r_idx >= total {
            break;
        }
        push_click(
            st,
            Rect::new(tbl_area.x, tbl_area.y + 1 + vi as u16, tbl_area.width, 1),
            ClickAction::SelectRecRow(r_idx),
        );
    }
}

// ── Dedicated [F8] Equalizer Center View ────────────────────────────────────

fn draw_equalizer_view(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let inner = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), area.height.saturating_sub(1));
    if inner.height < 8 || inner.width < 28 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(9), Constraint::Min(4)])
        .split(inner);

    // Top Graphic 7-Band EQ Meter Stage
    let eq_box = chunks[0];
    let preset = get_eq_preset(&st.eq_preset);
    let mut lines = vec![Line::from(vec![
        Span::styled(
            format!(" ACTIVE PRESET: {} ", preset.label.to_ascii_uppercase()),
            Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("   Speed {:.2}× [C]   Crossfade {}s [x]   Loudness {} [N]",
                st.speed, st.crossfade_seconds, if st.loudness_norm { "ON" } else { "OFF" }),
            Style::default().fg(c(t.subtext)).bg(bg_c),
        ),
    ])];

    let bar_rows = 5;
    for r in (0..bar_rows).rev() {
        let mut spans = vec![Span::styled(
            if r == bar_rows - 1 { "+6dB │ " } else if r == bar_rows / 2 { " 0dB │ " } else if r == 0 { "-6dB │ " } else { "     │ " },
            Style::default().fg(c(t.muted)).bg(bg_c),
        )];
        for &g in &preset.gains_db {
            let norm = ((g + 6.0) / 12.0).clamp(0.0, 1.0) as f32;
            let level = (norm * bar_rows as f32).round() as usize;
            let ch = if level > r { "██████  " } else { "░░░░░░  " };
            let col = if level <= r {
                t.chip
            } else if g > 0.5 {
                t.accent
            } else if g < -0.5 {
                t.danger
            } else {
                t.success
            };
            spans.push(Span::styled(ch, Style::default().fg(c(col)).bg(bg_c)));
        }
        lines.push(Line::from(spans));
    }

    let mut hz_spans = vec![Span::styled("       ", Style::default().bg(bg_c))];
    for &hz in &EQ_BANDS_HZ {
        let lbl = if hz >= 1000 { format!("{:<8}", format!("{}kHz", hz / 1000)) } else { format!("{:<8}", format!("{hz}Hz")) };
        hz_spans.push(Span::styled(lbl, Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD)));
    }
    lines.push(Line::from(hz_spans));

    let mut db_spans = vec![Span::styled("       ", Style::default().bg(bg_c))];
    for &g in &preset.gains_db {
        db_spans.push(Span::styled(format!("{:<8}", format!("{g:+.1}dB")), Style::default().fg(c(t.subtext)).bg(bg_c)));
    }
    lines.push(Line::from(db_spans));
    f.render_widget(Paragraph::new(lines), eq_box);

    // Preset selector table
    let tbl_area = chunks[1];
    let mut rows = Vec::with_capacity(EQ_PRESETS.len());
    let cur_id = get_eq_preset(&st.eq_preset).id;
    for (i, p) in EQ_PRESETS.iter().enumerate() {
        let act = p.id == cur_id;
        let curve: String = p.gains_db.iter().map(|&g| format!("{g:+.0}")).collect::<Vec<_>>().join(" ");
        rows.push(Row::new(vec![
            Line::from(if act { "▶▶".to_string() } else { format!("{:02}", i + 1) }),
            Line::from(p.label.to_string()),
            Line::from(if act { "ACTIVE" } else { "PRESET" }),
            Line::from(curve),
        ]));
    }
    let table = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Percentage(34),
            Constraint::Length(10),
            Constraint::Percentage(52),
        ],
    )
    .header(Row::new(
        ["#", "Preset", "Status", "60  150  400  1k  2.5k  6k  14k (dB)"]
            .into_iter()
            .map(|h| Span::styled(h, Style::default().fg(c(t.subtext)).add_modifier(Modifier::BOLD))),
    ))
    .style(Style::default().bg(bg_c).fg(c(t.foreground)))
    .row_highlight_style(
        Style::default()
            .bg(c(t.accent))
            .fg(c(t.ink))
            .add_modifier(Modifier::BOLD),
    );
    let sel = st.eq_cursor.min(EQ_PRESETS.len().saturating_sub(1));
    let mut tstate = TableState::default().with_selected(Some(sel));
    f.render_stateful_widget(table, tbl_area, &mut tstate);
    let off = tstate.offset();
    for vi in 0..(tbl_area.height.saturating_sub(1) as usize) {
        let r_idx = off + vi;
        if r_idx >= EQ_PRESETS.len() {
            break;
        }
        push_click(
            st,
            Rect::new(tbl_area.x, tbl_area.y + 1 + vi as u16, tbl_area.width, 1),
            ClickAction::SelectEqPreset(r_idx),
        );
    }
}

// ── Right Rail: Now Playing + VU Meters + Live Spectrum Visualizer ───────────

fn draw_right_rail(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let cards = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(12),    // Now Playing Cover Art + Track Specs
            Constraint::Length(4),  // Stereo L / R VU Meters
            Constraint::Length(9),  // Live Spectrum Visualizer (32..8k Hz)
        ])
        .split(area);

    draw_right_now_playing(f, st, t, cards[0]);
    draw_vu_meters_card(f, st, t, cards[1]);
    draw_live_spectrum_card(f, st, t, cards[2]);
}

fn draw_right_now_playing(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let focused = st.focus_pane == FocusPane::RightRail;
    let blk = panel_block("Now Playing", t, focused);
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    if inner.height < 6 || inner.width < 12 {
        return;
    }

    let meta_h = 4u16;
    let avail_art_h = inner.height.saturating_sub(meta_h + 1);
    let max_art_w = inner.width.saturating_sub(2);
    if avail_art_h >= 4 && max_art_w >= 8 {
        // True 1:1 visual square (terminal cells are ~1:2 aspect ratio, so width = 2 * height)
        let sq_h = avail_art_h.min(max_art_w / 2).max(4);
        let sq_w = sq_h * 2;
        let ax = inner.x + inner.width.saturating_sub(sq_w) / 2;
        let ay = inner.y + avail_art_h.saturating_sub(sq_h) / 2;
        let art_rect = Rect::new(ax, ay, sq_w, sq_h);
        if let Some(img) = &st.artwork {
            if st.image_protocol == ImageProtocol::Halfblock {
                render_halfblock_art(img, art_rect, f.buffer_mut(), t.panel);
            } else {
                // Leave clean background cells for Sixel / Kitty TGP overlay rendered after draw_ui
                f.render_widget(Block::default().style(Style::default().bg(c(t.panel))), art_rect);
                st.art_render_rect = Some(art_rect);
            }
        } else {
            let cy = art_rect.height / 2;
            let mut ph_lines = Vec::with_capacity(art_rect.height as usize);
            for row in 0..art_rect.height {
                if row == cy {
                    ph_lines.push(Line::from(Span::styled("♪", Style::default().fg(c(t.accent)).bg(c(t.surface)).add_modifier(Modifier::BOLD))).centered());
                } else {
                    ph_lines.push(Line::from(""));
                }
            }
            f.render_widget(Paragraph::new(ph_lines).style(Style::default().bg(c(t.surface))), art_rect);
        }
        push_click(st, art_rect, ClickAction::OpenSongInfo);
    }

    let bg_c = c(t.panel);
    let my = inner.y + inner.height.saturating_sub(meta_h);
    let meta_rect = Rect::new(inner.x + 1, my, inner.width.saturating_sub(2), meta_h);
    let max_v = meta_rect.width.saturating_sub(9) as usize;
    let clip = |s: &str| -> String { s.chars().take(max_v).collect() };

    let (title, artist, album, src) = if let Some(tr) = &st.current_track {
        let s = if let Some(st_info) = &st.current_stream {
            format!("{} · {} kbps", st_info.codec.to_ascii_uppercase(), st_info.kbps.max(128))
        } else {
            "YouTube Music PCM".to_string()
        };
        (
            tr.title.as_str(),
            tr.artist.as_str(),
            if tr.album.is_empty() { "Single / Mix" } else { tr.album.as_str() },
            s,
        )
    } else {
        ("No Track Selected", "Select from library", "—", "Guest Streaming".to_string())
    };

    let row_meta = |idx: usize, key: &str, val: &str, base_col: Color| -> Line<'static> {
        let is_sel = focused && st.right_cursor == idx;
        let rbg = if is_sel { c(t.accent) } else { bg_c };
        let val_s = clip(val);
        let pad = (meta_rect.width as usize).saturating_sub(key.len() + val_s.chars().count());
        Line::from(vec![
            Span::styled(key.to_string(), Style::default().fg(if is_sel { c(t.ink) } else { c(t.muted) }).bg(rbg)),
            Span::styled(
                val_s,
                Style::default()
                    .fg(if is_sel { c(t.ink) } else { base_col })
                    .bg(rbg)
                    .add_modifier(if idx == 0 || is_sel { Modifier::BOLD } else { Modifier::empty() }),
            ),
            Span::styled(" ".repeat(pad), Style::default().bg(rbg)),
        ])
    };

    let lines = vec![
        row_meta(0, "Track:  ", title, c(t.foreground)),
        row_meta(1, "Artist: ", artist, c(t.subtext)),
        row_meta(2, "Album:  ", album, c(t.subtext)),
        Line::from(vec![
            Span::styled("Source: ", Style::default().fg(c(t.muted)).bg(bg_c)),
            Span::styled(clip(&src), Style::default().fg(c(t.success)).bg(bg_c)),
        ]),
    ];
    f.render_widget(Paragraph::new(lines), meta_rect);
    if meta_rect.height >= 4 {
        push_click(st, Rect::new(meta_rect.x, meta_rect.y, meta_rect.width, 1), ClickAction::OpenSongInfo);
        push_click(st, Rect::new(meta_rect.x, meta_rect.y + 1, meta_rect.width, 1), ClickAction::OpenArtist);
        push_click(st, Rect::new(meta_rect.x, meta_rect.y + 2, meta_rect.width, 1), ClickAction::OpenAlbum);
    }
}

fn draw_vu_meters_card(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let blk = panel_block("VU Meters", t, false);
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    if inner.height < 2 || inner.width < 16 {
        return;
    }

    let bg_c = c(t.panel);
    let bar_w = inner.width.saturating_sub(12) as usize;
    let active = st.is_playing && !st.is_paused;
    let l_db = if active { st.anim.vu_l_db } else { -60.0 };
    let r_db = if active { st.anim.vu_r_db } else { -60.0 };

    let render_vu_line = |lbl: &str, db: f32| -> Line {
        let ratio = ((db + 48.0) / 48.0).clamp(0.0, 1.0);
        let filled = (ratio * bar_w as f32).round() as usize;
        let mut spans = vec![Span::styled(format!(" {lbl} "), Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD))];
        for i in 0..bar_w {
            if i < filled {
                let frac = i as f32 / bar_w.max(1) as f32;
                let col = if frac > 0.85 {
                    t.danger
                } else if frac > 0.62 {
                    t.accent
                } else {
                    t.success
                };
                spans.push(Span::styled("▮", Style::default().fg(c(col)).bg(bg_c)));
            } else {
                spans.push(Span::styled("░", Style::default().fg(c(t.chip)).bg(bg_c)));
            }
        }
        let db_str = if db <= -58.0 { "  -∞ dB".to_string() } else { format!("{db:>5.1}dB") };
        spans.push(Span::styled(format!(" {db_str}"), Style::default().fg(c(t.subtext)).bg(bg_c)));
        Line::from(spans)
    };

    f.render_widget(
        Paragraph::new(vec![
            render_vu_line("L", l_db),
            render_vu_line("R", r_db),
        ]),
        inner,
    );
}

fn draw_live_spectrum_card(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let blk = panel_block("Live Spectrum Visualizer", t, false);
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    if inner.height < 4 || inner.width < 18 {
        return;
    }

    let bg_c = c(t.panel);
    let cols = ((inner.width.saturating_sub(2)) / 2).clamp(8, 24) as usize;
    let chart_rows = inner.height.saturating_sub(2) as usize;
    let active = st.visualizer_on && st.is_playing && !st.is_paused;

    let bars: Vec<f32> = (0..cols)
        .map(|i| {
            if !active {
                0.08
            } else if !st.anim.latest_bands.is_empty() {
                let idx = (i * st.anim.latest_bands.len()) / cols.max(1);
                st.anim.latest_bands[idx.min(st.anim.latest_bands.len() - 1)].clamp(0.05, 1.0)
            } else {
                0.15
            }
        })
        .collect();

    let mut lines = Vec::with_capacity(chart_rows + 2);
    for r in (0..chart_rows).rev() {
        let threshold = (r as f32 + 0.15) / chart_rows as f32;
        let mut spans = vec![Span::styled(" ", Style::default().bg(bg_c))];
        for &val in &bars {
            if val >= threshold {
                let col = lerp_rgb(t.secondary, t.accent, r as f32 / chart_rows.max(1) as f32);
                spans.push(Span::styled("▇ ", Style::default().fg(c(col)).bg(bg_c)));
            } else {
                spans.push(Span::styled("  ", Style::default().bg(bg_c)));
            }
        }
        lines.push(Line::from(spans));
    }

    // Baseline + Frequency Labels (32 64 125 250 500 1k 4k 8k)
    lines.push(Line::from(Span::styled(
        format!(" {}", "─".repeat(inner.width.saturating_sub(2) as usize)),
        Style::default().fg(c(t.border)).bg(bg_c),
    )));
    let axis = " 32 64 125 250 500 1k  4k  8k";
    let clipped_ax: String = axis.chars().take(inner.width as usize).collect();
    lines.push(Line::from(Span::styled(
        clipped_ax,
        Style::default().fg(c(t.subtext)).bg(bg_c),
    )));

    f.render_widget(Paragraph::new(lines), inner);
}

// ── Bottom Transport Box & Global Shortcut Bar ───────────────────────────────

fn draw_bottom_transport(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let blk = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(c(t.border)).bg(bg_c))
        .style(Style::default().bg(bg_c));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    if inner.height < 3 || inner.width < 24 {
        return;
    }

    let r0 = Rect::new(inner.x, inner.y, inner.width, 1);
    let r1 = Rect::new(inner.x, inner.y + 1, inner.width, 1);
    let r2 = Rect::new(inner.x, inner.y + 2, inner.width, 1);

    let eff = st.anim.effective_pos(st.is_playing, st.is_paused, st.pos, st.duration, st.speed);
    let pos_s = format_seconds(eff);
    let total_s = if st.duration > 0.0 { format_seconds(st.duration) } else { "--:--".into() };
    let pct = if st.duration > 0.0 { ((eff / st.duration) * 100.0).round().clamp(0.0, 100.0) as u8 } else { 0 };

    let (st_icon, st_lbl, st_col) = if st.is_buffering {
        (" ◌ ", "BUFFERING", t.warning)
    } else if st.is_playing && !st.is_paused {
        (" ▶ ", "STREAMING", t.success)
    } else if st.is_paused {
        (" ⏸ ", "PAUSED", t.warning)
    } else {
        (" ■ ", "IDLE", t.muted)
    };

    let track_meta = st
        .current_track
        .as_ref()
        .map(|tr| {
            let alb = if tr.album.is_empty() { "" } else { tr.album.as_str() };
            if alb.is_empty() {
                format!("{} — {}", tr.artist, tr.title)
            } else {
                format!("{} — {} [{}]", tr.artist, tr.title, alb)
            }
        })
        .unwrap_or_else(|| "Select a track from Search or Home".to_string());

    let codec_meta = st
        .current_stream
        .as_ref()
        .map(|s| format!("{} {} kbps", s.codec.to_ascii_uppercase(), s.kbps.max(128)))
        .unwrap_or_else(|| "Rust PCM Engine".to_string());
    let online_lbl = if st.current_stream.as_ref().and_then(|s| s.cached_path.as_ref()).is_some() {
        "Cached"
    } else {
        "Online"
    };
    let tail_meta = format!(" • {pos_s} / {total_s} [{pct}%] │ {codec_meta} │ {online_lbl} ");
    let prefix_w = st_icon.chars().count() + st_lbl.chars().count() + 3;
    let tail_w = tail_meta.chars().count();
    let avail_m = (r0.width as usize).saturating_sub(prefix_w + tail_w);
    let clipped_m: String = track_meta.chars().take(avail_m).collect();
    let used_m = clipped_m.chars().count();
    let pad_m = (r0.width as usize).saturating_sub(prefix_w + used_m + tail_w);

    let row0 = Line::from(vec![
        Span::styled(st_icon, Style::default().fg(c(st_col)).bg(bg_c).add_modifier(Modifier::BOLD)),
        Span::styled(st_lbl, Style::default().fg(c(st_col)).bg(bg_c).add_modifier(Modifier::BOLD)),
        Span::styled(" │ ", Style::default().fg(c(t.border)).bg(bg_c)),
        Span::styled(clipped_m, Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD)),
        Span::styled(" ".repeat(pad_m), Style::default().bg(bg_c)),
        Span::styled(tail_meta, Style::default().fg(c(t.subtext)).bg(bg_c)),
    ]);
    f.render_widget(Paragraph::new(row0), r0);

    // Row 1: Edge-to-edge Seek Bar + [Vol: XX%]
    let left_t = format!(" {pos_s} ");
    let vol_chip = format!("[Vol:{:>3}%] ", st.volume);
    let right_t = format!(" {total_s}  {vol_chip}");
    let bar_w = (r1.width as usize).saturating_sub(left_t.len() + right_t.len());
    let mut r1_spans = vec![Span::styled(left_t.clone(), Style::default().fg(c(t.subtext)).bg(bg_c))];
    let seek_x = r1.x + left_t.len() as u16;
    if bar_w > 4 {
        let ratio = if st.duration > 0.0 {
            (eff / st.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let filled = ((ratio * (bar_w - 1) as f32).round() as usize).min(bar_w - 1);
        let empty = bar_w - 1 - filled;
        if filled > 0 {
            r1_spans.push(Span::styled(
                "━".repeat(filled),
                Style::default().fg(c(lerp_rgb(t.secondary, t.accent, ratio))).bg(bg_c),
            ));
        }
        r1_spans.push(Span::styled(
            "●",
            Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
        ));
        if empty > 0 {
            r1_spans.push(Span::styled("─".repeat(empty), Style::default().fg(c(t.border)).bg(bg_c)));
        }
        push_click(st, Rect::new(seek_x, r1.y, bar_w as u16, 1), ClickAction::SeekAt);
    }
    r1_spans.push(Span::styled(format!(" {total_s}  "), Style::default().fg(c(t.subtext)).bg(bg_c)));
    let vol_x = r1.x + r1.width.saturating_sub(vol_chip.len() as u16);
    r1_spans.push(Span::styled(
        vol_chip.clone(),
        Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
    ));
    push_click(st, Rect::new(vol_x, r1.y, vol_chip.len() as u16, 1), ClickAction::ToggleMute);
    f.render_widget(Paragraph::new(Line::from(r1_spans)), r1);

    // Row 2: Compact clickable transport pills
    let btns: [(&str, &str, ClickAction); 10] = [
        ("[Space]", "Play/Pause", ClickAction::TogglePlay),
        ("[p]", "Prev", ClickAction::PrevTrack),
        ("[n]", "Next", ClickAction::NextTrack),
        ("[l]", "Repeat", ClickAction::CycleLoop),
        ("[x]", "XF", ClickAction::CycleCrossfade),
        ("[E]", "EQ", ClickAction::CycleEq),
        ("[m]", "Mute", ClickAction::ToggleMute),
        ("[/]", "Search", ClickAction::FocusSearch),
        ("[I]", "Info", ClickAction::OpenSongInfo),
        ("[f]", "Fav♥", ClickAction::ToggleFav),
    ];
    let mut r2_spans = vec![Span::styled(" ", Style::default().bg(bg_c))];
    let mut bx = r2.x + 1;
    for (idx, (k, lbl, act)) in btns.into_iter().enumerate() {
        let w = (k.chars().count() + 1 + lbl.chars().count()) as u16;
        let sep = if idx > 0 { 2 } else { 0 };
        if bx + sep + w > r2.x + r2.width {
            break;
        }
        if idx > 0 {
            r2_spans.push(Span::styled("  ", Style::default().bg(bg_c)));
            bx += 2;
        }
        r2_spans.push(Span::styled(k, Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD)));
        r2_spans.push(Span::styled(format!(" {lbl}"), Style::default().fg(c(t.subtext)).bg(bg_c)));
        push_click(st, Rect::new(bx, r2.y, w, 1), act);
        bx += w;
    }
    f.render_widget(Paragraph::new(Line::from(r2_spans)), r2);
}

fn draw_bottom_fn_strip(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.background);
    let items: [(&str, &str, Option<ViewId>); 10] = [
        ("F1", "Home", Some(ViewId::Home)),
        ("F2", "Explore", Some(ViewId::Explore)),
        ("F3", "Search", Some(ViewId::Search)),
        ("F4", "Library", Some(ViewId::Library)),
        ("F5", "Queue", Some(ViewId::Queue)),
        ("F6", "Radio", Some(ViewId::Radio)),
        ("F7", "Stats", Some(ViewId::Stats)),
        ("F8", "EQ", Some(ViewId::Equalizer)),
        ("F9", "Prefs", Some(ViewId::Settings)),
        ("?", "Help", None),
    ];
    let mut spans = vec![Span::styled(" ", Style::default().bg(bg_c))];
    let mut fx = area.x + 1;
    for (idx, (k, lbl, vid_opt)) in items.into_iter().enumerate() {
        let w = (k.chars().count() + 1 + lbl.chars().count()) as u16;
        if fx + w + 3 > area.x + area.width {
            break;
        }
        if idx > 0 {
            spans.push(Span::styled(" | ", Style::default().fg(c(t.border)).bg(bg_c)));
            fx += 3;
        }
        let act = vid_opt == Some(st.active_view);
        spans.push(Span::styled(k, Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(
            format!(" {lbl}"),
            Style::default().fg(c(if act { t.foreground } else { t.subtext })).bg(bg_c),
        ));
        if let Some(vid) = vid_opt {
            push_click(st, Rect::new(fx, area.y, w, 1), ClickAction::SwitchView(vid));
        } else {
            push_click(st, Rect::new(fx, area.y, w, 1), ClickAction::OpenHelp);
        }
        fx += w;
    }
    if fx + 18 <= area.x + area.width {
        spans.push(Span::styled(" | ", Style::default().fg(c(t.border)).bg(bg_c)));
        spans.push(Span::styled("Tab", Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(" Pane | ", Style::default().fg(c(t.subtext)).bg(bg_c)));
        spans.push(Span::styled("Q", Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(" Quit", Style::default().fg(c(t.subtext)).bg(bg_c)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn view_label(v: ViewId) -> &'static str {
    match v {
        ViewId::Home => "Home",
        ViewId::Explore => "Explore",
        ViewId::MoodDetail => "Mood",
        ViewId::Radio => "Radio",
        ViewId::PlaylistDetail => "Playlist",
        ViewId::ArtistDetail => "Artist",
        ViewId::Search => "Search",
        ViewId::Library => "Library",
        ViewId::Queue => "Queue",
        ViewId::Equalizer => "Equalizer",
        ViewId::Stats => "Replay Stats",
        ViewId::Settings => "Settings",
    }
}

fn draw_top_artists_card(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let sbg = c(t.surface);
    f.render_widget(Block::default().style(Style::default().bg(sbg)), area);
    if area.height < 3 || area.width < 16 {
        return;
    }
    let mut lines = vec![
        Line::from(vec![
            Span::styled(" TOP ARTISTS ", Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {}", st.stats_summary.period.to_ascii_uppercase()), Style::default().fg(c(t.muted)).bg(sbg)),
        ]),
        Line::from(Span::styled("─".repeat(area.width as usize), Style::default().fg(c(t.border)).bg(sbg))),
    ];
    let max_sec = st
        .stats_summary
        .top_artists
        .first()
        .map(|a| a.listen_seconds.max(1.0))
        .unwrap_or(1.0);
    let max_rows = (area.height as usize).saturating_sub(2).min(st.stats_summary.top_artists.len());
    for (i, ar) in st.stats_summary.top_artists.iter().take(max_rows).enumerate() {
        let ratio = (ar.listen_seconds / max_sec).clamp(0.0, 1.0) as f32;
        let bar_w = ((area.width.saturating_sub(24) as f32) * ratio).round() as usize;
        let name: String = ar.name.chars().take(15).collect();
        let meta = format!("{:>2}× {:>3.0}m", ar.play_count, ar.listen_seconds / 60.0);
        lines.push(Line::from(vec![
            Span::styled(format!(" {:>2}. ", i + 1), Style::default().fg(c(t.muted)).bg(sbg)),
            Span::styled(format!("{name:<15} "), Style::default().fg(c(t.foreground)).bg(sbg)),
            Span::styled("█".repeat(bar_w.max(1)), Style::default().fg(c(lerp_rgb(t.success, t.accent, ratio))).bg(sbg)),
            Span::styled(format!(" {meta}"), Style::default().fg(c(t.subtext)).bg(sbg)),
        ]));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_loader(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let sp = frames[st.anim.loader_frame % frames.len()];
    f.render_widget(
        Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                format!("{sp}  LOADING STREAM DATA…"),
                Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD),
            )),
        ])
        .centered(),
        area,
    );
}

// ── Modals (Help & Song Info) ────────────────────────────────────────────────

fn draw_help_modal(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let w = 78.min(area.width.saturating_sub(4));
    let h = 23.min(area.height.saturating_sub(4));
    let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    f.render_widget(Clear, rect);
    let blk = panel_block(format!("KEYBINDINGS · {} ({})", t.name.to_ascii_uppercase(), t.mode.to_ascii_uppercase()), t, true);
    let inner = blk.inner(rect);
    f.render_widget(blk, rect);

    let bindings = [
        ("F1..F5", "Home/Expl/Search/Lib/Q", "F6..F9", "Radio/Stats/EQ/Prefs"),
        ("space", "Play / Pause", "j / k", "Move down / up"),
        ("n / p", "Next / Previous track", "Tab", "Switch split pane focus"),
        ("← / →", "Seek -5s / +5s", "[ / ]", "Switch sub-tab / period"),
        ("+ / -", "Volume up / down", "m", "Mute / Unmute"),
        ("l / x", "Loop mode / Crossfade", "enter", "Play / Open highlighted"),
        ("N / C", "Loudness / Speed", "a / i", "Append / Play next"),
        ("E / M", "Cycle EQ / Skip silence", "A / P", "Queue all / Play all"),
        ("R", "Start song radio", "I / f", "Song info / Favourite ♥"),
        ("g / G", "Open artist / album", "d / S / c", "Remove / Shuffle / Clear"),
        ("T / b / v", "Theme / Sidebar / Spectrum", "? / Q", "Help / Quit"),
    ];
    let mut lines = Vec::new();
    for (k1, d1, k2, d2) in bindings {
        lines.push(Line::from(vec![
            Span::styled(format!(" {k1:<9}"), Style::default().fg(c(t.accent)).add_modifier(Modifier::BOLD)),
            Span::styled(format!("{d1:<25}"), Style::default().fg(c(t.foreground))),
            Span::styled("│ ", Style::default().fg(c(t.border))),
            Span::styled(format!("{k2:<9}"), Style::default().fg(c(t.accent)).add_modifier(Modifier::BOLD)),
            Span::styled(d2, Style::default().fg(c(t.foreground))),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(" press ? or esc or click anywhere to close", Style::default().fg(c(t.muted)))));
    f.render_widget(Paragraph::new(lines), inner);
    push_click(st, rect, ClickAction::CloseModal);
}

fn draw_song_info_modal(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let w = 72.min(area.width.saturating_sub(4));
    let h = 21.min(area.height.saturating_sub(4));
    let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    f.render_widget(Clear, rect);
    let blk = panel_block("SONG INFO & STUDIO CREDITS", t, true);
    let inner = blk.inner(rect);
    f.render_widget(blk, rect);

    let mut lines = Vec::new();
    let fallback_album = st.current_track.as_ref().map(|tr| tr.album.as_str()).unwrap_or("");
    if let Some(tr) = &st.current_track {
        lines.push(Line::from(Span::styled(format!(" {}", tr.title), Style::default().fg(c(t.foreground)).add_modifier(Modifier::BOLD))));
        lines.push(Line::from(Span::styled(format!(" {}", tr.artist), Style::default().fg(c(t.accent)))));
        lines.push(Line::from(""));
    }
    if let Some(info) = &st.song_info {
        let alb = if !info.album.is_empty() { info.album.as_str() } else if !fallback_album.is_empty() { fallback_album } else { "—" };
        let rel = if info.release_date.is_empty() { "—" } else { info.release_date.as_str() };
        let codec = if info.codec_info.is_empty() { st.format_nerd_stats() } else { info.codec_info.clone() };
        lines.push(Line::from(vec![
            Span::styled(" ALBUM     ", Style::default().fg(c(t.muted))),
            Span::styled(alb.to_string(), Style::default().fg(c(t.foreground))),
            Span::styled("   RELEASED  ", Style::default().fg(c(t.muted))),
            Span::styled(rel.to_string(), Style::default().fg(c(t.subtext))),
        ]));
        if !info.views.is_empty() || !info.likes.is_empty() || !info.comments.is_empty() {
            lines.push(Line::from(vec![
                Span::styled(" STATS     ", Style::default().fg(c(t.muted))),
                Span::styled(
                    format!(
                        "{} plays  ·  {} likes  ·  {} comments",
                        if info.views.is_empty() { "—" } else { &info.views },
                        if info.likes.is_empty() { "—" } else { &info.likes },
                        if info.comments.is_empty() { "—" } else { &info.comments },
                    ),
                    Style::default().fg(c(t.subtext)),
                ),
            ]));
        }
        lines.push(Line::from(vec![
            Span::styled(" STREAM    ", Style::default().fg(c(t.muted))),
            Span::styled(codec, Style::default().fg(c(t.success))),
        ]));
        lines.push(Line::from(Span::styled("─".repeat(inner.width as usize), Style::default().fg(c(t.border)))));
        for cr in info.credits.iter().take(7) {
            lines.push(Line::from(vec![
                Span::styled(format!(" {:<14}", cr.role), Style::default().fg(c(t.accent))),
                Span::styled(cr.text.clone(), Style::default().fg(c(t.foreground))),
            ]));
        }
    } else {
        let alb = if fallback_album.is_empty() { "—" } else { fallback_album };
        lines.push(Line::from(vec![
            Span::styled(" ALBUM     ", Style::default().fg(c(t.muted))),
            Span::styled(alb.to_string(), Style::default().fg(c(t.foreground))),
        ]));
        lines.push(Line::from(vec![
            Span::styled(" STREAM    ", Style::default().fg(c(t.muted))),
            Span::styled(st.format_nerd_stats(), Style::default().fg(c(t.success))),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(" Fetching studio credits…", Style::default().fg(c(t.muted)))));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(" press I, q, or esc to close", Style::default().fg(c(t.muted)))));
    f.render_widget(Paragraph::new(lines), inner);
    push_click(st, rect, ClickAction::CloseModal);
}
