use std::fmt::Write as _;
use std::time::Instant;

use image::DynamicImage;
use image::imageops::FilterType;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use crate::theme::rgb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageProtocol {
    Sixel,
    Kitty,
    Halfblock,
}

pub fn detect_image_protocol() -> ImageProtocol {
    if let Ok(forced) = std::env::var("AME_IMAGE_PROTOCOL") {
        match forced.trim().to_ascii_lowercase().as_str() {
            "sixel" => return ImageProtocol::Sixel,
            "kitty" | "tgp" => return ImageProtocol::Kitty,
            "halfblock" | "halfcell" => return ImageProtocol::Halfblock,
            _ => {}
        }
    }
    if std::env::var_os("KITTY_WINDOW_ID").is_some()
        || std::env::var_os("GHOSTTY_RESOURCES_DIR").is_some()
    {
        return ImageProtocol::Kitty;
    }
    let term = std::env::var("TERM").unwrap_or_default().to_ascii_lowercase();
    let term_prog = std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if term.contains("kitty") || term_prog.contains("ghostty") || term_prog.contains("wezterm") {
        return ImageProtocol::Kitty;
    }
    if term.contains("foot")
        || term_prog.contains("foot")
        || term.contains("contour")
        || term.contains("mlterm")
        || term_prog.contains("konsole")
        || term.contains("yaft")
    {
        return ImageProtocol::Sixel;
    }
    // Fallback probe (DA1 + Kitty TGP) for terminals like foot configured with TERM=xterm-256color
    if !term.is_empty()
        && term != "dumb"
        && std::env::var("AME_DISABLE_TERMINAL_PROBE").as_deref() != Ok("1")
    {
        if let Some(proto) = probe_terminal_protocol() {
            return proto;
        }
    }
    ImageProtocol::Halfblock
}

fn probe_terminal_protocol() -> Option<ImageProtocol> {
    use std::io::{IsTerminal, Write};
    use std::time::{Duration, Instant};

    if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        return None;
    }
    if crossterm::terminal::enable_raw_mode().is_err() {
        return None;
    }

    let res = (|| -> Option<ImageProtocol> {
        let mut stdout = std::io::stdout().lock();
        // Query Kitty TGP support + Primary Device Attributes (DA1)
        stdout
            .write_all(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[c")
            .ok()?;
        stdout.flush().ok()?;
        drop(stdout);

        let mut buf = Vec::with_capacity(128);
        let mut tmp = [0u8; 64];
        let deadline = Instant::now() + Duration::from_millis(90);

        while Instant::now() < deadline {
            let rem_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .max(1) as i32;
            let mut pfd = libc::pollfd {
                fd: libc::STDIN_FILENO,
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut pfd, 1, rem_ms) };
            if ready <= 0 {
                break;
            }
            if (pfd.revents & libc::POLLIN) != 0 {
                let n = unsafe {
                    libc::read(
                        libc::STDIN_FILENO,
                        tmp.as_mut_ptr() as *mut libc::c_void,
                        tmp.len(),
                    )
                };
                if n <= 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n as usize]);
                // DA1 reply ends with 'c' after "\x1b[?"
                if let Some(da_pos) = buf.windows(3).position(|w| w == b"\x1b[?") {
                    if buf[da_pos..].contains(&b'c') {
                        break;
                    }
                }
            } else {
                break;
            }
        }

        let resp = String::from_utf8_lossy(&buf);
        parse_probe_response(&resp)
    })();

    let _ = crossterm::terminal::disable_raw_mode();
    res
}

pub(crate) fn parse_probe_response(resp: &str) -> Option<ImageProtocol> {
    if resp.contains("\x1b_Gi=31;OK") {
        return Some(ImageProtocol::Kitty);
    }
    if let Some(idx) = resp.find("\x1b[?") {
        let rest = &resp[idx + 3..];
        if let Some(end) = rest.find('c') {
            let params = &rest[..end];
            if params.split(';').any(|p| p == "4") {
                return Some(ImageProtocol::Sixel);
            }
        }
    }
    None
}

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

pub fn prepare_square_artwork(img: &DynamicImage) -> DynamicImage {
    let (iw, ih) = (img.width(), img.height());
    if iw == 0 || ih == 0 {
        return img.clone();
    }
    // Trim 4:3 YouTube black letterbox bars if present, then center-crop to 1:1
    let sq = if iw * 3 == ih * 4 {
        (ih * 3 / 4).min(iw).max(1)
    } else {
        iw.min(ih)
    };
    let cx = (iw - sq) / 2;
    let cy = (ih - sq) / 2;
    img.crop_imm(cx, cy, sq, sq)
}

pub fn render_halfblock_art(img: &DynamicImage, area: Rect, buf: &mut Buffer, _bg: (u8, u8, u8)) {
    if area.width < 2 || area.height < 2 {
        return;
    }
    let cropped = prepare_square_artwork(img);
    let w = area.width as u32;
    let h = (area.height as u32) * 2;
    let resized = cropped.resize_exact(w, h, FilterType::Lanczos3).to_rgb8();
    for cy_cell in 0..area.height {
        for cx_cell in 0..area.width {
            let top = resized.get_pixel(cx_cell as u32, (cy_cell * 2) as u32).0;
            let bot = resized.get_pixel(cx_cell as u32, (cy_cell * 2 + 1) as u32).0;
            if let Some(cell) = buf.cell_mut((area.x + cx_cell, area.y + cy_cell)) {
                cell.set_char('▀').set_style(
                    Style::default()
                        .fg(rgb(top[0], top[1], top[2]))
                        .bg(rgb(bot[0], bot[1], bot[2])),
                );
            }
        }
    }
}

