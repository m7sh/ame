use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use image::DynamicImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::models::{Track, format_seconds};
use crate::theme::{ThemeColors, lerp_rgb, rgb, track_hue};

const BRAILLE_BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

pub struct BrailleCanvas {
    pub cols: usize,
    pub rows: usize,
    pub px_w: usize,
    pub px_h: usize,
    bits: Vec<u8>,
    colors: Vec<Option<(u8, u8, u8)>>,
    priorities: Vec<i32>,
}

impl BrailleCanvas {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let len = cols * rows;
        Self {
            cols,
            rows,
            px_w: cols * 2,
            px_h: rows * 4,
            bits: vec![0; len],
            colors: vec![None; len],
            priorities: vec![-1; len],
        }
    }

    pub fn set_px(&mut self, x: isize, y: isize, color: (u8, u8, u8), priority: i32) {
        if x < 0 || y < 0 || x >= self.px_w as isize || y >= self.px_h as isize {
            return;
        }
        let ux = x as usize;
        let uy = y as usize;
        let idx = (uy >> 2) * self.cols + (ux >> 1);
        self.bits[idx] |= BRAILLE_BITS[ux & 1][uy & 3];
        if priority >= self.priorities[idx] {
            self.colors[idx] = Some(color);
            self.priorities[idx] = priority;
        }
    }

    pub fn clear_px(&mut self, x: isize, y: isize) {
        if x < 0 || y < 0 || x >= self.px_w as isize || y >= self.px_h as isize {
            return;
        }
        let ux = x as usize;
        let uy = y as usize;
        let idx = (uy >> 2) * self.cols + (ux >> 1);
        self.bits[idx] &= !BRAILLE_BITS[ux & 1][uy & 3];
    }

    pub fn line(&mut self, mut x0: isize, mut y0: isize, x1: isize, y1: isize, color: (u8, u8, u8), priority: i32) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.set_px(x0, y0, color, priority);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: (u8, u8, u8), priority: i32, steps: usize) {
        for i in 0..steps {
            let a = (2.0 * std::f32::consts::PI * i as f32) / steps as f32;
            let x = (cx + a.cos() * r).round() as isize;
            let y = (cy + a.sin() * r).round() as isize;
            self.set_px(x, y, color, priority);
        }
    }

    pub fn ring_fill(&mut self, cx: f32, cy: f32, r_in: f32, r_out: f32, color: (u8, u8, u8), priority: i32) {
        let x0 = (cx - r_out).floor().max(0.0) as isize;
        let x1 = (cx + r_out).ceil().min((self.px_w - 1) as f32) as isize;
        let y0 = (cy - r_out).floor().max(0.0) as isize;
        let y1 = (cy + r_out).ceil().min((self.px_h - 1) as f32) as isize;
        let ri2 = r_in * r_in;
        let ro2 = r_out * r_out;
        for y in y0..=y1 {
            let dy = y as f32 - cy;
            for x in x0..=x1 {
                if ((x + y) & 1) != 0 {
                    continue;
                }
                let dx = x as f32 - cx;
                let d2 = dx * dx + dy * dy;
                if d2 >= ri2 && d2 <= ro2 {
                    self.set_px(x, y, color, priority);
                }
            }
        }
    }

    pub fn clear_below_polyline(&mut self, pts: &[(isize, isize)], max_y: isize) {
        let bottom = max_y.min(self.px_h as isize - 1);
        for win in pts.windows(2) {
            let (x0, y0) = win[0];
            let (x1, y1) = win[1];
            let steps = (x1 - x0).abs().max(1);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let x = (x0 as f32 + (x1 - x0) as f32 * t).round() as isize;
                let yt = (y0 as f32 + (y1 - y0) as f32 * t).round() as isize;
                for y in (yt + 1).max(0)..=bottom {
                    self.clear_px(x, y);
                }
            }
        }
    }

    pub fn to_lines(&self, bg: (u8, u8, u8), default_fg: (u8, u8, u8)) -> Vec<Vec<(char, Color)>> {
        let bg_c = rgb(bg.0, bg.1, bg.2);
        let _ = bg_c;
        let mut out = Vec::with_capacity(self.rows);
        for cy in 0..self.rows {
            let mut row = Vec::with_capacity(self.cols);
            for cx in 0..self.cols {
                let idx = cy * self.cols + cx;
                let b = self.bits[idx];
                if b == 0 {
                    row.push((' ', rgb(default_fg.0, default_fg.1, default_fg.2)));
                } else {
                    let c = self.colors[idx].unwrap_or(default_fg);
                    let ch = char::from_u32(0x2800 + b as u32).unwrap_or(' ');
                    row.push((ch, rgb(c.0, c.1, c.2)));
                }
            }
            out.push(row);
        }
        out
    }
}

