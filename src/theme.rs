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
    /// Main scrollable canvas (`--pageBG`).
    pub background: (u8, u8, u8),
    /// Glass sidebar / player pill / side panel base (`--glassMaterialBackground`).
    pub panel: (u8, u8, u8),
    /// Cards / shelves (`--shelfBG` / `--opaqueShelfBG`).
    pub surface: (u8, u8, u8),
    /// Row / button hover fill (`--tracklistHoverColor`).
    pub hover: (u8, u8, u8),
    /// Subtle control tracks / segmented bg (`--systemQuaternary`).
    pub chip: (u8, u8, u8),
    /// Hairline dividers & inner strokes (`--labelDivider` / `--glassMaterialInnerStroke`).
    pub border: (u8, u8, u8),
    /// Primary label text (`--systemPrimary`).
    pub foreground: (u8, u8, u8),
    /// Tertiary/hint text (`--systemTertiary`).
    pub muted: (u8, u8, u8),
    /// Secondary label text (`--systemSecondary`).
    pub subtext: (u8, u8, u8),
    /// Key accent color (`--keyColor`).
    pub accent: (u8, u8, u8),
    /// Primary pill button background (`--button-pill-background-color`).
    pub primary: (u8, u8, u8),
    /// Secondary accent for gradients / visualizer (`--keyColor-rollover`).
    pub secondary: (u8, u8, u8),
    pub success: (u8, u8, u8),
    pub warning: (u8, u8, u8),
    pub danger: (u8, u8, u8),
    /// Text drawn on top of `primary` pill buttons (`--button-pill-color`).
    pub ink: (u8, u8, u8),
}

/// BitChord / Apple Music Dark theme (tokens.css `data-theme='dark'`).
pub fn bitchord_dark_theme() -> ThemeColors {
    ThemeColors {
        name: "BitChord Dark".to_string(),
        mode: "dark".to_string(),
        background: (0x1f, 0x1f, 0x1f),
        panel: (0x26, 0x26, 0x28),
        surface: (0x2b, 0x2b, 0x2e),
        hover: (0x36, 0x36, 0x3a),
        chip: (0x3a, 0x3a, 0x3c),
        border: (0x48, 0x48, 0x4c),
        foreground: (0xeb, 0xeb, 0xeb),
        muted: (0x78, 0x78, 0x7d),
        subtext: (0xaa, 0xaa, 0xaf),
        accent: (0xfa, 0x58, 0x6a),
        primary: (0xff, 0xff, 0xff),
        secondary: (0xff, 0x7a, 0x8d),
        success: (0x32, 0xd7, 0x4b),
        warning: (0xff, 0xd6, 0x0a),
        danger: (0xff, 0x45, 0x3a),
        ink: (0x11, 0x11, 0x13),
    }
}

/// BitChord / Apple Music Light theme (tokens.css `:root`).
pub fn bitchord_light_theme() -> ThemeColors {
    ThemeColors {
        name: "BitChord Light".to_string(),
        mode: "light".to_string(),
        background: (0xff, 0xff, 0xff),
        panel: (0xf5, 0xf5, 0xf7),
        surface: (0xf2, 0xf2, 0xf7),
        hover: (0xe8, 0xe8, 0xed),
        chip: (0xe5, 0xe5, 0xea),
        border: (0xd1, 0xd1, 0xd6),
        foreground: (0x14, 0x14, 0x16),
        muted: (0x86, 0x86, 0x8b),
        subtext: (0x5c, 0x5c, 0x61),
        accent: (0xd6, 0x00, 0x17),
        primary: (0x11, 0x11, 0x13),
        secondary: (0xfa, 0x58, 0x6a),
        success: (0x28, 0xcd, 0x41),
        warning: (0xff, 0x9f, 0x0a),
        danger: (0xff, 0x3b, 0x30),
        ink: (0xff, 0xff, 0xff),
    }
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
        border: (0x3a, 0x40, 0x4a),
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
        border: (0x4a, 0x43, 0x38),
        foreground: (0xe7, 0xd5, 0xb9),
        muted: (0x76, 0x72, 0x66),
        subtext: (0xa8, 0x9a, 0x84),
        accent: (0x4f, 0xc2, 0x92),
        primary: (0xe7, 0xd5, 0xb9),
        secondary: (0xe0, 0xa0, 0x5f),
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
        chip: (0x22, 0x22, 0x26),
        border: (0x32, 0x32, 0x37),
        foreground: (0xe6, 0xe6, 0xe7),
        muted: (0x77, 0x77, 0x7e),
        subtext: (0xa0, 0xa0, 0xa6),
        accent: (0x3e, 0xe0, 0xb0),
        primary: (0xe6, 0xe6, 0xe7),
        secondary: (0x3c, 0xc8, 0xec),
        success: (0x3e, 0xe0, 0xb0),
        warning: (0xff, 0xaa, 0x3c),
        danger: (0xff, 0x54, 0x68),
        ink: (0x04, 0x14, 0x0e),
    }
}

