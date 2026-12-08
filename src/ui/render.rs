use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Row, Table, TableState};

use crate::equalizer::{EQ_BANDS_HZ, get_eq_preset};
use crate::models::format_seconds;
use crate::theme::{ThemeColors, lerp_rgb, rgb, track_hue};
use crate::ui::walzer::{
    BrailleCanvas, draw_reel, draw_ridgeline_lines, reel_radii, render_arrangement_lines,
    render_halfblock_art,
};
use crate::ui::{ClickAction, ClickTarget, ModalMode, SidePanelMode, UiAppState, ViewId};
use crate::ytmusic::is_spotify_playlist_url;

fn c(rgb_t: (u8, u8, u8)) -> Color {
    rgb(rgb_t.0, rgb_t.1, rgb_t.2)
}

fn push_click(st: &mut UiAppState, rect: Rect, action: ClickAction) {
    if rect.width > 0 && rect.height > 0 {
        st.clicks.push(ClickTarget { rect, action });
    }
}

pub fn draw_ui(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors) {
    st.clicks.clear();
    let area = f.area();
    f.render_widget(Block::default().style(Style::default().bg(c(t.background))), area);

    let is_np = st.active_view == ViewId::NowPlaying;
    let show_spec = !is_np && st.visualizer_on && st.is_playing && !st.is_paused;

    let mut constraints = vec![Constraint::Length(2), Constraint::Min(8)];
    if !is_np {
        if show_spec {
            constraints.push(Constraint::Length(1));
        }
        constraints.push(Constraint::Length(4));
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    draw_top_bar(f, st, t, chunks[0]);

    if is_np {
        draw_now_playing(f, st, t, chunks[1]);
    } else {
        let body_area = chunks[1];
        let show_rail = st.show_sidebar && body_area.width >= 94;
        if show_rail {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Length(23),
                    Constraint::Length(1),
                    Constraint::Min(30),
                ])
                .split(body_area);
            draw_sidebar(f, st, t, cols[0]);
            draw_main_view(f, st, t, cols[2]);
        } else {
            draw_main_view(f, st, t, body_area);
        }

        if show_spec {
            draw_mini_spectrum(f, st, t, chunks[2]);
            draw_player_bar(f, st, t, chunks[3]);
        } else {
            draw_player_bar(f, st, t, chunks[2]);
        }
    }

    // Floating toast notification at bottom-right
    if let Some((msg, ts)) = &st.toast {
        if ts.elapsed().as_secs_f32() < 3.0 && area.width > 24 && area.height > 6 {
            let w = (msg.chars().count() as u16 + 4).min(area.width - 2);
            let rect = Rect::new(area.width - w - 1, 2, w, 1);
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!(" {msg} "),
                    Style::default().fg(c(t.ink)).bg(c(t.primary)).add_modifier(Modifier::BOLD),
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

fn draw_top_bar(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    if area.height < 2 {
        return;
    }
    let row0 = Rect::new(area.x, area.y, area.width, 1);
    let row1 = Rect::new(area.x, area.y + 1, area.width, 1);

    let panel_bg = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(panel_bg)), row0);

    let mut x = row0.x + 1;
    let mut left_spans: Vec<Span> = Vec::new();
    left_spans.push(Span::styled(" ", Style::default().bg(panel_bg)));
    left_spans.push(Span::styled(
        " A M E ",
        Style::default().fg(c(t.ink)).bg(c(t.primary)).add_modifier(Modifier::BOLD),
    ));
    x += 8;
    left_spans.push(Span::styled(
        " ↗",
        Style::default().fg(c(t.foreground)).bg(panel_bg).add_modifier(Modifier::BOLD),
    ));
    let dot_col = if st.is_buffering || st.is_paused {
        t.warning
    } else if st.is_playing {
        t.success
    } else {
        t.muted
    };
    let dot_ch = if st.is_playing || st.is_paused || st.is_buffering {
        " ● PCM "
    } else {
        " ○ PCM "
    };
    left_spans.push(Span::styled(dot_ch, Style::default().fg(c(dot_col)).bg(panel_bg).add_modifier(Modifier::BOLD)));
    x += 7;

    let mut active_span: Option<(u16, u16)> = None;
    for (idx, &(key, label, view_id)) in ViewId::TOP_TABS.iter().enumerate() {
        if idx > 0 {
            left_spans.push(Span::styled(" ", Style::default().bg(panel_bg)));
            x += 1;
        }
        let active = st.active_view == view_id;
        let pill_bg = if active { c(t.chip) } else { panel_bg };
        let start_x = x;
        if active {
            left_spans.push(Span::styled(" ▸ ", Style::default().fg(c(t.accent)).bg(pill_bg).add_modifier(Modifier::BOLD)));
            x += 3;
        }
        let rest_style = if active {
            Style::default().fg(c(t.foreground)).bg(pill_bg).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(c(t.muted)).bg(pill_bg)
        };
        let key_style = Style::default()
            .fg(c(if active { t.accent } else { t.primary }))
            .bg(pill_bg)
            .add_modifier(Modifier::BOLD);

        if label.to_ascii_lowercase().starts_with(&key.to_ascii_lowercase().to_string()) {
            let rest = &label[1..];
            left_spans.push(Span::styled(key.to_string(), key_style));
            left_spans.push(Span::styled(rest, rest_style));
            x += 1 + rest.len() as u16;
        } else {
            left_spans.push(Span::styled(format!("{key}·"), key_style));
            left_spans.push(Span::styled(label, rest_style));
            x += 2 + label.len() as u16;
        }
        if active {
            left_spans.push(Span::styled(" ", Style::default().bg(pill_bg)));
            x += 1;
            active_span = Some((start_x, x));
        }
        push_click(
            st,
            Rect::new(start_x, row0.y, x - start_x, 1),
            ClickAction::SwitchView(view_id),
        );
    }

    if !st.status_text.is_empty() && x + 16 < row0.width {
        let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let fr = frames[st.anim.loader_frame % frames.len()];
        left_spans.push(Span::styled("  · ", Style::default().fg(c(t.muted)).bg(panel_bg)));
        left_spans.push(Span::styled(format!("{fr} "), Style::default().fg(c(t.accent)).bg(panel_bg)));
        let max_s = (row0.width - x - 10).min(32) as usize;
        let s: String = st.status_text.chars().take(max_s).collect();
        left_spans.push(Span::styled(s, Style::default().fg(c(t.foreground)).bg(panel_bg)));
    }

    // Right status chips
    let mut right_spans: Vec<Span> = Vec::new();
    let mut right_len = 0u16;
    if row0.width >= 104 {
        for sw in [t.secondary, t.primary, t.accent, t.success] {
            right_spans.push(Span::styled("▪", Style::default().fg(c(sw)).bg(panel_bg)));
            right_len += 1;
        }
        right_spans.push(Span::styled(" ", Style::default().bg(panel_bg)));
        let tname = format!(" {}·{} ", t.name.to_ascii_uppercase(), t.mode.to_ascii_uppercase());
        right_len += 1 + tname.chars().count() as u16;
        right_spans.push(Span::styled(
            tname,
            Style::default().fg(c(t.subtext)).bg(c(t.chip)).add_modifier(Modifier::BOLD),
        ));
        right_spans.push(Span::styled("  ", Style::default().bg(panel_bg)));
        right_len += 2;
    }
    if st.sleep_remaining_s > 0 {
        let m = st.sleep_remaining_s / 60;
        let s = st.sleep_remaining_s % 60;
        let lbl = format!(" ☾ {m:02}:{s:02} ");
        right_len += lbl.chars().count() as u16 + 1;
        right_spans.push(Span::styled(
            lbl,
            Style::default().fg(c(t.ink)).bg(c(t.warning)).add_modifier(Modifier::BOLD),
        ));
        right_spans.push(Span::styled(" ", Style::default().bg(panel_bg)));
    }
    let filled_vol = ((st.volume as f32 / 100.0) * 8.0).round() as usize;
    let meter = format!("{}{}", "█".repeat(filled_vol), "░".repeat(8 - filled_vol));
    let vol_lbl = format!(" {:>3}%", st.volume);
    right_spans.push(Span::styled("VOL ", Style::default().fg(c(t.muted)).bg(panel_bg)));
    let vol_bar_offset = right_len + 4;
    right_spans.push(Span::styled(meter, Style::default().fg(c(t.accent)).bg(panel_bg).add_modifier(Modifier::BOLD)));
    right_spans.push(Span::styled(vol_lbl.clone(), Style::default().fg(c(t.subtext)).bg(panel_bg)));
    right_len += 4 + 8 + vol_lbl.len() as u16;

    let mut q_rel_offset: Option<(u16, u16)> = None;
    if !st.queue.is_empty() {
        let ql = format!(" Q{} ", st.queue.len());
        let qw = ql.chars().count() as u16;
        q_rel_offset = Some((right_len + 1, qw));
        right_spans.push(Span::styled(" ", Style::default().bg(panel_bg)));
        right_spans.push(Span::styled(
            ql,
            Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD),
        ));
        right_len += 1 + qw;
    }
    let help_rel_offset = right_len + 1;
    right_spans.push(Span::styled(" ", Style::default().bg(panel_bg)));
    right_spans.push(Span::styled(
        " ? ",
        Style::default().fg(c(t.subtext)).bg(c(t.chip)).add_modifier(Modifier::BOLD),
    ));
    right_len += 4;

    if x + right_len + 2 <= row0.width {
        let right_start = row0.width - right_len - 1;
        let pad = right_start - x;
        left_spans.push(Span::styled(" ".repeat(pad as usize), Style::default().bg(panel_bg)));
        left_spans.extend(right_spans);
        push_click(st, Rect::new(right_start + vol_bar_offset, row0.y, 8, 1), ClickAction::SetVolume);
        if let Some((qoff, qw)) = q_rel_offset {
            push_click(st, Rect::new(right_start + qoff, row0.y, qw, 1), ClickAction::SwitchView(ViewId::Queue));
        }
        push_click(st, Rect::new(right_start + help_rel_offset, row0.y, 3, 1), ClickAction::OpenHelp);
    }
    f.render_widget(Paragraph::new(Line::from(left_spans)), row0);

    // Row 1: Swiss calibration ruler
    let bg_c = c(t.background);
    let mut r_spans = Vec::with_capacity(row1.width as usize);
    for col in 0..row1.width {
        if let Some((a0, a1)) = active_span {
            if col >= a0 && col < a1 {
                r_spans.push(Span::styled(
                    "━",
                    Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD),
                ));
                continue;
            }
        }
        if col % 12 == 0 {
            r_spans.push(Span::styled("┴", Style::default().fg(c(t.muted)).bg(bg_c)));
        } else {
            r_spans.push(Span::styled("─", Style::default().fg(c(t.chip)).bg(bg_c)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(r_spans)), row1);
}

