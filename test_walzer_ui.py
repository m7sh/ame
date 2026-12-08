"""Tests for Walzer Studio UI, animated widgets, and theme preset."""

from __future__ import annotations

import asyncio
from pathlib import Path
from unittest.mock import MagicMock, patch

from PIL import Image as PILImage

from api import Track
from settings import AppSettingsStore
from theme import (
    OXIDE_TRACK_PALETTE,
    OmarchyThemeManager,
    WALZER_TRACK_PALETTE,
    oxide_theme,
    track_hue,
    walzer_theme,
)
from ui.walzer_widgets import (
    ArrangementLaneMsg,
    ArrangementStrip,
    BrailleCanvas,
    RidgelineSpectrum,
    TapeDeckClickMsg,
    TapeDeckWidget,
)
from ui.widgets import NowPlayingView, PlayerBar, TopBar
from ui.views import PlayTrackMsg, ToggleSettingMsg


class TestWalzerTheme:
    def test_oxide_and_walzer_palettes_and_track_hues(self):
        ox = oxide_theme()
        assert ox.name == "Oxide 26"
        assert ox.background == "#090703"
        assert ox.panel == "#130e07"
        assert ox.surface == "#1e170d"
        assert ox.chip == "#2c2317"
        assert ox.accent == "#4fc292"
        assert ox.primary == "#e0a05f"
        assert ox.secondary == "#c25247"
        assert len(OXIDE_TRACK_PALETTE) == 10
        assert track_hue(0, "oxide") == OXIDE_TRACK_PALETTE[0]

        t = walzer_theme()
        assert t.name == "Walzer"
        assert t.background == "#0a0a0b"
        assert t.panel == "#121214"
        assert t.surface == "#18181b"
        assert t.chip == "#1e1e21"
        assert t.accent == "#3ee0b0"
        assert len(WALZER_TRACK_PALETTE) == 10
        assert track_hue(0, "walzer") == WALZER_TRACK_PALETTE[0]
        assert track_hue(10, "walzer") == WALZER_TRACK_PALETTE[0]

    def test_theme_manager_switches_modes(self):
        tm = OmarchyThemeManager(theme_mode="oxide")
        assert tm.current_theme.name == "Oxide 26"
        assert tm.has_theme_changed() is False
        tm.set_theme_mode("walzer")
        assert tm.current_theme.name == "Walzer"
        assert tm.current_theme.background == "#0a0a0b"
        tm.set_theme_mode("omarchy")
        assert tm.theme_mode == "omarchy"
        tm.set_theme_mode("oxide")
        assert tm.current_theme.background == "#090703"

    def test_settings_persists_theme_mode(self, tmp_path: Path):
        p = tmp_path / "settings.json"
        store = AppSettingsStore(path=p)
        assert store.data.theme_mode == "oxide"
        store.data.theme_mode = "walzer"
        store.save()
        reloaded = AppSettingsStore(path=p)
        assert reloaded.data.theme_mode == "walzer"


class TestWalzerWidgets:
    def test_braille_canvas_and_occlusion(self):
        canvas = BrailleCanvas(10, 4, bg_style="#121214")
        canvas.line(0, 8, 19, 8, color="#77777e", priority=1)
        canvas.clear_below_polyline([(0, 4), (19, 4)], max_y=15)
        canvas.line(0, 4, 19, 4, color="#e6e6e7", priority=2)
        lines = canvas.render_lines("#e6e6e7")
        assert len(lines) == 4
        # Top half contains the front ridge; cleared row below has no leftover bits
        assert any(ord(ch) >= 0x2800 for ch in lines[1].plain if ch != " ")
        assert lines[2].plain.strip() == ""

    def test_tape_deck_physics_and_render(self):
        deck = TapeDeckWidget()
        tr = Track(id="w1", title="Neon Tide", artist="Walzer", duration="01:00", duration_seconds=60)
        deck.set_track(tr, quality="Opus 141kbps")
        deck.set_state(True, False, False)
        deck.set_progress(15.0, 60.0)
        deck.push_audio_energy([0.8, 0.7, 0.2, 0.1])

        r_left_start, r_right_start = deck._reel_radii(0.0)
        r_left_end, r_right_end = deck._reel_radii(1.0)
        assert r_left_start > r_left_end
        assert r_right_end > r_right_start

        with patch.object(TapeDeckWidget, "size", new_callable=lambda: property(lambda _s: MagicMock(width=56, height=8))):
            rendered = deck.render().plain
        assert "TAPE DECK" in rendered
        assert "00:15" in rendered
        assert "LIVE" in rendered
        assert "OUTPUT LEVEL" in rendered

    def test_ridgeline_spectrum_renders_layers_and_meter(self):
        spec = RidgelineSpectrum()
        spec.set_state(True, False)
        spec.set_bands([0.2, 0.7, 0.9, 0.4, 0.3, 0.6])
        spec._tick()
        with patch.object(RidgelineSpectrum, "size", new_callable=lambda: property(lambda _s: MagicMock(width=52, height=9))):
            rendered = spec.render().plain
        assert "SIGNAL" in rendered
        assert "OUT" in rendered
        assert "-12" in rendered

    def test_arrangement_strip_renders_lanes_and_playhead(self):
        arr = ArrangementStrip()
        t1 = Track(id="t1", title="Pad Layer", artist="Artist", duration="02:00", duration_seconds=120)
        t2 = Track(id="t2", title="Kick Layer", artist="Artist", duration="02:00", duration_seconds=120)
        arr.set_tracks(t1, [t2])
        arr.set_state(True, False)
        arr.set_progress(60.0, 120.0)
        with patch.object(ArrangementStrip, "size", new_callable=lambda: property(lambda _s: MagicMock(width=64, height=6))):
            rendered = arr.render().plain
        assert "ARRANGEMENT" in rendered
        assert "01 ● Pad Layer" in rendered
        assert "02 ● Kick Layer" in rendered
        assert "▼" in rendered