pub struct AnimState {
    pub angle_l: f32,
    pub angle_r: f32,
    pub beat_idx: usize,
    pub beat_flash: f32,
    pub prev_bass: f32,
    pub last_beat: Instant,
    pub last_tick: Instant,
    pub last_progress_ts: Instant,
    pub ridgeline: VecDeque<Vec<f32>>,
    pub peak_level: f32,
    pub peak_hold: f32,
    pub vu_l_db: f32,
    pub vu_r_db: f32,
    pub phase: f32,
    pub latest_bands: Vec<f32>,
    pub energy: f32,
    pub loader_frame: usize,
}

impl Default for AnimState {
    fn default() -> Self {
        let mut ridgeline = VecDeque::with_capacity(8);
        for _ in 0..7 {
            ridgeline.push_back(vec![0.0; 34]);
        }
        Self {
            angle_l: 0.2,
            angle_r: 1.1,
            beat_idx: 0,
            beat_flash: 0.0,
            prev_bass: 0.0,
            last_beat: Instant::now(),
            last_tick: Instant::now(),
            last_progress_ts: Instant::now(),
            ridgeline,
            peak_level: 0.0,
            peak_hold: 0.0,
            vu_l_db: -60.0,
            vu_r_db: -60.0,
            phase: 0.0,
            latest_bands: Vec::new(),
            energy: 0.0,
            loader_frame: 0,
        }
    }
}

impl AnimState {
    pub fn push_bands(&mut self, bands: Vec<f32>) {
        if bands.is_empty() {
            return;
        }
        let n = (bands.len() / 5).max(2).min(bands.len());
        let bass = bands[..n].iter().sum::<f32>() / n as f32;
        let delta = bass - self.prev_bass;
        self.prev_bass = self.prev_bass * 0.65 + bass * 0.35;
        if delta > 0.08 && bass > 0.24 && self.last_beat.elapsed().as_secs_f32() > 0.24 {
            self.beat_idx = (self.beat_idx + 1) % 4;
            self.beat_flash = 1.0;
            self.last_beat = Instant::now();
        }
        let peak = bands.iter().copied().fold(0.0f32, f32::max);
        self.peak_level = peak.max(self.peak_level * 0.7);
        self.peak_hold = self.peak_level.max(self.peak_hold * 0.94);
        self.energy = bands.iter().sum::<f32>() / bands.len() as f32;
        self.latest_bands = bands;
    }

    pub fn push_levels(&mut self, left_db: f32, right_db: f32) {
        self.vu_l_db = if left_db > self.vu_l_db {
            self.vu_l_db * 0.25 + left_db * 0.75
        } else {
            self.vu_l_db * 0.72 + left_db * 0.28
        };
        self.vu_r_db = if right_db > self.vu_r_db {
            self.vu_r_db * 0.25 + right_db * 0.75
        } else {
            self.vu_r_db * 0.72 + right_db * 0.28
        };
    }

    pub fn tick(&mut self, is_playing: bool, is_paused: bool, pos: f64, dur: f64, speed: f64) {
        let dt = self.last_tick.elapsed().as_secs_f32().clamp(0.01, 0.2);
        self.last_tick = Instant::now();
        self.phase += dt;
        self.loader_frame = self.loader_frame.wrapping_add(1);

        let active = is_playing && !is_paused;
        if active {
            let eff = self.effective_pos(true, false, pos, dur, speed);
            let prog = if dur > 0.0 {
                (eff / dur).clamp(0.0, 1.0) as f32
            } else {
                ((eff * 0.04) % 1.0) as f32
            };
            let (rl, rr) = reel_radii(prog);
            let vel = 16.0 * speed as f32;
            self.angle_l += (vel / rl.max(2.5)) * dt;
            self.angle_r += (vel / rr.max(2.5)) * dt;

            if self.last_beat.elapsed().as_secs_f32() >= (0.5 / speed.max(0.5)) as f32 {
                self.beat_idx = (self.beat_idx + 1) % 4;
                self.beat_flash = 0.85;
                self.last_beat = Instant::now();
            }
        }
        self.beat_flash = (self.beat_flash - dt * 5.5).max(0.0);

        let row = if active && !self.latest_bands.is_empty() {
            sample_row(&self.latest_bands, 34)
        } else {
            let amp = if active { 0.68 } else { 0.22 };
            let r: Vec<f32> = (0..34)
                .map(|i| {
                    let x = i as f32 / 33.0;
                    let env = (std::f32::consts::PI * x).sin().powf(0.75);
                    let w = 0.5 * (x * 11.0 + self.phase * 1.9).sin()
                        + 0.35 * (x * 23.0 - self.phase * 2.7).cos()
                        + 0.25 * (x * 5.0 + self.phase * 0.8).sin();
                    ((0.38 + 0.42 * w).max(0.0) * env * amp).min(1.0)
                })
                .collect();
            if active {
                let p = r.iter().copied().fold(0.0f32, f32::max);
                self.peak_level = p.max(self.peak_level * 0.75);
                self.peak_hold = self.peak_level.max(self.peak_hold * 0.94);
            } else {
                self.peak_level *= 0.82;
                self.peak_hold *= 0.92;
            }
            r
        };
        if self.ridgeline.len() >= 7 {
            self.ridgeline.pop_front();
        }
        self.ridgeline.push_back(row);
    }

