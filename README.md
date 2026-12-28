# ame

**ame** is a desktop music player built directly on **[TeamBitChord/BitChord-PC](https://github.com/TeamBitChord/BitChord-PC)** (relicensed to **GPL-3.0** — see [LICENSE](LICENSE)).

It includes the full BitChord-PC UI and playback stack:
- Apple Music-inspired **Liquid Glass** desktop UI (React 19, Tailwind v4, Electron)
- Floating glass player pill, LCD scrubber, slide-in Playing Next / Lyrics panel, and full-screen WebGL mesh player
- Complete playback sources: YouTube Music (`youtubei.js`, `bgutils-js` BotGuard, `googlevideo`, `shaka-player`, `hls.js`), Apple Music artwork & motion art, Spotify playlists & Canvas, and addons
- AI **AutoMix** (`essentia.js`, `beat_this_final0_q8.onnx`, `signalsmith-stretch`), 4-stem **Karaoke** (`vocals_umxhq_int8.onnx`), word/syllable-synced lyrics (`@uimaxbai/am-lyrics` + multi-provider fallback)
- Discord Rich Presence, scrobbling, downloads, Connect, and Audio Pipeline inspector

## Build & Run

Requires Node.js >= 22 and `pnpm`:

```bash
pnpm install
pnpm --filter @bitchord/desktop build:app
./ame
```

## Updating

```bash
ame --update
```

## Attribution & License

Based on [TeamBitChord/BitChord-PC](https://github.com/TeamBitChord/BitChord-PC) by Kushagra Singh and contributors.
Licensed under the **GNU General Public License v3.0 (GPL-3.0)**.
