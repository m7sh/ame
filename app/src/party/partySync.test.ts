// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { create } from 'zustand';
import { EMPTY_PLAYBACK, EMPTY_QUEUE } from './models';

let mockPlayheadSec = 0;
let mockAudioCurrentTime = 0;
let mockAudioSeeking = false;
const seekToMock = vi.fn();

const mockPlayerStore = create(() => ({
  queue: [
    {
      entryId: 'e1',
      tier: 'user' as const,
      source: { title: 'Listen Together', type: 'queue' as const },
      track: {
        videoId: 'vid-1',
        title: 'Track 1',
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
  status: 'playing' as const,
}));

vi.mock('@/state/player', () => ({
  usePlayer: mockPlayerStore,
  getAudio: () => ({
    currentTime: mockAudioCurrentTime,
    seeking: mockAudioSeeking,
    paused: false,
    duration: 200,
  }),
  getPlayhead: () => ({ sec: mockPlayheadSec, paused: false }),
  partyPlayer: {
    load: vi.fn(async () => {}),
    play: vi.fn(),
    pause: vi.fn(),
    seekTo: (...args: unknown[]) => seekToMock(...args),
    setUpcoming: vi.fn(),
  },
  setPartyHooks: vi.fn(),
  syncPartyMixing: vi.fn(),
}));

const partyPositionMsMock = vi.fn(() => 45_000);
const usePartyStore = create<{
  code: string | null;
  you: { memberId: string; userId: string; displayName: string; avatarUrl: string | null; isHost: boolean; connected: boolean; joinedAtMs: number; lastSeenMs: number } | null;
  members: never[];
  maxMembers: number;
  hostOnlyControl: boolean;
  playback: typeof EMPTY_PLAYBACK;
  queue: typeof EMPTY_QUEUE;
  connection: 'live' | 'offline' | 'connecting';
  clockSynced: boolean;
  roundTripMs: number;
  error: string | null;
  activity: never[];
  awaitingStart: boolean;
}>(() => ({
  code: 'PARTY1',
  you: { memberId: 'm1', userId: 'u1', displayName: 'Me', avatarUrl: null, isHost: false, connected: true, joinedAtMs: 0, lastSeenMs: 0 },
  members: [],
  maxMembers: 5,
  hostOnlyControl: false,
  playback: { ...EMPTY_PLAYBACK },
  queue: { ...EMPTY_QUEUE },
  connection: 'live' as const,
  clockSynced: true,
  roundTripMs: 20,
  error: null,
  activity: [],
  awaitingStart: false,
}));

vi.mock('./listenTogether', () => ({
  useParty: usePartyStore,
  controlsLocked: () => false,
  msUntilStart: () => 0,
  party: {
    play: vi.fn(),
    pause: vi.fn(),
    seek: vi.fn(),
    setTrack: vi.fn(),
    setQueue: vi.fn(),
    queueMove: vi.fn(),
    queueAdd: vi.fn(),
  },
  partyPositionMs: () => partyPositionMsMock(),
}));

const { startPartySync } = await import('./partySync');

describe('partySync loop prevention', () => {
  let stop: (() => void) | null = null;

  beforeEach(() => {
    vi.useFakeTimers();
    seekToMock.mockReset();
    mockAudioCurrentTime = 0;
    mockAudioSeeking = false;
    mockPlayheadSec = 45;
    partyPositionMsMock.mockReturnValue(45_000);
    mockPlayerStore.setState({ status: 'playing' });
    usePartyStore.setState({
      code: 'PARTY1',
      clockSynced: true,
      playback: {
        ...EMPTY_PLAYBACK,
        seq: 1,
        anchorMs: 1_000,
        positionMs: 0,
        isPlaying: true,
        track: { videoId: 'vid-1', title: 'Track 1', artist: 'Artist', thumbnailUrl: null, durationMs: 200_000, fromAutoplay: false },
      },
      queue: {
        seq: 1,
        index: 0,
        items: [{ videoId: 'vid-1', title: 'Track 1', artist: 'Artist', thumbnailUrl: null, durationMs: 200_000, fromAutoplay: false }],
      },
    });
  });

  afterEach(() => {
    usePartyStore.setState({ code: null, playback: { ...EMPTY_PLAYBACK } });
    stop?.();
    stop = null;
    vi.useRealTimers();
  });

  it('uses getPlayhead() instead of stale audio.currentTime=0 so Exclusive mode does not loop-seek', async () => {
    // audio.currentTime stays 0 (as during WASAPI Exclusive), while getPlayhead() is at 45s matching partyPositionMs().
    stop = startPartySync();
    await vi.advanceTimersByTimeAsync(15_000);
    expect(seekToMock).not.toHaveBeenCalled();
  });

  it('does not trigger 120ms snap seeks on periodic state re-anchors along the same timeline', async () => {
    // Initial alignment on seq=1 (offset 250ms triggers initial track alignment once).
    mockPlayheadSec = 44.75;
    partyPositionMsMock.mockReturnValue(45_000);
    stop = startPartySync();
    await vi.advanceTimersByTimeAsync(700);
    seekToMock.mockClear();

    // Server re-anchors (seq=2, positionMs=10_000, anchorMs=11_000 -> same curve: pos - anchor = -1000).
    mockPlayheadSec = 54.75;
    partyPositionMsMock.mockReturnValue(55_000);
    usePartyStore.setState((s) => ({
      playback: { ...s.playback, seq: 2, positionMs: 10_000, anchorMs: 11_000 },
    }));

    await vi.advanceTimersByTimeAsync(3_000);
    expect(seekToMock).not.toHaveBeenCalled();
  });

  it('ignores drift strikes while audio.seeking is true and applies cooldown after a control seek', async () => {
    mockPlayheadSec = 30;
    partyPositionMsMock.mockReturnValue(45_000);
    stop = startPartySync();
    await vi.advanceTimersByTimeAsync(700);
    expect(seekToMock).toHaveBeenCalledTimes(1);
    seekToMock.mockClear();

    // Element is still seeking: no drift strikes should accumulate or re-seek.
    mockAudioSeeking = true;
    await vi.advanceTimersByTimeAsync(8_000);
    expect(seekToMock).not.toHaveBeenCalled();
  });
});