fn draw_sidebar(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled(" ", Style::default().bg(bg_c)),
        Span::styled(
            " A M E ",
            Style::default().fg(c(t.ink)).bg(c(t.primary)).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  MK-IV", Style::default().fg(c(t.muted)).bg(bg_c)),
    ]));
    lines.push(Line::from(""));

    let sections: [(&str, &[(char, &str, Option<ViewId>)]); 3] = [
        (
            "BROWSE",
            &[
                ('h', "Home", Some(ViewId::Home)),
                ('e', "New & Moods", Some(ViewId::Explore)),
                ('s', "Search", Some(ViewId::Search)),
                ('r', "Radio", Some(ViewId::Radio)),
            ],
        ),
        (
            "LIBRARY",
            &[
                ('F', "Library", Some(ViewId::Library)),
                ('q', "Queue", Some(ViewId::Queue)),
                ('Y', "Replay", Some(ViewId::Stats)),
            ],
        ),
        (
            "PLAYER",
            &[
                ('w', "Audio Dossier", Some(ViewId::NowPlaying)),
                (',', "Settings", Some(ViewId::Settings)),
            ],
        ),
    ];

    for (sec, items) in sections {
        lines.push(Line::from(Span::styled(
            format!(" ▸ {sec}"),
            Style::default().fg(c(t.muted)).bg(bg_c).add_modifier(Modifier::BOLD),
        )));
        for &(key, label, target_opt) in items {
            let row_y = area.y + lines.len() as u16;
            let active = target_opt == Some(st.active_view);
            let row_bg = if active { c(t.chip) } else { bg_c };
            let dot = if active { "● " } else { "  " };
            let dot_col = if active { t.accent } else { t.muted };
            lines.push(Line::from(vec![
                Span::styled(format!(" {dot}"), Style::default().fg(c(dot_col)).bg(row_bg)),
                Span::styled(
                    format!("{key} "),
                    Style::default()
                        .fg(c(if active { t.accent } else { t.primary }))
                        .bg(row_bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{:<16}", label),
                    Style::default()
                        .fg(c(if active { t.foreground } else { t.subtext }))
                        .bg(row_bg),
                ),
            ]));
            if let Some(vid) = target_opt {
                if row_y < area.y + area.height {
                    push_click(st, Rect::new(area.x, row_y, area.width, 1), ClickAction::SwitchView(vid));
                }
            }
        }
        lines.push(Line::from(""));
    }

    f.render_widget(Paragraph::new(lines), area);

    // Spec footer (3 lines)
    if area.height > 19 {
        let ftr = Rect::new(area.x, area.y + area.height - 3, area.width, 3);
        f.render_widget(Block::default().style(Style::default().bg(c(t.surface))), ftr);
        let now_txt = st
            .current_track
            .as_ref()
            .map(|tr| tr.title.chars().take(18).collect::<String>())
            .unwrap_or_else(|| "idle · guest".to_string());
        let artist_txt = st
            .current_track
            .as_ref()
            .map(|tr| tr.artist.chars().take(19).collect::<String>())
            .unwrap_or_else(|| "select a track".to_string());
        let eq_lbl = get_eq_preset(&st.eq_preset).label;
        let f_lines = vec![
            Line::from(vec![
                Span::styled(" ♫ ", Style::default().fg(c(if st.is_playing { t.success } else { t.accent })).bg(c(t.surface))),
                Span::styled(now_txt, Style::default().fg(c(t.foreground)).bg(c(t.surface)).add_modifier(Modifier::BOLD)),
            ]),
            Line::from(Span::styled(
                format!("   {artist_txt}"),
                Style::default().fg(c(t.subtext)).bg(c(t.surface)),
            )),
            Line::from(Span::styled(
                format!(" {eq_lbl} · {:.2}× · XF:{}s", st.speed, st.crossfade_seconds),
                Style::default().fg(c(t.muted)).bg(c(t.surface)),
            )),
        ];
        f.render_widget(Paragraph::new(f_lines), ftr);
    }
}

fn draw_mini_spectrum(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let glyphs = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let step = if area.width >= 40 { 2usize } else { 1usize };
    let bars = (area.width as usize / step).max(4);
    let half = bars / 2;
    let mut spans = Vec::with_capacity(bars * 2);
    for i in 0..bars {
        let dist = (i as isize - half as isize).unsigned_abs() as f32 / half.max(1) as f32;
        let amp = if st.anim.latest_bands.is_empty() {
            0.25 + 0.35 * ((i as f32 * 0.4 + st.anim.phase * 4.0).sin().abs())
        } else {
            let idx = ((dist * (st.anim.latest_bands.len() - 1) as f32).round() as usize)
                .min(st.anim.latest_bands.len() - 1);
            st.anim.latest_bands[idx]
        };
        let lvl = ((amp * 8.0).round() as usize).clamp(1, 8);
        let col = if amp < 0.35 {
            lerp_rgb(t.muted, t.primary, amp / 0.35)
        } else {
            lerp_rgb(t.primary, t.accent, (amp - 0.35) / 0.65)
        };
        spans.push(Span::styled(
            glyphs[lvl].to_string(),
            Style::default().fg(c(col)).bg(bg_c),
        ));
        if step == 2 && i + 1 < bars {
            spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)).style(Style::default().bg(bg_c)), area);
}

fn draw_player_bar(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    if area.height < 3 {
        return;
    }
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);

    let inner = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), area.height.saturating_sub(1));
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(6), Constraint::Length(2), Constraint::Min(10)])
        .split(inner);

    // Mini artwork box
    let art_box = Rect::new(cols[0].x, cols[0].y, 6, 3.min(cols[0].height));
    if let Some(img) = &st.artwork {
        render_halfblock_art(img, art_box, f.buffer_mut(), t.surface);
    } else {
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled("  ♫   ", Style::default().fg(c(t.accent)).bg(c(t.surface)))),
            ])
            .style(Style::default().bg(c(t.surface))),
            art_box,
        );
    }
    push_click(st, art_box, ClickAction::MaximizeNowPlaying);

    let main_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1), Constraint::Length(1)])
        .split(cols[2]);

    // Row 0: Track title + status badge + MM:SS.cc clock
    let r0 = main_rows[0];
    let eff = st.anim.effective_pos(st.is_playing, st.is_paused, st.pos, st.duration, st.speed);
    let mins = (eff as u64) / 60;
    let secs = (eff as u64) % 60;
    let hun = ((eff - eff.floor()) * 100.0) as u64 % 100;
    let total_s = if st.duration > 0.0 {
        format_seconds(st.duration)
    } else {
        "--:--".to_string()
    };

    let (badge_lbl, badge_bg) = if st.is_buffering {
        (" ◌ LOAD ", t.warning)
    } else if st.is_playing && !st.is_paused {
        (" ● LIVE ", t.success)
    } else if st.is_paused {
        (" ● HOLD ", t.warning)
    } else {
        (" ○ IDLE ", t.chip)
    };

    let mut row0_spans = Vec::new();
    let title_str = st
        .current_track
        .as_ref()
        .map(|tr| format!("♫ {} · {}", tr.title, tr.artist))
        .unwrap_or_else(|| "idle · select a track".to_string());
    let nerd = if st.show_nerd_stats && st.current_stream.is_some() {
        format!(" [{}]", st.format_nerd_stats())
    } else {
        String::new()
    };
    let right_meta = format!("{nerd} {mins:02}:{secs:02}.{hun:02} / {total_s} ");
    let avail_t = r0
        .width
        .saturating_sub(right_meta.chars().count() as u16 + badge_lbl.chars().count() as u16 + 2)
        as usize;
    let clipped_t: String = title_str.chars().take(avail_t).collect();
    row0_spans.push(Span::styled(
        clipped_t.clone(),
        Style::default()
            .fg(c(if st.current_track.is_some() { t.foreground } else { t.muted }))
            .bg(bg_c)
            .add_modifier(Modifier::BOLD),
    ));
    let pad = r0.width.saturating_sub(
        clipped_t.chars().count() as u16
            + right_meta.chars().count() as u16
            + badge_lbl.chars().count() as u16,
    );
    row0_spans.push(Span::styled(" ".repeat(pad as usize), Style::default().bg(bg_c)));
    if !nerd.is_empty() {
        row0_spans.push(Span::styled(nerd, Style::default().fg(c(t.primary)).bg(bg_c)));
    }
    row0_spans.push(Span::styled(
        format!(" {mins:02}:{secs:02}"),
        Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
    ));
    row0_spans.push(Span::styled(format!(".{hun:02}"), Style::default().fg(c(t.muted)).bg(bg_c)));
    row0_spans.push(Span::styled(format!(" / {total_s} "), Style::default().fg(c(t.muted)).bg(bg_c)));
    row0_spans.push(Span::styled(
        badge_lbl,
        Style::default()
            .fg(c(if st.is_playing || st.is_paused || st.is_buffering { t.ink } else { t.muted }))
            .bg(c(badge_bg))
            .add_modifier(Modifier::BOLD),
    ));
    f.render_widget(Paragraph::new(Line::from(row0_spans)), r0);
    push_click(st, r0, ClickAction::MaximizeNowPlaying);

    // Row 1: Flat transport + quick DSP pills
    let r1 = main_rows[1];
    let play_lbl = if st.is_playing && !st.is_paused {
        " ⏸ "
    } else {
        " ▶ "
    };
    let is_fav = st
        .current_track
        .as_ref()
        .map(|tr| st.favourites.iter().any(|f| f.id == tr.id))
        .unwrap_or(false);
    let fav_lbl = if is_fav { " ♥ " } else { " ♡ " };
    let eq_chip = format!(" EQ:{} ", get_eq_preset(&st.eq_preset).label);
    let spd_chip = format!(" {:.2}× ", st.speed);
    let lp_chip = match st.loop_mode {
        crate::models::LoopMode::Off => " LP:OFF ".to_string(),
        crate::models::LoopMode::LoopOne => " LP:ONE ".to_string(),
        crate::models::LoopMode::StopAfterOne => " LP:1× ".to_string(),
    };
    let mut buttons: Vec<(String, Color, Color, ClickAction)> = vec![
        (" ⏮ ".to_string(), c(t.foreground), c(t.chip), ClickAction::PrevTrack),
        (play_lbl.to_string(), c(t.ink), c(t.accent), ClickAction::TogglePlay),
        (" ⏭ ".to_string(), c(t.foreground), c(t.chip), ClickAction::NextTrack),
        (
            fav_lbl.to_string(),
            c(if is_fav { t.secondary } else { t.muted }),
            c(t.chip),
            ClickAction::ToggleFav,
        ),
    ];
    if r1.width >= 66 {
        buttons.push((eq_chip, c(t.primary), c(t.surface), ClickAction::CycleEq));
        buttons.push((spd_chip, c(t.subtext), c(t.surface), ClickAction::CycleSpeed));
        buttons.push((lp_chip, c(t.subtext), c(t.surface), ClickAction::CycleLoop));
    }
    let mut bx = r1.x;
    let mut r1_spans = Vec::new();
    for (lbl, fg, bg, act) in buttons {
        let w = lbl.chars().count() as u16;
        if bx + w + 12 >= r1.x + r1.width {
            break;
        }
        r1_spans.push(Span::styled(lbl, Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD)));
        push_click(st, Rect::new(bx, r1.y, w, 1), act);
        r1_spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        bx += w + 1;
    }
    let exp_lbl = " ↗ DOSSIER ";
    let exp_w = exp_lbl.chars().count() as u16;
    if bx + exp_w <= r1.x + r1.width {
        let gap = r1.x + r1.width - bx - exp_w;
        r1_spans.push(Span::styled(" ".repeat(gap as usize), Style::default().bg(bg_c)));
        r1_spans.push(Span::styled(
            exp_lbl,
            Style::default().fg(c(t.foreground)).bg(c(t.chip)).add_modifier(Modifier::BOLD),
        ));
        push_click(st, Rect::new(r1.x + r1.width - exp_w, r1.y, exp_w, 1), ClickAction::MaximizeNowPlaying);
    }
    f.render_widget(Paragraph::new(Line::from(r1_spans)), r1);

    // Row 2: Seek bar
    draw_seek_bar(f, st, t, main_rows[2], eff);
}

