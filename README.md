<p align="center">
  <img src="Logo.png" alt="ame" width="112" />
</p>

<h1 align="center">ame</h1>

<p align="center">
  A desktop music player tailored for <strong>Omarchy</strong> and Linux, built on <a href="https://github.com/TeamBitChord/BitChord-PC">TeamBitChord/BitChord-PC</a>.
</p>

---

## Highlights

- **Live Omarchy theme sync** — watches your active `colors.toml` (`$XDG_STATE_HOME/omarchy/current/theme/colors.toml` or `~/.config/omarchy/current/theme/colors.toml`) and updates surfaces, borders, text, and accents live with no separate light/dark toggle.
- **Native Linux window handling** — custom minimize, maximize, and close buttons are hidden on Linux so tiling window managers like Hyprland/Omarchy stay clean (kept on Windows; native traffic lights on macOS).
- **Ambient playback effects** — lightweight artwork-tinted particle effects (`auto`, `embers`, `fireflies`, `snow`, `starlight`, or `off`) with configurable intensity (`subtle`, `normal`, `vivid`), pre-baked canvas sprites, 30 fps cap, and automatic pause in full-screen view.
- **Motion artwork banners** — full-bleed animated video headers on Artist and Album pages with track/release fallback loops and smooth bottom fades.
- **Full playback stack** — YouTube Music (`youtubei.js`, `bgutils-js` BotGuard, `googlevideo`, `shaka-player`, `hls.js`), Apple Music artwork & motion art, Spotify playlists & Canvas, and addon sources.
- **AI AutoMix, Karaoke & lyrics** — AutoMix (`essentia.js`, `beat_this_final0_q8.onnx`, `signalsmith-stretch`), 4-stem Karaoke (`vocals_umxhq_int8.onnx`), and word/syllable-synced lyrics (`@uimaxbai/am-lyrics` with multi-provider fallback).
- **Offline downloads** — local library downloads with failure tracking, retry support, real error reporting, and dynamic Music folder storage paths.
- **Native system tray menu** — Wayland/StatusNotifierItem tray context menu with Play/Pause, Previous, Next, Shuffle, Repeat, Mute, Open, and Quit.
- **Performance tuned** — zero-blur radial glows, capped DPR and WebGL backing resolution (`640`), lighter glass blurs, and no permanent scroll-layer promotion on the main view.
- **Built-in updater & CLI update** — checks [GitHub Releases](https://github.com/m7sh/ame/releases) for newer versions in-app, plus `ame --update` for source installs.

## Requirements

- **Node.js** >= 22
- **pnpm** (optional — the `ame` launcher and `update.sh` fall back to `npx --yes pnpm@12.11.2`)
- Linux (Omarchy/Wayland recommended), Windows, or macOS

## Build & Run

```bash
git clone https://github.com/m7sh/ame.git
cd ame
pnpm install
pnpm --filter @bitchord/desktop build:app
./ame
```

Prebuilt installers and packages for tagged releases are published on the [Releases](https://github.com/m7sh/ame/releases) page via GitHub Actions.

## Updating

- **In-app:** packaged builds check `m7sh/ame` GitHub Releases and prompt when a newer version is available.
- **Source install:** run:

```bash
ame --update
```

`update.sh` pulls the latest changes, rebuilds the Electron app, refreshes the desktop entry and icons (`512x512` PNG + SVG), and updates the icon cache.

## CLI Usage

```text
ame                  Launch desktop app
ame --update         Update ame and rebuild Electron app
ame --uninstall      Uninstall ame and remove symlinks / data
ame --help, -h       Show help message
```

## Configuration & Platform Notes

- **Omarchy theme paths:** `ame` looks for `colors.toml` at:
  1. `$XDG_STATE_HOME/omarchy/current/theme/colors.toml` (default `~/.local/state/omarchy/current/theme/colors.toml`)
  2. `$XDG_CONFIG_HOME/omarchy/current/theme/colors.toml` (default `~/.config/omarchy/current/theme/colors.toml`)
- **Window controls:** hidden on Linux (`desktop.platform !== 'win32'`) so window managers handle closing/tiling directly; top header offsets on Artist, Lyrics, and Up Next panels collapse accordingly. Windows keeps custom title-bar buttons, and macOS keeps native traffic lights.
- **Optional environment variables at build time:**
  - `VITE_PARTY_SERVER_URL` — enables Listen Together.
  - `BITCHORD_ADDON_AUTH_URL` — enables addon authentication.
  - When unset, those integrations stay disabled and the build completes with a warning.

## Attribution & License

Built on [TeamBitChord/BitChord-PC](https://github.com/TeamBitChord/BitChord-PC) by Kushagra Singh and contributors.

Licensed under the **GNU General Public License v3.0 (GPL-3.0)** — see [LICENSE](LICENSE).
