import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TrackAnalysis } from '../analysis/types';
import { Timeline } from './timeline';

const mockAnalyzerGet = vi.fn<(videoId: string) => TrackAnalysis | null>();
const mockAnalyzerRequest = vi.fn();

vi.mock('../analysis/analyzer', () => ({
  analyzer: {
    get: (videoId: string) => mockAnalyzerGet(videoId),
    request: (...args: unknown[]) => mockAnalyzerRequest(...args),
    audioBytes: vi.fn(),
  },
}));

import { AutoDJ, type AutomixHost } from './autodj';
import type { Deck } from './deck';
import { scheduleTransition } from './transition-scheduler';

function makeTrackAnalysis(videoId: string, durationSec: number, overrides: Partial<TrackAnalysis> = {}): TrackAnalysis {
  return {
    fileKey: videoId,
    path: `youtube:${videoId}`,
    tags: { title: videoId, artist: 'Artist' },
    durationSec,
    bpm: 120,
    beatIntervalSec: 0.5,
    firstDownbeatSec: 0.5,
    gridConfidence: 0.9,
    camelot: '8A',
    keyName: 'A minor',
    keyConfidence: 0.9,
    energy: 0.8,
    energyCurve: [],
    introEndSec: 8,
    outroStartSec: Math.max(0, durationSec - 16),
    analysisVersion: 1,
    ...overrides,
  } as TrackAnalysis;
}

function makeFakeDeck(options: {
  id?: string;
  durationSec?: number;
  expectedTrackTime?: number | null;
  reportedTrackTime?: number;
  timelineEmpty?: boolean;
}) {
  const timeline = new Timeline();
  if (!options.timelineEmpty) {
    timeline.add({ output: 100, input: options.reportedTrackTime ?? 10, rate: 1, active: true });
  }
  const param = () => ({
    value: 1,
    cancelScheduledValues: vi.fn(),
    setValueAtTime: vi.fn(),
    linearRampToValueAtTime: vi.fn(),
    setTargetAtTime: vi.fn(),
    setValueCurveAtTime: vi.fn(),
    exponentialRampToValueAtTime: vi.fn(),
  });
  return {
    id: options.id ?? 'A',
    ctx: { currentTime: 100 } as AudioContext,
    audio: {} as HTMLAudioElement,
    eq: {
      reset: vi.fn(),
      setGainAt: vi.fn(),
      rampGain: vi.fn(),
    },
    gain: { gain: param() },
    fader: { gain: param() },
    sweep: { highpass: { frequency: param() }, lowpass: { frequency: param() } },
    timeline,
    loaded: null,
    latencySec: 0.12,
    scheduleAhead: 0.17,
    isPlaying: true,
    durationSec: options.durationSec ?? 200,
    expectedTrackTime: options.expectedTrackTime === undefined ? (options.reportedTrackTime ?? 10) : options.expectedTrackTime,
    reportedTrackTime: options.reportedTrackTime ?? 10,
    anchor: vi.fn(),
    lock: vi.fn(),
    release: vi.fn(),
    cancel: vi.fn(),
    resetSweep: vi.fn(),
    playAt: vi.fn(),
    pauseAt: vi.fn(),
    setRate: vi.fn(),
    setVolume: vi.fn(),
    unfollow: vi.fn(),
  } as unknown as Deck;
}