pub struct ThemeManager {
    pub theme_mode: String,
    state_dir: std::path::PathBuf,
    colors_toml: std::path::PathBuf,
    last_mtime: Option<std::time::SystemTime>,
    pub base_theme: ThemeColors,
    pub current_theme: ThemeColors,
    pub mesh_palette: [(u8, u8, u8); 4],
}

impl ThemeManager {
    pub fn new(mode: &str) -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/tmp"));
        let state_dir = home.join(".local/state/omarchy/current/theme");
        let mut colors_toml = state_dir.join("colors.toml");
        if !colors_toml.exists() {
            let alt = home.join(".config/omarchy/current/theme/colors.toml");
            if alt.exists() {
                colors_toml = alt;
            }
        }
        let valid_mode = Self::normalize_mode(mode);
        let base = bitchord_dark_theme();
        let mut mgr = Self {
            theme_mode: valid_mode,
            state_dir,
            colors_toml,
            last_mtime: None,
            mesh_palette: default_mesh_palette(&base),
            base_theme: base.clone(),
            current_theme: base,
        };
        mgr.base_theme = mgr.load_theme();
        mgr.current_theme = mgr.base_theme.clone();
        mgr.mesh_palette = default_mesh_palette(&mgr.base_theme);
        mgr
    }

    fn normalize_mode(mode: &str) -> String {
        match mode {
            "bitchord" | "bitchord_light" | "omarchy" | "beatline" | "oxide" | "walzer" => {
                mode.to_string()
            }
            _ => "bitchord".to_string(),
        }
    }

    pub fn set_mode(&mut self, mode: &str) -> &ThemeColors {
        self.theme_mode = Self::normalize_mode(mode);
        self.base_theme = self.load_theme();
        self.current_theme = self.base_theme.clone();
        self.mesh_palette = default_mesh_palette(&self.base_theme);
        &self.current_theme
    }

    pub fn cycle_mode(&mut self) -> &ThemeColors {
        let next = match self.theme_mode.as_str() {
            "bitchord" => "bitchord_light",
            "bitchord_light" => "omarchy",
            "omarchy" => "beatline",
            "beatline" => "oxide",
            "oxide" => "walzer",
            _ => "bitchord",
        };
        self.set_mode(next)
    }

    fn read_omarchy_name(&self) -> String {
        if let Some(parent) = self.state_dir.parent() {
            let name_file = parent.join("theme.name");
            if let Ok(s) = std::fs::read_to_string(name_file) {
                let t = s.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
        "Omarchy".to_string()
    }

    pub fn load_theme(&mut self) -> ThemeColors {
        match self.theme_mode.as_str() {
            "bitchord" => return bitchord_dark_theme(),
            "bitchord_light" => return bitchord_light_theme(),
            "beatline" => return beatline_theme(),
            "oxide" => return oxide_theme(),
            "walzer" => return walzer_theme(),
            _ => {}
        }

        if let Ok(meta) = std::fs::metadata(&self.colors_toml) {
            self.last_mtime = meta.modified().ok();
        }
        if let Ok(raw) = std::fs::read_to_string(&self.colors_toml) {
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
                    let panel = get_c(&["background", "bg"], (0x26, 0x26, 0x28));
                    let bg = get_c(&["darker_background", "darker_bg", "dark_background"], panel);
                    let surface = get_c(&["lighter_background", "lighter_bg", "surface"], (0x2b, 0x2b, 0x2e));
                    let selection = get_c(&["selection", "active_tab_background"], (0x36, 0x36, 0x3a));
                    let fg = get_c(&["foreground", "fg"], (0xeb, 0xeb, 0xeb));
                    let muted = get_c(&["muted"], (0x78, 0x78, 0x7d));
                    let subtext = get_c(&["dark_foreground", "dark_fg"], fg);
                    let accent = get_c(&["accent", "bright_blue"], (0xfa, 0x58, 0x6a));
                    let secondary = get_c(&["red", "magenta", "orange"], accent);
                    let success = get_c(&["green", "bright_green"], accent);
                    let warning = get_c(&["yellow", "orange"], accent);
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
                        primary: fg,
                        secondary,
                        success,
                        warning,
                        danger,
                        ink: panel,
                    };
                }
            }
        }
        bitchord_dark_theme()
    }

    pub fn poll_omarchy_reload(&mut self) -> bool {
        if self.theme_mode != "omarchy" {
            return false;
        }
        if let Ok(meta) = std::fs::metadata(&self.colors_toml) {
            if let Ok(mtime) = meta.modified() {
                if Some(mtime) != self.last_mtime {
                    self.base_theme = self.load_theme();
                    self.current_theme = self.base_theme.clone();
                    self.mesh_palette = default_mesh_palette(&self.base_theme);
                    return true;
                }
            }
        }
        false
    }

    pub fn apply_artwork_tint(&mut self, img: Option<&DynamicImage>) {
        let Some(im) = img else {
            self.current_theme = self.base_theme.clone();
            self.mesh_palette = default_mesh_palette(&self.base_theme);
            return;
        };
        let palette = extract_mesh_palette(im);
        self.mesh_palette = palette;
        if let Some((accent, secondary)) = extract_artwork_colors(im) {
            let mut tinted = self.base_theme.clone();
            tinted.accent = lerp_rgb(self.base_theme.accent, accent, 0.58);
            tinted.secondary = lerp_rgb(self.base_theme.secondary, secondary, 0.58);
            self.current_theme = tinted;
        } else {
            self.current_theme = self.base_theme.clone();
        }
    }
}

