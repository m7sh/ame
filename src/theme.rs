use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use egui::Color32;
use image::DynamicImage;

pub fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() < 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some((r, g, b))
}

#[inline]
pub fn c32(rgb: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

#[inline]
pub fn c32a(rgb: (u8, u8, u8), alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha)
}

pub fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), f: f32) -> (u8, u8, u8) {
    let f = f.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * f).round() as u8 };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

#[derive(Debug, Clone)]
pub struct ThemeColors {
    pub name: String,
    pub mode: String,
    pub background: (u8, u8, u8),
    pub panel: (u8, u8, u8),
    pub surface: (u8, u8, u8),
    pub hover: (u8, u8, u8),
    pub chip: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub foreground: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub subtext: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub primary: (u8, u8, u8),
    pub secondary: (u8, u8, u8),
    pub success: (u8, u8, u8),
    pub warning: (u8, u8, u8),
    pub danger: (u8, u8, u8),
    pub ink: (u8, u8, u8),
}

pub fn beatline_theme() -> ThemeColors {
    ThemeColors {
        name: "Beatline".to_string(),
        mode: "dark".to_string(),
        background: (0x10, 0x12, 0x15),
        panel: (0x15, 0x18, 0x1c),
        surface: (0x1c, 0x20, 0x26),
        hover: (0x26, 0x2b, 0x33),
        chip: (0x23, 0x27, 0x2e),
        border: (0x54, 0x59, 0x62),
        foreground: (0xe8, 0xe4, 0xd8),
        muted: (0x82, 0x87, 0x92),
        subtext: (0xbc, 0xb7, 0xa8),
        accent: (0xf0, 0xb9, 0x49),
        primary: (0xf0, 0xb9, 0x49),
        secondary: (0xe8, 0xd8, 0xaa),
        success: (0x9e, 0xd6, 0x70),
        warning: (0xf0, 0xb9, 0x49),
        danger: (0xe0, 0x6c, 0x75),
        ink: (0x11, 0x13, 0x16),
    }
}

pub fn oxide_theme() -> ThemeColors {
    ThemeColors {
        name: "Oxide 26".to_string(),
        mode: "dark".to_string(),
        background: (0x09, 0x07, 0x03),
        panel: (0x13, 0x0e, 0x07),
        surface: (0x1e, 0x17, 0x0d),
        hover: (0x2c, 0x23, 0x17),
        chip: (0x2c, 0x23, 0x17),
        border: (0x65, 0x6b, 0x5b),
        foreground: (0xe7, 0xd5, 0xb9),
        muted: (0x65, 0x6b, 0x5b),
        subtext: (0xa8, 0x9a, 0x84),
        accent: (0x4f, 0xc2, 0x92),
        primary: (0xe0, 0xa0, 0x5f),
        secondary: (0xc2, 0x52, 0x47),
        success: (0x4f, 0xc2, 0x92),
        warning: (0xe0, 0xa0, 0x5f),
        danger: (0xf3, 0x75, 0x65),
        ink: (0x13, 0x0e, 0x07),
    }
}

pub fn walzer_theme() -> ThemeColors {
    ThemeColors {
        name: "Walzer".to_string(),
        mode: "dark".to_string(),
        background: (0x0a, 0x0a, 0x0b),
        panel: (0x12, 0x12, 0x14),
        surface: (0x18, 0x18, 0x1b),
        hover: (0x27, 0x27, 0x2b),
        chip: (0x1e, 0x1e, 0x21),
        border: (0x2a, 0x2a, 0x2e),
        foreground: (0xe6, 0xe6, 0xe7),
        muted: (0x77, 0x77, 0x7e),
        subtext: (0xa0, 0xa0, 0xa6),
        accent: (0x3e, 0xe0, 0xb0),
        primary: (0x3c, 0xc8, 0xec),
        secondary: (0xa0, 0xa0, 0xa6),
        success: (0x3e, 0xe0, 0xb0),
        warning: (0xff, 0xaa, 0x3c),
        danger: (0xff, 0x54, 0x68),
        ink: (0x04, 0x14, 0x0e),
    }
}

pub struct ThemeManager {
    pub theme_mode: String,
    state_dir: PathBuf,
    colors_toml: PathBuf,
    last_mtime: Option<SystemTime>,
    pub base_theme: ThemeColors,
    pub current_theme: ThemeColors,
}

