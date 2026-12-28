// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';

const addonStreamForMock = vi.fn();
const clearAddonLookupsMock = vi.fn();
const pinMock = vi.fn();
const unpinMock = vi.fn();
const refuseUpgradesMock = vi.fn();

vi.mock('shaka-player/dist/shaka-player.compiled', () => ({
  default: {
    Player: { isBrowserSupported: () => true },
    polyfill: { installAll: vi.fn() },
    net: {
      NetworkingEngine: {
        PluginPriority: { FALLBACK: 1, PREFERRED: 2, APPLICATION: 3 },
        registerScheme: vi.fn(),
        unregisterScheme: vi.fn(),
      },
      HttpFetchPlugin: { parse: vi.fn() },
    },
    util: {
      Error: Object.assign(class FakeShakaError {}, {
        Severity: { RECOVERABLE: 1, CRITICAL: 2 },
        Category: { NETWORK: 1 },
        Code: { BAD_HTTP_STATUS: 1001, HTTP_ERROR: 1002 },
      }),
    },
  },
}));

vi.mock('@/addons/resolve', () => ({
  addonStreamFor: (...args: unknown[]) => addonStreamForMock(...args),
  clearAddonLookups: (...args: unknown[]) => clearAddonLookupsMock(...args),
  isAddonKey: (key: string) => key.startsWith('src:'),
  streamForKey: vi.fn(),
}));

vi.mock('@/addons/upgrade', () => ({
  allowUpgrades: vi.fn(),
  beginUpgrade: vi.fn(),
  endUpgrade: vi.fn(),
  isPinned: () => false,
  noteNothingBetter: vi.fn(),
  pin: (...args: unknown[]) => pinMock(...args),
  refuseUpgrades: (...args: unknown[]) => refuseUpgradesMock(...args),
  sameRecording: () => true,
  targetDuration: () => 200,
  unpin: (...args: unknown[]) => unpinMock(...args),
  upgradesRefused: () => false,
  useUpgrades: { getState: () => ({ upgrading: [] }) },
  worthSwapping: () => true,
}));

vi.mock('@/playback/exclusiveTransport', () => ({
  clearExclusiveFallbackReason: vi.fn(),
  isEligibleAddonStreamForExclusive: () => false,
  isExclusiveAudioRequested: async () => false,
  openExclusivePreparedPayload: vi.fn(),
  prepareExclusiveAddonPayload: vi.fn(),
  releaseExclusiveSession: vi.fn(),
  setActiveExclusivePlayhead: vi.fn(),
  startExclusiveForAddon: vi.fn(),
}));

import { YouTubeEngine, type LoadedTrack } from './engine';

function makeAudio() {
  const listeners = new Map<string, Set<() => void>>();
  return {
    currentTime: 42.5,
    paused: false,
    muted: false,
    duration: 200,
    readyState: 4,
    play: vi.fn(async () => {}),
    pause: vi.fn(),
    load: vi.fn(),
    removeAttribute: vi.fn(),
    addEventListener: (ev: string, fn: () => void) => {
      if (!listeners.has(ev)) listeners.set(ev, new Set());
      listeners.get(ev)!.add(fn);
    },
    removeEventListener: (ev: string, fn: () => void) => {
      listeners.get(ev)?.delete(fn);
    },
    dispatchEvent: vi.fn(),
  } as unknown as HTMLAudioElement;
}

const sampleStream = {
  url: 'https://cdn.example.com/fresh.flac',
  transport: null,
  format: { codec: 'flac', container: 'flac', kbps: 1411, sampleRateHz: 44100, bitDepth: 16, lossless: true, isDolbyAtmos: false },
  durationSec: 200,
  configId: 'cfg-1',
  sourceName: 'TestAddon',
  trackId: 't-1',
  belowRequest: false,
};

const sampleLoaded = (client: string): LoadedTrack => ({
  videoId: 'vid-1',
  title: 'Song',
  author: 'Artist',
  durationSec: 200,
  thumbnails: [],
  client,
  addon: client === 'TestAddon' ? { configId: 'cfg-1', name: 'TestAddon' } : null,
  format: 'FLAC',
  stream: { codec: 'FLAC', itag: null, bitrateKbps: 1411, sampleRateHz: 44100, channels: 2, bitDepth: 16, mode: 'addon' },
  loudnessDb: null,
});

