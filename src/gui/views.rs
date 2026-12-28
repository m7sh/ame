use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

use crate::equalizer::{EQ_BANDS_HZ, EQ_PRESETS, compute_preamp_db, get_eq_preset};
use crate::gui::widgets::{
    Icon, draw_artwork, draw_fullscreen_scrubber, draw_lcd_scrubber, draw_spectrum,
    draw_track_row, draw_volume_slider, draw_vu_meters, icon_button, loop_icon, paint_glass_pill,
    paint_icon, paint_mesh_backdrop, paint_rounded_texture, truncate_to_width,
};
use crate::gui::{AmeApp, ModalMode, ViewId};
use crate::models::{Album, Artist, LoopMode, Playlist, Track, format_seconds};
use crate::player::{CROSSFADE_PRESETS, SPEED_PRESETS};
use crate::theme::{c32, c32a};

/// BitChord / Apple Music left glass navigation sidebar (`--web-navigation-width: 248px`).
pub fn draw_sidebar(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.panel))
        .stroke(Stroke::new(1.0, c32a(t.border, 90)))
        .inner_margin(Margin::symmetric(12, 16));
    egui::Panel::left("ame_sidebar")
        .resizable(false)
        .exact_size(248.0)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            // BitChord top-left brand header (logo mark + bold wordmark)
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                let (badge_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                ui.painter().rect_filled(badge_r, CornerRadius::same(7), c32(t.accent));
                ui.painter().text(
                    badge_r.center(),
                    Align2::CENTER_CENTER,
                    "雨",
                    FontId::proportional(14.5),
                    Color32::WHITE,
                );
                ui.label(
                    RichText::new("ame")
                        .size(20.0)
                        .strong()
                        .color(c32(t.foreground)),
                );
            });
            ui.add_space(16.0);

            ScrollArea::vertical()
                .id_salt("sidebar_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Primary section (mirrors BitChord Sidebar `PRIMARY`)
                    nav_item(app, ui, Icon::Search, "Search", ViewId::Search, None);
                    nav_item(app, ui, Icon::Home, "Home", ViewId::Home, None);
                    nav_item(app, ui, Icon::Explore, "New", ViewId::Explore, None);
                    nav_item(app, ui, Icon::Radio, "Radio", ViewId::Radio, None);

                    ui.add_space(14.0);
                    nav_section_label(ui, "Library", &t);
                    let fav_badge = if app.favourites.is_empty() {
                        None
                    } else {
                        Some(app.favourites.len().to_string())
                    };
                    nav_item(app, ui, Icon::Library, "Liked Songs", ViewId::Library, fav_badge);
                    nav_item(app, ui, Icon::Stats, "Replay", ViewId::Stats, None);

                    ui.add_space(14.0);
                    nav_section_label(ui, "Studio", &t);
                    let q_badge = if app.queue.is_empty() {
                        None
                    } else {
                        Some(app.queue.len().to_string())
                    };
                    nav_item(app, ui, Icon::Queue, "Playing Next", ViewId::Queue, q_badge);
                    nav_item(app, ui, Icon::Eq, "Equalizer", ViewId::Equalizer, None);
                });

            // Bottom strip (mirrors BitChord Sidebar bottom Account + Settings gear)
            ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                ui.horizontal(|ui| {
                    let pill_w = (ui.available_width() - 36.0).max(100.0);
                    let pill_resp = ui.add(
                        egui::Button::new(
                            RichText::new(truncate_to_width(&t.name, 18.0))
                                .size(11.5)
                                .color(c32(t.subtext)),
                        )
                        .fill(c32(t.surface))
                        .stroke(Stroke::new(1.0, c32a(t.border, 85)))
                        .corner_radius(CornerRadius::same(14))
                        .min_size(vec2(pill_w, 28.0)),
                    );
                    if pill_resp
                        .on_hover_text("Click to cycle theme (BitChord / Light / Omarchy / Beatline / Oxide / Walzer)")
                        .clicked()
                    {
                        app.cycle_theme();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let gear_col = if app.active_view == ViewId::Settings {
                            c32(t.accent)
                        } else {
                            c32(t.subtext)
                        };
                        if icon_button(ui, 28.0, Icon::Settings, gear_col, c32(t.hover), "Settings").clicked() {
                            app.navigate_to(ViewId::Settings);
                        }
                    });
                });
                if app.sleep_remaining_s > 0 {
                    ui.add_space(4.0);
                    let mins = (app.sleep_remaining_s + 59) / 60;
                    ui.label(
                        RichText::new(format!("Sleep timer · {mins}m left"))
                            .size(11.0)
                            .color(c32(t.warning)),
                    );
                }
            });
        });
}

fn nav_section_label(ui: &mut Ui, label: &str, t: &crate::theme::ThemeColors) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(
            RichText::new(label)
                .size(12.0)
                .strong()
                .color(c32(t.subtext)),
        );
    });
    ui.add_space(4.0);
}

fn nav_item(
    app: &mut AmeApp,
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    target: ViewId,
    badge: Option<String>,
) {
    let t = &app.theme_mgr.current_theme;
    let active = app.active_view == target;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    // BitChord sidebar row: 11px radius, 10% primary fill when active, keyColor icon!
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(11), c32a(t.foreground, 26));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(11), c32a(t.foreground, 13));
    }
    let icon_col = if active { c32(t.accent) } else { c32(t.subtext) };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(17.0, 17.0)),
        icon,
        icon_col,
    );
    ui.painter().text(
        pos2(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        c32(if active { t.foreground } else { t.foreground }),
    );
    if let Some(b) = badge {
        ui.painter().text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            b,
            FontId::monospace(10.5),
            c32(t.muted),
        );
    }
    if resp.clicked() {
        app.navigate_to(target);
    }
}

/// Slim BitChord-style top navigation & search bar.
pub fn draw_top_bar(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.background))
        .inner_margin(Margin::symmetric(24, 10));
    egui::Panel::top("ame_topbar")
        .resizable(false)
        .exact_size(54.0)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if icon_button(
                    ui,
                    28.0,
                    Icon::Sidebar,
                    c32(if app.show_sidebar { t.subtext } else { t.muted }),
                    c32(t.hover),
                    "Toggle sidebar (Ctrl+B)",
                )
                .clicked()
                {
                    app.toggle_sidebar();
                }
                if icon_button(
                    ui,
                    28.0,
                    Icon::Back,
                    c32(if app.back_stack.is_empty() { t.muted } else { t.foreground }),
                    c32(t.hover),
                    "Back",
                )
                .clicked()
                {
                    app.go_back();
                }
                if icon_button(
                    ui,
                    28.0,
                    Icon::Forward,
                    c32(if app.forward_stack.is_empty() { t.muted } else { t.foreground }),
                    c32(t.hover),
                    "Forward",
                )
                .clicked()
                {
                    app.go_forward();
                }

                ui.add_space(10.0);
                let right_reserve = 138.0;
                let search_w = (ui.available_width() - right_reserve).clamp(150.0, 440.0);
                let mut submit = false;
                Frame::new()
                    .fill(c32(t.surface))
                    .stroke(Stroke::new(
                        1.0,
                        if app.search_has_focus {
                            c32(t.accent)
                        } else {
                            c32a(t.border, 90)
                        },
                    ))
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            paint_icon(ui.painter(), ir, Icon::Search, c32(t.muted));
                            let edit = TextEdit::singleline(&mut app.search_query)
                                .hint_text("Search songs, albums, artists, or Spotify playlist URL…")
                                .frame(Frame::NONE)
                                .desired_width((search_w - 46.0).max(90.0))
                                .text_color(c32(t.foreground));
                            let resp = ui.add(edit);
                            app.search_has_focus = resp.has_focus();
                            if app.focus_search_next {
                                resp.request_focus();
                                app.focus_search_next = false;
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                submit = true;
                            }
                            if !app.search_query.is_empty()
                                && icon_button(ui, 18.0, Icon::Close, c32(t.muted), c32(t.hover), "Clear").clicked()
                            {
                                app.search_query.clear();
                            }
                        });
                    });
                if submit {
                    app.trigger_search();
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(
                        ui,
                        28.0,
                        Icon::RightPanel,
                        c32(if app.show_right_panel { t.accent } else { t.subtext }),
                        c32(t.hover),
                        "Toggle Playing Next panel (Q)",
                    )
                    .clicked()
                    {
                        app.toggle_right_panel();
                    }
                    if icon_button(ui, 28.0, Icon::Help, c32(t.subtext), c32(t.hover), "Keyboard shortcuts (?)").clicked() {
                        app.modal = ModalMode::Help;
                    }
                    if icon_button(ui, 28.0, Icon::Refresh, c32(t.subtext), c32(t.hover), "Refresh picks").clicked() {
                        app.refresh_home();
                    }
                    if app.is_any_loading() {
                        ui.add(egui::Spinner::new().size(15.0).color(c32(t.accent)));
                    }
                });
            });
        });
}

