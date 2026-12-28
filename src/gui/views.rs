use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, TextEdit, Ui, pos2, vec2,
};

use crate::equalizer::{EQ_BANDS_HZ, EQ_PRESETS, compute_preamp_db, get_eq_preset};
use crate::gui::widgets::{
    Icon, circle_play_button, draw_artwork, draw_seek_bar, draw_spectrum,
    draw_track_row, draw_volume_slider, draw_vu_meters, icon_button, loop_icon, paint_icon,
    paint_rounded_texture, truncate_to_width,
};
use crate::gui::{AmeApp, ModalMode, ViewId};
use crate::models::{Album, Artist, Playlist, Track, format_seconds};
use crate::player::{CROSSFADE_PRESETS, SPEED_PRESETS};
use crate::theme::{c32, c32a};

pub fn draw_sidebar(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.panel))
        .inner_margin(Margin::symmetric(12, 14));
    egui::Panel::left("ame_sidebar")
        .resizable(false)
        .exact_size(214.0)
        .show_separator_line(true)
        .frame(frame)
        .show(ui, |ui| {
            // Wordmark
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (badge_rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                ui.painter().rect_filled(badge_rect, CornerRadius::same(7), c32(t.accent));
                ui.painter().text(
                    badge_rect.center(),
                    Align2::CENTER_CENTER,
                    "雨",
                    FontId::proportional(14.5),
                    c32(t.ink),
                );
                ui.label(
                    RichText::new("AME")
                        .size(18.0)
                        .strong()
                        .color(c32(t.foreground)),
                );
                ui.label(
                    RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .font(FontId::monospace(10.0))
                        .color(c32(t.muted)),
                );
            });
            ui.add_space(16.0);

            nav_section_label(ui, "DISCOVER", &t);
            nav_item(app, ui, Icon::Home, "Home", ViewId::Home, None);
            nav_item(app, ui, Icon::Explore, "Explore", ViewId::Explore, None);
            nav_item(app, ui, Icon::Search, "Search", ViewId::Search, None);
            nav_item(app, ui, Icon::Radio, "Radio", ViewId::Radio, None);

            ui.add_space(14.0);
            nav_section_label(ui, "YOUR MUSIC", &t);
            nav_item(
                app,
                ui,
                Icon::Library,
                "Library",
                ViewId::Library,
                if app.favourites.is_empty() {
                    None
                } else {
                    Some(app.favourites.len().to_string())
                },
            );
            nav_item(
                app,
                ui,
                Icon::Queue,
                "Queue",
                ViewId::Queue,
                if app.queue.is_empty() {
                    None
                } else {
                    Some(app.queue.len().to_string())
                },
            );
            nav_item(app, ui, Icon::Stats, "Replay", ViewId::Stats, None);

            ui.add_space(14.0);
            nav_section_label(ui, "STUDIO", &t);
            nav_item(app, ui, Icon::Eq, "Equalizer", ViewId::Equalizer, None);
            nav_item(app, ui, Icon::Settings, "Settings", ViewId::Settings, None);

            ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                // Live theme pill
                let mode_label = format!("Theme: {}", app.theme_mgr.current_theme.name);
                let pill_resp = ui.add(
                    egui::Button::new(
                        RichText::new(mode_label)
                            .size(11.5)
                            .color(c32(t.subtext)),
                    )
                    .fill(c32(t.surface))
                    .stroke(Stroke::new(1.0, c32a(t.border, 90)))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(vec2(ui.available_width(), 30.0)),
                );
                if pill_resp.on_hover_text("Click to cycle theme (Beatline / Oxide / Omarchy / Walzer)").clicked() {
                    app.cycle_theme();
                }

                ui.add_space(6.0);
                if app.sleep_remaining_s > 0 {
                    let mins = (app.sleep_remaining_s + 59) / 60;
                    ui.label(
                        RichText::new(format!("Sleep timer: {mins}m left"))
                            .size(11.0)
                            .color(c32(t.warning)),
                    );
                }
            });
        });
}

fn nav_section_label(ui: &mut Ui, label: &str, t: &crate::theme::ThemeColors) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(label)
            .size(10.0)
            .strong()
            .color(c32(t.muted)),
    );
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
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let bg = if active {
        c32a(t.accent, 34)
    } else if resp.hovered() {
        c32(t.hover)
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    }
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(pos2(rect.left(), rect.top() + 7.0), vec2(3.0, 20.0)),
            CornerRadius::same(2),
            c32(t.accent),
        );
    }
    let fg = if active { c32(t.accent) } else { c32(t.subtext) };
    paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0)),
        icon,
        fg,
    );
    ui.painter().text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if active { c32(t.foreground) } else { fg },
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

