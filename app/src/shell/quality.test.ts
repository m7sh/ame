import { describe, expect, it } from 'vitest';
import { qualityLabel, qualityOf } from './quality';

const stream = (codec: string, extra: Partial<{ bitDepth: number; sampleRateHz: number; bitrateKbps: number }> = {}) => ({
  codec,
  itag: null,
  bitrateKbps: extra.bitrateKbps ?? null,
  sampleRateHz: extra.sampleRateHz ?? null,
  channels: 2,
  bitDepth: extra.bitDepth,
  mode: 'addon' as const,
  client: 'Unified',
});

describe('qualityOf (the phone badge)', () => {
  it('names CD-quality FLAC Lossless and past it Hi-Res Lossless', () => {
    expect(qualityOf(stream('FLAC', { bitDepth: 16, sampleRateHz: 44_100 }), false)).toBe('lossless');
    expect(qualityOf(stream('FLAC', { bitDepth: 24, sampleRateHz: 48_000 }), false)).toBe('hi-res');
    expect(qualityOf(stream('FLAC', { bitDepth: 16, sampleRateHz: 96_000 }), false)).toBe('hi-res');
  });
  it('calls 256 kbps+ lossy High quality, and says nothing for YouTube Opus', () => {
    expect(qualityOf(stream('MP3', { bitrateKbps: 320 }), false)).toBe('high');
    expect(qualityOf(stream('Opus', { bitrateKbps: 175 }), false)).toBe(null);
  });
  it('shows Upgrading quality over a lossy stream while a look runs, never over lossless', () => {
    expect(qualityOf(stream('Opus', { bitrateKbps: 175 }), true)).toBe('upgrading');
    expect(qualityOf(stream('FLAC', { bitDepth: 16 }), true)).toBe('lossless');
  });
  it('detects Dolby Atmos codecs directly', () => {
    expect(qualityOf(stream('eac3-joc', { bitrateKbps: 768 }), false)).toBe('dolby');
    expect(qualityOf(stream('Dolby Atmos'), false)).toBe('dolby');
  });
});

describe('qualityLabel (only the three phone badge tiers)', () => {
  it('shows Lossless, Hi-Res Lossless and Dolby Atmos', () => {
    expect(qualityLabel('lossless')).toBe('Lossless');
    expect(qualityLabel('hi-res')).toBe('Hi-Res Lossless');
    expect(qualityLabel('dolby')).toBe('Dolby Atmos');
  });

  it('shows nothing for lossy tiers, an in-flight upgrade or no tier', () => {
    expect(qualityLabel('high')).toBeNull();
    expect(qualityLabel('upgrading')).toBeNull();
    expect(qualityLabel(null)).toBeNull();
  });

  it('never derives a badge from a codec name', () => {
    // qualityOf reads the decoder's codec/bitrate, but only the three tiers above
    // reach the badge; every lossy or compile-time codec label is filtered out.
    for (const codec of ['AAC', 'MP3', 'Opus', 'Vorbis', 'E-AC-3', 'AC-4', 'HE-AAC']) {
      expect(qualityLabel(qualityOf(stream(codec, { bitrateKbps: 320 }), false))).toBeNull();
      expect(qualityLabel(qualityOf(stream(codec, { bitrateKbps: 320 }), true))).toBeNull();
    }
    for (const codec of ['FLAC', 'ALAC', 'WAV', 'AIFF', 'APE', 'WV', 'DSF', 'DFF']) {
      expect(qualityLabel(qualityOf(stream(codec, { bitDepth: 16, sampleRateHz: 44_100 }), false))).toBe('Lossless');
    }
    expect(qualityLabel(qualityOf(stream('FLAC', { bitDepth: 24, sampleRateHz: 96_000 }), false))).toBe('Hi-Res Lossless');
    expect(qualityLabel(qualityOf(stream('WAV', { bitDepth: 24, sampleRateHz: 96_000 }), false))).toBe('Hi-Res Lossless');
    for (const codec of ['eac3-joc', 'ec3-joc', 'dolby-atmos']) {
      expect(qualityLabel(qualityOf(stream(codec), false))).toBe('Dolby Atmos');
    }
  });
});
