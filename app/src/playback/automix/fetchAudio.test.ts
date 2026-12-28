import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mockResolvePlayer = vi.fn();
const mockExcludeClient = vi.fn();
const mockPlayerRequest = vi.fn();
const mockGetInnertube = vi.fn();
const mockGetSignedInnertube = vi.fn();
const mockStreamForKey = vi.fn();
const mockAddonStreamFor = vi.fn();
const mockFetchManifestAudio = vi.fn();

const sabrStartQueue: Array<() => Promise<{ audioStream: ReadableStream<Uint8Array>; selectedFormats: { audioFormat: { mimeType?: string; contentLength?: string } } }>> = [];

vi.mock('googlevideo/sabr-stream', () => ({
  SabrStream: class FakeSabrStream {
    on = vi.fn();
    abort = vi.fn();
    setStreamingURL = vi.fn();
    setUstreamerConfig = vi.fn();
    async start() {
      const next = sabrStartQueue.shift();
      if (!next) throw new Error('unexpected SabrStream.start call');
      return next();
    }
  },
}));

vi.mock('googlevideo/utils', () => ({
  buildSabrFormat: (f: unknown) => f,
  EnabledTrackTypes: { AUDIO_ONLY: 2 },
}));

vi.mock('@/playback/youtube/resolver', () => {
  class UnplayableError extends Error {
    ageGated = false;
    constructor(msg: string, ageGated = false) {
      super(msg);
      this.ageGated = ageGated;
    }
  }
  return {
    UnplayableError,
    resolvePlayer: (...args: unknown[]) => mockResolvePlayer(...args),
    excludeClient: (...args: unknown[]) => mockExcludeClient(...args),
    playerRequest: (...args: unknown[]) => mockPlayerRequest(...args),
    usesWebPo: (client: string) => client === 'YTMUSIC' || client === 'WEB' || client === 'MWEB',
  };
});

vi.mock('@/playback/youtube/innertube', () => ({
  getInnertube: () => mockGetInnertube(),
  getSignedInnertube: () => mockGetSignedInnertube(),
}));

vi.mock('@/playback/youtube/botguard', () => ({
  botguard: {
    mint: vi.fn().mockResolvedValue('mock-po-token'),
    coldStartToken: vi.fn().mockResolvedValue('mock-cold-token'),
  },
}));

vi.mock('@/extension/useYtAuth', () => ({
  ytAuthSnapshot: () => ({ signedIn: false }),
}));

vi.mock('@/playback/downloadedStore', () => ({
  resolveLocalDownload: vi.fn().mockResolvedValue(null),
}));

vi.mock('@/addons/media', () => ({
  proxied: (url: string) => `bitchord-media://proxy?u=${encodeURIComponent(url)}`,
}));

vi.mock('@/addons/resolve', () => ({
  isAddonKey: (key: string) => key.startsWith('src:'),
  streamForKey: (...args: unknown[]) => mockStreamForKey(...args),
  addonStreamFor: (...args: unknown[]) => mockAddonStreamFor(...args),
}));

vi.mock('@/playback/manifestFile', () => ({
  fetchManifestAudio: (...args: unknown[]) => mockFetchManifestAudio(...args),
}));

vi.mock('@/playback/trackLog', () => ({
  trackLog: { d: vi.fn(), i: vi.fn(), w: vi.fn() },
}));

import { fetchAddonTrackAudio, fetchTrackAudio } from './fetchAudio';

function makeFakeYt() {
  return {
    session: {
      context: { client: { osName: 'Windows', osVersion: '10', clientName: 'WEB', clientVersion: '2.20260101' } },
      player: { decipher: vi.fn(async (u?: string) => u ?? '') },
    },
    actions: {},
  };
}

function makeDirectResolved(client: string, url: string) {
  const yt = makeFakeYt();
  return {
    videoId: 'vid-1',
    client,
    signed: false,
    yt,
    info: {
      basic_info: { duration: 180 },
      streaming_data: {
        adaptive_formats: [
          {
            itag: 251,
            has_audio: true,
            has_video: false,
            is_drc: false,
            url,
            mime_type: 'audio/webm; codecs="opus"',
            bitrate: 160000,
            content_length: '4',
            decipher: async () => url,
          },
        ],
      },
    },
  };
}

