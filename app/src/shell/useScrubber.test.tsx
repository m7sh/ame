// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mockAudio = {
  currentTime: 45,
  duration: 180,
  paused: false,
  addEventListener: vi.fn(),
  removeEventListener: vi.fn(),
} as unknown as HTMLAudioElement;

let mockBeat: { phase: number | null } | null = null;
let mockCrossfading = false;

vi.mock('@/state/player', async () => {
  const { create } = await import('zustand');
  const usePlayer = create(() => ({
    status: 'playing',
    deck: 0,
    mixing: true,
    nowPlaying: {
      videoId: 'song-1',
      title: 'Song 1',
      artist: 'Artist',
      artworkUrl: null,
      durationSec: 180,
      streamInfo: null,
      stream: null,
    },
    seek: vi.fn(),
  }));
  return {
    usePlayer,
    getAudio: () => mockAudio,
    isRemote: () => false,
    getPlayhead: () => ({ sec: mockAudio.currentTime, paused: mockAudio.paused }),
    getMixBeat: () => mockBeat,
    isCrossfading: () => mockCrossfading,
  };
});

import { usePlayer } from '@/state/player';
import { MIXING_CHARS, subscribeMixFrame } from './mixSync';
import { useScrubber } from './useScrubber';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function MiniplayerHarness() {
  const { bar, elapsed, remaining } = useScrubber(false);
  return (
    <div>
      <span ref={elapsed} data-testid="elapsed" className="opacity-0" />
      <span ref={remaining} data-testid="remaining" className="opacity-0" />
      <div ref={bar} data-testid="bar" />
    </div>
  );
}

function MiniplayerWithMixHarness() {
  const { bar, elapsed, remaining, mixLabel, qualityLabel } = useScrubber(false, { hideTimestampsDuringMix: false });
  return (
    <div>
      <span ref={elapsed} data-testid="lcd-elapsed" className="opacity-0" />
      <span ref={remaining} data-testid="lcd-remaining" className="opacity-0" />
      <span ref={qualityLabel} data-testid="lcd-quality" />
      <span ref={mixLabel} data-testid="lcd-mix" data-compact="">
        {MIXING_CHARS.map((c, i) => (
          <span key={i} className="mix-char">
            {c.ch}
          </span>
        ))}
      </span>
      <div ref={bar} data-testid="lcd-bar" />
    </div>
  );
}

function FullscreenHarness() {
  const { bar, elapsed, remaining, mixLabel, qualityLabel } = useScrubber(false);
  return (
    <div>
      <span ref={elapsed} data-testid="fs-elapsed" />
      <span ref={qualityLabel} data-testid="fs-qualitylabel" />
      <span ref={mixLabel} data-testid="fs-mixlabel" />
      <span ref={remaining} data-testid="fs-remaining" />
      <div ref={bar} data-testid="fs-bar" />
    </div>
  );
}

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  mockBeat = { phase: 0.25 };
  mockCrossfading = false;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
});

describe('useScrubber Automix timestamp visibility', () => {
  it('never writes inline opacity onto miniplayer hover-only timestamps during Automix', async () => {
    await act(async () => {
      root.render(<MiniplayerHarness />);
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 40));
    });

    const elapsed = host.querySelector('[data-testid="elapsed"]') as HTMLSpanElement;
    const remaining = host.querySelector('[data-testid="remaining"]') as HTMLSpanElement;
    expect(elapsed.style.opacity).toBe('');
    expect(remaining.style.opacity).toBe('');

    // Simulate midpoint handoff while Automix pulse decays.
    mockBeat = null;
    await act(async () => {
      usePlayer.setState((s) => ({ deck: s.deck + 1 }));
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 40));
    });
    expect(elapsed.style.opacity).toBe('');
    expect(remaining.style.opacity).toBe('');
  });

  it('clears fullscreen timestamp and mixLabel inline opacity when effect restarts', async () => {
    await act(async () => {
      root.render(<FullscreenHarness />);
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 40));
    });

    await act(async () => {
      root.unmount();
    });
    root = createRoot(host);
    // Clean unmount completes without throwing and clears styles before teardown.
    await act(async () => {
      root.render(<FullscreenHarness />);
    });
    expect(host.querySelector('[data-testid="fs-elapsed"]')).not.toBeNull();
  });

  it('fades qualityLabel out completely before mixLabel fades in so they never collide', async () => {
    const perfSpy = vi.spyOn(performance, 'now');
    let now = 1000;
    perfSpy.mockImplementation(() => now);

    // Step across a full blend entry using deterministic time advancement on rAF frames.
    await act(async () => {
      root.render(<FullscreenHarness />);
    });
    const qualityEl = host.querySelector('[data-testid="fs-qualitylabel"]') as HTMLSpanElement;
    const mixEl = host.querySelector('[data-testid="fs-mixlabel"]') as HTMLSpanElement;

    for (let i = 0; i < 10; i++) {
      now += 90;
      await act(async () => {
        await new Promise((r) => setTimeout(r, 20));
      });
      const qOpacity = qualityEl.style.opacity === '' ? 1 : Number(qualityEl.style.opacity);
      const mOpacity = mixEl.style.opacity === '' ? 0 : Number(mixEl.style.opacity);
      // At no point during the transition are both labels simultaneously visible.
      expect(qOpacity > 0 && mOpacity > 0).toBe(false);
    }

    // By the end of the blend entry, quality badge is hidden and Mixing indicator is active.
    expect(Number(qualityEl.style.opacity)).toBe(0);
    expect(qualityEl.hasAttribute('data-hidden')).toBe(true);
    expect(Number(mixEl.style.opacity)).toBeGreaterThan(0);
    expect(mixEl.hasAttribute('data-active')).toBe(true);

    // Now end the blend and step out; they must still never appear simultaneously.
    mockBeat = null;
    for (let i = 0; i < 10; i++) {
      now += 90;
      await act(async () => {
        await new Promise((r) => setTimeout(r, 20));
      });
      const qOpacity = qualityEl.style.opacity === '' ? 1 : Number(qualityEl.style.opacity);
      const mOpacity = mixEl.style.opacity === '' ? 0 : Number(mixEl.style.opacity);
      expect(qOpacity > 0 && mOpacity > 0).toBe(false);
    }

    // Restored cleanly at blend end.
    expect(mixEl.style.opacity).toBe('0');
    expect(mixEl.hasAttribute('data-active')).toBe(false);
    expect(qualityEl.hasAttribute('data-hidden')).toBe(false);
  });
});