/// BitChord's slide-in right glass Up Next panel (`--side-panel-width: 300px`).
pub fn draw_right_panel(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.panel))
        .stroke(Stroke::new(1.0, c32a(t.border, 90)))
        .inner_margin(Margin::symmetric(14, 16));
    egui::Panel::right("ame_up_next_panel")
        .resizable(true)
        .default_size(304.0)
        .min_size(260.0)
        .max_size(390.0)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Playing Next")
                        .size(16.0)
                        .strong()
                        .color(c32(t.foreground)),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, 24.0, Icon::Close, c32(t.muted), c32(t.hover), "Close panel (Q)").clicked() {
                        app.toggle_right_panel();
                    }
                    if icon_button(ui, 24.0, Icon::Trash, c32(t.muted), c32(t.hover), "Clear queue").clicked() {
                        app.clear_queue();
                    }
                    if icon_button(
                        ui,
                        24.0,
                        Icon::Shuffle,
                        c32(if app.shuffled { t.foreground } else { t.muted }),
                        c32(t.hover),
                        "Shuffle / Unshuffle",
                    )
                    .clicked()
                    {
                        app.toggle_shuffle();
                    }
                });
            });
            let total_s: u64 = app.queue.iter().map(|x| x.duration_seconds).sum();
            let meta = if total_s > 0 {
                format!("{} songs · {}", app.queue.len(), format_seconds(total_s as f64))
            } else {
                format!("{} songs", app.queue.len())
            };
            ui.label(RichText::new(meta).size(11.5).color(c32(t.muted)));
            ui.add_space(10.0);

            ScrollArea::vertical()
                .id_salt("up_next_side_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if app.queue.is_empty() {
                        ui.add_space(32.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Queue is empty")
                                    .size(14.0)
                                    .strong()
                                    .color(c32(t.subtext)),
                            );
                            ui.label(
                                RichText::new(if app.settings.autoplay {
                                    "Autoplay will add matching tracks."
                                } else {
                                    "Add songs to play next."
                                })
                                .size(11.5)
                                .color(c32(t.muted)),
                            );
                        });
                    } else {
                        let q = app.queue.clone();
                        let q_len = q.len();
                        for (i, qt) in q.into_iter().enumerate() {
                            app.ensure_artwork(&qt);
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                            let hov = resp.hovered() || ui.rect_contains_pointer(r);
                            if hov {
                                ui.painter().rect_filled(r, CornerRadius::same(7), c32(t.hover));
                            }
                            let ar = Rect::from_center_size(pos2(r.left() + 24.0, r.center().y), vec2(38.0, 38.0));
                            if let Some(tex) = app.textures.get(&qt.id) {
                                paint_rounded_texture(ui, ar, tex, 5);
                            } else {
                                ui.painter().rect_filled(ar, CornerRadius::same(5), c32(t.surface));
                            }
                            let right_pad = if hov { 72.0 } else { 44.0 };
                            let text_w = (r.width() - 52.0 - right_pad).max(60.0);
                            ui.painter().text(
                                pos2(r.left() + 50.0, r.center().y - 7.5),
                                Align2::LEFT_CENTER,
                                truncate_to_width(&qt.title, text_w / 7.0),
                                FontId::proportional(12.5),
                                c32(t.foreground),
                            );
                            ui.painter().text(
                                pos2(r.left() + 50.0, r.center().y + 8.5),
                                Align2::LEFT_CENTER,
                                truncate_to_width(&qt.artist, text_w / 6.3),
                                FontId::proportional(11.0),
                                c32(t.muted),
                            );
                            let mut hit_child = false;
                            if hov {
                                let mut bx = r.right() - 16.0;
                                let rm = Rect::from_center_size(pos2(bx, r.center().y), vec2(22.0, 22.0));
                                let rmr = ui.allocate_rect(rm, Sense::click());
                                paint_icon(ui.painter(), rm.shrink(5.0), Icon::Close, c32(t.danger));
                                if rmr.on_hover_text("Remove").clicked() {
                                    app.handle_track_action(crate::gui::widgets::TrackRowAction::Remove, &qt, &[], i, true);
                                    hit_child = true;
                                }
                                bx -= 24.0;
                                if i + 1 < q_len {
                                    let dn = Rect::from_center_size(pos2(bx, r.center().y), vec2(22.0, 22.0));
                                    let dnr = ui.allocate_rect(dn, Sense::click());
                                    paint_icon(ui.painter(), dn.shrink(5.0), Icon::ArrowDown, c32(t.subtext));
                                    if dnr.clicked() {
                                        app.handle_track_action(crate::gui::widgets::TrackRowAction::MoveDown, &qt, &app.queue.clone(), i, true);
                                        hit_child = true;
                                    }
                                    bx -= 22.0;
                                }
                                if i > 0 {
                                    let up = Rect::from_center_size(pos2(bx, r.center().y), vec2(22.0, 22.0));
                                    let upr = ui.allocate_rect(up, Sense::click());
                                    paint_icon(ui.painter(), up.shrink(5.0), Icon::ArrowUp, c32(t.subtext));
                                    if upr.clicked() {
                                        app.handle_track_action(crate::gui::widgets::TrackRowAction::MoveUp, &qt, &app.queue.clone(), i, true);
                                        hit_child = true;
                                    }
                                }
                            } else {
                                ui.painter().text(
                                    pos2(r.right() - 8.0, r.center().y),
                                    Align2::RIGHT_CENTER,
                                    qt.display_duration(),
                                    FontId::monospace(10.0),
                                    c32(t.muted),
                                );
                            }
                            if resp.clicked() && !hit_child {
                                app.play_from_queue(i);
                            }
                        }
                    }
                    ui.add_space(92.0);
                });
        });
}

