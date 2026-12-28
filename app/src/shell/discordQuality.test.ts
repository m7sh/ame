import { describe, expect, it } from 'vitest';
import type { StreamStats } from '@/playback/youtube/engine';
import { discordAudioQualityLine } from './discordQuality';

type Figures = Pick<StreamStats, 'codec' | 'bitDepth' | 'sampleRateHz' | 'bitrateKbps' | 'channels'>;

/** The decoder's figures, as StreamStats carries them. */
const stats = (over: Partial<Figures> = {}): Figures => ({
  codec: 'FLAC',
  bitrateKbps: 1411,
  sampleRateHz: 44_100,
  channels: 2,
  bitDepth: 16,
  ...over,
});

describe('discord audio quality line', () => {
  it('names a CD-quality lossless stream Lossless, with its figures', () => {
    expect(discordAudioQualityLine(stats())).toBe(
      'Lossless · FLAC · 1411 kbps · 16-bit · 44.1 kHz · Stereo',
    );
    expect(discordAudioQualityLine(stats({ codec: 'PCM', bitDepth: null }))).toBe(
      'Lossless · PCM · 1411 kbps · 44.1 kHz · Stereo',
    );
    expect(discordAudioQualityLine(stats({ codec: null, bitDepth: 24, sampleRateHz: 96_000 }))).toBe(
      'Hi-Res Lossless · 1411 kbps · 24-bit · 96.0 kHz · Stereo',
    );
  });

  it('gives a lossy codec no line, even when its source reports a bit depth', () => {
    expect(discordAudioQualityLine(stats({ codec: 'aac', bitrateKbps: 320, bitDepth: 16 }))).toBeNull();
    expect(discordAudioQualityLine(stats({ codec: 'mp3', bitrateKbps: 320, bitDepth: 24, sampleRateHz: 96_000 }))).toBeNull();
  });

  it('calls anything past CD quality Hi-Res Lossless', () => {
    expect(discordAudioQualityLine(stats({ bitDepth: 24, sampleRateHz: 96_000 }))).toMatch(
      /^Hi-Res Lossless · FLAC/,
    );
    // Either dimension is enough, as on the phone.
    expect(discordAudioQualityLine(stats({ sampleRateHz: 96_000 }))).toMatch(/^Hi-Res Lossless/);
    expect(discordAudioQualityLine(stats({ bitDepth: 24 }))).toMatch(/^Hi-Res Lossless/);
  });

  it('names Dolby Atmos first, and never calls it lossless', () => {
    const line = discordAudioQualityLine(stats({ codec: 'ec3-joc' }));
    expect(line).toMatch(/^◗◖ Dolby Atmos/);
    expect(line).not.toContain('Lossless');
  });

  it('says nothing for an ordinary lossy stream', () => {
    expect(
      discordAudioQualityLine(stats({ codec: 'Opus', bitrateKbps: 160, bitDepth: null, sampleRateHz: 48_000 })),
    ).toBeNull();
    // High-bitrate lossy is still lossy.
    expect(discordAudioQualityLine(stats({ codec: 'AAC', bitrateKbps: 320, bitDepth: null }))).toBeNull();
  });

  it('says nothing before the decoder has reported anything', () => {
    expect(discordAudioQualityLine(null)).toBeNull();
    expect(discordAudioQualityLine(undefined)).toBeNull();
    expect(discordAudioQualityLine(stats({ codec: null, bitDepth: null }))).toBeNull();
  });

  it('keeps even a fully specified line inside Discord’s field limit', () => {
    const line = discordAudioQualityLine(
      stats({ bitDepth: 32, sampleRateHz: 768_000, channels: 8, bitrateKbps: 99_999 }),
    )!;
    expect(line.length).toBeLessThanOrEqual(128);
  });
});
