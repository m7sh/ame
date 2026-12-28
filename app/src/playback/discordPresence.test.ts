// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { create } from 'zustand';

const calls: { track: unknown }[] = [];
let audio: (EventTarget & { currentTime: number; duration: number; playbackRate: number }) | null = null;
interface TestStream {
  codec: string;
  bitDepth?: number;
  sampleRateHz?: number;
  bitrateKbps?: number;
  channels?: number;
}
const player = create<{ nowPlaying: { videoId: string; title: string; artist: string; stream?: TestStream } | null; status: string; queue: []; index: number; deck: number }>()(
  () => ({ nowPlaying: null, status: 'idle', queue: [], index: 0, deck: 0 }),
);

vi.mock('@/state/player', () => ({ usePlayer: player, getAudio: () => audio }));
vi.mock('@/extension/bridge', () => ({
  getBridge: () => ({
    call: async (_: string, payload: { track: unknown }) => {
      if (payload.track) calls.push(payload);
    },
  }),
}));
const discordOptions = vi.hoisted(() => {
  const listeners = new Set<() => void>();
  const state = { options: {} as Record<string, unknown>, showAudioQuality: true };
  return {
    state,
    getState: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    set: (change: Partial<typeof state>) => {
      Object.assign(state, change);
      for (const listener of listeners) listener();
    },
  };
});
vi.mock('@/extension/useDiscord', () => ({ useDiscord: () => ({ state: 'checking' }), useDiscordOptions: discordOptions }));
vi.mock('@/lib/artwork', () => ({ sizedArtwork: (url: string) => url }));

const { startPublisher } = await import('./discordPresence');

describe('discord presence', () => {
  let stop: (() => void) | null = null;
  afterEach(() => {
    stop?.();
    vi.useRealTimers();
  });

  it('republishes on a seek when the decks were made after it started', async () => {
    vi.useFakeTimers();
    stop = startPublisher(); // connected before anything played: no element yet
    await vi.advanceTimersByTimeAsync(500);

    // The first play makes the decks; the deck counter only moves on a crossfade.
    audio = Object.assign(new EventTarget(), { currentTime: 0, duration: 200, playbackRate: 1 });
    player.setState({ nowPlaying: { videoId: 'abcdefghijk', title: 't', artist: 'a' }, status: 'playing' });
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toHaveLength(1);

    audio.currentTime = 90;
    audio.dispatchEvent(new Event('seeked'));
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toHaveLength(2);
  });

  it('republishes when the same track is upgraded to lossless', async () => {
    vi.useFakeTimers();
    calls.length = 0;
    audio = Object.assign(new EventTarget(), { currentTime: 0, duration: 200, playbackRate: 1 });
    player.setState({
      nowPlaying: { videoId: 'cdefghijklm', title: 't', artist: 'a', stream: { codec: 'Opus', bitrateKbps: 160, sampleRateHz: 48000 } },
      status: 'playing',
    });
    stop = startPublisher();
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toHaveLength(1);
    expect((calls[0]!.track as { audioQuality: string | null }).audioQuality).toBeNull();

    // The lossless upgrade lands mid-track: same song, better stream.
    player.setState({
      nowPlaying: {
        videoId: 'cdefghijklm',
        title: 't',
        artist: 'a',
        stream: { codec: 'FLAC', bitDepth: 24, sampleRateHz: 96000, bitrateKbps: 4608, channels: 2 },
      },
    });
    await vi.advanceTimersByTimeAsync(500);

    expect(calls).toHaveLength(2);
    expect((calls[1]!.track as { audioQuality: string | null }).audioQuality).toMatch(/^Hi-Res Lossless/);
  });

  it('leaves the audio quality off the card when Show audio quality is off', async () => {
    vi.useFakeTimers();
    calls.length = 0;
    discordOptions.set({ showAudioQuality: false });
    audio = Object.assign(new EventTarget(), { currentTime: 0, duration: 200, playbackRate: 1 });
    player.setState({
      nowPlaying: {
        videoId: 'defghijklmn',
        title: 't',
        artist: 'a',
        stream: { codec: 'FLAC', bitDepth: 24, sampleRateHz: 96000, bitrateKbps: 4608, channels: 2 },
      },
      status: 'playing',
    });
    stop = startPublisher();
    await vi.advanceTimersByTimeAsync(500);

    expect(calls).toHaveLength(1);
    expect((calls[0]!.track as { audioQuality: string | null }).audioQuality).toBeNull();
    discordOptions.set({ showAudioQuality: true });
  });

  it('republishes without the quality when Show audio quality is turned off', async () => {
    vi.useFakeTimers();
    calls.length = 0;
    discordOptions.set({ showAudioQuality: true });
    audio = Object.assign(new EventTarget(), { currentTime: 0, duration: 200, playbackRate: 1 });
    player.setState({
      nowPlaying: {
        videoId: 'efghijklmno',
        title: 't',
        artist: 'a',
        stream: { codec: 'FLAC', bitDepth: 16, sampleRateHz: 44100, bitrateKbps: 1411, channels: 2 },
      },
      status: 'playing',
    });
    stop = startPublisher();
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toHaveLength(1);
    expect((calls[0]!.track as { audioQuality: string | null }).audioQuality).toMatch(/^Lossless/);

    discordOptions.set({ showAudioQuality: false });
    await vi.advanceTimersByTimeAsync(500);

    expect(calls).toHaveLength(2);
    expect((calls[1]!.track as { audioQuality: string | null }).audioQuality).toBeNull();
    discordOptions.set({ showAudioQuality: true });
  });

  it('republishes a seek that buffers before it plays again', async () => {
    vi.useFakeTimers();
    calls.length = 0;
    audio = Object.assign(new EventTarget(), { currentTime: 0, duration: 200, playbackRate: 1 });
    player.setState({ nowPlaying: { videoId: 'bcdefghijkl', title: 't', artist: 'a' }, status: 'playing' });
    stop = startPublisher();
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toHaveLength(1);

    // Every seek of the element goes waiting → playing, and the push must survive it.
    audio.currentTime = 90;
    audio.dispatchEvent(new Event('seeked'));
    player.setState({ status: 'buffering' });
    await vi.advanceTimersByTimeAsync(500);
    player.setState({ status: 'playing' });
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toHaveLength(2);
  });
});