fn draw_seek_bar(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect, eff_pos: f64) {
    let w = area.width as usize;
    if w == 0 {
        return;
    }
    let bg_c = c(t.panel);
    let mut spans = Vec::new();
    if st.is_buffering {
        spans.push(Span::styled("┄".repeat(w), Style::default().fg(c(t.warning)).bg(bg_c)));
    } else if st.duration <= 0.0 {
        spans.push(Span::styled("─".repeat(w), Style::default().fg(c(t.border)).bg(bg_c)));
    } else {
        let ratio = (eff_pos / st.duration).clamp(0.0, 1.0) as f32;
        let filled = ((ratio * (w - 1) as f32).round() as usize).min(w - 1);
        let empty = w - 1 - filled;
        let fill_col = lerp_rgb(t.primary, t.accent, ratio);
        if filled > 0 {
            spans.push(Span::styled("━".repeat(filled), Style::default().fg(c(fill_col)).bg(bg_c)));
        }
        spans.push(Span::styled(
            "┃",
            Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
        ));
        if empty > 0 {
            spans.push(Span::styled("─".repeat(empty), Style::default().fg(c(t.border)).bg(bg_c)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
    push_click(st, area, ClickAction::SeekAt);
}

fn draw_now_playing(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let inner = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), area.height);
    if inner.height < 12 || inner.width < 36 {
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(10)])
        .split(inner);

    // Header bar
    let hdr = rows[0];
    f.render_widget(Block::default().style(Style::default().bg(c(t.panel))), hdr);
    let min_lbl = " − MINIMIZE ";
    let min_w = min_lbl.len() as u16;
    let h_spans = vec![
        Span::styled("┌─ ", Style::default().fg(c(t.muted)).bg(c(t.panel))),
        Span::styled(
            "UNIT 01 · AUDIO DOSSIER",
            Style::default().fg(c(t.foreground)).bg(c(t.panel)).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::default().bg(c(t.panel))),
        Span::styled(
            " REV 4.5 ",
            Style::default().fg(c(t.subtext)).bg(c(t.chip)),
        ),
    ];
    f.render_widget(Paragraph::new(Line::from(h_spans)), hdr);
    let min_rect = Rect::new(hdr.x + hdr.width.saturating_sub(min_w), hdr.y, min_w, 1);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            min_lbl,
            Style::default().fg(c(t.foreground)).bg(c(t.chip)).add_modifier(Modifier::BOLD),
        ))),
        min_rect,
    );
    push_click(st, min_rect, ClickAction::MinimizeNowPlaying);

    let body = Rect::new(rows[1].x, rows[1].y + 1, rows[1].width, rows[1].height.saturating_sub(1));
    if st.side_panel == SidePanelMode::None {
        draw_now_playing_bento(f, st, t, body);
    } else {
        let split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(55),
                Constraint::Length(1),
                Constraint::Percentage(44),
            ])
            .split(body);
        draw_now_playing_bento(f, st, t, split[0]);
        draw_side_panel(f, st, t, split[2]);
    }
}

fn draw_now_playing_bento(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    // Full-width Bento when Lyrics is closed, or compact stack when side panel is open
    let wide_bento = area.width >= 96 && st.side_panel == SidePanelMode::None;
    let show_arr = area.height >= 21;

    let v_constraints = if wide_bento {
        if show_arr {
            vec![Constraint::Length(8), Constraint::Length(1), Constraint::Length(6), Constraint::Min(6)]
        } else {
            vec![Constraint::Length(8), Constraint::Length(1), Constraint::Min(6)]
        }
    } else if area.height >= 24 {
        vec![
            Constraint::Length(7),
            Constraint::Length(1),
            Constraint::Length(7),
            Constraint::Length(1),
            Constraint::Min(6),
        ]
    } else {
        vec![Constraint::Length(7), Constraint::Length(1), Constraint::Min(6)]
    };

    let vchunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(v_constraints)
        .split(area);

    if wide_bento {
        // Top Bento row: Art | TapeDeck | Signal Ridgeline side-by-side!
        let top_cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(16),
                Constraint::Length(1),
                Constraint::Percentage(42),
                Constraint::Length(1),
                Constraint::Min(28),
            ])
            .split(vchunks[0]);
        draw_cover_card(f, st, t, top_cols[0]);
        draw_tape_deck_card(f, st, t, top_cols[2]);
        draw_ridgeline_card(f, st, t, top_cols[4]);

        if show_arr {
            draw_arrangement_card(f, st, t, vchunks[2]);
            draw_transport_deck(f, st, t, vchunks[3]);
        } else {
            draw_transport_deck(f, st, t, vchunks[2]);
        }
    } else {
        if area.width >= 56 {
            let top_cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(14), Constraint::Length(1), Constraint::Min(30)])
                .split(vchunks[0]);
            draw_cover_card(f, st, t, top_cols[0]);
            draw_tape_deck_card(f, st, t, top_cols[2]);
        } else {
            draw_tape_deck_card(f, st, t, vchunks[0]);
        }
        if area.height >= 24 {
            draw_ridgeline_card(f, st, t, vchunks[2]);
            draw_transport_deck(f, st, t, vchunks[4]);
        } else {
            draw_transport_deck(f, st, t, vchunks[2]);
        }
    }
}

fn draw_cover_card(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let bg = c(t.surface);
    f.render_widget(Block::default().style(Style::default().bg(bg)), area);
    if let Some(img) = &st.artwork {
        render_halfblock_art(img, area, f.buffer_mut(), t.surface);
    } else {
        let mid_y = area.height / 2;
        let mut lines = Vec::new();
        for r in 0..area.height {
            if r == mid_y.saturating_sub(1) {
                lines.push(Line::from(Span::styled("♫", Style::default().fg(c(t.accent)).bg(bg))).centered());
            } else if r == mid_y {
                lines.push(Line::from(Span::styled("NO ART", Style::default().fg(c(t.muted)).bg(bg))).centered());
            } else {
                lines.push(Line::from(""));
            }
        }
        f.render_widget(Paragraph::new(lines), area);
    }
}

fn draw_tape_deck_card(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    if area.height < 6 || area.width < 24 {
        return;
    }
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);
    let inner = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), area.height);

    let active = st.is_playing && !st.is_paused;
    let eff = st.anim.effective_pos(st.is_playing, st.is_paused, st.pos, st.duration, st.speed);
    let prog = if st.duration > 0.0 {
        (eff / st.duration).clamp(0.0, 1.0) as f32
    } else {
        ((eff * 0.04) % 1.0) as f32
    };
    let (rl, rr) = reel_radii(prog);

    // Row 0: Header
    let r0 = Rect::new(inner.x, inner.y, inner.width, 1);
    let (badge_txt, badge_bg) = if st.is_buffering {
        (" LOAD ", t.warning)
    } else if active {
        (" ● LIVE ", t.accent)
    } else if st.is_paused {
        (" ● HOLD ", t.warning)
    } else {
        (" ○ IDLE ", t.chip)
    };
    let qual = if st.current_quality.is_empty() {
        "STREAM".to_string()
    } else {
        st.current_quality.to_ascii_uppercase()
    };
    let mid_info = format!(" {} · {:.2}×", qual, st.speed);
    let used = 11 + mid_info.chars().count() as u16 + badge_txt.chars().count() as u16;
    let pad = r0.width.saturating_sub(used);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" TAPE DECK ", Style::default().fg(c(t.ink)).bg(c(t.primary)).add_modifier(Modifier::BOLD)),
            Span::styled(mid_info, Style::default().fg(c(t.subtext)).bg(bg_c)),
            Span::styled(" ".repeat(pad as usize), Style::default().bg(bg_c)),
            Span::styled(
                badge_txt,
                Style::default()
                    .fg(c(if active || st.is_paused || st.is_buffering { t.ink } else { t.muted }))
                    .bg(c(badge_bg))
                    .add_modifier(Modifier::BOLD),
            ),
        ])),
        r0,
    );

    // Rows 1..6: Left Reel | Center Clock + Beat Ticks | Right Reel
    let show_reels = inner.width >= 38;
    let left_reel = if show_reels { draw_reel(t, rl, st.anim.angle_l, active) } else { Vec::new() };
    let right_reel = if show_reels { draw_reel(t, rr, st.anim.angle_r, active) } else { Vec::new() };
    let reel_w = if show_reels { 10u16 } else { 0 };
    let center_w = inner.width.saturating_sub(reel_w * 2) as usize;

    let mins = (eff as u64) / 60;
    let secs = (eff as u64) % 60;
    let hun = ((eff - eff.floor()) * 100.0) as u64 % 100;
    let bar_num = (eff / 2.0) as u64 + 1;
    let beat_in_bar = (st.anim.beat_idx % 4) + 1;
    let pct = if st.duration > 0.0 {
        (prog * 100.0).round() as u64
    } else {
        0
    };
    let rem_str = if st.duration > 0.0 {
        format_seconds((st.duration - eff).max(0.0))
    } else {
        "--:--".to_string()
    };

    for row_i in 0..5usize {
        let ry = inner.y + 1 + row_i as u16;
        if ry >= area.y + area.height - 1 {
            break;
        }
        let mut spans = Vec::new();
        if show_reels {
            for &(ch, fg) in &left_reel[row_i] {
                spans.push(Span::styled(ch.to_string(), Style::default().fg(fg).bg(bg_c)));
            }
        }
        if row_i == 1 {
            let clk = format!("{mins:02}:{secs:02}.{hun:02}");
            let lp = center_w.saturating_sub(clk.len()) / 2;
            let rp = center_w.saturating_sub(clk.len() + lp);
            spans.push(Span::styled(" ".repeat(lp), Style::default().bg(bg_c)));
            spans.push(Span::styled(
                format!("{mins:02}:{secs:02}"),
                Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(format!(".{hun:02}"), Style::default().fg(c(t.muted)).bg(bg_c)));
            spans.push(Span::styled(" ".repeat(rp), Style::default().bg(bg_c)));
        } else if row_i == 2 {
            let bar_lbl = format!("  BAR {bar_num:02}.{beat_in_bar}");
            let total_c = 7 + bar_lbl.len();
            let lp = center_w.saturating_sub(total_c) / 2;
            let rp = center_w.saturating_sub(total_c + lp);
            spans.push(Span::styled(" ".repeat(lp), Style::default().bg(bg_c)));
            for bi in 0..4 {
                if bi > 0 {
                    spans.push(Span::styled(" ", Style::default().bg(bg_c)));
                }
                let is_on = active && bi == st.anim.beat_idx && st.anim.beat_flash > 0.12;
                if is_on {
                    let col = if bi == 0 { t.accent } else { t.primary };
                    let ch = if st.anim.beat_flash > 0.45 { "┃" } else { "│" };
                    spans.push(Span::styled(ch, Style::default().fg(c(col)).bg(bg_c).add_modifier(Modifier::BOLD)));
                } else {
                    spans.push(Span::styled("╻", Style::default().fg(c(t.border)).bg(bg_c)));
                }
            }
            spans.push(Span::styled(bar_lbl, Style::default().fg(c(t.subtext)).bg(bg_c)));
            spans.push(Span::styled(" ".repeat(rp), Style::default().bg(bg_c)));
        } else if row_i == 3 {
            let lbl = format!("{pct:3}% · -{rem_str}");
            let lp = center_w.saturating_sub(lbl.len()) / 2;
            let rp = center_w.saturating_sub(lbl.len() + lp);
            spans.push(Span::styled(" ".repeat(lp), Style::default().bg(bg_c)));
            spans.push(Span::styled(lbl, Style::default().fg(c(t.muted)).bg(bg_c)));
            spans.push(Span::styled(" ".repeat(rp), Style::default().bg(bg_c)));
        } else {
            spans.push(Span::styled(" ".repeat(center_w), Style::default().bg(bg_c)));
        }
        if show_reels {
            for &(ch, fg) in &right_reel[row_i] {
                spans.push(Span::styled(ch.to_string(), Style::default().fg(fg).bg(bg_c)));
            }
        }
        f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(inner.x, ry, inner.width, 1));
    }

    // Bottom Output Level slider
    let sy = area.y + area.height - 1;
    let lbl = format!("OUTPUT LEVEL {:>3}%  ", st.volume);
    let sw = (inner.width as usize).saturating_sub(lbl.len()).max(6);
    let filled = ((st.volume as f32 / 100.0) * sw as f32).round() as usize;
    let empty = sw.saturating_sub(filled);
    let mut s_spans = vec![
        Span::styled("OUTPUT LEVEL ", Style::default().fg(c(t.muted)).bg(bg_c)),
        Span::styled(
            format!("{:>3}%  ", st.volume),
            Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
        ),
    ];
    if filled > 0 {
        s_spans.push(Span::styled("━".repeat(filled - 1), Style::default().fg(c(t.accent)).bg(bg_c)));
        s_spans.push(Span::styled("╸", Style::default().fg(c(t.foreground)).bg(bg_c)));
    }
    if empty > 0 {
        s_spans.push(Span::styled("─".repeat(empty), Style::default().fg(c(t.border)).bg(bg_c)));
    }
    f.render_widget(Paragraph::new(Line::from(s_spans)), Rect::new(inner.x, sy, inner.width, 1));
    push_click(
        st,
        Rect::new(inner.x + lbl.len() as u16, sy, sw as u16, 1),
        ClickAction::SetVolume,
    );
}