pub fn default_mesh_palette(t: &ThemeColors) -> [(u8, u8, u8); 4] {
    [
        lerp_rgb((0x12, 0x10, 0x14), t.accent, 0.35),
        lerp_rgb((0x0c, 0x0e, 0x14), t.secondary, 0.28),
        (0x14, 0x14, 0x18),
        (0x09, 0x09, 0x0b),
    ]
}

/// Extracts 4 quadrant-averaged rich ambient colors from album artwork for the
/// BitChord-style full-screen MeshBackdrop.
pub fn extract_mesh_palette(img: &DynamicImage) -> [(u8, u8, u8); 4] {
    let small = img
        .resize_exact(16, 16, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut sums = [(0u64, 0u64, 0u64, 0u64); 4];
    for y in 0..16u32 {
        for x in 0..16u32 {
            let q = ((y / 8) * 2 + (x / 8)) as usize;
            let [r, g, b] = small.get_pixel(x, y).0;
            sums[q].0 += r as u64;
            sums[q].1 += g as u64;
            sums[q].2 += b as u64;
            sums[q].3 += 1;
        }
    }
    let mut out = [(0x18, 0x18, 0x1c); 4];
    for (i, &(sr, sg, sb, n)) in sums.iter().enumerate() {
        if n > 0 {
            let avg = ((sr / n) as u8, (sg / n) as u8, (sb / n) as u8);
            // Keep mesh moody and legible behind white on-dark typography
            out[i] = lerp_rgb((0x0b, 0x0b, 0x0e), avg, 0.62);
        }
    }
    out
}

pub fn extract_artwork_colors(img: &DynamicImage) -> Option<((u8, u8, u8), (u8, u8, u8))> {
    let small = img
        .resize_exact(24, 24, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut best_sat = 0.0f32;
    let mut best = (0xfa, 0x58, 0x6a);
    let mut second = (0xff, 0x7a, 0x8d);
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