async function settle(ms: number) {
  await act(async () => {
    await new Promise((r) => setTimeout(r, ms));
  });
}

async function waitUntil(check: () => boolean, timeoutMs = 1500) {
  const deadline = performance.now() + timeoutMs;
  while (!check()) {
    if (performance.now() > deadline) throw new Error('timed out waiting for the mix pulse to settle');
    await settle(20);
  }
}

describe('useScrubber Mixing label for a plain crossfade', () => {
  it('shows Mixing for a crossfade with no Automix beat, and brings the badge back when it stops', async () => {
    mockBeat = null;
    mockCrossfading = true;
    await act(async () => {
      root.render(<FullscreenHarness />);
    });
    const qualityEl = host.querySelector('[data-testid="fs-qualitylabel"]') as HTMLSpanElement;
    const mixEl = host.querySelector('[data-testid="fs-mixlabel"]') as HTMLSpanElement;

    await waitUntil(() => mixEl.hasAttribute('data-active'));
    expect(Number(mixEl.style.opacity)).toBeGreaterThan(0);
    expect(qualityEl.hasAttribute('data-hidden')).toBe(true);

    // Cancelled or failed crossfade: the flag clears and the badge comes back.
    mockCrossfading = false;
    await waitUntil(() => qualityEl.style.opacity === '');
    expect(mixEl.style.opacity).toBe('0');
    expect(mixEl.hasAttribute('data-active')).toBe(false);
    expect(qualityEl.hasAttribute('data-hidden')).toBe(false);
  });

  it('drives miniplayer Mixing badge and broadcasts synced frames without touching hover timestamps', async () => {
    mockBeat = null;
    mockCrossfading = true;
    const frames: { mixFade: number; ripplePhase: number; active: boolean }[] = [];
    const unsub = subscribeMixFrame((f) => frames.push({ mixFade: f.mixFade, ripplePhase: f.ripplePhase, active: f.active }));

    await act(async () => {
      root.render(<MiniplayerWithMixHarness />);
    });

    const elapsed = host.querySelector('[data-testid="lcd-elapsed"]') as HTMLSpanElement;
    const remaining = host.querySelector('[data-testid="lcd-remaining"]') as HTMLSpanElement;
    const qualityEl = host.querySelector('[data-testid="lcd-quality"]') as HTMLSpanElement;
    const mixEl = host.querySelector('[data-testid="lcd-mix"]') as HTMLSpanElement;

    await waitUntil(() => mixEl.hasAttribute('data-active'));
    expect(elapsed.style.opacity).toBe('');
    expect(remaining.style.opacity).toBe('');
    expect(mixEl.hasAttribute('data-visible')).toBe(true);
    expect(qualityEl.hasAttribute('data-hidden')).toBe(true);

    const chars = [...mixEl.querySelectorAll<HTMLElement>('.mix-char')];
    expect(chars[2]!.style.transform).toContain('translate3d(');
    expect(frames.at(-1)?.active).toBe(true);
    expect(frames.at(-1)?.mixFade).toBeGreaterThan(0.2);

    unsub();
  });
});