pub fn draw_top_bar(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.background))
        .inner_margin(Margin::symmetric(16, 10));
    egui::Panel::top("ame_topbar")
        .resizable(false)
        .exact_size(56.0)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if icon_button(
                    ui,
                    30.0,
                    Icon::Sidebar,
                    c32(if app.show_sidebar { t.foreground } else { t.muted }),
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

                // Search bar (accepts queries OR Spotify playlist URLs)
                let search_w = (ui.available_width() - 180.0).clamp(180.0, 520.0);
                let frame_search = Frame::new()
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
                    .inner_margin(Margin::symmetric(12, 6));
                let mut submit = false;
                frame_search.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Search, c32(t.muted));
                        let edit = TextEdit::singleline(&mut app.search_query)
                            .hint_text("Search songs, albums, artists, or paste Spotify playlist URL…")
                            .frame(Frame::NONE)
                            .desired_width((search_w - 44.0).max(120.0))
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
                        30.0,
                        Icon::RightPanel,
                        c32(if app.show_right_panel { t.accent } else { t.muted }),
                        c32(t.hover),
                        "Toggle Now Playing panel",
                    )
                    .clicked()
                    {
                        app.toggle_right_panel();
                    }
                    if icon_button(
                        ui,
                        28.0,
                        Icon::Help,
                        c32(t.subtext),
                        c32(t.hover),
                        "Keyboard shortcuts (?)",
                    )
                    .clicked()
                    {
                        app.modal = ModalMode::Help;
                    }
                    if icon_button(
                        ui,
                        28.0,
                        Icon::Refresh,
                        c32(t.subtext),
                        c32(t.hover),
                        "Refresh recommendations",
                    )
                    .clicked()
                    {
                        app.refresh_home();
                    }
                    if app.is_any_loading() {
                        ui.add(egui::Spinner::new().size(16.0).color(c32(t.accent)));
                    }
                });
            });
        });
}

pub fn draw_right_panel(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.panel))
        .inner_margin(Margin::symmetric(16, 16));
    egui::Panel::right("ame_now_playing_rail")
        .resizable(true)
        .default_size(300.0)
        .min_size(250.0)
        .max_size(400.0)
        .show_separator_line(true)
        .frame(frame)
        .show(ui, |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.label(
                    RichText::new("NOW PLAYING")
                        .size(10.5)
                        .strong()
                        .color(c32(t.muted)),
                );
                ui.add_space(10.0);

                let art_side = ui.available_width().clamp(160.0, 268.0);
                let cur_opt = app.current_track.clone();
                let tex = cur_opt
                    .as_ref()
                    .and_then(|tr| app.textures.get(&tr.id));
                let art_label = cur_opt
                    .as_ref()
                    .map(|t| t.title.as_str())
                    .unwrap_or("ame");
                let art_resp = draw_artwork(ui, vec2(art_side, art_side), tex, &t, 12, art_label);
                if art_resp.clicked() && cur_opt.is_some() {
                    app.open_song_info();
                }

                ui.add_space(14.0);

                if let Some(tr) = cur_opt {
                    let is_fav = app.is_fav(&tr.id);
                ui.horizontal(|ui| {
                    let text_w = (ui.available_width() - 36.0).max(80.0);
                    ui.allocate_ui(vec2(text_w, 56.0), |ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(truncate_to_width(&tr.title, text_w / 7.8))
                                    .size(16.5)
                                    .strong()
                                    .color(c32(t.foreground)),
                            );
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(truncate_to_width(&tr.artist, text_w / 6.8))
                                            .size(13.0)
                                            .color(c32(t.subtext)),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_text("Open artist")
                                .clicked()
                                && !tr.artist_id.is_empty()
                            {
                                app.open_artist(&tr.artist_id, &tr.artist);
                            }
                            if !tr.album.is_empty() {
                                if ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(truncate_to_width(&tr.album, text_w / 6.2))
                                                .size(11.5)
                                                .color(c32(t.muted)),
                                        )
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_text("Open album")
                                    .clicked()
                                    && !tr.album_id.is_empty()
                                {
                                    app.open_album(&tr.album_id, &tr.album);
                                }
                            }
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            30.0,
                            if is_fav { Icon::HeartFilled } else { Icon::Heart },
                            c32(if is_fav { t.accent } else { t.muted }),
                            c32(t.hover),
                            "Like / Unlike",
                        )
                        .clicked()
                        {
                            app.toggle_fav(&tr);
                        }
                    });
                });

                    ui.add_space(10.0);

                    if app.settings.show_nerd_stats {
                        let stats = app.format_nerd_stats();
                        if !stats.is_empty() {
                            Frame::new()
                                .fill(c32(t.surface))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(stats)
                                            .font(FontId::monospace(10.0))
                                            .color(c32(t.accent)),
                                    );
                                });
                            ui.add_space(8.0);
                        }
                    }

                    // Action chips
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        if chip_btn(ui, "Info & Credits", false, &t).clicked() {
                            app.open_song_info();
                        }
                        if chip_btn(ui, "Radio", false, &t).clicked() {
                            app.start_radio(&tr);
                        }
                        let sleep_lbl = if app.sleep_remaining_s > 0 {
                            format!("Sleep {}m", (app.sleep_remaining_s + 59) / 60)
                        } else {
                            "Sleep".to_string()
                        };
                        if chip_btn(ui, &sleep_lbl, app.sleep_remaining_s > 0, &t).clicked() {
                            app.cycle_sleep_timer();
                        }
                    });
                } else {
                    ui.label(
                        RichText::new("Nothing playing yet")
                            .size(15.0)
                            .strong()
                            .color(c32(t.subtext)),
                    );
                    ui.label(
                        RichText::new("Pick a song from Home, Explore, or Search.")
                            .size(12.0)
                            .color(c32(t.muted)),
                    );
                }

                ui.add_space(16.0);

                if app.settings.visualizer_enabled {
                    ui.label(
                        RichText::new("LIVE SPECTRUM")
                            .size(10.0)
                            .strong()
                            .color(c32(t.muted)),
                    );
                    ui.add_space(5.0);
                    draw_spectrum(ui, 86.0, &app.spectrum_bands, &app.spectrum_peaks, &t);
                    ui.add_space(10.0);
                    draw_vu_meters(ui, app.left_db, app.right_db, app.peak_left_db, app.peak_right_db, &t);
                    ui.add_space(16.0);
                }

                // Mini Up Next peek
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("UP NEXT")
                            .size(10.0)
                            .strong()
                            .color(c32(t.muted)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new("See queue")
                                        .size(11.0)
                                        .color(c32(t.accent)),
                                )
                                .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            app.navigate_to(ViewId::Queue);
                        }
                    });
                });
                ui.add_space(6.0);

                if app.queue.is_empty() {
                    ui.label(
                        RichText::new(if app.settings.autoplay {
                            "Autoplay will queue matching tracks when this ends."
                        } else {
                            "Queue is empty."
                        })
                        .size(11.5)
                        .color(c32(t.muted)),
                    );
                } else {
                    let preview: Vec<(usize, Track)> =
                        app.queue.iter().take(5).cloned().enumerate().collect();
                    for (i, qt) in preview {
                        app.ensure_artwork(&qt);
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(6), c32(t.hover));
                        }
                        let art_r = egui::Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(32.0, 32.0));
                        if let Some(tex) = app.textures.get(&qt.id) {
                            paint_rounded_texture(ui, art_r, tex, 5);
                        } else {
                            ui.painter().rect_filled(art_r, CornerRadius::same(5), c32(t.surface));
                        }
                        ui.painter().text(
                            pos2(r.left() + 44.0, r.center().y - 7.0),
                            Align2::LEFT_CENTER,
                            truncate_to_width(&qt.title, 24.0),
                            FontId::proportional(12.0),
                            c32(t.foreground),
                        );
                        ui.painter().text(
                            pos2(r.left() + 44.0, r.center().y + 8.0),
                            Align2::LEFT_CENTER,
                            truncate_to_width(&qt.artist, 24.0),
                            FontId::proportional(10.5),
                            c32(t.muted),
                        );
                        if resp.clicked() {
                            app.play_from_queue(i);
                        }
                    }
                }
            });
        });
}

