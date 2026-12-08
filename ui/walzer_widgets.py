"""
ui/walzer_widgets.py - Walzer-inspired animated audio workstation widgets for ame.

Ports the visual language and physics/animation loops from DominikScholz/walzer
into Textual TUI widgets using Unicode Braille sub-pixel rendering and rich Text:
- TapeDeckWidget: constant-area dual tape reels, MM:SS.cc clock, 4 beat ticks
- RidgelineSpectrum: 3D isometric "Unknown Pleasures" spectrum + segmented dB meter
- ArrangementStrip: 10-hue track lanes, activity LEDs, stem waveforms & ▼ playhead
"""

from __future__ import annotations

import hashlib
import math
import time
from collections import deque
from typing import Callable, Deque, List, Optional, Tuple

from rich.text import Text
from textual import events
from textual.message import Message
from textual.widget import Widget
from textual.widgets import Static

from api import Track, format_seconds
from theme import ThemeColors, track_hue


# Unicode Braille dot bitmasks indexed by (dx in 0..1, dy in 0..3)
_BRAILLE_BITS = (
    (0x01, 0x02, 0x04, 0x40),
    (0x08, 0x10, 0x20, 0x80),
)


def lerp_hex(start: str, end: str, factor: float) -> str:
    """Blend two hex colors, factor 0 -> start, 1 -> end."""
    try:
        a = int(start.lstrip("#")[:6], 16)
        b = int(end.lstrip("#")[:6], 16)
    except ValueError:
        return start
    factor = max(0.0, min(1.0, factor))
    channels = []
    for shift in (16, 8, 0):
        va = (a >> shift) & 0xFF
        vb = (b >> shift) & 0xFF
        channels.append(int(round(va + (vb - va) * factor)))
    return "#{:02x}{:02x}{:02x}".format(*channels)


def _palette(widget: Widget) -> ThemeColors:
    try:
        app = widget.app
        if hasattr(app, "theme_manager"):
            return app.theme_manager.current_theme
    except Exception:
        pass
    return ThemeColors()


class BrailleCanvas:
    """Sub-pixel 2x4 Braille canvas with per-cell foreground color tracking."""

    def __init__(self, cols: int, rows: int, bg_style: str = "") -> None:
        self.cols = max(1, cols)
        self.rows = max(1, rows)
        self.px_w = self.cols * 2
        self.px_h = self.rows * 4
        self.bg_style = bg_style
        self._bits = [0] * (self.cols * self.rows)
        self._colors: List[Optional[str]] = [None] * (self.cols * self.rows)
        self._priorities = [-1] * (self.cols * self.rows)

    def set_px(self, x: int, y: int, color: Optional[str] = None, priority: int = 1) -> None:
        if x < 0 or x >= self.px_w or y < 0 or y >= self.px_h:
            return
        cx = x >> 1
        cy = y >> 2
        idx = cy * self.cols + cx
        self._bits[idx] |= _BRAILLE_BITS[x & 1][y & 3]
        if color is not None and priority >= self._priorities[idx]:
            self._colors[idx] = color
            self._priorities[idx] = priority

    def clear_px(self, x: int, y: int) -> None:
        if x < 0 or x >= self.px_w or y < 0 or y >= self.px_h:
            return
        cx = x >> 1
        cy = y >> 2
        idx = cy * self.cols + cx
        self._bits[idx] &= ~_BRAILLE_BITS[x & 1][y & 3]

    def line(self, x0: int, y0: int, x1: int, y1: int, color: Optional[str] = None, priority: int = 1) -> None:
        dx = abs(x1 - x0)
        dy = -abs(y1 - y0)
        sx = 1 if x0 < x1 else -1
        sy = 1 if y0 < y1 else -1
        err = dx + dy
        while True:
            self.set_px(x0, y0, color=color, priority=priority)
            if x0 == x1 and y0 == y1:
                break
            e2 = 2 * err
            if e2 >= dy:
                err += dy
                x0 += sx
            if e2 <= dx:
                err += dx
                y0 += sy

    def circle(self, cx: float, cy: float, radius: float, color: Optional[str] = None, priority: int = 1, steps: int = 48) -> None:
        if radius <= 0.4:
            return
        for i in range(steps):
            ang = (2.0 * math.pi * i) / steps
            x = int(round(cx + math.cos(ang) * radius))
            y = int(round(cy + math.sin(ang) * radius))
            self.set_px(x, y, color=color, priority=priority)

    def ring_fill(
        self,
        cx: float,
        cy: float,
        r_inner: float,
        r_outer: float,
        color: Optional[str] = None,
        priority: int = 0,
        dither: int = 1,
    ) -> None:
        x0 = max(0, int(math.floor(cx - r_outer)))
        x1 = min(self.px_w - 1, int(math.ceil(cx + r_outer)))
        y0 = max(0, int(math.floor(cy - r_outer)))
        y1 = min(self.px_h - 1, int(math.ceil(cy + r_outer)))
        r_in2 = r_inner * r_inner
        r_out2 = r_outer * r_outer
        for y in range(y0, y1 + 1):
            dy = y - cy
            for x in range(x0, x1 + 1):
                if dither > 1 and ((x + y) % dither) != 0:
                    continue
                dx = x - cx
                d2 = dx * dx + dy * dy
                if r_in2 <= d2 <= r_out2:
                    self.set_px(x, y, color=color, priority=priority)

    def clear_below_polyline(self, pts: List[Tuple[int, int]], max_y: int) -> None:
        """Clear previously drawn ridge pixels underneath a front polyline for 3D occlusion."""
        if not pts:
            return
        bottom = min(self.px_h - 1, max_y)
        for idx in range(len(pts) - 1):
            x0, y0 = pts[idx]
            x1, y1 = pts[idx + 1]
            if x1 == x0:
                for y in range(max(0, y0 + 1), bottom + 1):
                    self.clear_px(x0, y)
                continue
            steps = abs(x1 - x0)
            for s in range(steps + 1):
                t = s / steps
                x = int(round(x0 + (x1 - x0) * t))
                y_top = int(round(y0 + (y1 - y0) * t))
                for y in range(max(0, y_top + 1), bottom + 1):
                    self.clear_px(x, y)

    def render_lines(self, default_color: str) -> List[Text]:
        lines: List[Text] = []
        bg = f" on {self.bg_style}" if self.bg_style else ""
        for cy in range(self.rows):
            row_txt = Text(no_wrap=True)
            base = cy * self.cols
            for cx in range(self.cols):
                idx = base + cx
                bits = self._bits[idx]
                if bits == 0:
                    row_txt.append(" ", style=bg.strip() if bg else "")
                else:
                    col = self._colors[idx] or default_color
                    row_txt.append(chr(0x2800 + bits), style=f"{col}{bg}")
            lines.append(row_txt)
        return lines