def test_walzer_studio_end_to_end(tmp_path: Path):
    asyncio.run(_run_walzer_studio_e2e(tmp_path))


async def _run_walzer_studio_e2e(tmp_path: Path) -> None:
    import app as app_mod

    fake_player = MagicMock()
    fake_player.volume = 75
    fake_player.is_playing = True
    fake_player.is_paused = False
    fake_player.is_buffering = False
    fake_player.playback_pos = 12.5
    fake_player.duration = 120.0
    fake_player.speed = 1.0
    fake_player.eq_preset = "flat"
    fake_player.crossfade_seconds = 0
    fake_player.skip_silence = False
    fake_player.loudness_normalization = True
    fake_player.autoplay = True
    fake_player.queue = []
    fake_player.history = []
    fake_player.current_track = None
    fake_player.current_stream_quality = "Opus 141kbps"
    fake_player.current_stream_info = None

    fake_api = MagicMock()
    fake_api.resolver = MagicMock()
    fake_api.get_trending_songs.return_value = []
    fake_api.get_recommendations.return_value = []
    fake_api.get_recommended_playlists.return_value = []
    fake_api.get_charts.return_value = ([], [])

    t1 = Track(id="t1", title="Neon Tide", artist="Walzer", duration="02:00", duration_seconds=120)
    t2 = Track(id="t2", title="Glass Pulse", artist="Walzer", duration="02:30", duration_seconds=150)
    fake_player.queue = [t2]

    with (
        patch.object(app_mod, "YTMusicAPI", return_value=fake_api),
        patch.object(app_mod, "MPVPlayer", return_value=fake_player),
        patch.object(app_mod.CavaSpectrum, "available", return_value=False),
        patch.object(app_mod, "MPRISController", return_value=MagicMock()),
        patch.object(app_mod, "DiscordPresence", return_value=MagicMock()),
        patch("favourites._default_path", return_value=tmp_path / "favs.json"),
        patch("stats._default_stats_dir", return_value=tmp_path / "stats"),
        patch("settings._default_settings_path", return_value=tmp_path / "settings.json"),
        patch("settings._default_recent_path", return_value=tmp_path / "recent.json"),
    ):
        ame_app = app_mod.AmeApp()
        assert ame_app.theme_manager.current_theme.name == "Oxide 26"

        async with ame_app.run_test(size=(140, 42)) as pilot:
            await pilot.pause()
            assert "OXIDE 26" in ame_app.query_one("#top_bar", TopBar).render().plain

            fake_player.current_track = t1
            ame_app.post_message(PlayTrackMsg(t1, [t2]))
            ame_app._on_player_track_change(t1)
            ame_app._on_player_state_change(True, False, False)
            ame_app._on_player_progress(12.5, 120.0)
            ame_app._on_player_queue_change()
            await pilot.pause()

            np = ame_app.query_one("#view_now_playing", NowPlayingView)
            assert np.query_one("#np_tape_deck", TapeDeckWidget).display is True
            assert np.query_one("#np_ridgeline", RidgelineSpectrum).display is True
            assert np.query_one("#np_arrangement", ArrangementStrip).display is True

            # TapeDeckClickMsg updates player volume
            ame_app.post_message(TapeDeckClickMsg(60))
            await pilot.pause()
            fake_player.set_volume.assert_called_with(60)

            # ArrangementLaneMsg jumps to queued track
            np.post_message(ArrangementLaneMsg(0))
            await pilot.pause()
            fake_player.play_from_queue.assert_called_with(0)

            # Toggling theme_mode cycles Oxide -> Omarchy -> Walzer -> Oxide
            ame_app.post_message(ToggleSettingMsg("theme_mode"))
            await pilot.pause()
            assert ame_app.settings.data.theme_mode == "omarchy"
            ame_app.post_message(ToggleSettingMsg("theme_mode"))
            await pilot.pause()
            assert ame_app.settings.data.theme_mode == "walzer"