function makeSabrResolved(client: string, sabrUrl: string) {
  const yt = makeFakeYt();
  return {
    videoId: 'vid-1',
    client,
    signed: false,
    yt,
    info: {
      basic_info: { duration: 180 },
      player_config: {
        media_common_config: {
          media_ustreamer_request_config: { video_playback_ustreamer_config: 'cfg' },
        },
      },
      streaming_data: {
        server_abr_streaming_url: sabrUrl,
        adaptive_formats: [
          {
            itag: 251,
            has_audio: true,
            has_video: false,
            is_drc: false,
            mime_type: 'audio/webm; codecs="opus"',
            bitrate: 160000,
          },
        ],
      },
    },
  };
}

function streamOfChunks(chunks: Uint8Array[]): ReadableStream<Uint8Array> {
  return new ReadableStream({
    start(controller) {
      for (const c of chunks) controller.enqueue(c);
      controller.close();
    },
  });
}

describe('fetchAudio', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    sabrStartQueue.length = 0;
    mockGetInnertube.mockResolvedValue(makeFakeYt());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('excludes direct client on HTTP 403 and falls back to SABR without throwing', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 403 }));
    vi.stubGlobal('fetch', fetchMock);

    mockResolvePlayer
      .mockResolvedValueOnce(makeDirectResolved('VISIONOS', 'https://example.com/direct.webm'))
      .mockResolvedValueOnce(makeSabrResolved('YTMUSIC', 'https://example.com/sabr'))
      .mockRejectedValue(new Error('no more clients'));

    const payload = new Uint8Array([1, 2, 3, 4]);
    sabrStartQueue.push(async () => ({
      audioStream: streamOfChunks([payload]),
      selectedFormats: { audioFormat: { mimeType: 'audio/webm; codecs="opus"', contentLength: '4' } },
    }));

    const out = await fetchTrackAudio('vid-1');

    expect(mockExcludeClient).toHaveBeenCalledWith('vid-1', 'VISIONOS', 'audio fetch HTTP 403', false);
    expect(Array.from(new Uint8Array(out.bytes))).toEqual([1, 2, 3, 4]);
    expect(out.mime).toBe('audio/webm; codecs="opus"');
  });

  it('tries the next SABR candidate if the first SABR stream yields 0 bytes', async () => {
    mockResolvePlayer.mockImplementation(async (_yt: unknown, _id: string, skip: Set<string>) => {
      if (!skip.has('VISIONOS')) return makeSabrResolved('VISIONOS', 'https://example.com/sabr-vision');
      if (!skip.has('YTMUSIC')) return makeSabrResolved('YTMUSIC', 'https://example.com/sabr-ytm');
      throw new Error('no more clients');
    });

    // Sabr candidates are sorted WebPO-first (YTMUSIC before VISIONOS), so YTMUSIC runs first and returns 0 bytes.
    const fallbackBytes = new Uint8Array([9, 8, 7]);
    sabrStartQueue.push(
      async () => ({
        audioStream: streamOfChunks([]),
        selectedFormats: { audioFormat: { mimeType: 'audio/webm; codecs="opus"' } },
      }),
      async () => ({
        audioStream: streamOfChunks([fallbackBytes]),
        selectedFormats: { audioFormat: { mimeType: 'audio/mp4; codecs="mp4a.40.2"' } },
      }),
    );

    const out = await fetchTrackAudio('vid-1');
    expect(Array.from(new Uint8Array(out.bytes))).toEqual([9, 8, 7]);
    expect(out.mime).toBe('audio/mp4; codecs="mp4a.40.2"');
  });

  it('fetches addon track audio for src: keys', async () => {
    mockStreamForKey.mockResolvedValue({
      url: 'https://cdn.example.com/track.flac',
      transport: null,
      format: { codec: 'flac', kbps: null, sampleRateHz: 44100, bitDepth: 16 },
      durationSec: 200,
      configId: 'qobuz',
      sourceName: 'Qobuz',
      trackId: '123',
      belowRequest: false,
    });
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        new Response(new Uint8Array([10, 20, 30, 40]), {
          status: 200,
          headers: { 'content-type': 'audio/flac' },
        }),
      ),
    );

    const out = await fetchAddonTrackAudio('src:qobuz::123', { title: 'Track', artist: 'Artist' });

    expect(mockStreamForKey).toHaveBeenCalledWith('src:qobuz::123', { fresh: true });
    expect(out.mime).toBe('audio/flac');
    expect(Array.from(new Uint8Array(out.bytes))).toEqual([10, 20, 30, 40]);
  });
});