describe('AutoDJ boundary & mix-in safety guards', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers();
    mockAnalyzerGet.mockReturnValue(null);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('waits when an unanalyzed front deck has durationSec 0 instead of immediately mixing to the next song', async () => {
    const front = makeFakeDeck({ id: 'A', durationSec: 0, expectedTrackTime: 0, reportedTrackTime: 0, timelineEmpty: true });
    const back = makeFakeDeck({ id: 'B', durationSec: 200 });
    const loadBack = vi.fn(async () => true);

    const host: AutomixHost = {
      ctx: { currentTime: 100 } as AudioContext,
      front: () => front,
      back: () => back,
      current: () => ({ videoId: 'track-b', title: 'Track B', artist: 'Artist' }),
      next: () => ({ videoId: 'track-c', title: 'Track C', artist: 'Artist' }),
      loadBack,
      handoff: vi.fn(),
      finished: vi.fn(),
      loopDecks: vi.fn(),
      sungSpans: vi.fn(async () => null),
      hold: vi.fn(),
    };

    const dj = new AutoDJ(host);
    dj.start();
    await Promise.resolve();

    expect(loadBack).not.toHaveBeenCalled();
    expect(dj.snapshot.state).toBe('playing');
    dj.stop();
  });

  it('estimates remaining time from pos when front.timeline.ctxTimeAt returns null instead of triggering an instant blend', async () => {
    mockAnalyzerGet.mockImplementation((id) => (id === 'track-b' ? makeTrackAnalysis('track-b', 200) : makeTrackAnalysis('track-c', 200)));

    const front = makeFakeDeck({
      id: 'A',
      durationSec: 200,
      expectedTrackTime: null,
      reportedTrackTime: 20,
      timelineEmpty: true,
    });
    const back = makeFakeDeck({ id: 'B', durationSec: 200 });
    const loadBack = vi.fn(async () => true);

    const host: AutomixHost = {
      ctx: { currentTime: 100 } as AudioContext,
      front: () => front,
      back: () => back,
      current: () => ({ videoId: 'track-b', title: 'Track B', artist: 'Artist' }),
      next: () => ({ videoId: 'track-c', title: 'Track C', artist: 'Artist' }),
      loadBack,
      handoff: vi.fn(),
      finished: vi.fn(),
      loopDecks: vi.fn(),
      sungSpans: vi.fn(async () => null),
      hold: vi.fn(),
    };

    const dj = new AutoDJ(host);
    dj.start();
    await Promise.resolve();

    expect(loadBack).not.toHaveBeenCalled();
    expect(dj.snapshot.state).toBe('playing');
    dj.stop();
  });

  it('ignores truncated cached analysis shorter than live deck duration so mix-out does not fire minutes early', async () => {
    // Simulated truncated cached analysis (50s vs real 220s playback).
    mockAnalyzerGet.mockImplementation((id) => (id === 'track-b' ? makeTrackAnalysis('track-b', 50) : makeTrackAnalysis('track-c', 200)));

    const front = makeFakeDeck({
      id: 'A',
      durationSec: 220,
      reportedTrackTime: 30,
    });
    const back = makeFakeDeck({ id: 'B', durationSec: 200 });
    const loadBack = vi.fn(async () => true);

    const host: AutomixHost = {
      ctx: { currentTime: 100 } as AudioContext,
      front: () => front,
      back: () => back,
      current: () => ({ videoId: 'track-b', title: 'Track B', artist: 'Artist' }),
      next: () => ({ videoId: 'track-c', title: 'Track C', artist: 'Artist' }),
      loadBack,
      handoff: vi.fn(),
      finished: vi.fn(),
      loopDecks: vi.fn(),
      sungSpans: vi.fn(async () => null),
      hold: vi.fn(),
    };

    const dj = new AutoDJ(host);
    dj.start();
    await Promise.resolve();

    expect(loadBack).not.toHaveBeenCalled();
    expect(dj.snapshot.state).toBe('playing');
    dj.stop();
  });

  it('clamps incoming mixInTrackTime away from the end of a short incoming track', () => {
    const from = makeFakeDeck({ id: 'A', durationSec: 200, reportedTrackTime: 170 });
    const to = makeFakeDeck({ id: 'B', durationSec: 36, reportedTrackTime: 0, timelineEmpty: true });
    const plan = scheduleTransition({
      from,
      to,
      fromAnalysis: makeTrackAnalysis('track-a', 200),
      toAnalysis: makeTrackAnalysis('track-b', 36, { introEndSec: 30, outroStartSec: 34 }),
      bars: 8,
    });

    // Must never start near the end of Track B (36s track with 16s blend should stay near the start).
    expect(plan.mixInTrackTime).toBeLessThanOrEqual(8);
    expect(plan.mixInTrackTime).toBeGreaterThanOrEqual(0);
  });
});