/// BitChord's iconic floating Liquid Glass player pill (`668px × 58px`, `bottom: 18px`).
pub fn draw_floating_player_pill(app: &mut AmeApp, ctx: &egui::Context) {
    let t = app.theme_mgr.current_theme.clone();
    let time_sec = ctx.input(|i| i.time);
    let screen = ctx.content_rect();

    // Shift center smoothly into the visible canvas between sidebar and optional right panel
    let left_inset = if app.show_sidebar { 248.0 } else { 0.0 };
    let right_inset = if app.show_right_panel { 304.0 } else { 0.0 };
    let avail_center_w = (screen.width() - left_inset - right_inset - 32.0).max(320.0);
    let pill_w = avail_center_w.min(720.0);
    let pill_h = 58.0;
    let center_x = screen.left() + left_inset + (screen.width() - left_inset - right_inset) * 0.5;
    let pill_rect = Rect::from_center_size(
        pos2(center_x, screen.bottom() - 18.0 - pill_h * 0.5),
        vec2(pill_w, pill_h),
    );

    egui::Area::new(egui::Id::new("ame_floating_player_pill"))
        .fixed_pos(pill_rect.min)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_min_size(pill_rect.size());
            ui.set_max_size(pill_rect.size());
            paint_glass_pill(ui.painter(), pill_rect, 29, &t);

            // Inner 3-column layout matching BitChord `PlayerBar.tsx`
            let inner = pill_rect.shrink2(vec2(14.0, 4.0));
            let transport_w = 152.0;
            let right_w = (if pill_w >= 620.0 { 196.0f32 } else { 116.0f32 }).min(inner.width() * 0.34);
            let lcd_rect = Rect::from_min_max(
                pos2(inner.left() + transport_w + 10.0, inner.top()),
                pos2(inner.right() - right_w - 10.0, inner.bottom()),
            );

            // ── LEFT: Transport controls (Shuffle, Prev, Play/Pause, Next, Repeat) ──
            let tr_rect = Rect::from_min_size(inner.min, vec2(transport_w, inner.height()));
            ui.scope_builder(egui::UiBuilder::new().max_rect(tr_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // BitChord rule: active Shuffle & Repeat are primary white, never loud red
                    if icon_button(
                        ui,
                        26.0,
                        Icon::Shuffle,
                        c32(if app.shuffled { t.foreground } else { t.muted }),
                        c32a(t.foreground, 22),
                        "Shuffle (S)",
                    )
                    .clicked()
                    {
                        app.toggle_shuffle();
                    }
                    if icon_button(ui, 26.0, Icon::Prev, c32(t.foreground), c32a(t.foreground, 22), "Previous (P)").clicked() {
                        app.prev_track();
                    }
                    let play_now = app.is_playing && !app.is_paused;
                    if app.is_buffering {
                        let (sr, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                        ui.scope_builder(egui::UiBuilder::new().max_rect(sr), |ui| {
                            ui.centered_and_justified(|ui| {
                                ui.add(egui::Spinner::new().size(18.0).color(c32(t.foreground)));
                            });
                        });
                        if resp.on_hover_text("Loading… (click to pause)").clicked() {
                            app.toggle_pause();
                        }
                    } else if icon_button(
                        ui,
                        30.0,
                        if play_now { Icon::Pause } else { Icon::Play },
                        c32(t.foreground),
                        c32a(t.foreground, 26),
                        "Play / Pause (Space)",
                    )
                    .clicked()
                    {
                        app.toggle_pause();
                    }
                    if icon_button(ui, 26.0, Icon::Next, c32(t.foreground), c32a(t.foreground, 22), "Next (N)").clicked() {
                        app.next_track();
                    }
                    let loop_on = app.loop_mode != LoopMode::Off;
                    if icon_button(
                        ui,
                        26.0,
                        loop_icon(app.loop_mode),
                        c32(if loop_on { t.foreground } else { t.muted }),
                        c32a(t.foreground, 22),
                        &format!("Loop: {} (L)", app.loop_mode.label()),
                    )
                    .clicked()
                    {
                        app.cycle_loop();
                    }
                });
            });

            // ── CENTER: BitChord LCD (Artwork + Title/Artist + Thin bottom scrubber) ──
            let has_track = app.current_track.is_some();
            if let Some(tr) = app.current_track.clone() {
                let (seek_hit, scrub_active) = draw_lcd_scrubber(
                    ui,
                    lcd_rect,
                    app.pos,
                    app.duration,
                    app.is_buffering,
                    &mut app.dragging_seek_frac,
                    &t,
                    time_sec,
                );
                if let Some(secs) = seek_hit {
                    app.seek_to(secs);
                }

                let art_r = Rect::from_min_size(
                    pos2(lcd_rect.left(), lcd_rect.center().y - 20.0),
                    vec2(36.0, 36.0),
                );
                let art_resp = ui.allocate_rect(art_r, Sense::click());
                if let Some(tex) = app.textures.get(&tr.id) {
                    paint_rounded_texture(ui, art_r, tex, 6);
                } else {
                    ui.painter().rect_filled(art_r, CornerRadius::same(6), c32(t.surface));
                    ui.painter().text(art_r.center(), Align2::CENTER_CENTER, "♪", FontId::proportional(14.0), c32(t.muted));
                }
                if art_resp.hovered() || ui.rect_contains_pointer(lcd_rect) {
                    ui.painter().rect_filled(
                        art_r,
                        CornerRadius::same(6),
                        Color32::from_rgba_unmultiplied(0, 0, 0, 125),
                    );
                    paint_icon(ui.painter(), art_r.shrink(10.0), Icon::Expand, Color32::WHITE);
                }
                let text_rect = Rect::from_min_max(
                    pos2(art_r.right() + 10.0, lcd_rect.top() + 3.0),
                    pos2(lcd_rect.right(), lcd_rect.bottom() - 12.0),
                );
                let text_resp = ui.allocate_rect(text_rect, Sense::click());
                let text_alpha = if scrub_active { 65 } else { 255 };
                let text_w = text_rect.width().max(60.0);
                let badge = if app.settings.show_nerd_stats {
                    app.current_stream
                        .as_ref()
                        .map(|s| format!("{} {}", s.codec.to_ascii_uppercase(), s.kbps))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let badge_reserve = if badge.is_empty() { 0.0 } else { badge.len() as f32 * 5.8 + 16.0 };
                let title_str = truncate_to_width(&tr.title, (text_w - badge_reserve) / 7.1);
                ui.painter().text(
                    pos2(text_rect.left(), text_rect.center().y - 7.5),
                    Align2::LEFT_CENTER,
                    &title_str,
                    FontId::proportional(13.0),
                    c32a(t.foreground, text_alpha),
                );
                if !badge.is_empty() && !scrub_active {
                    let br = Rect::from_min_size(
                        pos2((text_rect.left() + title_str.chars().count() as f32 * 6.9 + 8.0).min(text_rect.right() - badge_reserve + 4.0), text_rect.center().y - 14.0),
                        vec2(badge_reserve - 6.0, 14.0),
                    );
                    if br.right() <= text_rect.right() + 2.0 {
                        ui.painter().rect_filled(br, CornerRadius::same(3), c32a(t.foreground, 22));
                        ui.painter().text(br.center(), Align2::CENTER_CENTER, badge, FontId::monospace(8.5), c32(t.subtext));
                    }
                }
                ui.painter().text(
                    pos2(text_rect.left(), text_rect.center().y + 8.0),
                    Align2::LEFT_CENTER,
                    truncate_to_width(&tr.artist, text_w / 6.3),
                    FontId::proportional(11.5),
                    c32a(t.subtext, text_alpha),
                );
                if (art_resp.on_hover_text("Open Now Playing (F)").clicked() || text_resp.clicked()) && has_track {
                    app.full_screen_player = true;
                }
            } else {
                ui.painter().text(
                    lcd_rect.center(),
                    Align2::CENTER_CENTER,
                    "雨  ame · select a song to play",
                    FontId::proportional(12.5),
                    c32(t.muted),
                );
            }

            // ── RIGHT: Heart, Up Next side panel, EQ, Volume ──
            let right_rect = Rect::from_min_max(
                pos2(inner.right() - right_w, inner.top()),
                inner.max,
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if pill_w >= 620.0 {
                        if let Some(nv) = draw_volume_slider(ui, app.volume, &t) {
                            app.set_volume(nv);
                        }
                    }
                    if icon_button(
                        ui,
                        24.0,
                        if app.volume == 0 { Icon::VolumeMute } else { Icon::VolumeHigh },
                        c32(if app.volume == 0 { t.danger } else { t.subtext }),
                        c32a(t.foreground, 22),
                        "Mute / Unmute (M)",
                    )
                    .clicked()
                    {
                        app.toggle_mute();
                    }
                    if icon_button(
                        ui,
                        24.0,
                        Icon::Queue,
                        c32(if app.show_right_panel { t.accent } else { t.subtext }),
                        c32a(t.foreground, 22),
                        "Playing Next (Q)",
                    )
                    .clicked()
                    {
                        app.toggle_right_panel();
                    }
                    if icon_button(
                        ui,
                        24.0,
                        Icon::Eq,
                        c32(if app.eq_preset != "flat" { t.accent } else { t.subtext }),
                        c32a(t.foreground, 22),
                        "Equalizer",
                    )
                    .clicked()
                    {
                        app.navigate_to(ViewId::Equalizer);
                    }
                    if let Some(tr) = app.current_track.clone() {
                        let is_fav = app.is_fav(&tr.id);
                        if icon_button(
                            ui,
                            24.0,
                            if is_fav { Icon::HeartFilled } else { Icon::Heart },
                            c32(if is_fav { t.accent } else { t.subtext }),
                            c32a(t.foreground, 22),
                            "Like / Unlike",
                        )
                        .clicked()
                        {
                            app.toggle_fav(&tr);
                        }
                    }
                });
            });
        });
}