pub fn draw_player_bar(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let time_sec = ui.input(|i| i.time);
    let frame = Frame::new()
        .fill(c32(t.panel))
        .stroke(Stroke::new(1.0, c32a(t.border, 85)))
        .inner_margin(Margin::symmetric(16, 10));
    egui::Panel::bottom("ame_player_bar")
        .resizable(false)
        .exact_size(84.0)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let side_w = ((total_w - 320.0) * 0.5).clamp(170.0, 300.0);
            let center_w = (total_w - side_w * 2.0 - 20.0).max(260.0);

            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                // LEFT: current track info
                ui.allocate_ui_with_layout(vec2(side_w, 60.0), Layout::left_to_right(Align::Center), |ui| {
                    if let Some(tr) = app.current_track.clone() {
                        let tex = app.textures.get(&tr.id);
                        if draw_artwork(ui, vec2(48.0, 48.0), tex, &t, 7, &tr.title).clicked() {
                            app.show_right_panel = true;
                        }
                        ui.add_space(6.0);
                        let meta_w = (side_w - 94.0).max(60.0);
                        ui.allocate_ui(vec2(meta_w, 42.0), |ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(truncate_to_width(&tr.title, meta_w / 7.2))
                                        .size(13.0)
                                        .strong()
                                        .color(c32(t.foreground)),
                                );
                                let sub_txt = if app.is_buffering {
                                    format!("Buffering… · {}", tr.artist)
                                } else {
                                    tr.artist.clone()
                                };
                                ui.label(
                                    RichText::new(truncate_to_width(&sub_txt, meta_w / 6.2))
                                        .size(11.0)
                                        .color(c32(if app.is_buffering { t.accent } else { t.muted })),
                                );
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let is_fav = app.is_fav(&tr.id);
                            if icon_button(
                                ui,
                                26.0,
                                if is_fav { Icon::HeartFilled } else { Icon::Heart },
                                c32(if is_fav { t.accent } else { t.muted }),
                                c32(t.hover),
                                "Like / Unlike",
                            )
                            .clicked()
                            {
                                app.toggle_fav(&tr);
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("ame · ready to play")
                                .size(12.5)
                                .color(c32(t.muted)),
                        );
                    }
                });

                // CENTER: transport controls + seek bar
                ui.allocate_ui_with_layout(vec2(center_w, 60.0), Layout::top_down(Align::Center), |ui| {
                    ui.horizontal(|ui| {
                        let controls_w = 28.0 * 4.0 + 38.0 + 10.0 * 4.0;
                        let gap = ((ui.available_width() - controls_w) * 0.5).max(0.0);
                        if gap > 0.0 {
                            ui.add_space(gap);
                        }
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if icon_button(
                            ui,
                            28.0,
                            Icon::Shuffle,
                            c32(if app.shuffled { t.accent } else { t.subtext }),
                            c32(t.hover),
                            "Toggle shuffle",
                        )
                        .clicked()
                        {
                            app.toggle_shuffle();
                        }
                        if icon_button(ui, 28.0, Icon::Prev, c32(t.foreground), c32(t.hover), "Previous (p)").clicked() {
                            app.prev_track();
                        }
                        let playing_now = app.is_playing && !app.is_paused;
                        if circle_play_button(ui, 38.0, playing_now, c32(t.accent), c32(t.ink))
                            .on_hover_text("Play / Pause (Space)")
                            .clicked()
                        {
                            app.toggle_pause();
                        }
                        if icon_button(ui, 28.0, Icon::Next, c32(t.foreground), c32(t.hover), "Next (n)").clicked() {
                            app.next_track();
                        }
                        let l_active = app.loop_mode != crate::models::LoopMode::Off;
                        if icon_button(
                            ui,
                            28.0,
                            loop_icon(app.loop_mode),
                            c32(if l_active { t.accent } else { t.subtext }),
                            c32(t.hover),
                            &format!("Loop: {} (l)", app.loop_mode.label()),
                        )
                        .clicked()
                        {
                            app.cycle_loop();
                        }
                    });
                    ui.add_space(2.0);
                    if let Some(target) = draw_seek_bar(
                        ui,
                        app.pos,
                        app.duration,
                        app.is_buffering,
                        &mut app.dragging_seek_frac,
                        &t,
                        time_sec,
                    ) {
                        app.seek_to(target);
                    }
                });

                // RIGHT: EQ, speed, crossfade, volume
                ui.allocate_ui_with_layout(vec2(side_w, 60.0), Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(nv) = draw_volume_slider(ui, app.volume, &t) {
                        app.set_volume(nv);
                    }
                    if icon_button(
                        ui,
                        26.0,
                        if app.volume == 0 { Icon::VolumeMute } else { Icon::VolumeHigh },
                        c32(if app.volume == 0 { t.danger } else { t.subtext }),
                        c32(t.hover),
                        "Mute / Unmute (m)",
                    )
                    .clicked()
                    {
                        app.toggle_mute();
                    }
                    if icon_button(
                        ui,
                        26.0,
                        Icon::Eq,
                        c32(if app.eq_preset != "flat" { t.accent } else { t.subtext }),
                        c32(t.hover),
                        &format!("EQ: {}", get_eq_preset(&app.eq_preset).label),
                    )
                    .clicked()
                    {
                        app.navigate_to(ViewId::Equalizer);
                    }
                    let spd_lbl = if (app.speed - 1.0).abs() < 0.01 {
                        "1x".to_string()
                    } else {
                        format!("{:.2}x", app.speed)
                    };
                    if chip_btn(ui, &spd_lbl, (app.speed - 1.0).abs() >= 0.01, &t)
                        .on_hover_text("Cycle playback speed")
                        .clicked()
                    {
                        app.cycle_speed();
                    }
                    if app.crossfade_seconds > 0 {
                        if chip_btn(ui, &format!("CF {}s", app.crossfade_seconds), true, &t)
                            .on_hover_text("Cycle crossfade")
                            .clicked()
                        {
                            app.cycle_crossfade();
                        }
                    }
                });
            });
        });
}

