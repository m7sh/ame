// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConnectDevice, ConnectEvent, ConnectSnapshot } from '@bitchord/shared/connect';

const sentMessages: { id: string; message: unknown }[] = [];
let eventListener: ((event: ConnectEvent) => void) | null = null;
let mockSnapshot: ConnectSnapshot;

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

vi.mock('@/lyrics/repository', () => ({
  setPeerLyrics: vi.fn(),
  sharedResult: vi.fn(),
}));

const { startConnect, transferTo, useConnect } = await import('./session');
const { usePlayer } = await import('@/state/player');

function makePhoneDevice(volume: number): ConnectDevice {
  return {
    id: 'phone-1',
    name: 'Pixel',
    platform: 'android',
    form: 'phone',
    connected: true,
    paired: true,
    state: {
      t: 'state',
      active: true,
      playing: true,
      buffering: false,
      ended: false,
      track: { id: 'vid-1', title: 'Song', artist: 'Artist', durationMs: 200_000 },
      positionMs: 12_000,
      durationMs: 200_000,
      volume,
      repeat: 'off',
      shuffle: false,
    },
    stateAt: Date.now(),
    queue: { t: 'queue', tracks: [{ id: 'vid-1', title: 'Song', artist: 'Artist', durationMs: 200_000 }], index: 0 },
    addons: null,
  };
}

describe('Connect remote mute/unmute', () => {
  let stop: (() => void) | null = null;

  beforeEach(() => {
    sentMessages.length = 0;
    mockSnapshot = {
      enabled: true,
      name: 'Desktop',
      form: 'desktop',
      devices: [makePhoneDevice(0.8)],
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
            videoId: 'vid-1',
            title: 'Song',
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

  it('sends volume=0 to Mobile on mute and restores previous Mobile volume on unmute', async () => {
    await transferTo('phone-1');
    expect(useConnect.getState().remote).toBe('phone-1');
    expect(usePlayer.getState().volume).toBe(0.8);
    expect(usePlayer.getState().muted).toBe(false);

    sentMessages.length = 0;
    usePlayer.getState().toggleMute();
    expect(sentMessages).toEqual([{ id: 'phone-1', message: { t: 'control', action: 'volume', volume: 0 } }]);
    expect(usePlayer.getState().muted).toBe(true);
    expect(usePlayer.getState().volume).toBe(0.8);

    // Phone reporting back volume=0 keeps desktop muted state and saved pre-mute volume.
    eventListener?.({
      kind: 'snapshot',
      snapshot: { ...mockSnapshot, devices: [makePhoneDevice(0)] },
    });
    expect(usePlayer.getState().muted).toBe(true);
    expect(usePlayer.getState().volume).toBe(0.8);

    // Unmuting restores the saved Mobile volume.
    sentMessages.length = 0;
    usePlayer.getState().toggleMute();
    expect(sentMessages).toEqual([{ id: 'phone-1', message: { t: 'control', action: 'volume', volume: 0.8 } }]);
    expect(usePlayer.getState().muted).toBe(false);
    expect(usePlayer.getState().volume).toBe(0.8);
  });

  it('clears mute when adjusting the remote volume slider directly', async () => {
    await transferTo('phone-1');
    usePlayer.getState().toggleMute();
    expect(usePlayer.getState().muted).toBe(true);

    sentMessages.length = 0;
    usePlayer.getState().setVolume(0.35);
    expect(sentMessages).toEqual([{ id: 'phone-1', message: { t: 'control', action: 'volume', volume: 0.35 } }]);
    expect(usePlayer.getState().muted).toBe(false);
    expect(usePlayer.getState().volume).toBe(0.35);
  });
});