/// BitChord's immersive Full-Screen Ambient Mesh Player (`FullScreenPlayer.tsx`).
pub fn draw_fullscreen_player(app: &mut AmeApp, ui: &mut Ui, ctx: &egui::Context) {
    let t = app.theme_mgr.current_theme.clone();
    let time_sec = ctx.input(|i| i.time);
    let full_rect = ctx.content_rect();
    paint_mesh_backdrop(ui.painter(), full_rect, app.theme_mgr.mesh_palette, time_sec);

    // Top collapse chevron pill
    let top_rect = Rect::from_min_size(full_rect.min, vec2(full_rect.width(), 56.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_rect), |ui| {
        ui.centered_and_justified(|ui| {
            let (btn_r, resp) = ui.allocate_exact_size(vec2(52.0, 28.0), Sense::click());
            ui.painter().rect_filled(
                btn_r,
                CornerRadius::same(14),
                Color32::from_rgba_unmultiplied(255, 255, 255, if resp.hovered() { 42 } else { 20 }),
            );
            paint_icon(ui.painter(), btn_r.shrink(6.0), Icon::Collapse, Color32::WHITE);
            if resp.on_hover_text("Close full screen (Esc / F)").clicked() {
                app.full_screen_player = false;
            }
        });
    });

    let body = full_rect.shrink2(vec2(64.0, 64.0));
    let left_w = (body.width() * 0.44).clamp(300.0, 460.0);
    let right_w = (body.width() - left_w - 56.0).max(260.0);
    let left_rect = Rect::from_min_size(body.min, vec2(left_w, body.height()));
    let right_rect = Rect::from_min_size(pos2(body.right() - right_w, body.top()), vec2(right_w, body.height()));

    // ── LEFT COLUMN: Hero HD Cover + Title/Artist + Scrubber + Large Transport + Volume ──
    ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
        ui.vertical_centered(|ui| {
            let art_side = (left_w - 24.0).min((body.height() - 230.0).max(220.0)).max(200.0);
            let cur_opt = app.current_track.clone();
            let tex = cur_opt.as_ref().and_then(|tr| app.textures.get(&tr.id));
            let label = cur_opt.as_ref().map(|x| x.title.as_str()).unwrap_or("ame");
            let (art_r, _) = ui.allocate_exact_size(vec2(art_side, art_side), Sense::hover());
            // Soft ambient drop shadow behind hero artwork
            ui.painter().rect_filled(
                art_r.expand(6.0).translate(vec2(0.0, 12.0)),
                CornerRadius::same(18),
                Color32::from_rgba_unmultiplied(0, 0, 0, 95),
            );
            if let Some(tx) = tex {
                paint_rounded_texture(ui, art_r, tx, 12);
            } else {
                ui.painter().rect_filled(art_r, CornerRadius::same(12), Color32::from_rgba_unmultiplied(255, 255, 255, 18));
                ui.painter().text(art_r.center(), Align2::CENTER_CENTER, label.chars().next().unwrap_or('♪').to_string(), FontId::proportional(48.0), Color32::from_rgba_unmultiplied(255, 255, 255, 120));
            }

            ui.add_space(22.0);
            if let Some(tr) = cur_opt {
                ui.horizontal(|ui| {
                    let meta_w = (art_side - 64.0).max(120.0);
                    ui.allocate_ui(vec2(meta_w, 48.0), |ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(truncate_to_width(&tr.title, meta_w / 9.8))
                                    .size(21.0)
                                    .strong()
                                    .color(Color32::from_rgb(245, 245, 247)),
                            );
                            let sub = if tr.album.is_empty() {
                                tr.artist.clone()
                            } else {
                                format!("{} — {}", tr.artist, tr.album)
                            };
                            ui.label(
                                RichText::new(truncate_to_width(&sub, meta_w / 7.2))
                                    .size(14.5)
                                    .color(Color32::from_rgba_unmultiplied(255, 255, 255, 165)),
                            );
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, 30.0, Icon::Info, Color32::from_rgba_unmultiplied(255, 255, 255, 180), Color32::from_rgba_unmultiplied(255, 255, 255, 28), "Song Info & Credits").clicked() {
                            app.open_song_info();
                        }
                        let is_fav = app.is_fav(&tr.id);
                        if icon_button(
                            ui,
                            30.0,
                            if is_fav { Icon::HeartFilled } else { Icon::Heart },
                            if is_fav { c32(t.accent) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 180) },
                            Color32::from_rgba_unmultiplied(255, 255, 255, 28),
                            "Like / Unlike",
                        )
                        .clicked()
                        {
                            app.toggle_fav(&tr);
                        }
                    });
                });
            }

            ui.add_space(16.0);
            let q_badge = if app.settings.show_nerd_stats {
                app.format_nerd_stats()
            } else {
                String::new()
            };
            if let Some(target) = draw_fullscreen_scrubber(
                ui,
                app.pos,
                app.duration,
                app.is_buffering,
                &q_badge,
                &mut app.dragging_seek_frac,
                &t,
                time_sec,
            ) {
                app.seek_to(target);
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let row_w = 34.0 * 2.0 + 46.0 * 2.0 + 54.0 + 18.0 * 4.0;
                let pad = ((ui.available_width() - row_w) * 0.5).max(0.0);
                ui.add_space(pad);
                ui.spacing_mut().item_spacing.x = 18.0;
                let on_dark_dim = Color32::from_rgba_unmultiplied(255, 255, 255, 130);
                let hov_bg = Color32::from_rgba_unmultiplied(255, 255, 255, 26);
                if icon_button(ui, 34.0, Icon::Shuffle, if app.shuffled { Color32::WHITE } else { on_dark_dim }, hov_bg, "Shuffle").clicked() {
                    app.toggle_shuffle();
                }
                if icon_button(ui, 46.0, Icon::Prev, Color32::WHITE, hov_bg, "Previous").clicked() {
                    app.prev_track();
                }
                let play_now = app.is_playing && !app.is_paused;
                if icon_button(ui, 54.0, if play_now { Icon::Pause } else { Icon::Play }, Color32::WHITE, hov_bg, "Play / Pause").clicked() {
                    app.toggle_pause();
                }
                if icon_button(ui, 46.0, Icon::Next, Color32::WHITE, hov_bg, "Next").clicked() {
                    app.next_track();
                }
                if icon_button(ui, 34.0, loop_icon(app.loop_mode), if app.loop_mode != LoopMode::Off { Color32::WHITE } else { on_dark_dim }, hov_bg, "Loop").clicked() {
                    app.cycle_loop();
                }
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let pad = ((ui.available_width() - 126.0) * 0.5).max(0.0);
                ui.add_space(pad);
                if icon_button(
                    ui,
                    24.0,
                    if app.volume == 0 { Icon::VolumeMute } else { Icon::VolumeHigh },
                    Color32::from_rgba_unmultiplied(255, 255, 255, 175),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                    "Mute",
                )
                .clicked()
                {
                    app.toggle_mute();
                }
                if let Some(nv) = draw_volume_slider(ui, app.volume, &t) {
                    app.set_volume(nv);
                }
            });
        });
    });

    // ── RIGHT COLUMN: Live Spectrum & VU | Up Next queue ──
    ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (idx, lbl) in [(0, "Spectrum & VU"), (1, "Playing Next")] {
                let active = app.fullscreen_tab == idx;
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(lbl)
                                .size(12.5)
                                .color(if active { Color32::BLACK } else { Color32::from_rgba_unmultiplied(255, 255, 255, 195) }),
                        )
                        .fill(if active {
                            Color32::from_rgb(245, 245, 247)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 24)
                        })
                        .corner_radius(CornerRadius::same(16))
                        .min_size(vec2(0.0, 30.0)),
                    )
                    .clicked()
                {
                    app.fullscreen_tab = idx;
                }
            }
        });
        ui.add_space(18.0);
        if app.fullscreen_tab == 0 {
            draw_spectrum(ui, (right_rect.height() * 0.42).clamp(150.0, 260.0), &app.spectrum_bands, &app.spectrum_peaks, &t);
            ui.add_space(16.0);
            draw_vu_meters(ui, app.left_db, app.right_db, app.peak_left_db, app.peak_right_db, &t);
            ui.add_space(18.0);
            if app.settings.show_nerd_stats {
                let stats = app.format_nerd_stats();
                if !stats.is_empty() {
                    ui.label(
                        RichText::new(format!("AUDIO STREAM  ·  {stats}"))
                            .font(FontId::monospace(11.0))
                            .color(Color32::from_rgba_unmultiplied(255, 255, 255, 165)),
                    );
                }
            }
        } else {
            ScrollArea::vertical()
                .id_salt("fs_up_next")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let q = app.queue.clone();
                    if q.is_empty() {
                        ui.label(
                            RichText::new("Queue is empty")
                                .size(14.0)
                                .color(Color32::from_rgba_unmultiplied(255, 255, 255, 140)),
                        );
                    } else {
                        for (i, qt) in q.iter().enumerate() {
                            app.ensure_artwork(qt);
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, CornerRadius::same(8), Color32::from_rgba_unmultiplied(255, 255, 255, 22));
                            }
                            let ar = Rect::from_center_size(pos2(r.left() + 26.0, r.center().y), vec2(40.0, 40.0));
                            if let Some(tex) = app.textures.get(&qt.id) {
                                paint_rounded_texture(ui, ar, tex, 6);
                            } else {
                                ui.painter().rect_filled(ar, CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 18));
                            }
                            ui.painter().text(
                                pos2(r.left() + 56.0, r.center().y - 7.5),
                                Align2::LEFT_CENTER,
                                truncate_to_width(&qt.title, (r.width() - 120.0) / 7.2),
                                FontId::proportional(13.0),
                                Color32::WHITE,
                            );
                            ui.painter().text(
                                pos2(r.left() + 56.0, r.center().y + 8.5),
                                Align2::LEFT_CENTER,
                                truncate_to_width(&qt.artist, (r.width() - 120.0) / 6.5),
                                FontId::proportional(11.5),
                                Color32::from_rgba_unmultiplied(255, 255, 255, 150),
                            );
                            ui.painter().text(
                                pos2(r.right() - 10.0, r.center().y),
                                Align2::RIGHT_CENTER,
                                qt.display_duration(),
                                FontId::monospace(10.5),
                                Color32::from_rgba_unmultiplied(255, 255, 255, 130),
                            );
                            if resp.clicked() {
                                app.play_from_queue(i);
                            }
                        }
                    }
                });
        }
    });
}

pub fn draw_main_content(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.background))
        .inner_margin(Margin::symmetric(28, 8));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        ScrollArea::vertical()
            .id_salt(format!("main_scroll_{:?}", app.active_view))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                match app.active_view {
                    ViewId::Home => draw_home(app, ui),
                    ViewId::Explore => draw_explore(app, ui),
                    ViewId::MoodDetail => draw_mood_detail(app, ui),
                    ViewId::Search => draw_search(app, ui),
                    ViewId::Library => draw_library(app, ui),
                    ViewId::Queue => draw_queue(app, ui),
                    ViewId::Radio => draw_radio(app, ui),
                    ViewId::PlaylistDetail => draw_playlist_detail(app, ui),
                    ViewId::ArtistDetail => draw_artist_detail(app, ui),
                    ViewId::Stats => draw_stats(app, ui),
                    ViewId::Equalizer => draw_equalizer(app, ui),
                    ViewId::Settings => draw_settings(app, ui),
                }
                // Generous bottom scroll padding so the last item scrolls cleanly above the floating pill
                ui.add_space(98.0);
            });
    });
}

fn draw_home(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Home")
                .size(32.0)
                .strong()
                .color(c32(t.foreground)),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let list = match app.home_tab {
                0 => app.home_recs.clone(),
                1 => app.home_recent.clone(),
                2 => app.home_trending.clone(),
                _ => Vec::new(),
            };
            if !list.is_empty() && primary_pill_btn(ui, "Play", &t).clicked() {
                app.play_list_from(list, 0);
            }
        });
    });
    ui.add_space(12.0);

    // Quick picks compact tiles (BitChord horizontal lockup cards)
    let quick: Vec<Track> = if !app.home_recent.is_empty() {
        app.home_recent.iter().take(6).cloned().collect()
    } else {
        app.home_recs.iter().take(6).cloned().collect()
    };
    if !quick.is_empty() {
        ui.label(RichText::new("Top Picks for You").size(18.0).strong().color(c32(t.foreground)));
        ui.add_space(8.0);
        let cols = if ui.available_width() > 740.0 { 3 } else { 2 };
        let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 12.0) / cols as f32).max(160.0);
        egui::Grid::new("home_quick_grid").spacing(vec2(12.0, 10.0)).show(ui, |ui| {
            for (i, tr) in quick.iter().enumerate() {
                app.ensure_artwork(tr);
                let (r, resp) = ui.allocate_exact_size(vec2(card_w, 58.0), Sense::click());
                let bg = if resp.hovered() { c32(t.hover) } else { c32(t.surface) };
                ui.painter().rect_filled(r, CornerRadius::same(8), bg);
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(8),
                    Stroke::new(0.75, c32a(t.foreground, if resp.hovered() { 42 } else { 18 })),
                    StrokeKind::Inside,
                );
                let art_r = Rect::from_min_size(r.min, vec2(58.0, 58.0));
                if let Some(tex) = app.textures.get(&tr.id) {
                    paint_rounded_texture(ui, art_r, tex, 8);
                } else {
                    ui.painter().rect_filled(art_r, CornerRadius::same(8), c32(t.chip));
                }
                ui.painter().text(
                    pos2(r.left() + 70.0, r.center().y - 8.0),
                    Align2::LEFT_CENTER,
                    truncate_to_width(&tr.title, (card_w - 86.0) / 7.2),
                    FontId::proportional(13.0),
                    c32(t.foreground),
                );
                ui.painter().text(
                    pos2(r.left() + 70.0, r.center().y + 9.0),
                    Align2::LEFT_CENTER,
                    truncate_to_width(&tr.artist, (card_w - 86.0) / 6.3),
                    FontId::proportional(11.5),
                    c32(t.subtext),
                );
                if resp.hovered() {
                    let pr = Rect::from_center_size(pos2(art_r.center().x, art_r.center().y), vec2(28.0, 28.0));
                    ui.painter().circle_filled(pr.center(), 14.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
                    paint_icon(ui.painter(), pr.shrink(7.0).translate(vec2(1.0, 0.0)), Icon::Play, Color32::WHITE);
                }
                if resp.clicked() {
                    let mut full = if !app.home_recent.is_empty() {
                        app.home_recent.clone()
                    } else {
                        app.home_recs.clone()
                    };
                    if let Some(pos) = full.iter().position(|x| x.id == tr.id) {
                        app.play_list_from(full, pos);
                    } else {
                        full.insert(0, tr.clone());
                        app.play_list_from(full, 0);
                    }
                }
                if (i + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(20.0);
    }

    draw_segmented_tabs(ui, &["For You", "Recent", "Trending", "Mixes & Charts"], &mut app.home_tab, &t);
    ui.add_space(12.0);

    if app.home_loading && app.home_recs.is_empty() && app.home_trending.is_empty() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(c32(t.accent)));
            ui.label(RichText::new("Loading your personalized picks…").color(c32(t.muted)));
        });
        return;
    }

    match app.home_tab {
        0 => {
            let list = app.home_recs.clone();
            draw_track_list(app, ui, &list, false);
        }
        1 => {
            let list = app.home_recent.clone();
            if list.is_empty() {
                empty_state(ui, "No recent tracks yet", "Songs you play will appear here.", &t);
            } else {
                draw_track_list(app, ui, &list, false);
            }
        }
        2 => {
            let list = app.home_trending.clone();
            draw_track_list(app, ui, &list, false);
        }
        _ => {
            let pls = app.home_playlists.clone();
            draw_playlist_grid(app, ui, &pls);
        }
    }
}