pub fn draw_main_content(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    let frame = Frame::new()
        .fill(c32(t.background))
        .inner_margin(Margin::symmetric(22, 12));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        ScrollArea::vertical()
            .id_salt(format!("main_scroll_{:?}", app.active_view))
            .auto_shrink([false, false])
            .show(ui, |ui| match app.active_view {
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
            });
    });
}

fn draw_home(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Home")
                .size(26.0)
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
            if !list.is_empty() && accent_btn(ui, "Play All", &t).clicked() {
                app.play_list_from(list, 0);
            }
        });
    });
    ui.add_space(10.0);

    // Quick picks hero grid (if we have recent or recs)
    let quick: Vec<Track> = if !app.home_recent.is_empty() {
        app.home_recent.iter().take(6).cloned().collect()
    } else {
        app.home_recs.iter().take(6).cloned().collect()
    };
    if !quick.is_empty() {
        let cols = if ui.available_width() > 680.0 { 3 } else { 2 };
        let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 10.0) / cols as f32).max(160.0);
        egui::Grid::new("home_quick_grid")
            .spacing(vec2(10.0, 10.0))
            .show(ui, |ui| {
                for (i, tr) in quick.iter().enumerate() {
                    app.ensure_artwork(tr);
                    let (r, resp) = ui.allocate_exact_size(vec2(card_w, 56.0), Sense::click());
                    let bg = if resp.hovered() { c32(t.hover) } else { c32(t.surface) };
                    ui.painter().rect_filled(r, CornerRadius::same(8), bg);
                    let art_r = egui::Rect::from_min_size(r.min, vec2(56.0, 56.0));
                    if let Some(tex) = app.textures.get(&tr.id) {
                        paint_rounded_texture(ui, art_r, tex, 8);
                    } else {
                        ui.painter().rect_filled(art_r, CornerRadius::same(8), c32(t.chip));
                    }
                    ui.painter().text(
                        pos2(r.left() + 68.0, r.center().y - 7.0),
                        Align2::LEFT_CENTER,
                        truncate_to_width(&tr.title, (card_w - 86.0) / 7.0),
                        FontId::proportional(13.0),
                        c32(t.foreground),
                    );
                    ui.painter().text(
                        pos2(r.left() + 68.0, r.center().y + 9.0),
                        Align2::LEFT_CENTER,
                        truncate_to_width(&tr.artist, (card_w - 86.0) / 6.2),
                        FontId::proportional(11.0),
                        c32(t.muted),
                    );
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
        ui.add_space(16.0);
    }

    draw_tabs(ui, &["For You", "Recent", "Trending", "Mixes & Charts"], &mut app.home_tab, &t);
    ui.add_space(10.0);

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
    ui.label(RichText::new("Explore").size(26.0).strong().color(c32(t.foreground)));
    ui.add_space(10.0);
    draw_tabs(ui, &["New Releases", "Trending", "Moods & Genres"], &mut app.explore_tab, &t);
    ui.add_space(12.0);

    if app.explore_loading {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(c32(t.accent)));
            ui.label(RichText::new("Loading Explore…").color(c32(t.muted)));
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
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for cat in moods {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(&cat.title).size(13.0).color(c32(t.foreground)),
                            )
                            .fill(c32(t.surface))
                            .stroke(Stroke::new(1.0, c32a(t.border, 90)))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(vec2(140.0, 44.0)),
                        )
                        .clicked()
                    {
                        app.open_mood(&cat.title, &cat.params);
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
            .size(24.0)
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
    ui.label(RichText::new("Search").size(26.0).strong().color(c32(t.foreground)));
    ui.add_space(10.0);
    draw_tabs(ui, &["Songs", "Albums", "Artists", "Playlists"], &mut app.search_tab, &t);
    ui.add_space(12.0);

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
            "Type in the search bar above and press Enter. You can also paste a public Spotify playlist URL to import it.",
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
        ui.label(RichText::new("Library").size(26.0).strong().color(c32(t.foreground)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let list = match app.library_tab {
                0 => app.favourites.clone(),
                1 => app.home_recent.clone(),
                _ => Vec::new(),
            };
            if !list.is_empty() {
                if accent_btn(ui, "Play All", &t).clicked() {
                    app.play_list_from(list, 0);
                }
            }
        });
    });
    ui.add_space(10.0);
    draw_tabs(ui, &["Liked Songs", "Recently Played", "Top Artists"], &mut app.library_tab, &t);
    ui.add_space(12.0);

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
                        .fill(if i % 2 == 0 { c32a(t.surface, 80) } else { Color32::TRANSPARENT })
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
        ui.label(RichText::new("Playback Queue").size(26.0).strong().color(c32(t.foreground)));
        let meta = if q_total_secs > 0 {
            format!("({} up next · {})", app.queue.len(), format_seconds(q_total_secs as f64))
        } else {
            format!("({} up next)", app.queue.len())
        };
        ui.label(RichText::new(meta).size(13.0).color(c32(t.muted)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if chip_btn(ui, "Clear", false, &t).clicked() {
                app.clear_queue();
            }
            let sh_lbl = if app.shuffled { "Unshuffle" } else { "Shuffle" };
            if chip_btn(ui, sh_lbl, app.shuffled, &t).clicked() {
                app.toggle_shuffle();
            }
            let loop_lbl = format!("Loop: {}", app.loop_mode.label());
            if chip_btn(ui, &loop_lbl, app.loop_mode != crate::models::LoopMode::Off, &t).clicked() {
                app.cycle_loop();
            }
        });
    });
    ui.add_space(12.0);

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
                "Add songs from Home, Explore, or Search."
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
        ui.label(RichText::new("Radio").size(26.0).strong().color(c32(t.foreground)));
        if let Some(seed) = app.radio_seed.clone() {
            ui.label(
                RichText::new(format!("based on {} — {}", seed.title, seed.artist))
                    .size(13.0)
                    .color(c32(t.muted)),
            );
        }
    });
    ui.add_space(12.0);
    if app.radio_loading {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(c32(t.accent)));
            ui.label(RichText::new("Building endless radio mix…").color(c32(t.muted)));
        });
    } else if app.radio_tracks.is_empty() {
        empty_state(
            ui,
            "No active radio station",
            "Right-click any song and choose 'Start song radio', or click Radio on the Now Playing panel.",
            &t,
        );
    } else {
        let list = app.radio_tracks.clone();
        draw_track_list(app, ui, &list, false);
    }
}