fn draw_ridgeline_card(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    if area.height < 6 || area.width < 26 {
        return;
    }
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);
    let inner = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), area.height);

    let db = if st.anim.peak_level > 0.002 {
        20.0 * st.anim.peak_level.log10()
    } else {
        -99.0
    };
    let db_str = if db > -90.0 {
        format!("{db:+.1} dB")
    } else {
        "-∞ dB".to_string()
    };

    let h_left_len = 28u16;
    let pad = inner.width.saturating_sub(h_left_len + 4 + db_str.len() as u16);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" SIGNAL · CH 01 ", Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD)),
            Span::styled("  3D RIDGELINE", Style::default().fg(c(t.muted)).bg(bg_c)),
            Span::styled(" ".repeat(pad as usize), Style::default().bg(bg_c)),
            Span::styled("OUT ", Style::default().fg(c(t.muted)).bg(bg_c)),
            Span::styled(db_str, Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD)),
        ])),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );

    let meter_w = 8usize;
    let canvas_cols = (inner.width as usize).saturating_sub(meter_w + 1).max(12);
    let canvas_rows = (inner.height as usize).saturating_sub(2).clamp(4, 6);
    let lines = draw_ridgeline_lines(t, &st.anim, canvas_cols, canvas_rows);

    let active_segs = (st.anim.peak_level * canvas_rows as f32).round() as usize;
    let hold_row = canvas_rows
        .saturating_sub(1)
        .saturating_sub(((st.anim.peak_hold * (canvas_rows - 1) as f32).round() as usize).min(canvas_rows - 1));

    for r in 0..canvas_rows {
        let mut spans: Vec<Span> = lines[r]
            .iter()
            .map(|&(ch, fg)| Span::styled(ch.to_string(), Style::default().fg(fg).bg(bg_c)))
            .collect();
        spans.push(Span::styled(" ", Style::default().bg(bg_c)));

        let level_frac = (canvas_rows - r) as f32 / canvas_rows as f32;
        let seg_col = if level_frac > 0.85 {
            t.danger
        } else if level_frac > 0.68 {
            t.warning
        } else {
            t.foreground
        };
        let seg_idx = canvas_rows - 1 - r;
        let is_lit = seg_idx < active_segs;
        let is_hold = r == hold_row && st.anim.peak_hold > 0.04;
        if r == 1 {
            spans.push(Span::styled("─", Style::default().fg(c(t.accent)).bg(bg_c)));
        } else {
            spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        }
        if is_lit {
            spans.push(Span::styled("━━", Style::default().fg(c(seg_col)).bg(bg_c).add_modifier(Modifier::BOLD)));
        } else if is_hold {
            spans.push(Span::styled("──", Style::default().fg(c(t.accent)).bg(bg_c)));
        } else {
            spans.push(Span::styled("──", Style::default().fg(c(t.border)).bg(bg_c)));
        }
        if r == 1 {
            spans.push(Span::styled(" -12", Style::default().fg(c(t.accent)).bg(bg_c)));
        } else if r == canvas_rows - 1 {
            spans.push(Span::styled(" OUT", Style::default().fg(c(t.muted)).bg(bg_c)));
        } else {
            spans.push(Span::styled("    ", Style::default().bg(bg_c)));
        }

        f.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(inner.x, inner.y + 1 + r as u16, inner.width, 1),
        );
    }

    // Frequency calibration ruler
    let ry = inner.y + 1 + canvas_rows as u16;
    if ry < area.y + area.height {
        let q = (canvas_cols / 4).max(4);
        let mut ruler = format!(
            "{:─<w$}{:─<w$}{:─<w$}{:─<w2$}",
            "┴─40",
            "┴─250",
            "┴─1k",
            "┴─4k",
            w = q,
            w2 = canvas_cols.saturating_sub(3 * q)
        );
        ruler = ruler.chars().take(canvas_cols.saturating_sub(1)).collect();
        ruler.push('┴');
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(ruler, Style::default().fg(c(t.muted)).bg(bg_c)))),
            Rect::new(inner.x, ry, inner.width, 1),
        );
    }
}

fn draw_arrangement_card(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    if area.height < 3 {
        return;
    }
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);
    let inner = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), area.height);
    let total_layers = st.queue.len() + if st.current_track.is_some() { 1 } else { 0 };
    let right_lbl = format!("{total_layers} layer{}", if total_layers == 1 { "" } else { "s" });
    let pad = inner.width.saturating_sub(35 + right_lbl.len() as u16);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" 03 · ARRANGEMENT ", Style::default().fg(c(t.foreground)).bg(c(t.secondary)).add_modifier(Modifier::BOLD)),
            Span::styled("  TRACK WAVEFORMS", Style::default().fg(c(t.muted)).bg(bg_c)),
            Span::styled(" ".repeat(pad as usize), Style::default().bg(bg_c)),
            Span::styled(right_lbl, Style::default().fg(c(t.muted)).bg(bg_c)),
        ])),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );

    let max_lanes = (inner.height as usize).saturating_sub(2).max(1);
    let eff = st.anim.effective_pos(st.is_playing, st.is_paused, st.pos, st.duration, st.speed);
    let lines = render_arrangement_lines(
        t,
        st.current_track.as_ref(),
        &st.queue,
        eff,
        st.duration,
        st.is_playing && !st.is_paused,
        st.anim.energy,
        inner.width as usize,
        max_lanes,
    );
    for (li, line) in lines.into_iter().enumerate() {
        let y = inner.y + 1 + li as u16;
        if y >= area.y + area.height {
            break;
        }
        f.render_widget(Paragraph::new(line), Rect::new(inner.x, y, inner.width, 1));
        if li >= 2 {
            let q_idx = li - 2;
            if q_idx < st.queue.len() {
                push_click(st, Rect::new(inner.x, y, inner.width, 1), ClickAction::JumpQueue(q_idx));
            }
        }
    }
}