fn draw_explore(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.label(RichText::new("New").size(32.0).strong().color(c32(t.foreground)));
    ui.add_space(10.0);
    draw_segmented_tabs(ui, &["New Releases", "Trending", "Moods & Genres"], &mut app.explore_tab, &t);
    ui.add_space(14.0);

    if app.explore_loading {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(c32(t.accent)));
            ui.label(RichText::new("Loading new releases…").color(c32(t.muted)));
        });
        return;
    }

    match app.explore_tab {
        0 => {
            let albums = app.explore_albums.clone();
            draw_album_grid(app, ui, &albums);
        }
        1 => {
            let list = app.explore_trending.clone();
            draw_track_list(app, ui, &list, false);
        }
        _ => {
            let moods = app.explore_moods.clone();
            let accent_palette = [
                (0xfa, 0x58, 0x6a),
                (0x0a, 0x84, 0xff),
                (0x30, 0xd1, 0x58),
                (0xff, 0x9f, 0x0a),
                (0xbf, 0x5a, 0xf2),
                (0x64, 0xd2, 0xff),
            ];
            let cols = ((ui.available_width() / 190.0).floor() as usize).max(2);
            let tile_w = ((ui.available_width() - (cols as f32 - 1.0) * 12.0) / cols as f32).max(140.0);
            egui::Grid::new("mood_tiles_grid").spacing(vec2(12.0, 12.0)).show(ui, |ui| {
                for (i, cat) in moods.iter().enumerate() {
                    let stripe = accent_palette[i % accent_palette.len()];
                    let (r, resp) = ui.allocate_exact_size(vec2(tile_w, 54.0), Sense::click());
                    ui.painter().rect_filled(r, CornerRadius::same(10), c32(if resp.hovered() { t.hover } else { t.surface }));
                    ui.painter().rect_filled(
                        Rect::from_min_size(r.min + vec2(0.0, 8.0), vec2(5.0, r.height() - 16.0)),
                        CornerRadius::same(3),
                        c32(stripe),
                    );
                    ui.painter().text(
                        pos2(r.left() + 18.0, r.center().y),
                        Align2::LEFT_CENTER,
                        truncate_to_width(&cat.title, (tile_w - 28.0) / 7.5),
                        FontId::proportional(13.5),
                        c32(t.foreground),
                    );
                    if resp.clicked() {
                        app.open_mood(&cat.title, &cat.params);
                    }
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        }
    }
}

fn draw_mood_detail(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.label(
        RichText::new(if app.mood_title.is_empty() { "Mood & Genre" } else { &app.mood_title })
            .size(28.0)
            .strong()
            .color(c32(t.foreground)),
    );
    ui.add_space(12.0);
    if app.mood_loading {
        ui.add(egui::Spinner::new().color(c32(t.accent)));
    } else {
        let pls = app.mood_playlists.clone();
        draw_playlist_grid(app, ui, &pls);
    }
}

fn draw_search(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.label(RichText::new("Search").size(32.0).strong().color(c32(t.foreground)));
    ui.add_space(10.0);
    draw_segmented_tabs(ui, &["Songs", "Albums", "Artists", "Playlists"], &mut app.search_tab, &t);
    ui.add_space(14.0);

    if app.search_loading {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(c32(t.accent)));
            ui.label(RichText::new("Searching YouTube Music…").color(c32(t.muted)));
        });
        return;
    }

    let nothing = app.search_songs.is_empty()
        && app.search_albums.is_empty()
        && app.search_artists.is_empty()
        && app.search_playlists.is_empty();
    if nothing {
        empty_state(
            ui,
            "Search YouTube Music",
            "Use the search bar above (Ctrl+K or /) to find songs, albums, artists, or paste a Spotify playlist URL.",
            &t,
        );
        return;
    }

    match app.search_tab {
        0 => {
            let list = app.search_songs.clone();
            draw_track_list(app, ui, &list, false);
        }
        1 => {
            let al = app.search_albums.clone();
            draw_album_grid(app, ui, &al);
        }
        2 => {
            let ar = app.search_artists.clone();
            draw_artist_grid(app, ui, &ar);
        }
        _ => {
            let pl = app.search_playlists.clone();
            draw_playlist_grid(app, ui, &pl);
        }
    }
}

fn draw_library(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Library").size(32.0).strong().color(c32(t.foreground)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let list = match app.library_tab {
                0 => app.favourites.clone(),
                1 => app.home_recent.clone(),
                _ => Vec::new(),
            };
            if !list.is_empty() && primary_pill_btn(ui, "Play", &t).clicked() {
                app.play_list_from(list, 0);
            }
        });
    });
    ui.add_space(10.0);
    draw_segmented_tabs(ui, &["Liked Songs", "Recently Played", "Top Artists"], &mut app.library_tab, &t);
    ui.add_space(14.0);

    match app.library_tab {
        0 => {
            let list = app.favourites.clone();
            if list.is_empty() {
                empty_state(ui, "No liked songs yet", "Click the heart icon on any track to save it here.", &t);
            } else {
                draw_track_list(app, ui, &list, false);
            }
        }
        1 => {
            let list = app.home_recent.clone();
            if list.is_empty() {
                empty_state(ui, "No listening history yet", "Tracks you play will appear here.", &t);
            } else {
                draw_track_list(app, ui, &list, false);
            }
        }
        _ => {
            let artists = app.stats_summary.top_artists.clone();
            if artists.is_empty() {
                empty_state(ui, "No top artists yet", "Listen to music to build your library stats.", &t);
            } else {
                for (i, a) in artists.iter().enumerate() {
                    Frame::new()
                        .fill(if i % 2 == 0 { c32a(t.surface, 100) } else { Color32::TRANSPARENT })
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{:>2}", i + 1)).font(FontId::monospace(12.0)).color(c32(t.muted)));
                                ui.label(RichText::new(&a.name).size(14.0).strong().color(c32(t.foreground)));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{} plays · {}", a.play_count, format_seconds(a.listen_seconds)))
                                            .font(FontId::monospace(11.0))
                                            .color(c32(t.muted)),
                                    );
                                });
                            });
                        });
                }
            }
        }
    }
}

fn draw_queue(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let q_total_secs: u64 = app.queue.iter().map(|x| x.duration_seconds).sum();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Playing Next").size(32.0).strong().color(c32(t.foreground)));
        let meta = if q_total_secs > 0 {
            format!("{} songs · {}", app.queue.len(), format_seconds(q_total_secs as f64))
        } else {
            format!("{} songs", app.queue.len())
        };
        ui.label(RichText::new(meta).size(13.0).color(c32(t.muted)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if chip_btn(ui, "Clear", false, &t).clicked() {
                app.clear_queue();
            }
            if chip_btn(ui, if app.shuffled { "Unshuffle" } else { "Shuffle" }, app.shuffled, &t).clicked() {
                app.toggle_shuffle();
            }
            if chip_btn(ui, &format!("Loop: {}", app.loop_mode.label()), app.loop_mode != LoopMode::Off, &t).clicked() {
                app.cycle_loop();
            }
        });
    });
    ui.add_space(14.0);

    if let Some(cur) = app.current_track.clone() {
        ui.label(RichText::new("NOW PLAYING").size(10.5).strong().color(c32(t.muted)));
        ui.add_space(4.0);
        let tex = app.textures.get(&cur.id);
        let is_fav = app.is_fav(&cur.id);
        if let Some(act) = draw_track_row(
            ui,
            0,
            &cur,
            true,
            app.is_playing && !app.is_paused,
            is_fav,
            false,
            0,
            tex,
            &t,
            ui.input(|i| i.time),
        ) {
            app.handle_track_action(act, &cur, std::slice::from_ref(&cur), 0, false);
        }
        ui.add_space(16.0);
    }

    ui.label(RichText::new("UP NEXT").size(10.5).strong().color(c32(t.muted)));
    ui.add_space(4.0);
    if app.queue.is_empty() {
        empty_state(
            ui,
            "Queue is empty",
            if app.settings.autoplay {
                "Autoplay is ON — matching songs will queue automatically when playback ends."
            } else {
                "Add songs from Home, New, or Search."
            },
            &t,
        );
    } else {
        let q = app.queue.clone();
        draw_track_list(app, ui, &q, true);
    }
}