fn draw_playlist_detail(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(if app.detail_title.is_empty() { "Collection" } else { &app.detail_title })
                    .size(26.0)
                    .strong()
                    .color(c32(t.foreground)),
            );
            if !app.detail_subtitle.is_empty() {
                ui.label(RichText::new(&app.detail_subtitle).size(13.5).color(c32(t.muted)));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let list = app.detail_tracks.clone();
            if !list.is_empty() {
                if chip_btn(ui, "Queue All", false, &t).clicked() {
                    app.append_many(list.clone());
                }
                if accent_btn(ui, "Play All", &t).clicked() {
                    app.play_list_from(list, 0);
                }
            }
        });
    });
    ui.add_space(12.0);
    if app.detail_loading {
        ui.add(egui::Spinner::new().color(c32(t.accent)));
    } else {
        let list = app.detail_tracks.clone();
        draw_track_list(app, ui, &list, false);
    }
}

fn draw_artist_detail(app: &mut AmeApp, ui: &mut Ui) {
    let t = app.theme_mgr.current_theme.clone();
    if let Some(ar) = app.artist_detail.clone() {
        ui.label(RichText::new(&ar.name).size(28.0).strong().color(c32(t.foreground)));
        if !ar.subscribers.is_empty() {
            ui.label(RichText::new(&ar.subscribers).size(13.0).color(c32(t.muted)));
        }
    } else {
        ui.label(RichText::new("Artist").size(28.0).strong().color(c32(t.foreground)));
    }
    ui.add_space(10.0);
    draw_tabs(ui, &["Top Songs", "Albums"], &mut app.artist_tab, &t);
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
    ui.label(RichText::new("Replay & Listening Stats").size(26.0).strong().color(c32(t.foreground)));
    ui.add_space(10.0);
    let prev = app.stats_period;
    draw_tabs(ui, &["This Month", "Today", "All Time"], &mut app.stats_period, &t);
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
    ui.label(RichText::new("HOURLY ACTIVITY").size(10.5).strong().color(c32(t.muted)));
    ui.add_space(6.0);
    let chart_h = 110.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), chart_h), Sense::hover());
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
            egui::Rect::from_min_max(pos2(x0, inner.bottom() - 16.0 - bh), pos2(x0 + bw, inner.bottom() - 16.0)),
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
        cols[0].label(RichText::new("TOP TRACKS").size(10.5).strong().color(c32(t.muted)));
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
        cols[1].label(RichText::new("TOP ARTISTS").size(10.5).strong().color(c32(t.muted)));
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
        ui.label(RichText::new("Equalizer & DSP").size(26.0).strong().color(c32(t.foreground)));
        let label = if app.eq_preset == "custom" {
            "Custom"
        } else {
            get_eq_preset(&app.eq_preset).label
        };
        ui.label(RichText::new(format!("Active: {label}")).size(13.0).color(c32(t.accent)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if chip_btn(ui, "Reset Flat", false, &t).clicked() {
                app.set_eq_preset("flat");
            }
        });
    });
    ui.add_space(12.0);

    // 7-Band interactive sliders
    Frame::new()
        .fill(c32(t.surface))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(20, 18))
        .show(ui, |ui| {
            let mut gains = app.custom_eq_gains;
            let mut changed = false;
            ui.columns(7, |cols| {
                for (i, &hz) in EQ_BANDS_HZ.iter().enumerate() {
                    cols[i].vertical_centered(|ui| {
                        let hz_lbl = if hz >= 1000 {
                            format!("{}k", hz / 1000)
                        } else {
                            format!("{hz}")
                        };
                        ui.label(
                            RichText::new(format!("{:+.1} dB", gains[i]))
                                .font(FontId::monospace(10.5))
                                .color(c32(if gains[i].abs() > 0.1 { t.accent } else { t.muted })),
                        );
                        ui.add_space(6.0);
                        ui.spacing_mut().slider_width = 140.0;
                        let resp = ui.add(
                            egui::Slider::new(&mut gains[i], -12.0..=12.0)
                                .vertical()
                                .show_value(false),
                        );
                        if resp.changed() {
                            changed = true;
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(hz_lbl)
                                .font(FontId::monospace(11.0))
                                .strong()
                                .color(c32(t.subtext)),
                        );
                    });
                }
            });
            if changed {
                app.set_custom_eq_gains(gains);
            }
            ui.add_space(8.0);
            let preamp = compute_preamp_db(&gains);
            ui.label(
                RichText::new(format!("Auto-headroom preamp: {preamp:+.1} dB"))
                    .font(FontId::monospace(10.5))
                    .color(c32(t.muted)),
            );
        });

    ui.add_space(16.0);
    ui.label(RichText::new("PRESETS").size(10.5).strong().color(c32(t.muted)));
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for preset in EQ_PRESETS {
            let active = app.eq_preset == preset.id;
            if chip_btn(ui, preset.label, active, &t).clicked() {
                app.set_eq_preset(preset.id);
            }
        }
    });

    ui.add_space(18.0);
    ui.label(RichText::new("AUDIO PROCESSING").size(10.5).strong().color(c32(t.muted)));
    ui.add_space(6.0);
    Frame::new()
        .fill(c32(t.surface))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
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
                ui.add_space(16.0);
                ui.label(RichText::new("Speed:").color(c32(t.subtext)));
                for sp in SPEED_PRESETS {
                    let lbl = format!("{sp:.2}x");
                    if chip_btn(ui, &lbl, (app.speed - sp).abs() < 0.01, &t).clicked() {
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
    ui.label(RichText::new("Settings").size(26.0).strong().color(c32(t.foreground)));
    ui.add_space(14.0);

    settings_group(ui, "PLAYBACK", &t, |ui| {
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
    settings_group(ui, "APPEARANCE", &t, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Theme:").color(c32(t.subtext)));
            for (id, label) in [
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
        ui.add_space(6.0);
        let mut tint = app.settings.dynamic_art_tint;
        if ui.checkbox(&mut tint, "Dynamic accent color tinting from album artwork").changed() {
            app.set_dynamic_tint(tint);
        }
        let mut vis = app.settings.visualizer_enabled;
        if ui.checkbox(&mut vis, "Show live FFT spectrum & VU meters").changed() {
            app.set_visualizer(vis);
        }
        let mut ns = app.settings.show_nerd_stats;
        if ui.checkbox(&mut ns, "Show codec & bitrate stats (NerdStats)").changed() {
            app.settings.show_nerd_stats = ns;
            app.save_settings();
        }
    });

    ui.add_space(12.0);
    settings_group(ui, "INTEGRATIONS", &t, |ui| {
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
            let resp = ui.add(
                TextEdit::singleline(&mut app.settings.listenbrainz_token)
                    .password(true)
                    .desired_width(260.0)
                    .hint_text("Paste token…"),
            );
            if resp.changed() {
                app.lb_client.token = app.settings.listenbrainz_token.clone();
                app.save_settings();
            }
        });
    });

    ui.add_space(12.0);
    settings_group(ui, "STORAGE & CACHE", &t, |ui| {
        let (bytes, files) = app.cached_audio_stats;
        let mb = bytes as f64 / (1024.0 * 1024.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Audio LRU cache: {mb:.1} MiB / 512.0 MiB ({files} tracks)"))
                    .color(c32(t.subtext)),
            );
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
                .stroke(Stroke::new(1.0, c32(t.border)))
                .corner_radius(CornerRadius::same(12))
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
                    ("S", "Toggle shuffle"),
                    ("L", "Cycle loop mode (Off / All / One / Stop 1)"),
                    ("X", "Cycle crossfade (0s / 3s / 6s)"),
                    ("E", "Cycle equalizer preset"),
                    ("T", "Cycle theme (Omarchy / Beatline / Oxide / Walzer)"),
                    ("Ctrl+K or /", "Focus search bar"),
                    ("Ctrl+B", "Toggle sidebar"),
                    ("?", "Toggle shortcuts"),
                    ("Esc", "Close modal"),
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
                    let meta = [
                        ("Release", info.release_date.as_str()),
                        ("Views", info.views.as_str()),
                        ("Likes", info.likes.as_str()),
                        ("Comments", info.comments.as_str()),
                        ("Stream", info.codec_info.as_str()),
                    ];
                    for (k, v) in meta {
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
                            ui.label(
                                RichText::new(format!("{} — {}", c.role, c.text))
                                    .size(12.0)
                                    .color(c32(t.subtext)),
                            );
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
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -98.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(c32(t.surface))
                .stroke(Stroke::new(1.0, c32(t.accent)))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.label(RichText::new(msg).size(12.5).color(c32(t.foreground)));
                });
        });
}