    pub fn effective_pos(&self, is_playing: bool, is_paused: bool, pos: f64, dur: f64, speed: f64) -> f64 {
        if is_playing && !is_paused {
            let dt = self.last_progress_ts.elapsed().as_secs_f64().clamp(0.0, 0.5);
            let p = pos + dt * speed;
            if dur > 0.0 {
                p.min(dur)
            } else {
                p
            }
        } else {
            pos
        }
    }
}

pub fn reel_radii(progress: f32) -> (f32, f32) {
    let hub = 2.6f32;
    let outer = 10.6f32;
    let area = outer * outer - hub * hub;
    let p = progress.clamp(0.0, 1.0);
    let rl = (hub * hub + area * (1.0 - p * 0.85)).sqrt();
    let rr = (hub * hub + area * (0.15 + p * 0.85)).sqrt();
    (rl, rr)
}

fn sample_row(src: &[f32], count: usize) -> Vec<f32> {
    let n = src.len();
    (0..count)
        .map(|i| {
            if n == 0 {
                return 0.0;
            }
            let pos = (i as f32 / (count - 1).max(1) as f32) * (n - 1) as f32;
            let lo = pos as usize;
            let hi = (lo + 1).min(n - 1);
            let frac = pos - lo as f32;
            let v = src[lo] * (1.0 - frac) + src[hi] * frac;
            let edge = (std::f32::consts::PI * (i as f32 / (count - 1).max(1) as f32))
                .sin()
                .powf(0.45);
            (v * (0.35 + 0.65 * edge)).clamp(0.0, 1.0)
        })
        .collect()
}

pub fn draw_reel(
    t: &ThemeColors,
    pack_radius: f32,
    angle: f32,
    active: bool,
) -> Vec<Vec<(char, Color)>> {
    let mut canvas = BrailleCanvas::new(10, 5);
    let cx = canvas.px_w as f32 / 2.0 - 0.5;
    let cy = canvas.px_h as f32 / 2.0 - 0.5;
    let hub_r = 2.2f32;
    let outer_r = 8.8f32;
    let scaled_pack = hub_r + ((pack_radius - 2.6) / 8.0) * (outer_r - hub_r);
    let pack_col = lerp_rgb(t.surface, t.primary, 0.38);
    canvas.ring_fill(cx, cy, hub_r + 0.5, scaled_pack, pack_col, 0);
    let rim_col = if active { t.foreground } else { t.subtext };
    canvas.circle(cx, cy, outer_r, rim_col, 2, 48);
    canvas.circle(cx, cy, hub_r, t.primary, 2, 20);
    let spoke_col = if active { t.foreground } else { t.muted };
    for i in 0..3 {
        let a = angle + i as f32 * (2.0 * std::f32::consts::PI / 3.0);
        let x0 = (cx + a.cos() * (hub_r + 0.4)).round() as isize;
        let y0 = (cy + a.sin() * (hub_r + 0.4)).round() as isize;
        let x1 = (cx + a.cos() * (outer_r - 1.0)).round() as isize;
        let y1 = (cy + a.sin() * (outer_r - 1.0)).round() as isize;
        canvas.line(x0, y0, x1, y1, spoke_col, 3);
    }
    canvas.to_lines(t.panel, t.foreground)
}