fn draw_radio(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Radio").size(32.0).strong().color(c32(t.foreground)));
        if let Some(seed) = app.radio_seed.clone() {
            ui.label(
                RichText::new(format!("based on {} — {}", seed.title, seed.artist))
                    .size(13.5)
                    .color(c32(t.subtext)),
            );
        }
    });
    ui.add_space(14.0);
    if app.radio_loading {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(c32(t.accent)));
            ui.label(RichText::new("Building endless radio mix…").color(c32(t.muted)));
        });
    } else if app.radio_tracks.is_empty() {
        empty_state(
            ui,
            "No active radio station",
            "Right-click any song and choose 'Start song radio' to spin up an endless station.",
            &t,
        );
    } else {
        let list = app.radio_tracks.clone();
        draw_track_list(app, ui, &list, false);
    }
}

/// BitChord `DetailHeader.tsx`: large rounded artwork beside bold title & white Play pill.
fn draw_playlist_detail(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let list = app.detail_tracks.clone();
    let hero_tex = list.first().and_then(|tr| app.textures.get(&tr.id).cloned());
    if let Some(first) = list.first() {
        app.ensure_artwork(first);
    }

    ui.horizontal(|ui| {
        let hero_sz = vec2(168.0, 168.0);
        draw_artwork(ui, hero_sz, hero_tex.as_ref(), &t, 10, &app.detail_title);
        ui.add_space(20.0);
        ui.vertical(|ui| {
            ui.add_space(16.0);
            ui.label(
                RichText::new(if app.detail_title.is_empty() { "Collection" } else { &app.detail_title })
                    .size(28.0)
                    .strong()
                    .color(c32(t.foreground)),
            );
            if !app.detail_subtitle.is_empty() {
                ui.label(RichText::new(&app.detail_subtitle).size(15.0).color(c32(t.accent)));
            }
            if !list.is_empty() {
                let dur: u64 = list.iter().map(|x| x.duration_seconds).sum();
                ui.label(
                    RichText::new(format!("{} songs · {}", list.len(), format_seconds(dur as f64)))
                        .size(12.0)
                        .color(c32(t.muted)),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if primary_pill_btn(ui, "Play", &t).clicked() {
                        app.play_list_from(list.clone(), 0);
                    }
                    if chip_btn(ui, "Queue All", false, &t).clicked() {
                        app.append_many(list.clone());
                    }
                });
            }
        });
    });
    ui.add_space(18.0);
    if app.detail_loading {
        ui.add(egui::Spinner::new().color(c32(t.accent)));
    } else {
        draw_track_list(app, ui, &list, false);
    }
}

fn draw_artist_detail(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    if let Some(ar) = app.artist_detail.clone() {
        app.ensure_thumb_url(&ar.id, &ar.thumbnail);
        let tex = app.textures.get(&ar.id);
        ui.horizontal(|ui| {
            draw_artwork(ui, vec2(116.0, 116.0), tex, &t, 58, &ar.name);
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.add_space(22.0);
                ui.label(RichText::new(&ar.name).size(32.0).strong().color(c32(t.foreground)));
                if !ar.subscribers.is_empty() {
                    ui.label(RichText::new(&ar.subscribers).size(13.5).color(c32(t.subtext)));
                }
            });
        });
    } else {
        ui.label(RichText::new("Artist").size(32.0).strong().color(c32(t.foreground)));
    }
    ui.add_space(14.0);
    draw_segmented_tabs(ui, &["Top Songs", "Albums"], &mut app.artist_tab, &t);
    ui.add_space(12.0);
    if app.artist_loading {
        ui.add(egui::Spinner::new().color(c32(t.accent)));
    } else if app.artist_tab == 0 {
        let list = app.artist_songs.clone();
        draw_track_list(app, ui, &list, false);
    } else {
        let al = app.artist_albums.clone();
        draw_album_grid(app, ui, &al);
    }
}

fn draw_stats(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.label(RichText::new("Replay").size(32.0).strong().color(c32(t.foreground)));
    ui.add_space(10.0);
    let prev = app.stats_period;
    draw_segmented_tabs(ui, &["This Month", "Today", "All Time"], &mut app.stats_period, &t);
    if app.stats_period != prev {
        app.reload_stats();
    }
    ui.add_space(14.0);

    let s = app.stats_summary.clone();
    ui.columns(4, |cols| {
        kpi_card(&mut cols[0], "LISTEN TIME", &format_seconds(s.total_seconds), &t);
        kpi_card(&mut cols[1], "TOTAL PLAYS", &s.total_plays.to_string(), &t);
        kpi_card(&mut cols[2], "UNIQUE TRACKS", &s.unique_tracks.to_string(), &t);
        kpi_card(&mut cols[3], "UNIQUE ARTISTS", &s.unique_artists.to_string(), &t);
    });

    ui.add_space(18.0);
    ui.label(RichText::new("Hourly Activity").size(15.0).strong().color(c32(t.foreground)));
    ui.add_space(8.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 116.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), c32(t.surface));
    let max_h = s.hourly_seconds.iter().copied().fold(1.0f64, f64::max);
    let inner = rect.shrink2(vec2(14.0, 14.0));
    let bw = ((inner.width() - 23.0 * 4.0) / 24.0).max(4.0);
    for hr in 0..24 {
        let frac = (s.hourly_seconds[hr] / max_h) as f32;
        let bh = (frac * (inner.height() - 16.0)).max(2.0);
        let x0 = inner.left() + hr as f32 * (bw + 4.0);
        p.rect_filled(
            Rect::from_min_max(pos2(x0, inner.bottom() - 16.0 - bh), pos2(x0 + bw, inner.bottom() - 16.0)),
            CornerRadius::same(3),
            c32(if frac > 0.05 { t.accent } else { t.chip }),
        );
        if hr % 3 == 0 {
            p.text(
                pos2(x0 + bw * 0.5, inner.bottom() - 2.0),
                Align2::CENTER_BOTTOM,
                format!("{hr:02}"),
                FontId::monospace(9.5),
                c32(t.muted),
            );
        }
    }

    ui.add_space(18.0);
    ui.columns(2, |cols| {
        cols[0].label(RichText::new("Top Tracks").size(15.0).strong().color(c32(t.foreground)));
        cols[0].add_space(6.0);
        for (i, ts) in s.top_tracks.iter().take(10).enumerate() {
            let txt = format!("{}. {} — {}", i + 1, truncate_to_width(&ts.track.title, 26.0), ts.track.artist);
            if cols[0]
                .add(egui::Label::new(RichText::new(txt).size(12.5).color(c32(t.foreground))).sense(Sense::click()))
                .clicked()
            {
                app.play_list_from(vec![ts.track.clone()], 0);
            }
            cols[0].label(
                RichText::new(format!("   {} plays · {}", ts.play_count, format_seconds(ts.listen_seconds)))
                    .font(FontId::monospace(10.0))
                    .color(c32(t.muted)),
            );
        }
        cols[1].label(RichText::new("Top Artists").size(15.0).strong().color(c32(t.foreground)));
        cols[1].add_space(6.0);
        for (i, ar) in s.top_artists.iter().take(10).enumerate() {
            cols[1].label(RichText::new(format!("{}. {}", i + 1, ar.name)).size(12.5).color(c32(t.foreground)));
            cols[1].label(
                RichText::new(format!("   {} plays · {}", ar.play_count, format_seconds(ar.listen_seconds)))
                    .font(FontId::monospace(10.0))
                    .color(c32(t.muted)),
            );
        }
    });
}

fn draw_equalizer(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Equalizer").size(32.0).strong().color(c32(t.foreground)));
        let label = if app.eq_preset == "custom" {
            "Custom"
        } else {
            get_eq_preset(&app.eq_preset).label
        };
        ui.label(RichText::new(format!("· {label}")).size(16.0).color(c32(t.accent)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if chip_btn(ui, "Reset Flat", false, &t).clicked() {
                app.set_eq_preset("flat");
            }
        });
    });
    ui.add_space(14.0);

    Frame::new()
        .fill(c32(t.surface))
        .stroke(Stroke::new(0.75, c32a(t.border, 70)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(20, 18))
        .show(ui, |ui| {
            let mut gains = app.custom_eq_gains;
            let mut changed = false;
            ui.columns(7, |cols| {
                for (i, &hz) in EQ_BANDS_HZ.iter().enumerate() {
                    cols[i].vertical_centered(|ui| {
                        let hz_lbl = if hz >= 1000 { format!("{}k", hz / 1000) } else { format!("{hz}") };
                        ui.label(
                            RichText::new(format!("{:+.1} dB", gains[i]))
                                .font(FontId::monospace(10.5))
                                .color(c32(if gains[i].abs() > 0.1 { t.accent } else { t.muted })),
                        );
                        ui.add_space(6.0);
                        ui.spacing_mut().slider_width = 140.0;
                        if ui
                            .add(egui::Slider::new(&mut gains[i], -12.0..=12.0).vertical().show_value(false))
                            .changed()
                        {
                            changed = true;
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new(hz_lbl).font(FontId::monospace(11.0)).strong().color(c32(t.subtext)));
                    });
                }
            });
            if changed {
                app.set_custom_eq_gains(gains);
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("Auto-headroom preamp: {:+.1} dB", compute_preamp_db(&gains)))
                    .font(FontId::monospace(10.5))
                    .color(c32(t.muted)),
            );
        });

    ui.add_space(16.0);
    ui.label(RichText::new("Presets").size(15.0).strong().color(c32(t.foreground)));
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for preset in EQ_PRESETS {
            if chip_btn(ui, preset.label, app.eq_preset == preset.id, &t).clicked() {
                app.set_eq_preset(preset.id);
            }
        }
    });

    ui.add_space(18.0);
    settings_group(ui, "Audio Processing", &t, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
            let mut ln = app.loudness_norm;
            if ui.checkbox(&mut ln, "Loudness normalization").changed() {
                app.set_loudness(ln);
            }
            let mut ss = app.skip_silence;
            if ui.checkbox(&mut ss, "Skip silence").changed() {
                app.set_skip_silence(ss);
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Crossfade:").color(c32(t.subtext)));
            for cf in CROSSFADE_PRESETS {
                let lbl = if cf == 0 { "Off".to_string() } else { format!("{cf}s") };
                if chip_btn(ui, &lbl, app.crossfade_seconds == cf, &t).clicked() {
                    app.set_crossfade(cf);
                }
            }
            ui.add_space(14.0);
            ui.label(RichText::new("Speed:").color(c32(t.subtext)));
            for sp in SPEED_PRESETS {
                if chip_btn(ui, &format!("{sp:.2}x"), (app.speed - sp).abs() < 0.01, &t).clicked() {
                    app.set_speed(sp);
                }
            }
        });
    });

    if app.settings.visualizer_enabled {
        ui.add_space(16.0);
        draw_spectrum(ui, 120.0, &app.spectrum_bands, &app.spectrum_peaks, &t);
    }
}

