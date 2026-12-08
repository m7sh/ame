"""
theme.py - CBRPNKD Oxide, Walzer Studio, and Omarchy Desktop Theme Sync Engine.

Provides the 5-ink Brutalist Analog-Industrial palette inspired by CBRPNKD
wallpapers (Carbon, Bone, Verdigris, Oxide Amber, Vermilion), Walzer's flat
workstation preset, and live Omarchy Linux theme hot-reloading.
"""

import subprocess
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Dict, Optional, Tuple

from textual.theme import Theme

try:
    import tomllib  # Python 3.11+ standard library
except ImportError:
    import tomli as tomllib  # type: ignore


# Walzer's 10-hue track palette cycling around the color wheel.
WALZER_TRACK_PALETTE: Tuple[str, ...] = (
    "#f06262",  # red
    "#e9cb47",  # yellow
    "#82d64e",  # green
    "#3fd3a6",  # teal
    "#4cabf2",  # sky
    "#8f78f4",  # violet
    "#e25fd2",  # magenta
    "#f5944a",  # orange
    "#c4e04a",  # lime
    "#5f86f2",  # blue
)

# CBRPNKD 5-ink analog-industrial lane palette (Verdigris, Oxide Amber, Vermilion, Bone, Sage, etc.)
OXIDE_TRACK_PALETTE: Tuple[str, ...] = (
    "#4fc292",  # bright verdigris
    "#e0a05f",  # oxide amber
    "#f37565",  # vermilion
    "#e7d5b9",  # bone kraft
    "#7fad75",  # sage green
    "#5aa5aa",  # oxide cyan
    "#f2c27e",  # warm brass
    "#c25247",  # rust red
    "#b7a4b7",  # muted plum
    "#329975",  # deep verdigris
)


def track_hue(index: int, palette_mode: str = "oxide") -> str:
    """Return a deterministic track hue for a 0-based lane index."""
    pal = WALZER_TRACK_PALETTE if palette_mode == "walzer" else OXIDE_TRACK_PALETTE
    return pal[index % len(pal)]


@dataclass
class ThemeColors:
    """Normalized palette for Oxide Industrial, Walzer Studio, or Omarchy sync."""

    name: str = "Oxide 26"
    mode: str = "dark"
    background: str = "#090703"
    panel: str = "#130e07"
    surface: str = "#1e170d"
    surface_hover: str = "#2c2317"
    surface_active: str = "#2c2317"
    chip: str = "#2c2317"
    border: str = "#656b5b"
    foreground: str = "#e7d5b9"
    muted: str = "#656b5b"
    subtext: str = "#a89a84"
    accent: str = "#4fc292"
    primary: str = "#e0a05f"
    secondary: str = "#c25247"
    success: str = "#4fc292"
    warning: str = "#e0a05f"
    danger: str = "#f37565"
    blue: str = "#5aa5aa"
    ink: str = "#130e07"


def oxide_theme() -> ThemeColors:
    """Return the CBRPNKD 5-ink Brutalist Analog-Industrial palette."""
    return ThemeColors()


def walzer_theme() -> ThemeColors:
    """Return Walzer's flat dark workstation palette."""
    return ThemeColors(
        name="Walzer",
        mode="dark",
        background="#0a0a0b",
        panel="#121214",
        surface="#18181b",
        surface_hover="#27272b",
        surface_active="#1e1e21",
        chip="#1e1e21",
        border="#2a2a2e",
        foreground="#e6e6e7",
        muted="#77777e",
        subtext="#a0a0a6",
        accent="#3ee0b0",
        primary="#3cc8ec",
        secondary="#a0a0a6",
        success="#3ee0b0",
        warning="#ffaa3c",
        danger="#ff5468",
        blue="#4cabf2",
        ink="#04140e",
    )