fn draw_transport_deck(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    if area.height < 5 {
        return;
    }
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);
    let inner = Rect::new(area.x + 2, area.y, area.width.saturating_sub(4), area.height);
    let eff = st.anim.effective_pos(st.is_playing, st.is_paused, st.pos, st.duration, st.speed);

    // Row 0: Title + Artist on left | Nerd Stats + Links on right
    let r0 = Rect::new(inner.x, inner.y, inner.width, 1);
    let mut r0_spans = Vec::new();
    if let Some(tr) = &st.current_track {
        let is_fav = st.favourites.iter().any(|fv| fv.id == tr.id);
        r0_spans.push(Span::styled(
            tr.title.clone(),
            Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD),
        ));
        if is_fav {
            r0_spans.push(Span::styled(" ♥", Style::default().fg(c(t.secondary)).bg(bg_c).add_modifier(Modifier::BOLD)));
        }
        r0_spans.push(Span::styled(format!("  ·  {}", tr.artist), Style::default().fg(c(t.subtext)).bg(bg_c)));
        if !tr.album.is_empty() && inner.width >= 72 {
            r0_spans.push(Span::styled(format!("  ·  {}", tr.album), Style::default().fg(c(t.muted)).bg(bg_c)));
        }
    } else {
        r0_spans.push(Span::styled("Nothing Playing — pick a track from Home, Explore, or Search", Style::default().fg(c(t.muted)).bg(bg_c)));
    }
    f.render_widget(Paragraph::new(Line::from(r0_spans)), r0);

    // Row 1: Telemetry & Artist/Album/Info links
    let r1 = Rect::new(inner.x, inner.y + 1, inner.width, 1);
    let mut r1_spans = Vec::new();
    if st.show_nerd_stats {
        let ns = st.format_nerd_stats();
        if !ns.is_empty() {
            r1_spans.push(Span::styled(ns, Style::default().fg(c(t.muted)).bg(bg_c)));
        }
    }
    let mut rx = inner.x + inner.width;
    if st.current_track.is_some() {
        for (lbl, act) in [
            (" I INFO ", ClickAction::OpenSongInfo),
            (" G ALBUM ", ClickAction::OpenAlbum),
            (" g ARTIST ", ClickAction::OpenArtist),
        ] {
            let w = lbl.len() as u16;
            if rx > inner.x + w + 2 {
                rx -= w;
                let rect = Rect::new(rx, r1.y, w, 1);
                f.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        lbl,
                        Style::default().fg(c(t.primary)).bg(c(t.chip)),
                    ))),
                    rect,
                );
                push_click(st, rect, act);
                rx -= 1;
            }
        }
    }
    f.render_widget(Paragraph::new(Line::from(r1_spans)), Rect::new(r1.x, r1.y, rx.saturating_sub(r1.x), 1));

    // Row 2: Seek row (elapsed | full seek bar | total)
    let r2 = Rect::new(inner.x, inner.y + 2, inner.width, 1);
    let mins = (eff as u64) / 60;
    let secs = (eff as u64) % 60;
    let hun = ((eff - eff.floor()) * 100.0) as u64 % 100;
    let el_str = format!("{mins:02}:{secs:02}.{hun:02} ");
    let tot_str = if st.duration > 0.0 {
        format!(" {}", format_seconds(st.duration))
    } else {
        " --:--".to_string()
    };
    let s_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(el_str.len() as u16),
            Constraint::Min(10),
            Constraint::Length(tot_str.len() as u16),
        ])
        .split(r2);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("{mins:02}:{secs:02}"), Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD)),
            Span::styled(format!(".{hun:02} "), Style::default().fg(c(t.muted)).bg(bg_c)),
        ])),
        s_cols[0],
    );
    draw_seek_bar(f, st, t, s_cols[1], eff);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(tot_str, Style::default().fg(c(t.muted)).bg(bg_c)))),
        s_cols[2],
    );

    // Row 4: Single clean transport + DSP strip
    let r4_y = (inner.y + 4).min(area.y + area.height - 1);
    let is_fav = st
        .current_track
        .as_ref()
        .map(|tr| st.favourites.iter().any(|fv| fv.id == tr.id))
        .unwrap_or(false);
    let play_lbl = if st.is_playing && !st.is_paused {
        " ⏸ PAUSE "
    } else {
        " ▶ PLAY "
    };
    let loop_lbl = match st.loop_mode {
        crate::models::LoopMode::Off => " → FLOW ",
        crate::models::LoopMode::LoopOne => " ↻ LOOP 1 ",
        crate::models::LoopMode::StopAfterOne => " ■ STOP 1 ",
    };
    let xf_lbl = if st.crossfade_seconds > 0 {
        format!(" XF {}s ", st.crossfade_seconds)
    } else {
        " XF ".to_string()
    };
    let sp_lbl = if (st.speed - 1.0).abs() >= 0.01 {
        format!(" {:.2}× ", st.speed)
    } else {
        " 1× ".to_string()
    };
    let eq_lbl = if st.eq_preset != "flat" {
        format!(" EQ {} ", get_eq_preset(&st.eq_preset).label.to_ascii_uppercase())
    } else {
        " EQ ".to_string()
    };

    let chips: Vec<(String, (u8, u8, u8), (u8, u8, u8), ClickAction)> = vec![
        (
            if is_fav { " ♥ ".into() } else { " ♡ ".into() },
            if is_fav { t.foreground } else { t.muted },
            if is_fav { t.secondary } else { t.chip },
            ClickAction::ToggleFav,
        ),
        (" ⏮ ".into(), t.foreground, t.chip, ClickAction::PrevTrack),
        (play_lbl.into(), t.ink, t.accent, ClickAction::TogglePlay),
        (" ⏭ ".into(), t.foreground, t.chip, ClickAction::NextTrack),
        (
            loop_lbl.into(),
            if st.loop_mode != crate::models::LoopMode::Off { t.ink } else { t.muted },
            if st.loop_mode != crate::models::LoopMode::Off { t.accent } else { t.chip },
            ClickAction::CycleLoop,
        ),
        (
            xf_lbl,
            if st.crossfade_seconds > 0 { t.ink } else { t.muted },
            if st.crossfade_seconds > 0 { t.primary } else { t.chip },
            ClickAction::CycleCrossfade,
        ),
        (
            " NORM ".into(),
            if st.loudness_norm { t.ink } else { t.muted },
            if st.loudness_norm { t.accent } else { t.chip },
            ClickAction::ToggleLoudness,
        ),
        (
            sp_lbl,
            if (st.speed - 1.0).abs() >= 0.01 { t.ink } else { t.muted },
            if (st.speed - 1.0).abs() >= 0.01 { t.primary } else { t.chip },
            ClickAction::CycleSpeed,
        ),
        (
            eq_lbl,
            if st.eq_preset != "flat" { t.ink } else { t.muted },
            if st.eq_preset != "flat" { t.primary } else { t.chip },
            ClickAction::CycleEq,
        ),
        (
            " SKIP ".into(),
            if st.skip_silence { t.ink } else { t.muted },
            if st.skip_silence { t.accent } else { t.chip },
            ClickAction::ToggleSkipSilence,
        ),
        (
            " L LYRICS ".into(),
            if st.side_panel == SidePanelMode::Lyrics { t.ink } else { t.muted },
            if st.side_panel == SidePanelMode::Lyrics { t.accent } else { t.chip },
            ClickAction::ToggleSidePanel(SidePanelMode::Lyrics),
        ),
        (
            " O QUEUE ".into(),
            if st.side_panel == SidePanelMode::Queue { t.ink } else { t.muted },
            if st.side_panel == SidePanelMode::Queue { t.accent } else { t.chip },
            ClickAction::ToggleSidePanel(SidePanelMode::Queue),
        ),
        (
            " D TINT ".into(),
            if st.dynamic_tint { t.ink } else { t.muted },
            if st.dynamic_tint { t.primary } else { t.chip },
            ClickAction::ToggleTint,
        ),
    ];

    let total_w: u16 = chips.iter().map(|c_| c_.0.chars().count() as u16 + 1).sum();
    let mut cx = inner.x + inner.width.saturating_sub(total_w) / 2;
    let mut row_spans = Vec::new();
    let lead = cx.saturating_sub(inner.x);
    if lead > 0 {
        row_spans.push(Span::styled(" ".repeat(lead as usize), Style::default().bg(bg_c)));
    }
    for (lbl, fg, bg, act) in chips {
        let w = lbl.chars().count() as u16;
        if cx + w > inner.x + inner.width {
            break;
        }
        row_spans.push(Span::styled(lbl, Style::default().fg(c(fg)).bg(c(bg)).add_modifier(Modifier::BOLD)));
        push_click(st, Rect::new(cx, r4_y, w, 1), act);
        row_spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        cx += w + 1;
    }
    f.render_widget(Paragraph::new(Line::from(row_spans)), Rect::new(inner.x, r4_y, inner.width, 1));
}

fn draw_side_panel(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);
    let inner = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), area.height);
    if inner.height < 4 {
        return;
    }

    let hdr = Rect::new(inner.x, inner.y, inner.width, 1);
    let title = match st.side_panel {
        SidePanelMode::Lyrics => "LYRICS",
        SidePanelMode::Queue => "UP NEXT",
        SidePanelMode::None => return,
    };
    let mut h_spans = vec![
        Span::styled("┌─ ", Style::default().fg(c(t.muted)).bg(bg_c)),
        Span::styled(title, Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD)),
    ];
    if st.side_panel == SidePanelMode::Lyrics && !st.lyrics.source.is_empty() {
        h_spans.push(Span::styled("  ", Style::default().bg(bg_c)));
        h_spans.push(Span::styled(
            format!(" {} ", st.lyrics.source),
            Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD),
        ));
        if st.lyrics_offset_ms != 0 {
            h_spans.push(Span::styled(
                format!("  {:+.2}s", st.lyrics_offset_ms as f64 / 1000.0),
                Style::default().fg(c(t.primary)).bg(bg_c),
            ));
        }
    }
    f.render_widget(Paragraph::new(Line::from(h_spans)), hdr);
    let close_rect = Rect::new(hdr.x + hdr.width.saturating_sub(3), hdr.y, 3, 1);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(" × ", Style::default().fg(c(t.subtext)).bg(c(t.chip))))),
        close_rect,
    );
    push_click(st, close_rect, ClickAction::ToggleSidePanel(st.side_panel));

    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height.saturating_sub(2));
    if st.side_panel == SidePanelMode::Queue {
        if st.queue.is_empty() {
            f.render_widget(
                Paragraph::new(Line::from(Span::styled("queue is empty · autoplay active", Style::default().fg(c(t.muted)))))
                    .centered(),
                body,
            );
            return;
        }
        let pal_mode = if t.name.to_ascii_lowercase().contains("walzer") {
            "walzer"
        } else {
            "oxide"
        };
        let max_q = st.queue.len().min(body.height as usize);
        for idx in 0..max_q {
            let hue = track_hue(idx + 1, pal_mode);
            let ry = body.y + idx as u16;
            let (title, artist, dur) = {
                let tr = &st.queue[idx];
                (tr.title.clone(), tr.artist.clone(), tr.display_duration())
            };
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("● ", Style::default().fg(c(hue)).bg(bg_c)),
                    Span::styled(format!("{:02} ", idx + 1), Style::default().fg(c(t.muted)).bg(bg_c)),
                    Span::styled(
                        title,
                        Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(if idx == 0 {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                    ),
                    Span::styled(format!(" · {artist} {dur}"), Style::default().fg(c(t.muted)).bg(bg_c)),
                ])),
                Rect::new(body.x, ry, body.width, 1),
            );
            push_click(st, Rect::new(body.x, ry, body.width, 1), ClickAction::JumpQueue(idx));
        }
        return;
    }

    // Lyrics rendering with decaying word-sync highlight
    if st.lyrics_loading {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled("fetching synced lyrics…", Style::default().fg(c(t.muted))))).centered(),
            body,
        );
        return;
    }
    if st.lyrics.lines.is_empty() {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled("no lyrics found for this track", Style::default().fg(c(t.muted))))).centered(),
            body,
        );
        return;
    }

    let visible_rows = body.height as usize;
    let active_idx = st.active_lyric_idx.unwrap_or(0);
    let start_idx = active_idx.saturating_sub(visible_rows / 3);
    for (row_offset, idx) in (start_idx..st.lyrics.lines.len()).take(visible_rows).enumerate() {
        let line = &st.lyrics.lines[idx];
        let ry = body.y + row_offset as u16;
        let is_cur = st.active_lyric_idx == Some(idx);
        let rich = if !st.lyrics.synced {
            Line::from(Span::styled(line.text.clone(), Style::default().fg(c(t.foreground)).bg(bg_c)))
        } else if is_cur {
            if !line.words.is_empty() {
                let mut sp = vec![Span::styled("▸ ", Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD))];
                for (wi, w) in line.words.iter().enumerate() {
                    if wi > 0 {
                        sp.push(Span::styled(" ", Style::default().bg(bg_c)));
                    }
                    let st_w = if st.active_word_idx == Some(wi) {
                        Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD)
                    } else if st.active_word_idx.map(|aw| wi < aw).unwrap_or(false) {
                        let fg = st
                            .word_lit_ts
                            .get(&(idx, wi))
                            .map(|ts| {
                                let age = (ts.elapsed().as_secs_f32() / 0.45).clamp(0.0, 1.0);
                                lerp_rgb(t.foreground, t.accent, 0.4 + 0.6 * (1.0 - age))
                            })
                            .unwrap_or(t.accent);
                        Style::default().fg(c(fg)).bg(bg_c).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(c(t.subtext)).bg(bg_c)
                    };
                    sp.push(Span::styled(w.text.clone(), st_w));
                }
                Line::from(sp)
            } else {
                Line::from(Span::styled(
                    format!("▸ {}", line.text),
                    Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD),
                ))
            }
        } else {
            let dist = st.active_lyric_idx.map(|a| a.abs_diff(idx)).unwrap_or(10);
            let fg = if dist == 1 {
                lerp_rgb(t.muted, t.foreground, 0.72)
            } else if dist == 2 {
                lerp_rgb(t.muted, t.foreground, 0.32)
            } else {
                t.muted
            };
            Line::from(Span::styled(format!("  {}", line.text), Style::default().fg(c(fg)).bg(bg_c)))
        };
        let line_ms = line.time_ms;
        f.render_widget(Paragraph::new(rich), Rect::new(body.x, ry, body.width, 1));
        if let Some(ms) = line_ms {
            push_click(st, Rect::new(body.x, ry, body.width, 1), ClickAction::SeekToSec(ms as f64 / 1000.0));
        }
    }
}