fn draw_settings(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.label(RichText::new("Settings").size(32.0).strong().color(c32(t.foreground)));
    ui.add_space(14.0);

    settings_group(ui, "Playback", &t, |ui| {
        let mut ap = app.settings.autoplay;
        if ui.checkbox(&mut ap, "Continuous autoplay radio when queue ends").changed() {
            app.set_autoplay(ap);
        }
        let mut ln = app.loudness_norm;
        if ui.checkbox(&mut ln, "YouTube loudness normalization").changed() {
            app.set_loudness(ln);
        }
        let mut ss = app.skip_silence;
        if ui.checkbox(&mut ss, "Skip silence automatically").changed() {
            app.set_skip_silence(ss);
        }
    });

    ui.add_space(12.0);
    settings_group(ui, "Appearance", &t, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Theme:").color(c32(t.subtext)));
            for (id, label) in [
                ("bitchord", "BitChord Dark"),
                ("bitchord_light", "BitChord Light"),
                ("omarchy", "Omarchy (Live)"),
                ("beatline", "Beatline"),
                ("oxide", "Oxide 26"),
                ("walzer", "Walzer"),
            ] {
                if chip_btn(ui, label, app.theme_mgr.theme_mode == id, &t).clicked() {
                    app.set_theme_mode(id);
                }
            }
        });
        ui.add_space(8.0);
        let mut tint = app.settings.dynamic_art_tint;
        if ui.checkbox(&mut tint, "Dynamic accent & ambient mesh tinting from album artwork").changed() {
            app.set_dynamic_tint(tint);
        }
        let mut vis = app.settings.visualizer_enabled;
        if ui.checkbox(&mut vis, "Show live FFT spectrum & VU meters").changed() {
            app.set_visualizer(vis);
        }
        let mut ns = app.settings.show_nerd_stats;
        if ui.checkbox(&mut ns, "Show codec & bitrate quality badges").changed() {
            app.settings.show_nerd_stats = ns;
            app.save_settings();
        }
    });

    ui.add_space(12.0);
    settings_group(ui, "Integrations", &t, |ui| {
        let mut drpc = app.settings.discord_rpc;
        if ui.checkbox(&mut drpc, "Discord Rich Presence (persistent IPC)").changed() {
            app.settings.discord_rpc = drpc;
            app.save_settings();
            app.sync_discord();
        }
        let mut mpris = app.settings.mpris_enabled;
        if ui.checkbox(&mut mpris, "MPRIS2 media controls (playerctl / Waybar, restart to apply)").changed() {
            app.settings.mpris_enabled = mpris;
            app.save_settings();
        }
        let mut scr = app.settings.scrobble_enabled;
        if ui.checkbox(&mut scr, "ListenBrainz scrobbling").changed() {
            app.settings.scrobble_enabled = scr;
            app.lb_client.enabled = scr;
            app.save_settings();
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("ListenBrainz token:").color(c32(t.subtext)));
            if ui
                .add(TextEdit::singleline(&mut app.settings.listenbrainz_token).password(true).desired_width(260.0).hint_text("Paste token…"))
                .changed()
            {
                app.lb_client.token = app.settings.listenbrainz_token.clone();
                app.save_settings();
            }
        });
    });

    ui.add_space(12.0);
    settings_group(ui, "Storage & Cache", &t, |ui| {
        let (bytes, files) = app.cached_audio_stats;
        let mb = bytes as f64 / (1024.0 * 1024.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Audio LRU cache: {mb:.1} MiB / 512.0 MiB ({files} tracks)")).color(c32(t.subtext)));
            if chip_btn(ui, "Clear Audio Cache", false, &t).clicked() {
                let freed = app.audio_cache.clear_cache();
                app.cached_audio_stats = (0, 0);
                app.notify(format!("Cleared {:.1} MiB of cached audio", freed as f64 / 1_048_576.0));
            }
            if chip_btn(ui, "Clear Art Cache", false, &t).clicked() {
                app.artwork_cache.clear_cache();
                app.textures.clear();
                app.notify("Cleared artwork cache");
            }
        });
    });
}

pub fn draw_modals(app: &mut AmeApp, ctx: &egui::Context) {
    if app.modal == ModalMode::None {
        return;
    }
    let t = app.theme_mgr.current_theme.clone();
    let title = match app.modal {
        ModalMode::Help => "Keyboard Shortcuts",
        ModalMode::SongInfo => "Song Info & Studio Credits",
        ModalMode::None => "",
    };
    let mut open = true;
    egui::Window::new(title)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .default_width(440.0)
        .frame(
            Frame::new()
                .fill(c32(t.panel))
                .stroke(Stroke::new(1.0, c32a(t.border, 130)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(18)),
        )
        .show(ctx, |ui| match app.modal {
            ModalMode::Help => {
                let keys = [
                    ("Space", "Play / Pause"),
                    ("N / P", "Next / Previous track"),
                    ("Left / Right", "Seek -5s / +5s"),
                    ("+ / -", "Volume up / down"),
                    ("M", "Mute / Unmute"),
                    ("F", "Toggle Full-Screen Ambient Player"),
                    ("Q", "Toggle Playing Next side panel"),
                    ("S", "Toggle shuffle / unshuffle"),
                    ("L", "Cycle loop mode (Off / All / One / Stop 1)"),
                    ("X", "Cycle crossfade (0s / 3s / 6s)"),
                    ("E", "Cycle equalizer preset"),
                    ("T", "Cycle theme"),
                    ("Ctrl+K or /", "Focus search bar"),
                    ("Ctrl+B", "Toggle sidebar"),
                    ("Esc", "Close full screen / modal"),
                ];
                egui::Grid::new("help_grid").spacing(vec2(18.0, 6.0)).show(ui, |ui| {
                    for (k, d) in keys {
                        ui.label(RichText::new(k).font(FontId::monospace(12.0)).color(c32(t.accent)));
                        ui.label(RichText::new(d).size(12.5).color(c32(t.foreground)));
                        ui.end_row();
                    }
                });
            }
            ModalMode::SongInfo => {
                if let Some(tr) = &app.current_track {
                    ui.label(RichText::new(&tr.title).size(16.0).strong().color(c32(t.foreground)));
                    ui.label(RichText::new(format!("{} · {}", tr.artist, tr.album)).size(12.5).color(c32(t.subtext)));
                    ui.add_space(10.0);
                }
                if let Some(info) = &app.song_info {
                    for (k, v) in [
                        ("Release", info.release_date.as_str()),
                        ("Views", info.views.as_str()),
                        ("Likes", info.likes.as_str()),
                        ("Comments", info.comments.as_str()),
                        ("Stream", info.codec_info.as_str()),
                    ] {
                        if !v.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{k}:")).size(12.0).color(c32(t.muted)));
                                ui.label(RichText::new(v).size(12.0).color(c32(t.foreground)));
                            });
                        }
                    }
                    if !info.credits.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new("CREDITS").size(10.5).strong().color(c32(t.muted)));
                        for c in &info.credits {
                            ui.label(RichText::new(format!("{} — {}", c.role, c.text)).size(12.0).color(c32(t.subtext)));
                        }
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().color(c32(t.accent)));
                        ui.label(RichText::new("Loading song info…").color(c32(t.muted)));
                    });
                }
            }
            ModalMode::None => {}
        });
    if !open {
        app.modal = ModalMode::None;
    }
}

pub fn draw_toast(app: &mut AmeApp, ctx: &egui::Context) {
    let Some((msg, _)) = app.toast.clone() else {
        return;
    };
    let t = &app.theme_mgr.current_theme;
    egui::Area::new(egui::Id::new("ame_toast"))
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -90.0))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(c32(t.surface))
                .stroke(Stroke::new(1.0, c32a(t.border, 140)))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.label(RichText::new(msg).size(12.5).color(c32(t.foreground)));
                });
        });
}

