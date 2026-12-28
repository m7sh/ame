import type { StreamStats } from '@/playback/youtube/engine';
import { formatChannels, formatSampleRate } from '@/shell/audioPipeline';
import { qualityOf } from '@/shell/quality';

/**
 * The optional audio line shown on BitChord's Discord activity card
 * (DiscordAudioQuality.kt, on the phone).
 *
 * Only premium formats earn a line: Lossless, Hi-Res Lossless and Dolby
 * Atmos. The values are what the decoder reported, never the quality a source
 * merely advertised, so a lossy fallback cannot go on calling itself Lossless
 * on Discord. Everything is read through [qualityOf], the same tier the player
 * badge and the audio pipeline sheet draw, so the three can never disagree.
 */
export function discordAudioQualityLine(
  stream: Pick<StreamStats, 'codec' | 'bitDepth' | 'sampleRateHz' | 'bitrateKbps' | 'channels'> | null | undefined,
): string | null {
  if (!stream) return null;
  const label = whenQuality(qualityOf(stream, false));
  if (!label) return null;

  const parts: string[] = [label];
  const codec = stream.codec?.trim();
  if (codec) parts.push(codec);
  if ((stream.bitrateKbps ?? 0) > 0) parts.push(`${stream.bitrateKbps} kbps`);
  if ((stream.bitDepth ?? 0) > 0) parts.push(`${stream.bitDepth}-bit`);
  if ((stream.sampleRateHz ?? 0) > 0) parts.push(formatSampleRate(stream.sampleRateHz));
  if ((stream.channels ?? 0) > 0) parts.push(formatChannels(stream.channels));

  return parts.join(' · ').slice(0, DISCORD_TEXT_LIMIT).trimEnd();
}

/** The tier's name as the card shows it, or null for anything not premium. */
function whenQuality(tier: ReturnType<typeof qualityOf>): string | null {
  switch (tier) {
    case 'dolby':
      return '◗◖ Dolby Atmos';
    case 'hi-res':
      return 'Hi-Res Lossless';
    case 'lossless':
      return 'Lossless';
    default:
      return null;
  }
}

/** Discord caps each activity text field at 128 characters. */
const DISCORD_TEXT_LIMIT = 128;