fn draw_main_view(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    f.render_widget(Block::default().style(Style::default().bg(bg_c)), area);
    let inner = Rect::new(
        area.x + 2,
        area.y + 1,
        area.width.saturating_sub(4),
        area.height.saturating_sub(1),
    );
    if inner.height < 5 || inner.width < 20 {
        return;
    }

    let (hdr_title, sub_tabs): (&str, Vec<&str>) = match st.active_view {
        ViewId::Home => ("HOME", vec!["For You", "Recent", "Quick Picks", "Charts & Mixes"]),
        ViewId::Explore => ("EXPLORE", vec!["New Releases", "Trending", "Moods & Genres"]),
        ViewId::MoodDetail => (&st.mood_title, vec![]),
        ViewId::Radio => ("SONG RADIO", vec![]),
        ViewId::PlaylistDetail => (&st.detail_title, vec![]),
        ViewId::ArtistDetail => (
            st.artist_detail.as_ref().map(|a| a.name.as_str()).unwrap_or("ARTIST"),
            vec!["Top Songs", "Albums & Singles"],
        ),
        ViewId::Search => ("SEARCH", vec!["Songs", "Albums", "Artists", "Playlists"]),
        ViewId::Library => ("LIBRARY", vec!["Liked Songs", "Recently Played", "Top Artists"]),
        ViewId::Queue => ("QUEUE", vec![]),
        ViewId::Stats => ("REPLAY STATS", vec!["This Month", "Today", "All Time"]),
        ViewId::Settings => ("SETTINGS · CONSOLE BAY", vec![]),
        ViewId::NowPlaying => return,
    };

    let mut top_rows_needed = 3u16;
    if st.active_view == ViewId::Search {
        top_rows_needed = 5;
    } else if st.active_view == ViewId::Stats {
        top_rows_needed = 6;
    } else if st.active_view == ViewId::Settings {
        top_rows_needed = 6;
    }
    top_rows_needed = top_rows_needed.min(inner.height.saturating_sub(2));
    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(top_rows_needed), Constraint::Min(2)])
        .split(inner);

    // Row 0: Section badge + clickable sub-tabs + item telemetry counter
    let mut h_spans = vec![
        Span::styled("┌─ ", Style::default().fg(c(t.muted)).bg(bg_c)),
        Span::styled(
            hdr_title.to_ascii_uppercase(),
            Style::default()
                .fg(c(t.foreground))
                .bg(bg_c)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::default().bg(bg_c)),
    ];
    let mut hx = split[0].x + 5 + hdr_title.chars().count() as u16;
    let active_st = st.active_subtab();
    for (ti, tab_lbl) in sub_tabs.iter().enumerate() {
        let act = ti == active_st;
        let pill = format!(" {tab_lbl} ");
        let w = pill.chars().count() as u16;
        if hx + w >= split[0].x + split[0].width {
            break;
        }
        h_spans.push(Span::styled(
            pill,
            if act {
                Style::default()
                    .fg(c(t.ink))
                    .bg(c(t.accent))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(c(t.subtext)).bg(c(t.chip))
            },
        ));
        push_click(st, Rect::new(hx, split[0].y, w, 1), ClickAction::SubTab(ti));
        h_spans.push(Span::styled(" ", Style::default().bg(bg_c)));
        hx += w + 1;
    }

    let total_dur_s: u64 = st.active_tracks().iter().map(|tr| tr.duration_seconds).sum();
    let count_badge = if !st.active_tracks().is_empty() {
        let n = st.active_tracks().len();
        if total_dur_s > 0 {
            format!(" {n} tracks · {} ", format_seconds(total_dur_s as f64))
        } else {
            format!(" {n} tracks ")
        }
    } else {
        match st.active_view {
            ViewId::Settings => format!(" {} · {} ", t.name.to_ascii_uppercase(), t.mode.to_ascii_uppercase()),
            ViewId::Stats => format!(" {} ", st.stats_summary.period.to_ascii_uppercase()),
            _ => String::new(),
        }
    };
    if !count_badge.is_empty() {
        let bw = count_badge.chars().count() as u16;
        if hx + bw + 2 <= split[0].x + split[0].width {
            let gap = split[0].x + split[0].width - hx - bw;
            h_spans.push(Span::styled(" ".repeat(gap as usize), Style::default().bg(bg_c)));
            h_spans.push(Span::styled(
                count_badge,
                Style::default().fg(c(t.subtext)).bg(c(t.surface)),
            ));
        }
    }
    f.render_widget(
        Paragraph::new(Line::from(h_spans)),
        Rect::new(split[0].x, split[0].y, split[0].width, 1),
    );

    // Row 1: Context telemetry & keybind ribbon
    let hint_y = split[0].y + 1;
    if hint_y < split[0].y + split[0].height {
        let (ctx_left, ctx_right): (String, &str) = match st.active_view {
            ViewId::Home => (
                match st.home_tab {
                    0 => "curated stream picks & radio seeds".into(),
                    1 => format!("{} recently played local history", st.home_recent.len()),
                    2 => "quick-mix singles & rising tracks".into(),
                    _ => format!("{} curated playlists & charts", st.home_playlists.len()),
                },
                "enter play · a queue · R radio · u refresh",
            ),
            ViewId::Explore => (
                match st.explore_tab {
                    0 => format!("{} fresh albums & EPs", st.explore_albums.len()),
                    1 => format!("{} charting singles", st.explore_trending.len()),
                    _ => format!("{} mood & genre stations", st.explore_moods.len()),
                },
                "enter open · P play all",
            ),
            ViewId::PlaylistDetail | ViewId::MoodDetail => (
                if st.detail_subtitle.is_empty() {
                    "collection breakdown".into()
                } else {
                    st.detail_subtitle.clone()
                },
                "P play all · A queue all · a append",
            ),
            ViewId::ArtistDetail => {
                let subs = st
                    .artist_detail
                    .as_ref()
                    .map(|a| a.subscribers.as_str())
                    .unwrap_or("");
                (
                    if subs.is_empty() {
                        format!("{} top tracks · {} releases", st.artist_songs.len(), st.artist_albums.len())
                    } else {
                        format!("{subs} · {} tracks · {} releases", st.artist_songs.len(), st.artist_albums.len())
                    },
                    "[ / ] switch · P play all",
                )
            }
            ViewId::Radio => (
                st.radio_seed
                    .as_ref()
                    .map(|s| format!("seed: {} · {}", s.title, s.artist))
                    .unwrap_or_else(|| "press R on any track to spin endless radio".into()),
                "P play radio · A append queue",
            ),
            ViewId::Search => (
                if is_spotify_playlist_url(&st.search_query) {
                    "spotify playlist url detected — press enter to import".into()
                } else {
                    "press / to focus query · supports songs, albums, artists & Spotify URLs".into()
                },
                "[ / ] filter · enter play/open",
            ),
            ViewId::Library => (
                format!(
                    "{} liked songs · {} history · {} top artists",
                    st.favourites.len(),
                    st.home_recent.len(),
                    st.stats_summary.top_artists.len()
                ),
                "f toggle ♥ · [ / ] tab · A queue all",
            ),
            ViewId::Queue => (
                if st.queue.is_empty() {
                    "no upcoming tracks queued".into()
                } else {
                    format!("{} queued next · shuffle & reorder ready", st.queue.len())
                },
                "J/K reorder · d remove · S shuffle · c clear",
            ),
            ViewId::Stats => (
                "local listening telemetry across Rust audio sessions".into(),
                "[ / ] period · enter replay track",
            ),
            ViewId::Settings => (
                "in-process Rust PCM / Opus / Symphonia DSP console".into(),
                "enter toggle/cycle · T theme · v spectrum",
            ),
            ViewId::NowPlaying => (String::new(), ""),
        };

        let left_w = split[0].width.saturating_sub(ctx_right.chars().count() as u16 + 3) as usize;
        let clipped_l: String = ctx_left.chars().take(left_w).collect();
        let pad_w = split[0]
            .width
            .saturating_sub(clipped_l.chars().count() as u16 + ctx_right.chars().count() as u16);
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(clipped_l, Style::default().fg(c(t.subtext)).bg(bg_c)),
                Span::styled(" ".repeat(pad_w as usize), Style::default().bg(bg_c)),
                Span::styled(ctx_right, Style::default().fg(c(t.muted)).bg(bg_c)),
            ])),
            Rect::new(split[0].x, hint_y, split[0].width, 1),
        );
    }

    if st.active_view == ViewId::Search && split[0].height >= 4 {
        let srect = Rect::new(split[0].x, split[0].y + 3, split[0].width, 1);
        let sbg = if st.search_focused { c(t.hover) } else { c(t.surface) };
        let is_sp = is_spotify_playlist_url(&st.search_query);
        let content = if st.search_query.is_empty() && !st.search_focused {
            Line::from(Span::styled(
                " /  search songs, albums, artists, or paste Spotify playlist URL… ",
                Style::default().fg(c(t.muted)).bg(sbg),
            ))
        } else {
            let mut spans = vec![
                Span::styled(
                    if is_sp { " SPOTIFY ▸ " } else { " / " },
                    Style::default()
                        .fg(c(if is_sp { t.success } else { t.accent }))
                        .bg(sbg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(st.search_query.clone(), Style::default().fg(c(t.foreground)).bg(sbg)),
            ];
            if st.search_focused {
                spans.push(Span::styled("█", Style::default().fg(c(t.accent)).bg(sbg)));
            }
            Line::from(spans)
        };
        f.render_widget(Paragraph::new(content).style(Style::default().bg(sbg)), srect);
        push_click(st, srect, ClickAction::FocusSearch);
    }

    if st.active_view == ViewId::Stats && split[0].height >= 5 {
        let ov = Rect::new(split[0].x, split[0].y + 2, split[0].width, 1);
        let hrs = st.stats_summary.total_seconds / 3600.0;
        let mins = (st.stats_summary.total_seconds % 3600.0) / 60.0;
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!(" {} ", st.stats_summary.period.to_ascii_uppercase()),
                    Style::default().fg(c(t.ink)).bg(c(t.primary)).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  {} plays", st.stats_summary.total_plays),
                    Style::default().fg(c(t.accent)).bg(bg_c).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  ·  {:.0}h {:.0}m listened", hrs.floor(), mins),
                    Style::default().fg(c(t.foreground)).bg(bg_c),
                ),
                Span::styled(
                    format!(
                        "  ·  {} tracks  ·  {} artists",
                        st.stats_summary.unique_tracks, st.stats_summary.unique_artists
                    ),
                    Style::default().fg(c(t.muted)).bg(bg_c),
                ),
            ])),
            ov,
        );
        let hg = Rect::new(split[0].x, split[0].y + 3, split[0].width, 1);
        let peak_h = st
            .stats_summary
            .hourly_seconds
            .iter()
            .copied()
            .fold(1.0f64, f64::max);
        let glyphs = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        let mut hspans = vec![Span::styled("24H ", Style::default().fg(c(t.muted)).bg(bg_c))];
        for (hr, &sec) in st.stats_summary.hourly_seconds.iter().enumerate() {
            let r = (sec / peak_h) as f32;
            let gi = ((r * 7.0).round() as usize).min(7);
            let col = if sec <= 0.1 {
                t.border
            } else {
                lerp_rgb(t.primary, t.accent, r)
            };
            hspans.push(Span::styled(
                format!("{}", glyphs[gi]),
                Style::default().fg(c(col)).bg(bg_c),
            ));
            let gap = if hr % 6 == 5 && hr < 23 { "│" } else { " " };
            hspans.push(Span::styled(gap, Style::default().fg(c(t.chip)).bg(bg_c)));
        }
        f.render_widget(Paragraph::new(Line::from(hspans)), hg);
        let tick_y = split[0].y + 4;
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "    00          06          12          18          23h",
                Style::default().fg(c(t.border)).bg(bg_c),
            ))),
            Rect::new(split[0].x, tick_y, split[0].width, 1),
        );
    }

    if st.active_view == ViewId::Settings && split[0].height >= 5 {
        draw_settings_eq_monitor(
            f,
            st,
            t,
            Rect::new(split[0].x, split[0].y + 2, split[0].width, 3),
        );
    }

    // Bottom separator rule of header strip
    let rule_y = split[0].y + split[0].height.saturating_sub(1);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "─".repeat(split[0].width as usize),
            Style::default().fg(c(t.border)).bg(bg_c),
        ))),
        Rect::new(split[0].x, rule_y, split[0].width, 1),
    );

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

    // Dual-pane Replay Stats dashboard on wide terminals
    if st.active_view == ViewId::Stats && body.width >= 96 && !st.stats_summary.top_artists.is_empty() {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(62), Constraint::Length(2), Constraint::Min(28)])
            .split(body);
        draw_active_table(f, st, t, cols[0]);
        draw_top_artists_card(f, st, t, cols[2]);
        return;
    }

    draw_active_table(f, st, t, body);
}

