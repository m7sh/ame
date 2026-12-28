// @vitest-environment happy-dom
import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { StreamStats } from '@/playback/youtube/engine';

const mockState = vi.hoisted(() => ({ upgrading: [] as string[], bitPerfectAudio: false }));

vi.mock('@/state/player', async () => {
  const { create } = await import('zustand');
  const usePlayer = create(() => ({ nowPlaying: null, exclusiveState: null }));
  return { usePlayer };
});

vi.mock('@/addons/upgrade', () => ({
  useUpgrades: (selector: (state: { upgrading: string[] }) => unknown) => selector({ upgrading: mockState.upgrading }),
}));

vi.mock('@/desktop', () => ({
  getCachedExclusiveCapabilities: () => ({ backendLabel: 'Test DAC', outputBitDepth: 24, outputSampleRateHz: 48_000 }),
  useDesktopSettings: () => ({ data: { bitPerfectAudio: mockState.bitPerfectAudio } }),
  useExclusiveCapabilities: () => ({ data: { supported: true } }),
}));

vi.mock('@/state/ui', () => ({
  useUi: { getState: () => ({ setAudioPipelineOpen: () => {} }) },
}));

import { usePlayer } from '@/state/player';
import { QualityBadge } from './QualityBadge';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const stream = (
  codec: string,
  extra: Partial<Pick<StreamStats, 'bitDepth' | 'sampleRateHz' | 'bitrateKbps'>> = {},
): StreamStats => ({
  codec,
  itag: null,
  bitrateKbps: extra.bitrateKbps ?? null,
  sampleRateHz: extra.sampleRateHz ?? null,
  channels: 2,
  bitDepth: extra.bitDepth,
} as StreamStats);

function setStream(value: StreamStats | null, exclusiveActive = false) {
  act(() => {
    usePlayer.setState({
      nowPlaying: value ? { videoId: 'vid-1', stream: value } : null,
      exclusiveState: exclusiveActive ? { active: true } : null,
    } as never);
  });
}

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  mockState.upgrading = [];
  mockState.bitPerfectAudio = false;
  setStream(null);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function renderBadge(compact = false) {
  act(() => {
    root.render(createElement(QualityBadge, { compact }));
  });
}

describe('QualityBadge filtering', () => {
  it('shows the three allowed measured tiers', () => {
    setStream(stream('FLAC', { bitDepth: 16, sampleRateHz: 44_100 }));
    renderBadge();
    expect(host.textContent).toBe('Lossless');
    expect(host.textContent).not.toContain('FLAC');

    setStream(stream('FLAC', { bitDepth: 24, sampleRateHz: 96_000 }));
    renderBadge();
    expect(host.textContent).toBe('Hi-Res Lossless');

    setStream(stream('eac3-joc', { bitrateKbps: 768 }));
    renderBadge();
    expect(host.textContent).toBe('Dolby Atmos');
  });

  it('never renders codec or lossy badges', () => {
    const hidden = [
      stream('AAC', { bitrateKbps: 128 }),
      stream('AAC', { bitrateKbps: 320 }),
      stream('MP3', { bitrateKbps: 320 }),
      stream('Opus', { bitrateKbps: 160 }),
      stream('Vorbis', { bitrateKbps: 320 }),
      stream('E-AC-3', { bitrateKbps: 768 }),
      stream('AC-4', { bitrateKbps: 768 }),
      null,
    ];
    for (const value of hidden) {
      setStream(value);
      renderBadge();
      expect(host.querySelector('button')).toBeNull();
      expect(host.textContent).toBe('');
    }
  });

  it('draws the upgrading wave, not a tier, while a quality look runs over a lossy stream', () => {
    setStream(stream('Opus', { bitrateKbps: 160 }));
    mockState.upgrading = ['vid-1'];
    renderBadge();
    expect(host.textContent).toContain('Upgrading quality');
    expect(host.querySelectorAll('.animate-lossless-wave').length).toBeGreaterThan(0);
  });

  it('never claims Bit-Perfect while upgrading a lossy stream', () => {
    mockState.bitPerfectAudio = true;
    mockState.upgrading = ['vid-1'];
    setStream(stream('Opus', { bitrateKbps: 160 }));
    renderBadge();
    expect(host.textContent).not.toContain('Bit-Perfect');
    expect(host.textContent).toContain('Upgrading quality');
  });

  it('keeps the same filter in the compact miniplayer badge', () => {
    setStream(stream('FLAC', { bitDepth: 24, sampleRateHz: 96_000 }));
    renderBadge(true);
    expect(host.querySelector('button')).not.toBeNull();

    setStream(stream('MP3', { bitrateKbps: 320 }));
    renderBadge(true);
    expect(host.querySelector('button')).toBeNull();
  });

  it('still shows the PC Bit-Perfect state on its own', () => {
    // Bit-Perfect is an output-mode state, not a stream-quality label.
    setStream(stream('FLAC', { bitDepth: 16, sampleRateHz: 44_100 }), true);
    renderBadge();
    expect(host.textContent).toBe('Bit-Perfect');
  });
});