fn draw_track_list(app: &mut AmeApp, ui: &mut Ui, tracks: &[Track], is_queue: bool) {
    let t = app.theme_mgr.current_theme.clone();
    let cur_id = app
        .current_track
        .as_ref()
        .map(|x| x.id.as_str())
        .unwrap_or("")
        .to_string();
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
    let cols = ((ui.available_width() / 172.0).floor() as usize).max(2);
    let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 14.0) / cols as f32).max(130.0);
    egui::Grid::new("album_grid").spacing(vec2(14.0, 14.0)).show(ui, |ui| {
        for (i, al) in albums.iter().enumerate() {
            app.ensure_thumb_url(&al.id, &al.thumbnail);
            let tex = app.textures.get(&al.id);
            let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_w + 54.0), Sense::click());
            let bg = if resp.hovered() { c32(t.hover) } else { c32(t.surface) };
            ui.painter().rect_filled(card_rect, CornerRadius::same(10), bg);
            ui.painter().rect_stroke(
                card_rect,
                CornerRadius::same(10),
                Stroke::new(1.0, c32a(if resp.hovered() { t.accent } else { t.border }, if resp.hovered() { 110 } else { 45 })),
                egui::StrokeKind::Inside,
            );
            let art_rect = egui::Rect::from_min_size(card_rect.min + vec2(10.0, 10.0), vec2(card_w - 20.0, card_w - 20.0));
            if let Some(t_tex) = tex {
                paint_rounded_texture(ui, art_rect, t_tex, 8);
            } else {
                ui.painter().rect_filled(art_rect, CornerRadius::same(8), c32(t.chip));
                ui.painter().circle_stroke(art_rect.center(), (card_w - 20.0) * 0.24, Stroke::new(2.0, c32a(t.accent, 110)));
            }
            if resp.hovered() {
                let pr = egui::Rect::from_center_size(pos2(art_rect.right() - 22.0, art_rect.bottom() - 22.0), vec2(34.0, 34.0));
                ui.painter().circle_filled(pr.center(), 17.0, c32(t.accent));
                paint_icon(ui.painter(), pr.shrink(9.0).translate(vec2(1.0, 0.0)), Icon::Play, c32(t.ink));
            }
            ui.painter().text(
                pos2(card_rect.left() + 10.0, art_rect.bottom() + 15.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&al.title, (card_w - 20.0) / 7.2),
                FontId::proportional(12.5),
                c32(t.foreground),
            );
            ui.painter().text(
                pos2(card_rect.left() + 10.0, art_rect.bottom() + 32.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&al.artist, (card_w - 20.0) / 6.6),
                FontId::proportional(11.0),
                c32(t.muted),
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
    let cols = ((ui.available_width() / 172.0).floor() as usize).max(2);
    let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 14.0) / cols as f32).max(130.0);
    egui::Grid::new("playlist_grid").spacing(vec2(14.0, 14.0)).show(ui, |ui| {
        for (i, pl) in playlists.iter().enumerate() {
            app.ensure_thumb_url(&pl.id, &pl.thumbnail);
            let tex = app.textures.get(&pl.id);
            let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_w + 54.0), Sense::click());
            let bg = if resp.hovered() { c32(t.hover) } else { c32(t.surface) };
            ui.painter().rect_filled(card_rect, CornerRadius::same(10), bg);
            ui.painter().rect_stroke(
                card_rect,
                CornerRadius::same(10),
                Stroke::new(1.0, c32a(if resp.hovered() { t.accent } else { t.border }, if resp.hovered() { 110 } else { 45 })),
                egui::StrokeKind::Inside,
            );
            let art_rect = egui::Rect::from_min_size(card_rect.min + vec2(10.0, 10.0), vec2(card_w - 20.0, card_w - 20.0));
            if let Some(t_tex) = tex {
                paint_rounded_texture(ui, art_rect, t_tex, 8);
            } else {
                ui.painter().rect_filled(art_rect, CornerRadius::same(8), c32(t.chip));
                ui.painter().circle_stroke(art_rect.center(), (card_w - 20.0) * 0.24, Stroke::new(2.0, c32a(t.accent, 110)));
            }
            if resp.hovered() {
                let pr = egui::Rect::from_center_size(pos2(art_rect.right() - 22.0, art_rect.bottom() - 22.0), vec2(34.0, 34.0));
                ui.painter().circle_filled(pr.center(), 17.0, c32(t.accent));
                paint_icon(ui.painter(), pr.shrink(9.0).translate(vec2(1.0, 0.0)), Icon::Play, c32(t.ink));
            }
            ui.painter().text(
                pos2(card_rect.left() + 10.0, art_rect.bottom() + 15.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&pl.title, (card_w - 20.0) / 7.2),
                FontId::proportional(12.5),
                c32(t.foreground),
            );
            ui.painter().text(
                pos2(card_rect.left() + 10.0, art_rect.bottom() + 32.0),
                Align2::LEFT_CENTER,
                truncate_to_width(&pl.author, (card_w - 20.0) / 6.6),
                FontId::proportional(11.0),
                c32(t.muted),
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
    let cols = ((ui.available_width() / 160.0).floor() as usize).max(2);
    let card_w = ((ui.available_width() - (cols as f32 - 1.0) * 14.0) / cols as f32).max(120.0);
    egui::Grid::new("artist_grid").spacing(vec2(14.0, 14.0)).show(ui, |ui| {
        for (i, ar) in artists.iter().enumerate() {
            app.ensure_thumb_url(&ar.id, &ar.thumbnail);
            let tex = app.textures.get(&ar.id);
            let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_w + 42.0), Sense::click());
            let bg = if resp.hovered() { c32(t.hover) } else { c32(t.surface) };
            ui.painter().rect_filled(card_rect, CornerRadius::same(12), bg);
            let art_side = card_w - 20.0;
            let art_rect = egui::Rect::from_min_size(card_rect.min + vec2(10.0, 10.0), vec2(art_side, art_side));
            let rad = (art_side * 0.5).min(255.0) as u8;
            if let Some(t_tex) = tex {
                paint_rounded_texture(ui, art_rect, t_tex, rad);
            } else {
                ui.painter().circle_filled(art_rect.center(), art_side * 0.5, c32(t.chip));
                let ch = ar.name.chars().next().unwrap_or('♪').to_uppercase().to_string();
                ui.painter().text(art_rect.center(), Align2::CENTER_CENTER, ch, FontId::proportional(24.0), c32(t.subtext));
            }
            ui.painter().text(
                pos2(card_rect.center().x, art_rect.bottom() + 18.0),
                Align2::CENTER_CENTER,
                truncate_to_width(&ar.name, (card_w - 16.0) / 7.2),
                FontId::proportional(12.5),
                c32(t.foreground),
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

fn draw_tabs(ui: &mut Ui, labels: &[&str], active: &mut usize, t: &crate::theme::ThemeColors) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, lbl) in labels.iter().enumerate() {
            if chip_btn(ui, lbl, *active == i, t).clicked() {
                *active = i;
            }
        }
    });
}