describe('YouTubeEngine addon recovery', () => {
  beforeEach(() => {
    addonStreamForMock.mockReset();
    clearAddonLookupsMock.mockReset();
    pinMock.mockReset();
    unpinMock.mockReset();
    refuseUpgradesMock.mockReset();
  });

  it('refreshes the addon stream URL once at currentTime before falling back to YouTube on a second failure', async () => {
    const engine = new YouTubeEngine(makeAudio());
    const recovered: LoadedTrack[] = [];
    engine.onRecovered = (t) => recovered.push(t);

    const startAddonMock = vi.fn(async (_p, _k, _r, _m, _at, _play, _gen) => sampleLoaded('TestAddon'));
    const loadMock = vi.fn(async () => sampleLoaded('VISIONOS'));
    Object.assign(engine as unknown as Record<string, unknown>, {
      ensurePlayer: vi.fn(async () => ({})),
      startAddonStream: startAddonMock,
      load: loadMock,
      addonPlaying: {
        key: 'vid-1',
        meta: { title: 'Song', artist: 'Artist', album: null, durationSec: 200, artworkUrl: null },
        retried: false,
      },
    });

    addonStreamForMock.mockResolvedValueOnce(sampleStream);

    // 1st critical error: retries addon with fresh lookup at 42.5s
    (engine as unknown as { onShakaError: (e: unknown) => void }).onShakaError({ severity: 2, code: 1002 });
    await vi.waitFor(() => expect(recovered).toHaveLength(1));

    expect(clearAddonLookupsMock).toHaveBeenCalledTimes(1);
    expect(addonStreamForMock).toHaveBeenCalledTimes(1);
    expect(startAddonMock).toHaveBeenCalledWith(expect.anything(), 'vid-1', sampleStream, expect.anything(), 42.5, true, expect.any(Number), true);
    expect(refuseUpgradesMock).not.toHaveBeenCalled();
    expect(loadMock).not.toHaveBeenCalled();

    // 2nd critical error after retry: refuses upgrades and falls back to YouTube at 42.5s
    (engine as unknown as { onShakaError: (e: unknown) => void }).onShakaError({ severity: 2, code: 1002 });
    await vi.waitFor(() => expect(recovered).toHaveLength(2));

    expect(refuseUpgradesMock).toHaveBeenCalledWith('vid-1');
    expect(loadMock).toHaveBeenCalledWith('vid-1', expect.objectContaining({ startSec: 42.5, autoplay: true, youtubeOnly: true }));
  });

  it('falls back to YouTube when the fresh addon retry finds no stream', async () => {
    const engine = new YouTubeEngine(makeAudio());
    const recovered: LoadedTrack[] = [];
    engine.onRecovered = (t) => recovered.push(t);

    const loadMock = vi.fn(async () => sampleLoaded('VISIONOS'));
    Object.assign(engine as unknown as Record<string, unknown>, {
      ensurePlayer: vi.fn(async () => ({})),
      load: loadMock,
      addonPlaying: {
        key: 'vid-1',
        meta: { title: 'Song', artist: 'Artist', album: null, durationSec: 200, artworkUrl: null },
        retried: false,
      },
    });

    addonStreamForMock.mockResolvedValueOnce(null);

    (engine as unknown as { onShakaError: (e: unknown) => void }).onShakaError({ severity: 2, code: 1002 });
    await vi.waitFor(() => expect(recovered).toHaveLength(1));

    expect(clearAddonLookupsMock).toHaveBeenCalledTimes(1);
    expect(refuseUpgradesMock).toHaveBeenCalledWith('vid-1');
    expect(loadMock).toHaveBeenCalledWith('vid-1', expect.objectContaining({ startSec: 42.5, autoplay: true, youtubeOnly: true }));
  });

  it('keeps the deck off Bit-Perfect exclusive when an Automix deck recovers its addon stream', async () => {
    const engine = new YouTubeEngine(makeAudio());
    const startAddonMock = vi.fn(async () => ({ videoId: 'vid-1' }));
    const loadMock = vi.fn(async () => ({ videoId: 'vid-1' }));
    Object.assign(engine as unknown as Record<string, unknown>, {
      ensurePlayer: async () => ({}),
      startAddonStream: startAddonMock,
      load: loadMock,
      allowExclusive: false,
      addonPlaying: {
        key: 'vid-1',
        meta: { title: 'Song', artist: 'Artist', album: null, durationSec: 200, artworkUrl: null },
        retried: true,
      },
    });
    (engine as unknown as { onShakaError: (e: unknown) => void }).onShakaError({ severity: 2, code: 1002 });
    await vi.waitFor(() => expect(loadMock).toHaveBeenCalled());
    expect(loadMock).toHaveBeenCalledWith('vid-1', expect.objectContaining({ youtubeOnly: true, allowExclusive: false }));
  });

  it('uses onRevertSource crossfade hook for revertToOriginal and cuts over when the crossfade fails', async () => {
    const engine = new YouTubeEngine(makeAudio());
    const meta = { title: 'Song', artist: 'Artist', album: null, durationSec: 200, artworkUrl: null };
    const loadMock = vi.fn(async () => ({ videoId: 'vid-1' }));
    Object.assign(engine as unknown as Record<string, unknown>, {
      addonPlaying: { key: 'vid-1', meta, retried: false },
      load: loadMock,
    });

    let resolveHook!: (v: 'merged' | 'failed') => void;
    const revertHook = vi.fn(() => new Promise<'merged' | 'failed'>((r) => (resolveHook = r)));
    engine.onRevertSource = revertHook;

    expect(engine.revertToOriginal()).toBe(true);
    // Duplicate click while revert is in flight is ignored.
    expect(engine.revertToOriginal()).toBe(false);
    expect(pinMock).toHaveBeenCalledWith('vid-1');
    expect(revertHook).toHaveBeenCalledWith('vid-1', meta);

    resolveHook('failed');
    // Still on the addon: the revert goes ahead as a cut, and the track stays pinned.
    await vi.waitFor(() => expect(loadMock).toHaveBeenCalledWith('vid-1', expect.objectContaining({ youtubeOnly: true })));
    expect(unpinMock).not.toHaveBeenCalled();
  });
});