impl ThemeManager {
    pub fn new(mode: &str) -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
        let state_dir = home.join(".local/state/omarchy/current/theme");
        let mut colors_toml = state_dir.join("colors.toml");
        if !colors_toml.exists() {
            let alt = home.join(".config/omarchy/current/theme/colors.toml");
            if alt.exists() {
                colors_toml = alt;
            }
        }
        let valid_mode = match mode {
            "beatline" | "omarchy" | "walzer" | "oxide" => mode.to_string(),
            _ => "beatline".to_string(),
        };
        let mut mgr = Self {
            theme_mode: valid_mode,
            state_dir,
            colors_toml,
            last_mtime: None,
            base_theme: beatline_theme(),
            current_theme: beatline_theme(),
        };
        mgr.base_theme = mgr.load_theme();
        mgr.current_theme = mgr.base_theme.clone();
        mgr
    }

    pub fn set_mode(&mut self, mode: &str) -> &ThemeColors {
        self.theme_mode = match mode {
            "beatline" | "omarchy" | "walzer" | "oxide" => mode.to_string(),
            _ => "beatline".to_string(),
        };
        self.base_theme = self.load_theme();
        self.current_theme = self.base_theme.clone();
        &self.current_theme
    }

    pub fn cycle_mode(&mut self) -> &ThemeColors {
        let next = match self.theme_mode.as_str() {
            "beatline" => "oxide",
            "oxide" => "omarchy",
            "omarchy" => "walzer",
            _ => "beatline",
        };
        self.set_mode(next)
    }

    fn read_omarchy_name(&self) -> String {
        if let Some(parent) = self.state_dir.parent() {
            let name_file = parent.join("theme.name");
            if let Ok(s) = fs::read_to_string(name_file) {
                let t = s.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
        "Omarchy".to_string()
    }

    pub fn load_theme(&mut self) -> ThemeColors {
        if self.theme_mode == "beatline" {
            return beatline_theme();
        }
        if self.theme_mode == "oxide" {
            return oxide_theme();
        }
        if self.theme_mode == "walzer" {
            return walzer_theme();
        }

        if let Ok(meta) = fs::metadata(&self.colors_toml) {
            self.last_mtime = meta.modified().ok();
        }
        if let Ok(raw) = fs::read_to_string(&self.colors_toml) {
            if let Ok(val) = raw.parse::<toml::Value>() {
                if let Some(tbl) = val.as_table() {
                    let get_c = |keys: &[&str], def: (u8, u8, u8)| -> (u8, u8, u8) {
                        for k in keys {
                            if let Some(s) = tbl.get(*k).and_then(|v| v.as_str()) {
                                if let Some(rgb_v) = parse_hex(s) {
                                    return rgb_v;
                                }
                            }
                        }
                        def
                    };
                    let panel = get_c(&["background", "bg"], (0x13, 0x0e, 0x07));
                    let bg = get_c(&["darker_background", "darker_bg", "dark_background"], panel);
                    let surface = get_c(&["lighter_background", "lighter_bg", "surface"], (0x1e, 0x17, 0x0d));
                    let selection = get_c(&["selection", "active_tab_background"], (0x2c, 0x23, 0x17));
                    let fg = get_c(&["foreground", "fg"], (0xe7, 0xd5, 0xb9));
                    let muted = get_c(&["muted"], (0x65, 0x6b, 0x5b));
                    let subtext = get_c(&["dark_foreground", "dark_fg"], fg);
                    let accent = get_c(&["bright_blue", "accent"], (0x4f, 0xc2, 0x92));
                    let primary = get_c(&["yellow", "orange", "cyan"], accent);
                    let secondary = get_c(&["red", "magenta"], (0xc2, 0x52, 0x47));
                    let success = get_c(&["bright_blue", "green"], accent);
                    let warning = get_c(&["yellow", "orange"], primary);
                    let danger = get_c(&["bright_red", "red"], secondary);
                    return ThemeColors {
                        name: self.read_omarchy_name(),
                        mode: tbl
                            .get("mode")
                            .and_then(|v| v.as_str())
                            .unwrap_or("dark")
                            .to_string(),
                        background: bg,
                        panel,
                        surface,
                        hover: selection,
                        chip: selection,
                        border: muted,
                        foreground: fg,
                        muted,
                        subtext,
                        accent,
                        primary,
                        secondary,
                        success,
                        warning,
                        danger,
                        ink: panel,
                    };
                }
            }
        }
        oxide_theme()
    }

    pub fn poll_omarchy_reload(&mut self) -> bool {
        if self.theme_mode != "omarchy" {
            return false;
        }
        if let Ok(meta) = fs::metadata(&self.colors_toml) {
            if let Ok(mtime) = meta.modified() {
                if Some(mtime) != self.last_mtime {
                    self.base_theme = self.load_theme();
                    self.current_theme = self.base_theme.clone();
                    return true;
                }
            }
        }
        false
    }

    pub fn apply_artwork_tint(&mut self, img: Option<&DynamicImage>) {
        let Some(im) = img else {
            self.current_theme = self.base_theme.clone();
            return;
        };
        if let Some((accent, primary)) = extract_artwork_colors(im) {
            let mut tinted = self.base_theme.clone();
            tinted.accent = lerp_rgb(self.base_theme.accent, accent, 0.72);
            tinted.primary = lerp_rgb(self.base_theme.primary, primary, 0.65);
            self.current_theme = tinted;
        } else {
            self.current_theme = self.base_theme.clone();
        }
    }
}

pub fn extract_artwork_colors(img: &DynamicImage) -> Option<((u8, u8, u8), (u8, u8, u8))> {
    let small = img.resize_exact(24, 24, image::imageops::FilterType::Triangle).to_rgb8();
    let mut best_sat = 0.0f32;
    let mut best = (0x4f, 0xc2, 0x92);
    let mut second = (0xe0, 0xa0, 0x5f);
    let mut found = false;

    for px in small.pixels() {
        let [r, g, b] = px.0;
        let maxc = r.max(g).max(b) as f32 / 255.0;
        let minc = r.min(g).min(b) as f32 / 255.0;
        let l = (maxc + minc) * 0.5;
        if !(0.22..=0.82).contains(&l) {
            continue;
        }
        let sat = if maxc > minc {
            (maxc - minc) / (1.0 - (2.0 * l - 1.0).abs()).max(0.01)
        } else {
            0.0
        };
        if sat > best_sat {
            second = best;
            best_sat = sat;
            best = (r, g, b);
            found = true;
        }
    }
    if found && best_sat > 0.18 {
        Some((best, second))
    } else {
        None
    }
}