class TapeDeckClickMsg(Message):
    """Posted when user clicks the volume/intensity slider inside TapeDeckWidget."""

    def __init__(self, volume: int) -> None:
        super().__init__()
        self.volume = volume


class TapeDeckWidget(Static):
    """Walzer-inspired tape-deck transport with dual constant-area reels,
    MM:SS.cc tabular clock, 4 reactive beat ticks, and intensity/volume rail."""

    _HUB_R = 2.6
    _OUTER_R = 10.6
    _TAPE_AREA = (_OUTER_R * _OUTER_R) - (_HUB_R * _HUB_R)

    def __init__(self, **kwargs) -> None:
        super().__init__("", **kwargs)
        self._track: Optional[Track] = None
        self._pos: float = 0.0
        self._dur: float = 0.0
        self._speed: float = 1.0
        self._volume: int = 80
        self._quality: str = ""
        self._is_playing: bool = False
        self._is_paused: bool = False
        self._is_buffering: bool = False
        self._angle_l: float = 0.2
        self._angle_r: float = 1.1
        self._last_anim_ts: float = time.monotonic()
        self._last_progress_ts: float = time.monotonic()
        self._beat_idx: int = 0
        self._beat_flash: float = 0.0
        self._last_beat_ts: float = time.monotonic()
        self._prev_bass: float = 0.0
        self._slider_row_y: int = -1
        self._slider_x0: int = 0
        self._slider_w: int = 0

    def on_mount(self) -> None:
        self.set_interval(0.075, self._tick_anim)

    def set_track(self, track: Optional[Track], quality: str = "") -> None:
        self._track = track
        if quality:
            self._quality = quality
        elif track is None:
            self._quality = ""
        self.refresh()

    def set_quality(self, quality: str) -> None:
        self._quality = quality
        self.refresh()

    def set_progress(self, pos: float, duration: float) -> None:
        self._pos = max(0.0, float(pos))
        self._dur = max(0.0, float(duration))
        self._last_progress_ts = time.monotonic()
        self.refresh()

    def set_state(self, is_playing: bool, is_paused: bool, is_buffering: bool) -> None:
        self._is_playing = bool(is_playing)
        self._is_paused = bool(is_paused)
        self._is_buffering = bool(is_buffering)
        self._last_anim_ts = time.monotonic()
        self._last_progress_ts = self._last_anim_ts
        self.refresh()

    def set_speed(self, speed: float) -> None:
        self._speed = max(0.25, float(speed or 1.0))
        self.refresh()

    def set_volume(self, volume: int) -> None:
        self._volume = max(0, min(100, int(volume)))
        self.refresh()

    def push_audio_energy(self, bands: List[float]) -> None:
        """Drive the 4 beat ticks from low-end spectrum energy."""
        if not bands:
            return
        bass_slice = bands[: max(2, len(bands) // 5)]
        bass = sum(bass_slice) / len(bass_slice)
        now = time.monotonic()
        delta = bass - self._prev_bass
        self._prev_bass = self._prev_bass * 0.65 + bass * 0.35
        if delta > 0.085 and bass > 0.24 and (now - self._last_beat_ts) > 0.24:
            self._beat_idx = (self._beat_idx + 1) % 4
            self._beat_flash = 1.0
            self._last_beat_ts = now

    def _effective_pos(self, now: float) -> float:
        if self._is_playing and not self._is_paused and not self._is_buffering:
            dt = min(0.5, max(0.0, now - self._last_progress_ts))
            p = self._pos + dt * self._speed
            if self._dur > 0:
                return min(self._dur, p)
            return p
        return self._pos

    def _reel_radii(self, progress: float) -> Tuple[float, float]:
        p = max(0.0, min(1.0, progress))
        r_left = math.sqrt(self._HUB_R ** 2 + self._TAPE_AREA * (1.0 - p * 0.85))
        r_right = math.sqrt(self._HUB_R ** 2 + self._TAPE_AREA * (0.15 + p * 0.85))
        return r_left, r_right

    def _tick_anim(self) -> None:
        if not self.display:
            return
        now = time.monotonic()
        dt = min(0.2, max(0.0, now - self._last_anim_ts))
        self._last_anim_ts = now
        active = self._is_playing and not self._is_paused
        if not active and self._beat_flash <= 0.01:
            return

        if active:
            eff_pos = self._effective_pos(now)
            progress = (eff_pos / self._dur) if self._dur > 0 else ((eff_pos * 0.04) % 1.0)
            r_l, r_r = self._reel_radii(progress)
            tape_vel = 16.0 * self._speed
            self._angle_l += (tape_vel / max(2.5, r_l)) * dt
            self._angle_r += (tape_vel / max(2.5, r_r)) * dt

            # Fallback gentle tempo beat when no audio onset triggered recently
            if (now - self._last_beat_ts) >= (0.5 / max(0.5, self._speed)):
                self._beat_idx = (self._beat_idx + 1) % 4
                self._beat_flash = 0.85
                self._last_beat_ts = now

        self._beat_flash = max(0.0, self._beat_flash - dt * 5.5)
        self.refresh()

    def _draw_reel(
        self,
        t: ThemeColors,
        pack_radius: float,
        angle: float,
        bg_hex: str,
    ) -> List[Text]:
        cols, rows = 10, 5
        canvas = BrailleCanvas(cols, rows, bg_style=bg_hex)
        cx = canvas.px_w / 2.0 - 0.5
        cy = canvas.px_h / 2.0 - 0.5

        # Scale radii to 20x20 pixel box
        hub_r = 2.2
        outer_r = 8.8
        scaled_pack = hub_r + ((pack_radius - self._HUB_R) / max(0.1, self._OUTER_R - self._HUB_R)) * (outer_r - hub_r)

        # Tape pack (warm oxide/copper tone)
        pack_color = lerp_hex(t.surface, t.primary, 0.38)
        canvas.ring_fill(cx, cy, hub_r + 0.5, scaled_pack, color=pack_color, priority=0, dither=2)

        # Outer bone/metallic rim
        rim_color = t.foreground if (self._is_playing and not self._is_paused) else t.subtext
        canvas.circle(cx, cy, outer_r, color=rim_color, priority=2, steps=48)

        # Inner hub circle
        canvas.circle(cx, cy, hub_r, color=t.primary, priority=2, steps=20)

        # 3 rotating spokes + flange notches
        spoke_color = t.foreground if (self._is_playing and not self._is_paused) else t.muted
        for i in range(3):
            a = angle + i * (2.0 * math.pi / 3.0)
            x0 = int(round(cx + math.cos(a) * (hub_r + 0.4)))
            y0 = int(round(cy + math.sin(a) * (hub_r + 0.4)))
            x1 = int(round(cx + math.cos(a) * (outer_r - 1.0)))
            y1 = int(round(cy + math.sin(a) * (outer_r - 1.0)))
            canvas.line(x0, y0, x1, y1, color=spoke_color, priority=3)

        return canvas.render_lines(t.foreground)

    def render(self) -> Text:
        t = _palette(self)
        bg = t.panel
        width = max(36, self.size.width or 56)
        now = time.monotonic()
        eff_pos = self._effective_pos(now)
        progress = (eff_pos / self._dur) if self._dur > 0 else ((eff_pos * 0.04) % 1.0)
        r_l, r_r = self._reel_radii(progress)

        out = Text(no_wrap=True, overflow="crop")

        # Row 0: CBRPNKD Oxide Chassis header badge + telemetry + live badge
        active = self._is_playing and not self._is_paused
        if self._is_buffering:
            badge_bg, state_lbl = t.warning, "LOAD"
        elif active:
            badge_bg, state_lbl = t.accent, "● LIVE"
        elif self._is_paused:
            badge_bg, state_lbl = t.warning, "● HOLD"
        else:
            badge_bg, state_lbl = t.chip, "○ IDLE"

        dur_str = format_seconds(self._dur) if self._dur > 0 else "--:--"
        qual_str = (self._quality or "STREAM").upper()[:14]
        spd_str = f"{self._speed:.2g}×"

        head_left = Text(no_wrap=True)
        head_left.append(" TAPE DECK ", style=f"bold {t.ink} on {t.primary}")
        head_left.append(" ", style=f"on {bg}")
        head_left.append(qual_str, style=f"bold {t.foreground} on {bg}")
        head_left.append(f" · {spd_str} · {dur_str}", style=f"{t.muted} on {bg}")

        head_right = Text(no_wrap=True)
        if active or self._is_paused or self._is_buffering:
            head_right.append(f" {state_lbl} ", style=f"bold {t.ink} on {badge_bg}")
        else:
            head_right.append(f" {state_lbl} ", style=f"{t.muted} on {t.chip}")

        pad = max(1, width - head_left.cell_len - head_right.cell_len)
        out.append_text(head_left)
        out.append(" " * pad, style=f"on {bg}")
        out.append_text(head_right)
        out.append("\n")

        # Main Deck: Left Reel | Center Clock + Beat Ticks | Right Reel
        show_reels = width >= 38
        left_lines = self._draw_reel(t, r_l, self._angle_l, bg) if show_reels else []
        right_lines = self._draw_reel(t, r_r, self._angle_r, bg) if show_reels else []
        reel_w = 10 if show_reels else 0
        center_w = max(16, width - reel_w * 2)

        mins, rem = divmod(max(0.0, eff_pos), 60.0)
        secs = int(rem)
        hundredths = int((rem - secs) * 100) % 100
        clock_main = f"{int(mins):02d}:{secs:02d}"
        clock_frac = f".{hundredths:02d}"

        bar_num = int(eff_pos // 2.0) + 1
        beat_in_bar = (self._beat_idx % 4) + 1

        center_rows: List[Text] = []
        for row_idx in range(5):
            line = Text(no_wrap=True)
            if row_idx == 1:
                # Tabular clock MM:SS.cc
                clk_len = len(clock_main) + len(clock_frac)
                lpad = max(0, (center_w - clk_len) // 2)
                rpad = max(0, center_w - clk_len - lpad)
                line.append(" " * lpad, style=f"on {bg}")
                line.append(clock_main, style=f"bold {t.foreground} on {bg}")
                line.append(clock_frac, style=f"{t.muted} on {bg}")
                line.append(" " * rpad, style=f"on {bg}")
            elif row_idx == 2:
                # 4 vertical A/D/S/R-style beat meters + BAR 01.1 readout
                ticks_len = 7 + 2 + 8  # "┃ │ │ │" + "  " + "BAR 01.1"
                lpad = max(0, (center_w - ticks_len) // 2)
                rpad = max(0, center_w - ticks_len - lpad)
                line.append(" " * lpad, style=f"on {bg}")
                for bi in range(4):
                    if bi:
                        line.append(" ", style=f"on {bg}")
                    is_on = active and bi == self._beat_idx and self._beat_flash > 0.12
                    if is_on:
                        tick_col = t.accent if bi == 0 else t.primary
                        tick_ch = "┃" if self._beat_flash > 0.45 else "│"
                        line.append(tick_ch, style=f"bold {tick_col} on {bg}")
                    else:
                        line.append("╻", style=f"{t.border} on {bg}")
                line.append("  ", style=f"on {bg}")
                line.append(f"BAR {bar_num:02d}.{beat_in_bar}", style=f"{t.subtext} on {bg}")
                line.append(" " * rpad, style=f"on {bg}")
            elif row_idx == 3:
                # Crisp single-width progress & remaining time
                pct = int(round(progress * 100)) if self._dur > 0 else 0
                rem_s = format_seconds(max(0.0, self._dur - eff_pos)) if self._dur > 0 else "--:--"
                lbl = f"{pct:3d}%  ·  -{rem_s}"
                lpad = max(0, (center_w - len(lbl)) // 2)
                rpad = max(0, center_w - len(lbl) - lpad)
                line.append(" " * lpad, style=f"on {bg}")
                line.append(lbl, style=f"{t.muted} on {bg}")
                line.append(" " * rpad, style=f"on {bg}")
            else:
                line.append(" " * center_w, style=f"on {bg}")
            center_rows.append(line)

        for r in range(5):
            if show_reels:
                out.append_text(left_lines[r])
            out.append_text(center_rows[r])
            if show_reels:
                out.append_text(right_lines[r])
            out.append("\n")

        # Bottom Intensity / Output Gain Slider row
        self._slider_row_y = 6
        lbl_left = Text(no_wrap=True)
        lbl_left.append("OUTPUT LEVEL ", style=f"{t.muted} on {bg}")
        lbl_left.append(f"{self._volume:3d}%", style=f"bold {t.foreground} on {bg}")

        slider_w = max(8, width - lbl_left.cell_len - 2)
        self._slider_x0 = lbl_left.cell_len + 2
        self._slider_w = slider_w
        filled = max(0, min(slider_w, int(round((self._volume / 100.0) * slider_w))))
        empty = max(0, slider_w - filled)

        out.append_text(lbl_left)
        out.append("  ", style=f"on {bg}")
        if filled > 0:
            out.append("━" * max(0, filled - 1), style=f"bold {t.accent} on {bg}")
            out.append("╸", style=f"bold {t.foreground} on {bg}")
        if empty > 0:
            out.append("─" * empty, style=f"{t.border} on {bg}")

        return out

    def on_click(self, event: events.Click) -> None:
        if event.y == self._slider_row_y and self._slider_w > 0:
            rel = event.x - self._slider_x0
            if 0 <= rel <= self._slider_w:
                vol = int(round((rel / self._slider_w) * 100.0))
                self.post_message(TapeDeckClickMsg(max(0, min(100, vol))))
                event.stop()


class RidgelineSpectrum(Static):
    """Walzer 'Unknown Pleasures' 3D isometric ridgeline spectrum + segmented output meter."""

    _HISTORY_ROWS = 7
    _SAMPLES = 34

    def __init__(self, **kwargs) -> None:
        super().__init__("", **kwargs)
        self._history: Deque[List[float]] = deque(
            [[0.0] * self._SAMPLES for _ in range(self._HISTORY_ROWS)],
            maxlen=self._HISTORY_ROWS,
        )
        self._latest_bands: List[float] = []
        self._is_playing: bool = False
        self._is_paused: bool = False
        self._peak_level: float = 0.0
        self._peak_hold: float = 0.0
        self._last_push_ts: float = time.monotonic()
        self._phase: float = 0.0

    def on_mount(self) -> None:
        self.set_interval(0.08, self._tick)

    def set_state(self, is_playing: bool, is_paused: bool) -> None:
        self._is_playing = bool(is_playing)
        self._is_paused = bool(is_paused)
        if not self._is_playing or self._is_paused:
            self._latest_bands = []
        self.refresh()

    def set_bands(self, bands: List[float]) -> None:
        self._latest_bands = list(bands or [])
        if self._latest_bands:
            peak = max(self._latest_bands)
            self._peak_level = max(peak, self._peak_level * 0.7)
            self._peak_hold = max(self._peak_level, self._peak_hold * 0.94)

    def _sample_row(self, source: List[float]) -> List[float]:
        out: List[float] = []
        n = len(source)
        for i in range(self._SAMPLES):
            if n == 0:
                out.append(0.0)
                continue
            pos = (i / max(1, self._SAMPLES - 1)) * (n - 1)
            lo = int(pos)
            hi = min(lo + 1, n - 1)
            frac = pos - lo
            val = source[lo] * (1.0 - frac) + source[hi] * frac
            # Gentle bell taper at spectrum edges like Walzer's frequency rolloff
            edge = math.sin(math.pi * (i / max(1, self._SAMPLES - 1))) ** 0.45
            out.append(max(0.0, min(1.0, val * (0.35 + 0.65 * edge))))
        return out

    def _procedural_row(self, phase: float) -> List[float]:
        """Gentle harmonic ridge fallback when cava isn't streaming."""
        active = self._is_playing and not self._is_paused
        amp = 0.68 if active else 0.22
        row: List[float] = []
        for i in range(self._SAMPLES):
            x = i / max(1, self._SAMPLES - 1)
            envelope = math.sin(math.pi * x) ** 0.75
            wave = (
                0.5 * math.sin(x * 11.0 + phase * 1.9)
                + 0.35 * math.cos(x * 23.0 - phase * 2.7)
                + 0.25 * math.sin(x * 5.0 + phase * 0.8)
            )
            val = max(0.0, (0.38 + 0.42 * wave) * envelope * amp)
            row.append(min(1.0, val))
        if active:
            peak = max(row) if row else 0.0
            self._peak_level = max(peak, self._peak_level * 0.75)
            self._peak_hold = max(self._peak_level, self._peak_hold * 0.94)
        return row

    def _tick(self) -> None:
        if not self.display:
            return
        now = time.monotonic()
        dt = min(0.25, max(0.01, now - self._last_push_ts))
        self._last_push_ts = now
        self._phase += dt

        active = self._is_playing and not self._is_paused
        if active and self._latest_bands:
            row = self._sample_row(self._latest_bands)
        else:
            row = self._procedural_row(self._phase)
            if not active:
                self._peak_level *= 0.82
                self._peak_hold *= 0.92
        self._history.append(row)
        self.refresh()

    def render(self) -> Text:
        t = _palette(self)
        bg = t.panel
        width = max(28, self.size.width or 48)
        meter_w = 8
        canvas_cols = max(18, width - meter_w - 1)
        canvas_rows = max(4, min(7, (self.size.height or 7) - 2))

        out = Text(no_wrap=True, overflow="crop")

        # Header row
        db = (20.0 * math.log10(max(1e-4, self._peak_level))) if self._peak_level > 0.002 else -99.0
        db_str = f"{db:+.1f} dB" if db > -90 else "-∞ dB"

        h_left = Text(no_wrap=True)
        h_left.append(" SIGNAL · CH 01 ", style=f"bold {t.ink} on {t.accent}")
        h_left.append("  3D RIDGELINE", style=f"{t.muted} on {bg}")
        h_right = Text(no_wrap=True)
        h_right.append("OUT ", style=f"{t.muted} on {bg}")
        h_right.append(db_str, style=f"bold {t.foreground if self._peak_level > 0.02 else t.muted} on {bg}")
        pad = max(1, width - h_left.cell_len - h_right.cell_len)
        out.append_text(h_left)
        out.append(" " * pad, style=f"on {bg}")
        out.append_text(h_right)
        out.append("\n")

        # 3D Isometric Braille canvas (back-to-front occlusion)
        canvas = BrailleCanvas(canvas_cols, canvas_rows, bg_style=bg)
        px_w = canvas.px_w
        px_h = canvas.px_h

        # Faint dotted floor baseline ticks
        floor_y = px_h - 3
        for gx in range(2, px_w - 2, 6):
            canvas.set_px(gx, floor_y, color=t.border, priority=0)

        rows_list = list(self._history)
        num_rows = len(rows_list)
        max_lift = max(6.0, px_h * 0.36)
        depth_span_y = max(8.0, px_h * 0.56)
        skew_x = min(14.0, px_w * 0.16)

        for r_idx, row in enumerate(rows_list):
            # r_idx 0 = oldest (back/top), r_idx num_rows-1 = newest (front/bottom)
            depth_frac = r_idx / max(1, num_rows - 1)  # 0 back -> 1 front
            base_y = (px_h - 3) - (1.0 - depth_frac) * depth_span_y
            x_offset = (1.0 - depth_frac) * skew_x
            row_w = max(8.0, (px_w - 4) - (1.0 - depth_frac) * (skew_x * 1.15))

            pts: List[Tuple[int, int]] = []
            for i, amp in enumerate(row):
                u = i / max(1, len(row) - 1)
                x = int(round(2 + x_offset + u * row_w))
                y = int(round(base_y - amp * max_lift * (0.55 + 0.45 * depth_frac)))
                y = max(0, min(px_h - 2, y))
                pts.append((x, y))

            # Clear underneath this ridge down to its baseline for airy back-to-front occlusion
            canvas.clear_below_polyline(pts, min(px_h - 2, int(round(base_y)) + 1))

            if depth_frac > 0.85:
                col = t.foreground
            elif depth_frac > 0.45:
                col = lerp_hex(t.primary, t.foreground, (depth_frac - 0.45) / 0.4)
            else:
                col = lerp_hex(t.muted, t.primary, depth_frac / 0.45)

            for i in range(len(pts) - 1):
                canvas.line(pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1], color=col, priority=2 + r_idx)

        canvas_lines = canvas.render_lines(t.foreground)

        # Segmented Output Meter beside the ridgeline canvas
        active_segs = int(round(self._peak_level * canvas_rows))
        hold_row = canvas_rows - 1 - min(canvas_rows - 1, max(0, int(round(self._peak_hold * (canvas_rows - 1)))))
        mint_ref_row = 1  # ~80% height (-12 dB reference line)

        for r in range(canvas_rows):
            out.append_text(canvas_lines[r])
            out.append(" ", style=f"on {bg}")

            # Row r from top (0) to bottom (canvas_rows-1)
            level_from_bottom = (canvas_rows - r) / canvas_rows
            if level_from_bottom > 0.85:
                seg_col = t.danger
            elif level_from_bottom > 0.68:
                seg_col = t.warning
            else:
                seg_col = t.foreground

            seg_idx_from_bottom = canvas_rows - 1 - r
            is_lit = seg_idx_from_bottom < active_segs
            is_hold = r == hold_row and self._peak_hold > 0.04

            if r == mint_ref_row:
                out.append("─", style=f"bold {t.accent} on {bg}")
            else:
                out.append(" ", style=f"on {bg}")

            if is_lit:
                out.append("━━", style=f"bold {seg_col} on {bg}")
            elif is_hold:
                out.append("──", style=f"bold {t.accent} on {bg}")
            else:
                out.append("──", style=f"{t.border} on {bg}")

            if r == mint_ref_row:
                out.append(" -12", style=f"{t.accent} on {bg}")
            elif r == canvas_rows - 1:
                out.append(" OUT", style=f"{t.muted} on {bg}")
            else:
                out.append("    ", style=f"on {bg}")

            if r < canvas_rows - 1:
                out.append("\n")

        # Frequency axis calibration ruler footer row
        out.append("\n")
        q = max(4, canvas_cols // 4)
        ruler = f"┴─40".ljust(q, "─") + f"┴─250".ljust(q, "─") + f"┴─1k".ljust(q, "─") + f"┴─4k".ljust(max(4, canvas_cols - 3 * q), "─")
        ruler = ruler[:canvas_cols - 1] + "┴" if canvas_cols > 4 else ruler[:canvas_cols]
        out.append(ruler.ljust(canvas_cols), style=f"{t.muted} on {bg}")
        out.append(" " * (meter_w + 1), style=f"on {bg}")

        return out


class ArrangementLaneMsg(Message):
    """Posted when user clicks a lane in ArrangementStrip."""

    def __init__(self, queue_index: int) -> None:
        super().__init__()
        self.queue_index = queue_index


class ArrangementStrip(Static):
    """Walzer-inspired multi-lane track waveform arrangement with 10-hue LEDs and ▼ playhead."""

    _WAVE_GLYPHS = "▁▂▃▄▅▆▇█"

    def __init__(self, **kwargs) -> None:
        super().__init__("", **kwargs)
        self._current_track: Optional[Track] = None
        self._queue: List[Track] = []
        self._pos: float = 0.0
        self._dur: float = 0.0
        self._is_playing: bool = False
        self._is_paused: bool = False
        self._energy: float = 0.0
        self._lane_rows: List[Tuple[int, int]] = []  # (text_row, queue_idx)

    def set_tracks(self, current: Optional[Track], queue: List[Track]) -> None:
        self._current_track = current
        self._queue = list(queue)
        self.refresh()

    def set_progress(self, pos: float, duration: float) -> None:
        self._pos = max(0.0, float(pos))
        self._dur = max(0.0, float(duration))
        self.refresh()

    def set_state(self, is_playing: bool, is_paused: bool) -> None:
        self._is_playing = bool(is_playing)
        self._is_paused = bool(is_paused)
        self.refresh()

    def push_audio_energy(self, bands: List[float]) -> None:
        if bands:
            self._energy = sum(bands) / len(bands)
            self.refresh()

    @staticmethod
    def _track_waveform(track_id: str, width: int) -> List[float]:
        digest = hashlib.sha256((track_id or "ame").encode("utf-8")).digest()
        vals: List[float] = []
        for i in range(max(1, width)):
            b = digest[i % len(digest)]
            b2 = digest[(i * 3 + 7) % len(digest)]
            v = ((b + b2) / 510.0)
            # Shape a musical intro -> chorus -> outro contour
            u = i / max(1, width - 1)
            contour = 0.55 + 0.45 * math.sin(math.pi * u) ** 0.7
            vals.append(max(0.12, min(1.0, v * contour)))
        return vals

    def render(self) -> Text:
        t = _palette(self)
        bg = t.panel
        width = max(36, self.size.width or 72)
        out = Text(no_wrap=True, overflow="crop")
        self._lane_rows = []

        lanes: List[Tuple[int, Track, bool]] = []
        if self._current_track is not None:
            lanes.append((-1, self._current_track, True))
        for q_idx, tr in enumerate(self._queue[:3]):
            lanes.append((q_idx, tr, False))

        # Header
        h_left = Text(no_wrap=True)
        h_left.append(" 03 · ARRANGEMENT ", style=f"bold {t.foreground} on {t.secondary}")
        h_left.append("  TRACK WAVEFORMS", style=f"{t.muted} on {bg}")
        total_tracks = len(self._queue) + (1 if self._current_track else 0)
        h_right = Text(f"{total_tracks} layer{'s' if total_tracks != 1 else ''}", style=f"{t.muted} on {bg}")
        pad = max(1, width - h_left.cell_len - h_right.cell_len)
        out.append_text(h_left)
        out.append(" " * pad, style=f"on {bg}")
        out.append_text(h_right)
        out.append("\n")

        if not lanes:
            out.append("  queue is idle — pick a track to populate arrangement lanes", style=f"{t.muted} on {bg}")
            return out

        gutter_w = min(28, max(18, width // 3))
        roll_w = max(12, width - gutter_w - 2)
        ratio = max(0.0, min(1.0, self._pos / self._dur)) if self._dur > 0 else 0.0
        playhead_col = min(roll_w - 1, max(0, int(round(ratio * (roll_w - 1)))))

        # Playhead calibration ruler row with crisp ▼ cap
        out.append(" " * gutter_w, style=f"on {bg}")
        out.append("  ", style=f"on {bg}")
        for c in range(roll_w):
            if c == playhead_col:
                out.append("▼", style=f"bold {t.foreground} on {bg}")
            elif c % 8 == 0:
                out.append("┴", style=f"{t.muted} on {bg}")
            else:
                out.append("─", style=f"{t.chip} on {bg}")
        out.append("\n")

        pal_mode = "walzer" if "walzer" in (t.name or "").lower() else "oxide"
        active_playing = self._is_playing and not self._is_paused
        for idx, (q_idx, tr, is_current) in enumerate(lanes):
            hue = track_hue(idx, pal_mode)
            row_line_no = 2 + idx
            if not is_current:
                self._lane_rows.append((row_line_no, q_idx))

            # Left gutter: 01 ● Title
            num_str = f"{idx + 1:02d}"
            led_on = is_current and active_playing
            led_col = hue if is_current else lerp_hex(t.panel, hue, 0.72)
            title_avail = max(4, gutter_w - 6)
            short_title = tr.title if len(tr.title) <= title_avail else tr.title[: title_avail - 1] + "…"

            out.append(num_str, style=f"{t.muted} on {bg}")
            out.append(" ", style=f"on {bg}")
            out.append("●", style=f"bold {led_col} on {bg}")
            out.append(" ", style=f"on {bg}")
            title_col = t.foreground if is_current else t.subtext
            out.append(short_title.ljust(title_avail), style=f"{'bold ' if is_current else ''}{title_col} on {bg}")
            out.append("  ", style=f"on {bg}")

            # Right waveform roll
            wave = self._track_waveform(tr.id, roll_w)
            dim_hue = lerp_hex(t.border, hue, 0.42)
            bright_hue = lerp_hex(hue, t.foreground, 0.25 if led_on else 0.0)
            for col_i, amp in enumerate(wave):
                if col_i == playhead_col and is_current:
                    out.append("│", style=f"bold {t.foreground} on {bg}")
                    continue
                if is_current and led_on:
                    boost = 0.18 * self._energy * math.sin(col_i * 0.7 + self._pos * 5.0)
                    amp = max(0.1, min(1.0, amp + boost))
                g_idx = min(len(self._WAVE_GLYPHS) - 1, max(0, int(round(amp * (len(self._WAVE_GLYPHS) - 1)))))
                glyph = self._WAVE_GLYPHS[g_idx]
                if is_current and col_i <= playhead_col:
                    col_style = f"bold {bright_hue} on {bg}"
                elif is_current:
                    col_style = f"{hue} on {bg}"
                else:
                    col_style = f"{dim_hue} on {bg}"
                out.append(glyph, style=col_style)

            if idx < len(lanes) - 1:
                out.append("\n")

        return out

    def on_click(self, event: events.Click) -> None:
        for row_y, q_idx in self._lane_rows:
            if event.y == row_y:
                self.post_message(ArrangementLaneMsg(q_idx))
                event.stop()
                return