pub fn draw_ridgeline_lines(
    t: &ThemeColors,
    anim: &AnimState,
    cols: usize,
    rows: usize,
) -> Vec<Vec<(char, Color)>> {
    let mut canvas = BrailleCanvas::new(cols.max(12), rows.max(4));
    let px_w = canvas.px_w;
    let px_h = canvas.px_h;
    let floor_y = (px_h as isize - 3).max(0);
    for gx in (2..px_w.saturating_sub(2)).step_by(6) {
        canvas.set_px(gx as isize, floor_y, t.border, 0);
    }
    let num_rows = anim.ridgeline.len().max(1);
    let max_lift = (px_h as f32 * 0.36).max(6.0);
    let depth_span_y = (px_h as f32 * 0.56).max(8.0);
    let skew_x = (px_w as f32 * 0.16).min(14.0);

    for (r_idx, row) in anim.ridgeline.iter().enumerate() {
        let depth_frac = r_idx as f32 / (num_rows - 1).max(1) as f32;
        let base_y = (px_h as f32 - 3.0) - (1.0 - depth_frac) * depth_span_y;
        let x_off = (1.0 - depth_frac) * skew_x;
        let row_w = ((px_w as f32 - 4.0) - (1.0 - depth_frac) * (skew_x * 1.15)).max(8.0);
        let pts: Vec<(isize, isize)> = row
            .iter()
            .enumerate()
            .map(|(i, &amp)| {
                let u = i as f32 / (row.len() - 1).max(1) as f32;
                let x = (2.0 + x_off + u * row_w).round() as isize;
                let y = (base_y - amp * max_lift * (0.55 + 0.45 * depth_frac))
                    .round()
                    .clamp(0.0, (px_h - 2) as f32) as isize;
                (x, y)
            })
            .collect();
        canvas.clear_below_polyline(&pts, (base_y.round() as isize + 1).min(px_h as isize - 2));
        let col = if depth_frac > 0.85 {
            t.foreground
        } else if depth_frac > 0.45 {
            lerp_rgb(t.primary, t.foreground, (depth_frac - 0.45) / 0.4)
        } else {
            lerp_rgb(t.muted, t.primary, depth_frac / 0.45)
        };
        for w in pts.windows(2) {
            canvas.line(w[0].0, w[0].1, w[1].0, w[1].1, col, 2 + r_idx as i32);
        }
    }
    canvas.to_lines(t.panel, t.foreground)
}

pub fn render_halfblock_art(img: &DynamicImage, area: Rect, buf: &mut Buffer, bg: (u8, u8, u8)) {
    if area.width < 2 || area.height < 2 {
        return;
    }
    let (iw, ih) = (img.width(), img.height());
    if iw == 0 || ih == 0 {
        return;
    }
    // Center-crop to 1:1 square; if 4:3 YouTube thumbnail (480x360), trim black letterbox bars too
    let sq = if iw * 3 == ih * 4 {
        (ih * 3 / 4).min(iw).max(1)
    } else {
        iw.min(ih)
    };
    let cx = (iw - sq) / 2;
    let cy = (ih - sq) / 2;
    let cropped = img.crop_imm(cx, cy, sq, sq);

    let w = area.width as u32;
    let h = (area.height as u32) * 2;
    let resized = cropped
        .resize_exact(w, h, image::imageops::FilterType::Lanczos3)
        .to_rgb8();
    let _ = bg;
    for cy_cell in 0..area.height {
        for cx_cell in 0..area.width {
            let top = resized.get_pixel(cx_cell as u32, (cy_cell * 2) as u32).0;
            let bot = resized.get_pixel(cx_cell as u32, (cy_cell * 2 + 1) as u32).0;
            if let Some(cell) = buf.cell_mut((area.x + cx_cell, area.y + cy_cell)) {
                cell.set_char('▀')
                    .set_style(Style::default().fg(rgb(top[0], top[1], top[2])).bg(rgb(bot[0], bot[1], bot[2])));
            }
        }
    }
}

pub fn deterministic_waveform(track_id: &str, width: usize) -> Vec<f32> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    track_id.hash(&mut h);
    let mut seed = h.finish();
    (0..width.max(1))
        .map(|i| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = ((seed >> 32) as u32 as f32) / u32::MAX as f32;
            let u = i as f32 / (width.saturating_sub(1).max(1)) as f32;
            let contour = 0.55 + 0.45 * (std::f32::consts::PI * u).sin().powf(0.7);
            (r * contour).clamp(0.12, 1.0)
        })
        .collect()
}