fn chip_btn(ui: &mut Ui, label: &str, active: bool, t: &crate::theme::ThemeColors) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(12.0)
                .color(c32(if active { t.ink } else { t.subtext })),
        )
        .fill(c32(if active { t.accent } else { t.surface }))
        .stroke(Stroke::new(
            1.0,
            if active { c32(t.accent) } else { c32a(t.border, 85) },
        ))
        .corner_radius(CornerRadius::same(14))
        .min_size(vec2(0.0, 28.0)),
    )
}

fn accent_btn(ui: &mut Ui, label: &str, t: &crate::theme::ThemeColors) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.5).strong().color(c32(t.ink)))
            .fill(c32(t.accent))
            .corner_radius(CornerRadius::same(16))
            .min_size(vec2(88.0, 32.0)),
    )
}

fn kpi_card(ui: &mut Ui, label: &str, value: &str, t: &crate::theme::ThemeColors) {
    Frame::new()
        .fill(c32(t.surface))
        .stroke(Stroke::new(1.0, c32a(t.border, 70)))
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
    ui.label(RichText::new(title).size(10.5).strong().color(c32(t.muted)));
    ui.add_space(5.0);
    Frame::new()
        .fill(c32(t.surface))
        .stroke(Stroke::new(1.0, c32a(t.border, 65)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, add_contents);
}

fn empty_state(ui: &mut Ui, title: &str, subtitle: &str, t: &crate::theme::ThemeColors) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).size(17.0).strong().color(c32(t.subtext)));
        ui.add_space(6.0);
        ui.label(RichText::new(subtitle).size(12.5).color(c32(t.muted)));
    });
}