class OmarchyThemeManager:
    """Manages Oxide Industrial / Walzer Studio / Omarchy theme detection."""

    VALID_MODES = ("oxide", "omarchy", "walzer")

    def __init__(self, theme_mode: str = "oxide") -> None:
        self.theme_mode = theme_mode if theme_mode in self.VALID_MODES else "oxide"
        self.state_dir = Path.home() / ".local/state/omarchy/current/theme"
        self.colors_toml = self.state_dir / "colors.toml"
        self._last_mtime: float = 0.0
        self.base_theme: ThemeColors = self.load_theme()
        self.current_theme: ThemeColors = self.base_theme

    def set_theme_mode(self, mode: str) -> ThemeColors:
        """Switch between ``oxide``, ``omarchy``, and ``walzer`` theme engines."""
        self.theme_mode = mode if mode in self.VALID_MODES else "oxide"
        self.base_theme = self.load_theme()
        self.current_theme = self.base_theme
        return self.current_theme

    def get_theme_name(self) -> str:
        """Fetch the human-readable current theme name."""
        if self.theme_mode == "oxide":
            return "Oxide 26"
        if self.theme_mode == "walzer":
            return "Walzer"
        try:
            res = subprocess.run(
                ["omarchy", "theme", "current"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                timeout=1.0,
            )
            if res.returncode == 0 and res.stdout.strip():
                return res.stdout.strip()
        except Exception:
            pass

        readme = self.state_dir / "README.md"
        if readme.exists():
            try:
                first_line = readme.read_text(encoding="utf-8").split("\n")[0]
                name = first_line.replace("#", "").strip()
                if name:
                    return name
            except Exception:
                pass

        return "Omarchy"

    def load_theme(self) -> ThemeColors:
        """Load Oxide, Walzer, or the active Omarchy colors.toml."""
        if self.theme_mode == "oxide":
            return oxide_theme()
        if self.theme_mode == "walzer":
            return walzer_theme()

        if not self.colors_toml.exists():
            alt_path = Path.home() / ".config/omarchy/current/theme/colors.toml"
            if alt_path.exists():
                self.colors_toml = alt_path

        if self.colors_toml.exists():
            try:
                self._last_mtime = self.colors_toml.stat().st_mtime
                with open(self.colors_toml, "rb") as f:
                    data: Dict[str, str] = tomllib.load(f)

                bg = data.get("darker_background") or data.get("dark_background") or data.get("background", "#090703")
                panel = data.get("background", "#130e07")
                lighter_bg = data.get("lighter_background") or data.get("surface") or "#1e170d"
                fg = data.get("foreground", "#e7d5b9")
                muted = data.get("muted", "#656b5b")
                subtext = data.get("dark_foreground", fg)
                accent = data.get("bright_blue") or data.get("accent", "#4fc292")
                amber = data.get("yellow") or data.get("orange") or data.get("cyan", accent)
                secondary = data.get("red") or data.get("magenta", "#c25247")
                selection = data.get("selection") or data.get("active_tab_background") or "#2c2317"

                return ThemeColors(
                    name=self.get_theme_name(),
                    mode=data.get("mode", "dark"),
                    background=bg,
                    panel=panel,
                    surface=lighter_bg,
                    surface_hover=selection,
                    surface_active=data.get("color0", panel),
                    chip=selection,
                    border=muted,
                    foreground=fg,
                    muted=muted,
                    subtext=subtext,
                    accent=accent,
                    primary=amber,
                    secondary=secondary,
                    success=data.get("bright_blue") or data.get("green", "#4fc292"),
                    warning=data.get("yellow") or data.get("orange", "#e0a05f"),
                    danger=data.get("bright_red") or data.get("red", "#f37565"),
                    blue=data.get("bright_cyan") or data.get("cyan", accent),
                    ink=panel,
                )
            except Exception:
                pass

        return ThemeColors(name="Omarchy")

    def has_theme_changed(self) -> bool:
        """Return True if the Omarchy colors.toml changed on disk."""
        if self.theme_mode != "omarchy":
            return False
        if self.colors_toml.exists():
            try:
                return self.colors_toml.stat().st_mtime > self._last_mtime
            except OSError:
                pass
        return False

    def reload(self) -> Optional[ThemeColors]:
        """Reload and return the theme if it changed, otherwise None."""
        if self.has_theme_changed():
            self.base_theme = self.load_theme()
            self.current_theme = self.base_theme
            return self.current_theme
        return None

    def apply_artwork_tint(self, accent: Optional[str], secondary: Optional[str] = None) -> ThemeColors:
        """Return a copy of the base theme tinted with album-art accents."""
        if not accent:
            self.current_theme = self.base_theme
            return self.current_theme
        self.current_theme = replace(
            self.base_theme,
            accent=accent,
            primary=accent,
            secondary=secondary or self.base_theme.secondary,
        )
        return self.current_theme

    @staticmethod
    def build_textual_theme(colors: ThemeColors, version: int = 0) -> Theme:
        """Compile a palette into a native Textual Theme with custom variables."""
        return Theme(
            name=f"omarchy-synced-{version}",
            primary=colors.primary,
            secondary=colors.secondary,
            accent=colors.accent,
            foreground=colors.foreground,
            background=colors.background,
            surface=colors.surface,
            panel=colors.panel,
            warning=colors.warning,
            error=colors.danger,
            success=colors.success,
            dark=colors.mode != "light",
            variables={
                "ame-bg": colors.background,
                "ame-panel": colors.panel,
                "ame-surface": colors.surface,
                "ame-hover": colors.surface_hover,
                "ame-active": colors.surface_active,
                "ame-chip": colors.chip,
                "ame-border": colors.border,
                "ame-fg": colors.foreground,
                "ame-muted": colors.muted,
                "ame-subtext": colors.subtext,
                "ame-accent": colors.accent,
                "ame-primary": colors.primary,
                "ame-secondary": colors.secondary,
                "ame-success": colors.success,
                "ame-warning": colors.warning,
                "ame-danger": colors.danger,
                "ame-blue": colors.blue,
                "ame-ink": colors.ink,
            },
        )