fn draw_settings_eq_monitor(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let sbg = c(t.surface);
    f.render_widget(Block::default().style(Style::default().bg(sbg)), area);
    let preset = get_eq_preset(&st.eq_preset);
    let mut lines: Vec<Line> = Vec::new();

    // Line 0: EQ title + 7 bands dB bars
    let mut band_spans = vec![
        Span::styled(
            format!(" 7-BAND EQ · {:<14} ", preset.label.to_ascii_uppercase()),
            Style::default().fg(c(t.ink)).bg(c(t.primary)).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::default().bg(sbg)),
    ];
    let glyphs = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    for (idx, (&hz, &g)) in EQ_BANDS_HZ.iter().zip(preset.gains_db.iter()).enumerate() {
        let norm = ((g + 6.0) / 12.0).clamp(0.0, 1.0) as f32;
        let gi = (norm * 7.0).round() as usize;
        let col = if g > 0.5 {
            t.accent
        } else if g < -0.5 {
            t.secondary
        } else {
            t.muted
        };
        let hz_lbl = if hz >= 1000 {
            format!("{}k", hz / 1000)
        } else {
            format!("{hz}")
        };
        if idx > 0 {
            band_spans.push(Span::styled("  ", Style::default().bg(sbg)));
        }
        band_spans.push(Span::styled(format!("{hz_lbl}:"), Style::default().fg(c(t.muted)).bg(sbg)));
        band_spans.push(Span::styled(
            format!("{} {:+.1}", glyphs[gi], g),
            Style::default().fg(c(col)).bg(sbg).add_modifier(Modifier::BOLD),
        ));
    }
    lines.push(Line::from(band_spans));

    // Line 1: Active DSP bus summary
    let norm_badge = if st.loudness_norm { "ON" } else { "OFF" };
    let sil_badge = if st.skip_silence { "ON" } else { "OFF" };
    lines.push(Line::from(vec![
        Span::styled(" ENGINE ", Style::default().fg(c(t.muted)).bg(sbg)),
        Span::styled("IN-PROCESS RUST CPAL+SYMPHONIA+LIBOPUS", Style::default().fg(c(t.success)).bg(sbg).add_modifier(Modifier::BOLD)),
        Span::styled("  ·  SPEED ", Style::default().fg(c(t.muted)).bg(sbg)),
        Span::styled(format!("{:.2}×", st.speed), Style::default().fg(c(t.foreground)).bg(sbg).add_modifier(Modifier::BOLD)),
        Span::styled("  ·  CROSSFADE ", Style::default().fg(c(t.muted)).bg(sbg)),
        Span::styled(
            if st.crossfade_seconds > 0 { format!("{}s", st.crossfade_seconds) } else { "GAPLESS".into() },
            Style::default().fg(c(t.accent)).bg(sbg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  ·  NORM:{norm_badge}  SILENCE:{sil_badge}"), Style::default().fg(c(t.subtext)).bg(sbg)),
    ]));

    f.render_widget(Paragraph::new(lines), area);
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
        let name: String = ar.name.chars().take(16).collect();
        let meta = format!("{:>2}× {:>3.0}m", ar.play_count, ar.listen_seconds / 60.0);
        lines.push(Line::from(vec![
            Span::styled(format!(" {:>2}. ", i + 1), Style::default().fg(c(t.muted)).bg(sbg)),
            Span::styled(format!("{name:<16} "), Style::default().fg(c(t.foreground)).bg(sbg)),
            Span::styled("█".repeat(bar_w.max(1)), Style::default().fg(c(lerp_rgb(t.primary, t.accent, ratio))).bg(sbg)),
            Span::styled(format!(" {meta}"), Style::default().fg(c(t.subtext)).bg(sbg)),
        ]));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_loader(f: &mut Frame, st: &UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let sp = frames[st.anim.loader_frame % frames.len()];
    let mut canvas = BrailleCanvas::new(26, 3);
    let mut pts = Vec::new();
    for x in 0..canvas.px_w {
        let u = x as f32 / (canvas.px_w - 1).max(1) as f32;
        let step = ((u * 12.0 - st.anim.loader_frame as f32 * 0.28).sin() + 1.0) * 1.5;
        let y_val = step.round() / 3.0;
        let py = ((1.0 - y_val) * (canvas.px_h - 2) as f32).round() as isize + 1;
        pts.push((x as isize, py.clamp(0, canvas.px_h as isize - 1)));
    }
    for (i, w) in pts.windows(2).enumerate() {
        let col = if ((i / 6) + (st.anim.loader_frame / 3)) % 2 == 0 {
            t.accent
        } else {
            t.primary
        };
        canvas.line(w[0].0, w[0].1, w[1].0, w[0].1, col, 2);
        if w[1].1 != w[0].1 {
            canvas.line(w[1].0, w[0].1, w[1].0, w[1].1, col, 2);
        }
    }
    let wave = canvas.to_lines(t.panel, t.accent);
    let mut lines = Vec::new();
    let pad_y = area.height.saturating_sub(6) / 2;
    for _ in 0..pad_y {
        lines.push(Line::from(""));
    }
    lines.push(
        Line::from(vec![
            Span::styled("⊕ ", Style::default().fg(c(t.primary)).bg(bg_c)),
            Span::styled(format!("{sp}  LOADING STREAM DATA"), Style::default().fg(c(t.foreground)).bg(bg_c).add_modifier(Modifier::BOLD)),
        ])
        .centered(),
    );
    lines.push(Line::from(""));
    for wrow in wave {
        lines.push(
            Line::from(
                wrow.into_iter()
                    .map(|(ch, fg)| Span::styled(ch.to_string(), Style::default().fg(fg).bg(bg_c)))
                    .collect::<Vec<_>>(),
            )
            .centered(),
        );
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_active_table(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let bg_c = c(t.panel);
    let cursor = st.current_cursor();
    let mut rows: Vec<Row> = Vec::new();
    let mut headers: Vec<&str> = vec!["#", "TITLE", "ARTIST", "TIME"];
    let mut widths: Vec<Constraint> = vec![
        Constraint::Length(4),
        Constraint::Percentage(52),
        Constraint::Percentage(34),
        Constraint::Length(7),
    ];

    let tracks = st.active_tracks();
    if !tracks.is_empty()
        || matches!(st.active_view, ViewId::Queue | ViewId::Radio | ViewId::PlaylistDetail)
        || (st.active_view == ViewId::Home && st.home_tab != 3)
        || (st.active_view == ViewId::Library && st.library_tab != 2)
        || (st.active_view == ViewId::Explore && st.explore_tab == 1)
        || (st.active_view == ViewId::Search && st.search_tab == 0)
        || (st.active_view == ViewId::ArtistDetail && st.artist_tab == 0)
    {
        let cur_id = st.current_track.as_ref().map(|tr| tr.id.as_str()).unwrap_or("");
        let is_q = st.active_view == ViewId::Queue;
        let pal_mode = if t.name.to_ascii_lowercase().contains("walzer") {
            "walzer"
        } else {
            "oxide"
        };
        for (i, tr) in tracks.iter().enumerate() {
            let is_cur = !cur_id.is_empty() && tr.id == cur_id;
            let is_fav = st.favourites.iter().any(|f| f.id == tr.id);
            let num_cell = if is_cur {
                Line::from(Span::styled(
                    "▶  ",
                    Style::default().fg(c(t.accent)).add_modifier(Modifier::BOLD),
                ))
            } else if is_q {
                let hue = track_hue(i + 1, pal_mode);
                Line::from(vec![
                    Span::styled("●", Style::default().fg(c(hue))),
                    Span::styled(format!("{:>2}", i + 1), Style::default().fg(c(t.muted))),
                ])
            } else {
                Line::from(Span::styled(format!("{:>2}", i + 1), Style::default().fg(c(t.muted))))
            };
            let title_line = if is_fav {
                Line::from(vec![
                    Span::styled("♥ ", Style::default().fg(c(t.secondary))),
                    Span::styled(
                        tr.title.clone(),
                        if is_cur {
                            Style::default().fg(c(t.accent)).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(c(t.foreground))
                        },
                    ),
                ])
            } else {
                Line::from(Span::styled(
                    tr.title.clone(),
                    if is_cur {
                        Style::default().fg(c(t.accent)).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(c(t.foreground))
                    },
                ))
            };
            rows.push(Row::new(vec![
                num_cell,
                title_line,
                Line::from(Span::styled(tr.artist.clone(), Style::default().fg(c(t.subtext)))),
                Line::from(Span::styled(tr.display_duration(), Style::default().fg(c(t.muted)))),
            ]));
        }
    } else if (st.active_view == ViewId::Home && st.home_tab == 3)
        || st.active_view == ViewId::MoodDetail
        || (st.active_view == ViewId::Search && st.search_tab == 3)
    {
        headers = vec!["#", "PLAYLIST", "CURATOR"];
        widths = vec![Constraint::Length(4), Constraint::Percentage(62), Constraint::Percentage(34)];
        let list = match st.active_view {
            ViewId::Home => &st.home_playlists,
            ViewId::MoodDetail => &st.mood_playlists,
            _ => &st.search_playlists,
        };
        for (i, pl) in list.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:>2}", i + 1)),
                Line::from(pl.title.clone()),
                Line::from(Span::styled(pl.author.clone(), Style::default().fg(c(t.muted)))),
            ]));
        }
    } else if (st.active_view == ViewId::Explore && st.explore_tab == 0)
        || (st.active_view == ViewId::Search && st.search_tab == 1)
        || (st.active_view == ViewId::ArtistDetail && st.artist_tab == 1)
    {
        headers = vec!["#", "ALBUM", "ARTIST"];
        widths = vec![Constraint::Length(4), Constraint::Percentage(60), Constraint::Percentage(36)];
        let list = match st.active_view {
            ViewId::Explore => &st.explore_albums,
            ViewId::ArtistDetail => &st.artist_albums,
            _ => &st.search_albums,
        };
        for (i, al) in list.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:>2}", i + 1)),
                Line::from(al.title.clone()),
                Line::from(Span::styled(al.artist.clone(), Style::default().fg(c(t.subtext)))),
            ]));
        }
    } else if st.active_view == ViewId::Explore && st.explore_tab == 2 {
        headers = vec!["#", "MOOD / GENRE", "TYPE"];
        widths = vec![Constraint::Length(4), Constraint::Percentage(64), Constraint::Percentage(30)];
        for (i, m) in st.explore_moods.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:>2}", i + 1)),
                Line::from(m.title.clone()),
                Line::from(Span::styled(m.category_type.clone(), Style::default().fg(c(t.muted)))),
            ]));
        }
    } else if st.active_view == ViewId::Search && st.search_tab == 2 {
        headers = vec!["#", "ARTIST", "INFO"];
        widths = vec![Constraint::Length(4), Constraint::Percentage(64), Constraint::Percentage(30)];
        for (i, ar) in st.search_artists.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:>2}", i + 1)),
                Line::from(ar.name.clone()),
                Line::from(Span::styled("Artist", Style::default().fg(c(t.muted)))),
            ]));
        }
    } else if st.active_view == ViewId::Library && st.library_tab == 2 {
        headers = vec!["#", "ARTIST", "LISTENS"];
        widths = vec![Constraint::Length(4), Constraint::Percentage(64), Constraint::Percentage(30)];
        for (i, ar) in st.stats_summary.top_artists.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:>2}", i + 1)),
                Line::from(ar.name.clone()),
                Line::from(Span::styled(
                    format!("{}× · {:.0}m", ar.play_count, ar.listen_seconds / 60.0),
                    Style::default().fg(c(t.muted)),
                )),
            ]));
        }
    } else if st.active_view == ViewId::Stats {
        headers = vec!["#", "TOP TRACK", "ARTIST", "PLAYS"];
        widths = vec![Constraint::Length(4), Constraint::Percentage(46), Constraint::Percentage(32), Constraint::Length(14)];
        for (i, ts) in st.stats_summary.top_tracks.iter().enumerate() {
            rows.push(Row::new(vec![
                Line::from(format!("{:>2}", i + 1)),
                Line::from(ts.track.title.clone()),
                Line::from(Span::styled(ts.track.artist.clone(), Style::default().fg(c(t.subtext)))),
                Line::from(Span::styled(
                    format!("{}× {:.0}m", ts.play_count, ts.listen_seconds / 60.0),
                    Style::default().fg(c(t.accent)),
                )),
            ]));
        }
    } else if st.active_view == ViewId::Settings {
        headers = vec!["#", "CONTROL", "STATE", "KEY / NOTE"];
        widths = vec![
            Constraint::Length(4),
            Constraint::Percentage(42),
            Constraint::Length(18),
            Constraint::Percentage(34),
        ];
        let s = &st.settings;
        let items = [
            ("autoplay related tracks", if s.autoplay { "ON" } else { "OFF" }, "auto-queue radio when queue ends"),
            ("crossfade duration", if st.crossfade_seconds > 0 { "ACTIVE" } else { "GAPLESS" }, "hotkey [x] · 0 / 3 / 6s"),
            ("loudness normalization", if st.loudness_norm { "ON" } else { "OFF" }, "hotkey [N] · target replay gain"),
            ("playback speed", "ADJUST", "hotkey [C] · 0.75× .. 2.0×"),
            ("equalizer preset", get_eq_preset(&st.eq_preset).label, "hotkey [E] · 7-band RBJ biquad"),
            ("skip silence", if st.skip_silence { "ON" } else { "OFF" }, "hotkey [M] · -42dBFS RMS gate"),
            ("nerd stats (codec / cache)", if st.show_nerd_stats { "ON" } else { "OFF" }, "bitrate + cache telemetry"),
            ("dynamic album accent tint", if st.dynamic_tint { "ON" } else { "OFF" }, "hotkey [D] · cover-art accent"),
            ("navigation sidebar", if st.show_sidebar { "ON" } else { "OFF" }, "hotkey [b] · toggle left rail"),
            ("spectrum analyzer", if st.visualizer_on { "ON" } else { "OFF" }, "hotkey [v] · in-process realfft"),
            ("visual theme", match s.theme_mode.as_str() { "omarchy" => "OMARCHY", "walzer" => "WALZER", _ => "OXIDE 26" }, "hotkey [T] · cycle appearance"),
            ("discord rich presence", if s.discord_rpc { "ON" } else { "OFF" }, "local Unix IPC activity"),
            ("mpris2 desktop bridge", if s.mpris_enabled { "ON" } else { "OFF" }, "media keys & Waybar/Omarchy sync"),
            ("listenbrainz scrobbling", if s.scrobble_enabled { "ON" } else { "OFF" }, "scrobble plays after 50%"),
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
                Line::from(format!("{:>2}", i + 1)),
                Line::from(*lbl),
                Line::from(Span::styled(
                    format!("▸ {val}"),
                    Style::default().fg(c(vcol)).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(*note, Style::default().fg(c(t.muted)))),
            ]));
        }
    }

    if rows.is_empty() {
        let empty_msg = match st.active_view {
            ViewId::Search => "press / to search songs, albums, artists, or paste a Spotify URL",
            ViewId::Queue => "queue is empty — press a or i on any track to queue next",
            ViewId::Radio => "press R on any highlighted track to generate an endless radio",
            _ => "nothing here yet — press / to search or u to refresh",
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(empty_msg, Style::default().fg(c(t.muted)))))
                .centered(),
            area,
        );
        return;
    }

    let total_rows = rows.len();
    let sel = cursor.min(total_rows.saturating_sub(1));
    let mut header_cells: Vec<Span> = headers
        .into_iter()
        .map(|h| Span::styled(h, Style::default().fg(c(t.muted)).add_modifier(Modifier::BOLD)))
        .collect();
    if let Some(last) = header_cells.pop() {
        let pos_tag = format!("{} [{}/{}]", last.content, sel + 1, total_rows);
        header_cells.push(Span::styled(pos_tag, Style::default().fg(c(t.subtext)).add_modifier(Modifier::BOLD)));
    }
    let header_row = Row::new(header_cells).height(1);

    let table = Table::new(rows, widths)
        .header(header_row)
        .style(Style::default().bg(bg_c).fg(c(t.foreground)))
        .row_highlight_style(
            Style::default()
                .bg(c(t.hover))
                .fg(c(t.accent))
                .add_modifier(Modifier::BOLD),
        );

    let mut tstate = TableState::default().with_selected(Some(sel));
    f.render_stateful_widget(table, area, &mut tstate);

    let offset = tstate.offset();
    for vi in 0..(area.height.saturating_sub(1) as usize) {
        let r_idx = offset + vi;
        if r_idx >= total_rows {
            break;
        }
        push_click(
            st,
            Rect::new(area.x, area.y + 1 + vi as u16, area.width, 1),
            ClickAction::SelectTableRow(r_idx),
        );
    }
}