fn draw_track_list(app: &mut AmeApp, ui: &mut Ui, tracks: &[Track], is_queue: bool) {
    let t = app.theme_mgr.current_theme.clone();
    let cur_id = app.current_track.as_ref().map(|x| x.id.as_str()).unwrap_or("").to_string();
    let time_sec = ui.input(|i| i.time);
    for (i, tr) in tracks.iter().enumerate() {
        app.ensure_artwork(tr);
        let tex = app.textures.get(&tr.id);
        let is_cur = !is_queue && !cur_id.is_empty() && tr.id == cur_id;
        let is_fav = app.is_fav(&tr.id);
        if let Some(act) = draw_track_row(
            ui,
            i,
            tr,
            is_cur,
            app.is_playing && !app.is_paused,
            is_fav,
            is_queue,
            tracks.len(),
            tex,
            &t,
            time_sec,
        ) {
            app.handle_track_action(act, tr, tracks, i, is_queue);
        }
    }
}

fn draw_album_grid(app: &mut AmeApp, ui: &mut Ui, albums: &[Album]) {
    let t = app.theme_mgr.current_theme.clone();
    let cols = ((ui.available_width() / 184.0).floor() as usize).max(2);
    let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 16.0) / cols as f32).max(132.0);
    egui::Grid::new("album_grid").spacing(vec2(16.0, 18.0)).show(ui, |ui| {
        for (i, al) in albums.iter().enumerate() {
            app.ensure_thumb_url(&al.id, &al.thumbnail);
            let tex = app.textures.get(&al.id);
            let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_w + 46.0), Sense::click());
            let art_rect = Rect::from_min_size(card_rect.min, vec2(card_w, card_w));
            if let Some(t_tex) = tex {
                paint_rounded_texture(ui, art_rect, t_tex, 7);
            } else {
                ui.painter().rect_filled(art_rect, CornerRadius::same(7), c32(t.surface));
            }
            ui.painter().rect_stroke(
                art_rect,
                CornerRadius::same(7),
                Stroke::new(0.75, c32a(t.foreground, if resp.hovered() { 70 } else { 24 })),
                StrokeKind::Inside,
            );
            if resp.hovered() {
                let pr = Rect::from_center_size(pos2(art_rect.left() + 24.0, art_rect.bottom() - 24.0), vec2(32.0, 32.0));
                ui.painter().circle_filled(pr.center(), 16.0, Color32::from_rgba_unmultiplied(0, 0, 0, 165));
                paint_icon(ui.painter(), pr.shrink(8.0).translate(vec2(1.0, 0.0)), Icon::Play, Color32::WHITE);
            }
            ui.painter().text(
                pos2(card_rect.left() + 2.0, art_rect.bottom() + 14.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&al.title, card_w / 7.2),
                FontId::proportional(12.5),
                c32(t.foreground),
            );
            ui.painter().text(
                pos2(card_rect.left() + 2.0, art_rect.bottom() + 31.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&al.artist, card_w / 6.6),
                FontId::proportional(11.5),
                c32(t.subtext),
            );
            if resp.clicked() {
                app.open_album(&al.id, &al.title);
            }
            if (i + 1) % cols == 0 {
                ui.end_row();
            }
        }
    });
}

fn draw_playlist_grid(app: &mut AmeApp, ui: &mut Ui, playlists: &[Playlist]) {
    let t = app.theme_mgr.current_theme.clone();
    let cols = ((ui.available_width() / 184.0).floor() as usize).max(2);
    let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 16.0) / cols as f32).max(132.0);
    egui::Grid::new("playlist_grid").spacing(vec2(16.0, 18.0)).show(ui, |ui| {
        for (i, pl) in playlists.iter().enumerate() {
            app.ensure_thumb_url(&pl.id, &pl.thumbnail);
            let tex = app.textures.get(&pl.id);
            let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_w + 46.0), Sense::click());
            let art_rect = Rect::from_min_size(card_rect.min, vec2(card_w, card_w));
            if let Some(t_tex) = tex {
                paint_rounded_texture(ui, art_rect, t_tex, 7);
            } else {
                ui.painter().rect_filled(art_rect, CornerRadius::same(7), c32(t.surface));
            }
            ui.painter().rect_stroke(
                art_rect,
                CornerRadius::same(7),
                Stroke::new(0.75, c32a(t.foreground, if resp.hovered() { 70 } else { 24 })),
                StrokeKind::Inside,
            );
            if resp.hovered() {
                let pr = Rect::from_center_size(pos2(art_rect.left() + 24.0, art_rect.bottom() - 24.0), vec2(32.0, 32.0));
                ui.painter().circle_filled(pr.center(), 16.0, Color32::from_rgba_unmultiplied(0, 0, 0, 165));
                paint_icon(ui.painter(), pr.shrink(8.0).translate(vec2(1.0, 0.0)), Icon::Play, Color32::WHITE);
            }
            ui.painter().text(
                pos2(card_rect.left() + 2.0, art_rect.bottom() + 14.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&pl.title, card_w / 7.2),
                FontId::proportional(12.5),
                c32(t.foreground),
            );
            ui.painter().text(
                pos2(card_rect.left() + 2.0, art_rect.bottom() + 31.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&pl.author, card_w / 6.6),
                FontId::proportional(11.5),
                c32(t.subtext),
            );
            if resp.clicked() {
                app.open_playlist(&pl.id, &pl.title);
            }
            if (i + 1) % cols == 0 {
                ui.end_row();
            }
        }
    });
}

fn draw_artist_grid(app: &mut AmeApp, ui: &mut Ui, artists: &[Artist]) {
    let t = app.theme_mgr.current_theme.clone();
    let cols = ((ui.available_width() / 168.0).floor() as usize).max(2);
    let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 16.0) / cols as f32).max(120.0);
    egui::Grid::new("artist_grid").spacing(vec2(16.0, 18.0)).show(ui, |ui| {
        for (i, ar) in artists.iter().enumerate() {
            app.ensure_thumb_url(&ar.id, &ar.thumbnail);
            let tex = app.textures.get(&ar.id);
            let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_w + 34.0), Sense::click());
            let art_rect = Rect::from_min_size(card_rect.min, vec2(card_w, card_w));
            let rad = (card_w * 0.5).min(255.0) as u8;
            if let Some(t_tex) = tex {
                paint_rounded_texture(ui, art_rect, t_tex, rad);
            } else {
                ui.painter().circle_filled(art_rect.center(), card_w * 0.5, c32(t.surface));
                let ch = ar.name.chars().next().unwrap_or('♪').to_uppercase().to_string();
                ui.painter().text(art_rect.center(), Align2::CENTER_CENTER, ch, FontId::proportional(28.0), c32(t.subtext));
            }
            ui.painter().text(
                pos2(card_rect.center().x, art_rect.bottom() + 18.0),
                Align2::CENTER_CENTER,
                truncate_to_width(&ar.name, card_w / 7.2),
                FontId::proportional(12.5),
                c32(if resp.hovered() { t.accent } else { t.foreground }),
            );
            if resp.clicked() {
                app.open_artist(&ar.id, &ar.name);
            }
            if (i + 1) % cols == 0 {
                ui.end_row();
            }
        }
    });
}

/// BitChord / Apple Music segmented control (`--segmentedControlBG`).
fn draw_segmented_tabs(ui: &mut Ui, labels: &[&str], active: &mut usize, t: &crate::theme::ThemeColors) {
    Frame::new()
        .fill(c32a(t.chip, 175))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, lbl) in labels.iter().enumerate() {
                    let is_on = *active == i;
                    let fill = if is_on {
                        if t.mode == "light" { Color32::WHITE } else { c32((0x50, 0x50, 0x54)) }
                    } else {
                        Color32::TRANSPARENT
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(*lbl)
                                    .size(12.0)
                                    .color(c32(if is_on { t.foreground } else { t.subtext })),
                            )
                            .fill(fill)
                            .corner_radius(CornerRadius::same(7))
                            .min_size(vec2(0.0, 26.0)),
                        )
                        .clicked()
                    {
                        *active = i;
                    }
                }
            });
        });
}

fn chip_btn(ui: &mut Ui, label: &str, active: bool, t: &crate::theme::ThemeColors) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(12.0)
                .color(c32(if active { t.ink } else { t.subtext })),
        )
        .fill(c32(if active { t.primary } else { t.surface }))
        .stroke(Stroke::new(
            1.0,
            if active { c32(t.primary) } else { c32a(t.border, 85) },
        ))
        .corner_radius(CornerRadius::same(14))
        .min_size(vec2(0.0, 28.0)),
    )
}

/// Apple Music / BitChord signature pill button (white fill on dark, black fill on light).
fn primary_pill_btn(ui: &mut Ui, label: &str, t: &crate::theme::ThemeColors) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).strong().color(c32(t.ink)))
            .fill(c32(t.primary))
            .corner_radius(CornerRadius::same(18))
            .min_size(vec2(92.0, 34.0)),
    )
}

fn kpi_card(ui: &mut Ui, label: &str, value: &str, t: &crate::theme::ThemeColors) {
    Frame::new()
        .fill(c32(t.surface))
        .stroke(Stroke::new(0.75, c32a(t.border, 70)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(10.0).strong().color(c32(t.muted)));
            ui.add_space(4.0);
            ui.label(RichText::new(value).size(22.0).strong().color(c32(t.foreground)));
        });
}

fn settings_group(
    ui: &mut Ui,
    title: &str,
    t: &crate::theme::ThemeColors,
    add_contents: impl FnOnce(&mut Ui),
) {
    ui.label(RichText::new(title).size(14.5).strong().color(c32(t.foreground)));
    ui.add_space(6.0);
    Frame::new()
        .fill(c32(t.surface))
        .stroke(Stroke::new(0.75, c32a(t.border, 65)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, add_contents);
}

fn empty_state(ui: &mut Ui, title: &str, subtitle: &str, t: &crate::theme::ThemeColors) {
    ui.add_space(44.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).size(18.0).strong().color(c32(t.subtext)));
        ui.add_space(6.0);
        ui.label(RichText::new(subtitle).size(12.5).color(c32(t.muted)));
    });
}
