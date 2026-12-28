// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConnectDevice, ConnectEvent, ConnectSnapshot } from '@bitchord/shared/connect';

const sentMessages: { id: string; message: unknown }[] = [];
let eventListener: ((event: ConnectEvent) => void) | null = null;
let mockSnapshot: ConnectSnapshot;
const pauseMock = vi.fn();
const loadMock = vi.fn(async () => {});
const mirrorMock = vi.fn();
const restoreSettingsMock = vi.fn();
const fetchRadioMock = vi.fn(async (videoId: string) => ({
  seedIsVideo: false,
  candidates: [
    {
      isVideo: false,
      track: {
        videoId: `${videoId}-next`,
        title: 'Radio Next',
        artists: [{ id: null, name: 'Artist' }],
        album: null,
        durationSec: 180,
        explicit: false,
        thumbnail: null,
        index: null,
        plays: null,
      },
    },
  ],
}));

vi.mock('@/desktop', () => ({
  desktop: {
    platform: 'win32',
    connect: {
      snapshot: vi.fn(async () => mockSnapshot),
      onEvent: vi.fn((cb: (event: ConnectEvent) => void) => {
        eventListener = cb;
        return () => {
          eventListener = null;
        };
      }),
      send: vi.fn(async (id: string, message: unknown) => {
        sentMessages.push({ id, message });
        return true;
      }),
    },
  },
}));

vi.mock('@/addons/store', () => ({
  addonName: (s: { label: string }) => s.label,
  addonsEditor: { update: vi.fn() },
  duplicateOf: () => false,
  ensureAddonsLoaded: async () => {},
  identifyAddon: vi.fn(),
  useAddons: { getState: () => ({ sources: [] }) },
}));

vi.mock('@/data/music/queries', () => ({
  applyRemoteLike: vi.fn(),
  onLocalLike: () => () => {},
}));

vi.mock('@/data/music/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/data/music/api')>();
  return {
    ...actual,
    fetchRadio: fetchRadioMock,
  };
});

vi.mock('@/lyrics/repository', () => ({
  setPeerLyrics: vi.fn(),
  sharedResult: vi.fn(),
}));

const actualPlayer = await vi.importActual<typeof import('@/state/player')>('@/state/player');
const connectPlayerLoad = vi.fn(async (...args: Parameters<typeof actualPlayer.connectPlayer.load>) => {
  void args;
  actualPlayer.usePlayer.setState({ status: 'playing' });
});
const connectPlayerPause = vi.fn(() => {
  pauseMock();
  if (!actualPlayer.isRemote() && actualPlayer.usePlayer.getState().status !== 'idle') {
    actualPlayer.usePlayer.setState({ status: 'paused' });
  }
});

vi.mock('@/state/player', () => ({
  ...actualPlayer,
  connectPlayer: {
    ...actualPlayer.connectPlayer,
    load: (...args: Parameters<typeof actualPlayer.connectPlayer.load>) => {
      loadMock();
      return connectPlayerLoad(...args);
    },
    pause: () => connectPlayerPause(),
    mirror: (view: Parameters<typeof actualPlayer.connectPlayer.mirror>[0]) => {
      mirrorMock(view);
      return actualPlayer.connectPlayer.mirror(view);
    },
    restoreSettings: (s: Parameters<typeof actualPlayer.connectPlayer.restoreSettings>[0]) => {
      restoreSettingsMock(s);
      return actualPlayer.connectPlayer.restoreSettings(s);
    },
  },
}));

const { startConnect, transferTo, useConnect } = await import('./session');
const { usePlayer } = await import('@/state/player');

function makePhoneDevice({ active, playing }: { active: boolean; playing: boolean }): ConnectDevice {
  return {
    id: 'phone-1',
    name: 'Pixel',
    platform: 'android',
    form: 'phone',
    connected: true,
    paired: true,
    state: {
      t: 'state',
      active,
      playing,
      buffering: false,
      ended: false,
      track: { id: 'vid-phone-1', title: 'Phone Song', artist: 'Artist', durationMs: 200_000 },
      positionMs: 12_000,
      durationMs: 200_000,
      volume: 0.8,
      repeat: 'off',
      shuffle: false,
    },
    stateAt: Date.now(),
    queue: { t: 'queue', tracks: [{ id: 'vid-phone-1', title: 'Phone Song', artist: 'Artist', durationMs: 200_000 }], index: 0 },
    addons: null,
  };
}

