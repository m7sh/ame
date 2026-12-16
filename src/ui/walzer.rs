use std::time::Instant;

use image::DynamicImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use crate::theme::rgb;

pub struct AnimState {
    pub last_tick: Instant,
    pub last_progress_ts: Instant,
    pub vu_l_db: f32,
    pub vu_r_db: f32,
    pub phase: f32,
    pub latest_bands: Vec<f32>,
    pub loader_frame: usize,
}

impl Default for AnimState {
    fn default() -> Self {
        Self {
            last_tick: Instant::now(),
            last_progress_ts: Instant::now(),
            vu_l_db: -60.0,
            vu_r_db: -60.0,
            phase: 0.0,
            latest_bands: Vec::new(),
            loader_frame: 0,
        }
    }
}

impl AnimState {
    pub fn push_bands(&mut self, bands: Vec<f32>) {
        if bands.is_empty() {
            return;
        }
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

    pub fn tick(&mut self, _is_playing: bool, _is_paused: bool, _pos: f64, _dur: f64, _speed: f64) {
        let dt = self.last_tick.elapsed().as_secs_f32().clamp(0.01, 0.2);
        self.last_tick = Instant::now();
        self.phase += dt;
        self.loader_frame = self.loader_frame.wrapping_add(1);
    }

    pub fn effective_pos(
        &self,
        is_playing: bool,
        is_paused: bool,
        pos: f64,
        dur: f64,
        speed: f64,
    ) -> f64 {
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