pub fn render_arrangement_lines(
    t: &ThemeColors,
    current: Option<&Track>,
    queue: &[Track],
    pos: f64,
    dur: f64,
    active_playing: bool,
    energy: f32,
    width: usize,
    max_lanes: usize,
) -> Vec<Line<'static>> {
    let bg_c = rgb(t.panel.0, t.panel.1, t.panel.2);
    let mut lines = Vec::new();
    let mut lanes: Vec<(&Track, bool)> = Vec::new();
    if let Some(cur) = current {
        lanes.push((cur, true));
    }
    for tr in queue.iter().take(max_lanes.saturating_sub(lanes.len())) {
        lanes.push((tr, false));
    }
    if lanes.is_empty() {
        lines.push(Line::from(Span::styled(
            "  queue is idle — select a track to populate arrangement lanes",
            Style::default().fg(rgb(t.muted.0, t.muted.1, t.muted.2)).bg(bg_c),
        )));
        return lines;
    }

    let gutter_w = (width / 3).clamp(18, 28);
    let roll_w = width.saturating_sub(gutter_w + 2).max(10);
    let ratio = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
    let playhead_col = ((ratio * (roll_w - 1) as f64).round() as usize).min(roll_w - 1);

    let mut ruler_spans = vec![Span::styled(" ".repeat(gutter_w + 2), Style::default().bg(bg_c))];
    for c in 0..roll_w {
        if c == playhead_col {
            ruler_spans.push(Span::styled(
                "▼",
                Style::default()
                    .fg(rgb(t.foreground.0, t.foreground.1, t.foreground.2))
                    .bg(bg_c)
                    .add_modifier(Modifier::BOLD),
            ));
        } else if c % 8 == 0 {
            ruler_spans.push(Span::styled("┴", Style::default().fg(rgb(t.muted.0, t.muted.1, t.muted.2)).bg(bg_c)));
        } else {
            ruler_spans.push(Span::styled("─", Style::default().fg(rgb(t.chip.0, t.chip.1, t.chip.2)).bg(bg_c)));
        }
    }
    lines.push(Line::from(ruler_spans));

    let pal_mode = if t.name.to_ascii_lowercase().contains("walzer") {
        "walzer"
    } else {
        "oxide"
    };
    let glyphs = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

    for (idx, (tr, is_cur)) in lanes.iter().enumerate() {
        let hue = track_hue(idx, pal_mode);
        let led_col = if *is_cur {
            hue
        } else {
            lerp_rgb(t.panel, hue, 0.72)
        };
        let title_avail = gutter_w.saturating_sub(6).max(4);
        let short: String = if tr.title.chars().count() > title_avail {
            tr.title.chars().take(title_avail - 1).collect::<String>() + "…"
        } else {
            format!("{:<width$}", tr.title, width = title_avail)
        };
        let mut row = vec![
            Span::styled(format!("{:02} ", idx + 1), Style::default().fg(rgb(t.muted.0, t.muted.1, t.muted.2)).bg(bg_c)),
            Span::styled("● ", Style::default().fg(rgb(led_col.0, led_col.1, led_col.2)).bg(bg_c).add_modifier(Modifier::BOLD)),
            Span::styled(
                short,
                Style::default()
                    .fg(rgb(
                        if *is_cur { t.foreground.0 } else { t.subtext.0 },
                        if *is_cur { t.foreground.1 } else { t.subtext.1 },
                        if *is_cur { t.foreground.2 } else { t.subtext.2 },
                    ))
                    .bg(bg_c),
            ),
            Span::styled("  ", Style::default().bg(bg_c)),
        ];

        let wave = deterministic_waveform(&tr.id, roll_w);
        let dim_hue = lerp_rgb(t.border, hue, 0.45);
        let bright_hue = lerp_rgb(hue, t.foreground, if *is_cur && active_playing { 0.25 } else { 0.0 });
        for (ci, &amp0) in wave.iter().enumerate() {
            if ci == playhead_col && *is_cur {
                row.push(Span::styled(
                    "│",
                    Style::default()
                        .fg(rgb(t.foreground.0, t.foreground.1, t.foreground.2))
                        .bg(bg_c)
                        .add_modifier(Modifier::BOLD),
                ));
                continue;
            }
            let mut amp = amp0;
            if *is_cur && active_playing {
                amp = (amp + 0.18 * energy * (ci as f32 * 0.7 + pos as f32 * 5.0).sin()).clamp(0.1, 1.0);
            }
            let gi = ((amp * 7.0).round() as usize).min(7);
            let col = if *is_cur && ci <= playhead_col {
                bright_hue
            } else if *is_cur {
                hue
            } else {
                dim_hue
            };
            row.push(Span::styled(
                glyphs[gi].to_string(),
                Style::default().fg(rgb(col.0, col.1, col.2)).bg(bg_c),
            ));
        }
        lines.push(Line::from(row));
    }
    let _ = format_seconds;
    lines
}
