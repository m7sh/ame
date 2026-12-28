# ame

> A fast, pure-Rust desktop YouTube Music player with an in-process audio engine, DSP equalizer, MPRIS2 media controls, and live Omarchy theme syncing.
> Runs entirely in **guest mode** — no login, cookies, or API keys required.

`ame` (雨, "rain") v4.0 is built **100% in Rust** using `egui`/`eframe` (Wayland/X11, Glow GPU renderer), `tokio`, an in-process audio & DSP pipeline (`cpal` + `symphonia` + `libopus` + `realfft`), direct InnerTube discovery & stream resolution with request coalescing and 1 MiB byte-range probing, a bounded 512 MiB true-LRU disk cache, persistent Discord Rich Presence IPC, ListenBrainz scrobbling, and native MPRIS2 D-Bus controls (`zbus`).

> **Disclaimer:** `ame` does **not** host, mirror, or distribute any audio or artwork. It operates purely locally as an unauthenticated client fetching publicly available internet sources on demand.

---

## Features

- **Native pure-Rust desktop GUI** — crisp vector UI with smooth animations, rounded HD cover art, dynamic album-art accent tinting, and collapsible left navigation / right Now Playing panels.
- **Live theme syncing** — supports **Omarchy** (auto-reloads `colors.toml` live), **Beatline**, **Oxide 26**, and **Walzer**.
- **Full-featured playback & queue engine** — dual-deck equal-power crossfade with loudness-matched gain, gapless next-track pre-resolution, `Off` / `Loop All` / `Loop One` / `Stop After One` modes, Shuffle/Unshuffle (preserving original order), Play Next, queue reordering, persistent queue restore across restarts, one-shot stream retry, and a 3-error circuit breaker.
- **In-process DSP & studio equalizer** — interactive 7-band RBJ biquad EQ faders with custom curve & 16 presets, auto-headroom preamp, loudness normalization, skip silence, playback speed (`0.75x`–`2.0x`), soft-saturated limiter, live 32-band FFT spectrum visualizer with peak hold, and stereo L/R VU meters.
- **Discovery & library** — Home (`For You`, `Recent`, `Trending`, `Mixes & Charts`), Explore (`New Releases`, `Trending`, `Moods & Genres`), Search (songs, albums, artists, playlists + public Spotify playlist URL import), endless Radio, Library (`Liked Songs`, `Recently Played`, `Top Artists`), and Replay stats with 24-hour activity chart.
- **System integrations** — native MPRIS2 (`playerctl`, Waybar, Hyprland media keys), persistent Discord Rich Presence IPC, and optional ListenBrainz scrobbling.
- **Zero Python / mpv / cava required** — only system `libopus` (and optional `yt-dlp` fallback).

---

## Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Space` | Play / Pause |
| `N` / `P` | Next / Previous track |
| `Left` / `Right` | Seek -5s / +5s |
| `+` / `-` | Volume up / down |
| `M` | Mute / Unmute |
| `S` | Toggle shuffle / unshuffle |
| `L` | Cycle loop mode (`Off` / `All` / `One` / `Stop 1`) |
| `X` | Cycle crossfade (`Off` / `3s` / `6s`) |
| `E` | Cycle EQ preset |
| `T` | Cycle theme |
| `Ctrl+K` or `/` | Focus search bar |
| `Ctrl+B` | Toggle sidebar |
| `?` | Keyboard shortcuts modal |
| `Esc` | Close modal |

---

## Build & Run

```bash
git clone https://github.com/m7sh/ame.git
cd ame
cargo build --release
./ame
```

Install the desktop entry & icon for app launchers:

```bash
cp assets/ame.svg ~/.local/share/icons/hicolor/scalable/apps/ame.svg
cp assets/ame.desktop ~/.local/share/applications/ame.desktop
ln -sf "$PWD/ame" ~/.local/bin/ame
```

---

## Project Layout

```
ame/
├── Cargo.toml / build.rs     # Pure-Rust 2024 crate + libopus link & LTO release config
├── assets/
│   ├── ame.svg               # Application icon
│   └── ame.desktop           # Freedesktop / launcher entry
├── src/
│   ├── main.rs               # Entrypoint, CLI flags, eframe window & unit tests
│   ├── gui/
│   │   ├── mod.rs            # AmeApp state, Tokio bridge, shortcuts, MPRIS/Discord sync
│   │   ├── views.rs          # Sidebar, top bar, all views, Now Playing rail, dock & modals
│   │   └── widgets.rs        # Vector icons, HD artwork, spectrum, VU meters, seek/volume, track rows
│   ├── audio_engine.rs       # In-process cpal + symphonia + libopus + realfft DSP/playback engine
│   ├── player.rs             # Dual-deck crossfade, LoopAll, Shuffle/Unshuffle, retries & queue logic
│   ├── stream_resolver.rs    # Coalesced InnerTube resolver, 1 MiB probe & yt-dlp failsafe
│   ├── audio_cache.rs        # Bounded 512 MiB true-LRU disk cache with retries
│   ├── artwork.rs            # In-memory LRU + disk artwork cache
│   ├── equalizer.rs          # 7-band RBJ biquad presets & headroom preamp
│   ├── ytmusic.rs            # Async guest-mode WEB_REMIX discovery & Spotify playlist import
│   ├── mpris.rs              # Native MPRIS2 D-Bus bridge (zbus)
│   ├── integrations.rs       # Persistent Discord Rich Presence IPC & ListenBrainz scrobbling
│   ├── storage.rs            # Atomic JSON stores (settings, queue, favourites, recent, stats, cache)
│   ├── theme.rs              # Omarchy live sync, Beatline, Oxide 26, Walzer & dynamic art tinting
│   └── models.rs             # Shared data types & formatting helpers
├── ame                       # Launcher wrapper
├── update.sh                 # Self-updater (git pull + release rebuild)
└── uninstall.sh              # Uninstaller script
```

---

## License

MIT