fn draw_help_modal(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let w = 76.min(area.width.saturating_sub(4));
    let h = 24.min(area.height.saturating_sub(4));
    let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    f.render_widget(Clear, rect);
    f.render_widget(Block::default().style(Style::default().bg(c(t.surface))), rect);
    let inner = Rect::new(rect.x + 2, rect.y + 1, rect.width.saturating_sub(4), rect.height.saturating_sub(2));
    let bindings = [
        ("space", "play / pause", "j / k", "move down / up"),
        ("n / p", "next / previous track", "J / K", "reorder queue"),
        ("← / →", "seek -5s / +5s", "[ / ]", "switch sub-tab / period"),
        ("+ / -", "volume up / down", "enter", "play / open highlighted"),
        ("l / x", "loop mode / crossfade", "a / i", "append / play next"),
        ("N / C", "loudness / speed", "A / P", "queue all / play all"),
        ("E / M", "7-band EQ / skip silence", "R", "start song radio"),
        ("Z", "sleep timer (15..60m)", "g / G", "open artist / album"),
        ("L / O", "toggle lyrics / up-next", "I / f", "song info / favourite ♥"),
        ("< / >", "lyrics timing -/+0.25s", "d / S / c", "remove / shuffle / clear"),
        ("w / m", "audio dossier / minimize", "/", "focus search / Spotify URL"),
        ("T / b / v", "cycle theme / sidebar / eq", "? / Q", "help / quit"),
    ];
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                format!(" KEYBINDINGS · {} ", t.name.to_ascii_uppercase()),
                Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "   BUILT-IN RUST AUDIO ENGINE",
                Style::default().fg(c(t.success)).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(Span::styled("─".repeat(inner.width as usize), Style::default().fg(c(t.border)))),
    ];
    for (k1, d1, k2, d2) in bindings {
        lines.push(Line::from(vec![
            Span::styled(format!("{k1:<9}"), Style::default().fg(c(t.primary)).add_modifier(Modifier::BOLD)),
            Span::styled(format!("{d1:<24}"), Style::default().fg(c(t.foreground))),
            Span::styled("│ ", Style::default().fg(c(t.border))),
            Span::styled(format!("{k2:<9}"), Style::default().fg(c(t.primary)).add_modifier(Modifier::BOLD)),
            Span::styled(d2, Style::default().fg(c(t.foreground))),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("press ? or esc or click anywhere to close", Style::default().fg(c(t.muted)))));
    f.render_widget(Paragraph::new(lines), inner);
    push_click(st, rect, ClickAction::CloseModal);
}

fn draw_song_info_modal(f: &mut Frame, st: &mut UiAppState, t: &ThemeColors, area: Rect) {
    let w = 72.min(area.width.saturating_sub(4));
    let h = 23.min(area.height.saturating_sub(4));
    let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    f.render_widget(Clear, rect);
    f.render_widget(Block::default().style(Style::default().bg(c(t.surface))), rect);
    let inner = Rect::new(rect.x + 2, rect.y + 1, rect.width.saturating_sub(4), rect.height.saturating_sub(2));
    let mut lines = vec![
        Line::from(Span::styled(" SONG INFO & STUDIO CREDITS ", Style::default().fg(c(t.ink)).bg(c(t.accent)).add_modifier(Modifier::BOLD))),
        Line::from(Span::styled("─".repeat(inner.width as usize), Style::default().fg(c(t.border)))),
    ];
    let fallback_album = st.current_track.as_ref().map(|tr| tr.album.as_str()).unwrap_or("");
    if let Some(tr) = &st.current_track {
        lines.push(Line::from(Span::styled(tr.title.clone(), Style::default().fg(c(t.foreground)).add_modifier(Modifier::BOLD))));
        lines.push(Line::from(Span::styled(tr.artist.clone(), Style::default().fg(c(t.primary)))));
        lines.push(Line::from(""));
    }
    if let Some(info) = &st.song_info {
        let alb = if !info.album.is_empty() { info.album.as_str() } else if !fallback_album.is_empty() { fallback_album } else { "—" };
        let rel = if info.release_date.is_empty() { "—" } else { info.release_date.as_str() };
        let codec = if info.codec_info.is_empty() { st.format_nerd_stats() } else { info.codec_info.clone() };
        lines.push(Line::from(vec![
            Span::styled("ALBUM     ", Style::default().fg(c(t.muted))),
            Span::styled(alb.to_string(), Style::default().fg(c(t.foreground))),
            Span::styled("   RELEASED  ", Style::default().fg(c(t.muted))),
            Span::styled(rel.to_string(), Style::default().fg(c(t.subtext))),
        ]));
        if !info.views.is_empty() || !info.likes.is_empty() || !info.comments.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("STATS     ", Style::default().fg(c(t.muted))),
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
            Span::styled("STREAM    ", Style::default().fg(c(t.muted))),
            Span::styled(codec, Style::default().fg(c(t.success))),
        ]));
        lines.push(Line::from(Span::styled("─".repeat(inner.width as usize), Style::default().fg(c(t.border)))));
        for cr in info.credits.iter().take(7) {
            lines.push(Line::from(vec![
                Span::styled(format!("{:<15}", cr.role), Style::default().fg(c(t.primary))),
                Span::styled(cr.text.clone(), Style::default().fg(c(t.foreground))),
            ]));
        }
    } else {
        let alb = if fallback_album.is_empty() { "—" } else { fallback_album };
        lines.push(Line::from(vec![
            Span::styled("ALBUM     ", Style::default().fg(c(t.muted))),
            Span::styled(alb.to_string(), Style::default().fg(c(t.foreground))),
        ]));
        lines.push(Line::from(vec![
            Span::styled("STREAM    ", Style::default().fg(c(t.muted))),
            Span::styled(st.format_nerd_stats(), Style::default().fg(c(t.success))),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("fetching studio credits…", Style::default().fg(c(t.muted)))));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("press I, q, or esc to close", Style::default().fg(c(t.muted)))));
    f.render_widget(Paragraph::new(lines), inner);
    push_click(st, rect, ClickAction::CloseModal);
}