describe('Connect local/remote exclusivity when starting playback on phone', () => {
  let stop: (() => void) | null = null;

  beforeEach(() => {
    sentMessages.length = 0;
    pauseMock.mockClear();
    loadMock.mockClear();
    mirrorMock.mockClear();
    restoreSettingsMock.mockClear();
    fetchRadioMock.mockClear();
    mockSnapshot = {
      enabled: true,
      name: 'Desktop',
      form: 'desktop',
      devices: [makePhoneDevice({ active: false, playing: false })],
      pairing: null,
    };
    useConnect.setState({ snapshot: mockSnapshot, remote: null });
    usePlayer.setState({
      queue: [
        {
          entryId: 'e1',
          tier: 'context',
          source: { title: 'Test', type: 'other' },
          track: {
            videoId: 'aaaaaaaaaaa',
            title: 'Desktop Song',
            artists: [{ id: null, name: 'Artist' }],
            album: null,
            durationSec: 200,
            explicit: false,
            thumbnail: null,
            index: null,
            plays: null,
          },
        },
      ],
      index: 0,
      status: 'playing',
      volume: 0.65,
      muted: false,
      repeat: 'off',
      shuffle: false,
    });
    stop = startConnect();
  });

  afterEach(() => {
    stop?.();
    stop = null;
    useConnect.setState({ snapshot: null, remote: null });
  });

  it('pauses desktop playback when a connected phone starts playing a song locally', () => {
    expect(usePlayer.getState().status).toBe('playing');

    eventListener?.({
      kind: 'message',
      from: 'phone-1',
      message: {
        t: 'state',
        active: true,
        playing: true,
        positionMs: 0,
        durationMs: 200_000,
        volume: 0.8,
        repeat: 'off',
        shuffle: false,
        track: { id: 'bbbbbbbbbbb', title: 'Phone Clicked Song', artist: 'Artist', durationMs: 200_000 },
      },
    });

    expect(pauseMock).toHaveBeenCalledTimes(1);
    expect(usePlayer.getState().status).toBe('paused');
  });

  it('stops desktop playback when phone plays a song after handing off to desktop, while ignoring a stale pre-handoff packet', async () => {
    // Phone hands playback to Desktop via `load`.
    mockSnapshot = {
      ...mockSnapshot,
      devices: [makePhoneDevice({ active: true, playing: true })],
    };
    useConnect.setState({ snapshot: mockSnapshot });

    eventListener?.({
      kind: 'message',
      from: 'phone-1',
      message: {
        t: 'load',
        tracks: [{ id: 'ccccccccccc', title: 'Handed Track', artist: 'Artist', durationMs: 200_000 }],
        index: 0,
        positionMs: 5_000,
        playing: true,
      },
    });
    await Promise.resolve();
    expect(loadMock).toHaveBeenCalledTimes(1);
    pauseMock.mockClear();

    // Stale pre-handoff active state from phone right after `load` must NOT pause desktop.
    eventListener?.({
      kind: 'message',
      from: 'phone-1',
      message: {
        t: 'state',
        active: true,
        playing: true,
        positionMs: 5_000,
        durationMs: 200_000,
        volume: 0.8,
        repeat: 'off',
        shuffle: false,
      },
    });
    expect(pauseMock).not.toHaveBeenCalled();

    // Phone finishes switching to remote mode (inactive), then user clicks a song directly on Phone.
    eventListener?.({
      kind: 'message',
      from: 'phone-1',
      message: {
        t: 'state',
        active: false,
        playing: false,
        positionMs: 5_000,
        durationMs: 200_000,
        volume: 0.8,
        repeat: 'off',
        shuffle: false,
      },
    });
    eventListener?.({
      kind: 'message',
      from: 'phone-1',
      message: {
        t: 'state',
        active: true,
        playing: true,
        positionMs: 0,
        durationMs: 210_000,
        volume: 0.8,
        repeat: 'off',
        shuffle: false,
        track: { id: 'ddddddddddd', title: 'New Phone Song', artist: 'Artist', durationMs: 210_000 },
      },
    });

    expect(pauseMock).toHaveBeenCalledTimes(1);
    expect(usePlayer.getState().status).toBe('paused');
  });

  it('pauses loading desktop playback when transferring to phone and forwards startRadio to phone without playing locally', async () => {
    usePlayer.setState({ status: 'loading' });
    await transferTo('phone-1');

    expect(pauseMock).toHaveBeenCalledTimes(1);
    expect(useConnect.getState().remote).toBe('phone-1');

    sentMessages.length = 0;
    await usePlayer.getState().startRadio({
      videoId: 'eeeeeeeeeee',
      title: 'Radio Seed',
      artists: [{ id: null, name: 'Artist' }],
      album: null,
      durationSec: 190,
      explicit: false,
      thumbnail: null,
      index: null,
      plays: null,
    });

    expect(fetchRadioMock).toHaveBeenCalledWith('eeeeeeeeeee');
    expect(sentMessages).toEqual([
      {
        id: 'phone-1',
        message: expect.objectContaining({
          t: 'load',
          index: 0,
          playing: true,
          tracks: [
            expect.objectContaining({ id: 'eeeeeeeeeee' }),
            expect.objectContaining({ id: 'eeeeeeeeeee-next' }),
          ],
        }),
      },
    ]);
    // Desktop remains remote and never enters local loading state.
    expect(useConnect.getState().remote).toBe('phone-1');
    expect(usePlayer.getState().status).not.toBe('loading');
  });

  it('does not pause local desktop playback when an already-playing phone newly connects', () => {
    const initialDevice: ConnectDevice = { ...makePhoneDevice({ active: false, playing: false }), state: null };
    mockSnapshot = { ...mockSnapshot, devices: [initialDevice] };
    eventListener?.({ kind: 'snapshot', snapshot: mockSnapshot });

    eventListener?.({
      kind: 'message',
      from: 'phone-1',
      message: {
        t: 'state',
        active: true,
        playing: true,
        positionMs: 30_000,
        durationMs: 200_000,
        volume: 0.8,
        repeat: 'off',
        shuffle: false,
      },
    });

    expect(pauseMock).not.toHaveBeenCalled();
    expect(usePlayer.getState().status).toBe('playing');
  });
});