pub fn encode_sixel(img: &DynamicImage, target_px_w: u32, target_px_h: u32) -> String {
    let w = target_px_w.clamp(32, 480);
    let h = (target_px_h.clamp(30, 480) / 6).max(1) * 6;
    let sq = prepare_square_artwork(img);
    let rgb_img = sq.resize_exact(w, h, FilterType::Lanczos3).to_rgb8();
    let raw = rgb_img.as_raw();

    // Floyd-Steinberg error-diffusion quantization onto a 6x6x6 color cube (216 colors)
    const LEVELS: [i16; 6] = [0, 51, 102, 153, 204, 255];
    let mut err_buf: Vec<[i16; 3]> = raw
        .chunks_exact(3)
        .map(|p| [p[0] as i16, p[1] as i16, p[2] as i16])
        .collect();
    let mut indexed = vec![0u8; (w * h) as usize];
    let mut used = [false; 216];

    let quant_ch = |v: i16| -> usize {
        let vc = v.clamp(0, 255);
        ((vc * 5 + 127) / 255) as usize
    };

    for y in 0..h as usize {
        for x in 0..w as usize {
            let idx = y * w as usize + x;
            let [r, g, b] = err_buf[idx];
            let qr = quant_ch(r);
            let qg = quant_ch(g);
            let qb = quant_ch(b);
            let cidx = (qr * 36 + qg * 6 + qb) as u8;
            indexed[idx] = cidx;
            used[cidx as usize] = true;

            let er = r.clamp(0, 255) - LEVELS[qr];
            let eg = g.clamp(0, 255) - LEVELS[qg];
            let eb = b.clamp(0, 255) - LEVELS[qb];

            let mut spread = |nx: usize, ny: usize, num: i16| {
                if nx < w as usize && ny < h as usize {
                    let nidx = ny * w as usize + nx;
                    err_buf[nidx][0] += (er * num) >> 4;
                    err_buf[nidx][1] += (eg * num) >> 4;
                    err_buf[nidx][2] += (eb * num) >> 4;
                }
            };
            spread(x + 1, y, 7);
            if x > 0 {
                spread(x - 1, y + 1, 3);
            }
            spread(x, y + 1, 5);
            spread(x + 1, y + 1, 1);
        }
    }

    let mut out = String::with_capacity((w * h / 2) as usize);
    let _ = write!(out, "\x1bP0;0;0q\"1;1;{w};{h}");

    for (ci, &is_used) in used.iter().enumerate() {
        if !is_used {
            continue;
        }
        let r_pct = (LEVELS[ci / 36] as u32 * 100) / 255;
        let g_pct = (LEVELS[(ci / 6) % 6] as u32 * 100) / 255;
        let b_pct = (LEVELS[ci % 6] as u32 * 100) / 255;
        let _ = write!(out, "#{ci};2;{r_pct};{g_pct};{b_pct}");
    }

    let w_us = w as usize;
    let h_us = h as usize;
    let mut band_row = vec![0u8; w_us];
    for band_y in (0..h_us).step_by(6) {
        let mut first_color = true;
        for (ci, &is_used) in used.iter().enumerate() {
            if !is_used {
                continue;
            }
            let c_u8 = ci as u8;
            let mut any = false;
            for x in 0..w_us {
                let mut mask = 0u8;
                for dy in 0..6 {
                    if indexed[(band_y + dy) * w_us + x] == c_u8 {
                        mask |= 1 << dy;
                    }
                }
                band_row[x] = mask;
                if mask != 0 {
                    any = true;
                }
            }
            if !any {
                continue;
            }
            if !first_color {
                out.push('$');
            }
            first_color = false;
            let _ = write!(out, "#{ci}");

            // Trim trailing zero-mask columns in this color pass
            let mut end_x = w_us;
            while end_x > 0 && band_row[end_x - 1] == 0 {
                end_x -= 1;
            }
            let mut x = 0;
            while x < end_x {
                let val = band_row[x];
                let mut run = 1;
                while x + run < end_x && band_row[x + run] == val {
                    run += 1;
                }
                let ch = (val + 63) as char;
                if run >= 3 {
                    let _ = write!(out, "!{run}{ch}");
                } else {
                    for _ in 0..run {
                        out.push(ch);
                    }
                }
                x += run;
            }
        }
        if band_y + 6 < h_us {
            out.push('-');
        }
    }
    out.push_str("\x1b\\");
    out
}

pub fn encode_kitty_tgp(img: &DynamicImage, cols: u16, rows: u16, px_w: u32, px_h: u32) -> String {
    let w = px_w.clamp(32, 480);
    let h = px_h.clamp(32, 480);
    let sq = prepare_square_artwork(img);
    let rgb_img = sq.resize_exact(w, h, FilterType::Lanczos3).to_rgb8();
    let b64 = base64_encode(rgb_img.as_raw());
    let bytes = b64.as_bytes();
    let mut out = String::with_capacity(bytes.len() + 128);
    const CHUNK: usize = 4096;
    let total_chunks = (bytes.len() + CHUNK - 1) / CHUNK;
    for (idx, chunk) in bytes.chunks(CHUNK).enumerate() {
        let more = if idx + 1 < total_chunks { 1 } else { 0 };
        let chunk_str = std::str::from_utf8(chunk).unwrap_or("");
        if idx == 0 {
            let _ = write!(
                out,
                "\x1b_Ga=T,f=24,s={w},v={h},c={cols},r={rows},q=2,m={more};{chunk_str}\x1b\\"
            );
        } else {
            let _ = write!(out, "\x1b_Gm={more};{chunk_str}\x1b\\");
        }
    }
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TBL[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[(n & 63) as usize] as char } else { '=' });
    }
    out
}
