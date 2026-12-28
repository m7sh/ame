import { Constants, Utils, YT } from 'youtubei.js/web';
import { SabrStream } from 'googlevideo/sabr-stream';
import { buildSabrFormat, EnabledTrackTypes } from 'googlevideo/utils';
import { proxied } from '@/addons/media';
import { addonStreamFor, isAddonKey, streamForKey } from '@/addons/resolve';
import { ytAuthSnapshot } from '@/extension/useYtAuth';
import { fetchManifestAudio } from '@/playback/manifestFile';
import { trackLog } from '@/playback/trackLog';
import { botguard } from '@/playback/youtube/botguard';
import { getInnertube, getSignedInnertube } from '@/playback/youtube/innertube';
import { excludeClient, playerRequest, resolvePlayer, UnplayableError, usesWebPo, type PlayerClientName, type ResolvedPlayer } from '@/playback/youtube/resolver';

/**
 * A picture wider than this is a music video; a square one is YouTube's art
 * track for a song (the player's own rule, YouTubeEngine.MIN_VIDEO_ASPECT).
 */
const MIN_VIDEO_ASPECT = 1.2;

/** The track's audio, and whether YouTube serves it as a music video rather than a song. */
export interface TrackAudio {
  bytes: ArrayBuffer;
  musicVideo: boolean;
  /** "audio/webm; codecs=\"opus\"", for naming a saved copy. */
  mime: string;
}

export interface FetchAudioOptions {
  /** Stops reading past this many bytes (analysis needs 40 MB at most; a download wants it all). */
  maxBytes?: number;
  /** Bytes read so far, and the file's size when YouTube states it. */
  onProgress?: (read: number, total: number) => void;
  /** Ask as the signed-in user first, for YouTube Premium's ~256 kbps Opus (downloads; analysis doesn't need it). */
  premium?: boolean;
  /** Prefer AAC in MP4 (`.m4a`) over WebM/Opus (used by audio downloads). */
  preferM4a?: boolean;
  /** Target upper bitrate ceiling in bps (used by Standard quality downloads). */
  maxBitrate?: number;
  /** Read from a locally downloaded copy when available (used by Automix analysis; disabled by downloads). */
  allowLocal?: boolean;
}

/** googlevideo serves a direct URL in ranges; Android (vivi/InnerTubeX) asks for 512 KiB–1 MiB at a time. */
const CHUNK_BYTES = 1024 * 1024;
const MAX_BYTES = 40 * 1024 * 1024;
const ADDON_MAX_BYTES = 160 * 1024 * 1024;
const MAX_REFUSALS = 2;

function totalFromContentRange(header: string | null): number {
  if (!header) return 0;
  const match = /\/(\d+)$/.exec(header.trim());
  return match ? Number(match[1]) || 0 : 0;
}

function concatParts(parts: Uint8Array[], totalBytes: number): ArrayBuffer {
  const out = new Uint8Array(totalBytes);
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.byteLength;
  }
  return out.buffer;
}

function isMusicVideo(info: ResolvedPlayer['info']): boolean {
  const pictures = (info.streaming_data?.adaptive_formats ?? []).filter((f) => f.has_video && f.width && f.height);
  const widest = pictures.sort((a, b) => b.width! * b.height! - a.width! * a.height!)[0];
  return !!widest && widest.width! / widest.height! >= MIN_VIDEO_ASPECT;
}

function chooseFormatByBitrate<T>(items: T[], getBitrate: (item: T) => number, maxBitrate?: number): T | undefined {
  if (!items.length) return undefined;
  const descending = [...items].sort((a, b) => getBitrate(b) - getBitrate(a));
  if (!maxBitrate || !Number.isFinite(maxBitrate)) return descending[0];
  const capped = descending.filter((item) => getBitrate(item) <= maxBitrate);
  return capped[0] ?? descending[descending.length - 1];
}

function pickDirectFormat(
  info: ResolvedPlayer['info'],
  itag: number | undefined,
  preferM4a: boolean,
  maxBitrate?: number,
) {
  const audio = (info.streaming_data?.adaptive_formats ?? []).filter(
    (f) => f.has_audio && !f.has_video && (f.url || f.signature_cipher || f.cipher) && !f.is_drc,
  );
  const pick = (mime: string) =>
    chooseFormatByBitrate(
      audio.filter((f) => f.mime_type.startsWith(mime)),
      (f) => f.bitrate,
      maxBitrate,
    );
  return (
    (itag !== undefined ? audio.find((f) => f.itag === itag) : undefined) ??
    (preferM4a ? pick('audio/mp4') ?? pick('audio/webm') : pick('audio/webm') ?? pick('audio/mp4'))
  );
}

type DirectSource = {
  kind: 'direct';
  client: PlayerClientName;
  signed: boolean;
  url: URL;
  total: number;
  itag: number;
  musicVideo: boolean;
  mime: string;
};

/**
 * Resolves a direct downloadable audio URL (skipping clients like YTMUSIC/WEB
 * that answer with SABR-only so VISIONOS can be tried), and keeps all SABR
 * player responses as fallbacks when no client gives direct URLs or direct fetches fail.
 */
async function resolveDirectOrSabr(
  videoId: string,
  itag?: number,
  premium = false,
  preferM4a = false,
  maxBitrate?: number,
  skipUnsigned: ReadonlySet<PlayerClientName> = new Set(),
  skipSigned: ReadonlySet<PlayerClientName> = new Set(),
): Promise<DirectSource | { kind: 'sabr'; fallbacks: ResolvedPlayer[] }> {
  const sabrFallbacks: ResolvedPlayer[] = [];
  const attempts: { signed: boolean; skip: Set<PlayerClientName> }[] =
    premium && ytAuthSnapshot().signedIn
      ? [
          { signed: true, skip: new Set(skipSigned) },
          { signed: false, skip: new Set(skipUnsigned) },
        ]
      : [
          { signed: false, skip: new Set(skipUnsigned) },
          ...(ytAuthSnapshot().signedIn ? [{ signed: true, skip: new Set(skipSigned) }] : []),
        ];

  let lastError: unknown = null;
  for (const attempt of attempts) {
    for (let walk = 0; walk < 4; walk++) {
      let resolved: ResolvedPlayer;
      try {
        const yt = attempt.signed ? await getSignedInnertube() : await getInnertube();
        resolved = await resolvePlayer(yt, videoId, attempt.skip, attempt.signed);
      } catch (error) {
        lastError = error;
        if (error instanceof UnplayableError && error.ageGated && !attempt.signed) break;
        break;
      }

      const format = pickDirectFormat(resolved.info, itag, preferM4a, maxBitrate);
      if (format && resolved.yt.session.player) {
        try {
          const url = new URL(await format.decipher(resolved.yt.session.player));
          if (usesWebPo(resolved.client)) {
            const pot =
              (await botguard.mint(videoId).catch(() => undefined)) ??
              (await botguard.coldStartToken(videoId).catch(() => undefined));
            if (pot) url.searchParams.set('pot', pot);
          }
          return {
            kind: 'direct',
            client: resolved.client,
            signed: resolved.signed,
            url,
            total: Number(format.content_length) || 0,
            itag: format.itag,
            musicVideo: isMusicVideo(resolved.info),
            mime: format.mime_type,
          };
        } catch (error) {
          lastError = error;
        }
      }

      if (resolved.info.streaming_data?.server_abr_streaming_url) {
        sabrFallbacks.push(resolved);
      }
      if (itag !== undefined) break;
      attempt.skip.add(resolved.client);
    }
  }

  if (sabrFallbacks.length) {
    // Prefer WebPO-attested web clients (YTMUSIC/WEB/MWEB) ahead of unattested VISIONOS SABR.
    sabrFallbacks.sort((a, b) => Number(usesWebPo(b.client)) - Number(usesWebPo(a.client)));
    return { kind: 'sabr', fallbacks: sabrFallbacks };
  }
  throw lastError instanceof Error ? lastError : new Error('no downloadable YouTube audio found');
}

async function fetchSabrAudio(
  resolved: ResolvedPlayer,
  signal: AbortSignal | undefined,
  maxBytes: number,
  onProgress: ((read: number, total: number) => void) | undefined,
  preferM4a: boolean,
  maxBitrate?: number,
): Promise<TrackAudio> {
  const { videoId, info, yt, client } = resolved;
  const streaming = info.streaming_data!;
  const sessionClient = yt.session.context.client;
  const poToken = usesWebPo(client)
    ? ((await botguard.mint(videoId).catch(() => undefined)) ?? (await botguard.coldStartToken(videoId).catch(() => undefined)))
    : undefined;
  const sabrFormats = streaming.adaptive_formats
    .filter((f) => !f.is_drc)
    .map(buildSabrFormat);
  const durationMs = Number(info.basic_info.duration ?? 0) * 1000;

  const sabr = new SabrStream({
    formats: sabrFormats,
    serverAbrStreamingUrl: await yt.session.player!.decipher(streaming.server_abr_streaming_url!),
    videoPlaybackUstreamerConfig:
      info.player_config?.media_common_config.media_ustreamer_request_config?.video_playback_ustreamer_config,
    poToken,
    durationMs,
    clientInfo: {
      osName: sessionClient.osName,
      osVersion: sessionClient.osVersion,
      clientName: parseInt(Constants.CLIENT_NAME_IDS[sessionClient.clientName as keyof typeof Constants.CLIENT_NAME_IDS]),
      clientVersion: sessionClient.clientVersion,
    },
    fetch: (input, init) => {
      const merged =
        signal && init?.signal && typeof AbortSignal.any === 'function'
          ? AbortSignal.any([init.signal, signal])
          : (signal ?? init?.signal);
      return fetch(input, { ...init, ...(merged ? { signal: merged } : {}) });
    },
  });

  sabr.on('reloadPlayerResponse', (reloadContext) => {
    void (async () => {
      const response = await playerRequest(yt, videoId, client, reloadContext);
      const reloaded = new YT.VideoInfo([response], yt.actions, Utils.generateRandomString(16));
      const nextUrl = await yt.session.player?.decipher(reloaded.streaming_data?.server_abr_streaming_url);
      if (nextUrl) sabr.setStreamingURL(nextUrl);
      const nextCfg = (reloaded.player_config ?? info.player_config)?.media_common_config.media_ustreamer_request_config
        ?.video_playback_ustreamer_config;
      if (nextCfg) sabr.setUstreamerConfig(nextCfg);
    })().catch((err: unknown) => trackLog.d(`SABR reload failed (${client}): ${String(err)}`, videoId));
  });

  const onAbort = () => sabr.abort();
  signal?.addEventListener('abort', onAbort, { once: true });

  try {
    const { audioStream, selectedFormats } = await sabr.start({
      audioFormat: (formats) => {
        const mime = preferM4a ? 'audio/mp4' : 'audio/webm';
        return (
          chooseFormatByBitrate(
            formats.filter((f) => f.mimeType?.includes(mime)),
            (f) => f.bitrate ?? 0,
            maxBitrate,
          ) ?? formats[0]
        );
      },
      preferOpus: !preferM4a,
      preferMP4: preferM4a,
      enabledTrackTypes: EnabledTrackTypes.AUDIO_ONLY,
    });

    const expectedTotal = Number(selectedFormats.audioFormat.contentLength ?? 0) || 0;
    const reader = audioStream.getReader();
    const parts: Uint8Array[] = [];
    let read = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (value?.byteLength) {
        parts.push(value);
        read += value.byteLength;
        onProgress?.(read, expectedTotal);
        if (read > maxBytes) {
          sabr.abort();
          break;
        }
      }
    }
    if (read === 0) throw new Error(`SABR stream returned empty audio (${client})`);
    return {
      bytes: concatParts(parts, read),
      musicVideo: isMusicVideo(info),
      mime: selectedFormats.audioFormat.mimeType ?? (preferM4a ? 'audio/mp4' : 'audio/webm'),
    };
  } finally {
    signal?.removeEventListener('abort', onAbort);
  }
}

async function fetchSabrWithFallbacks(
  fallbacks: ResolvedPlayer[],
  signal: AbortSignal | undefined,
  maxBytes: number,
  onProgress: ((read: number, total: number) => void) | undefined,
  preferM4a: boolean,
  maxBitrate?: number,
): Promise<TrackAudio> {
  let lastError: unknown = new Error('no SABR audio source available');
  for (const candidate of fallbacks) {
    if (signal?.aborted) throw new DOMException('Aborted', 'AbortError');
    try {
      return await fetchSabrAudio(candidate, signal, maxBytes, onProgress, preferM4a, maxBitrate);
    } catch (error) {
      if (signal?.aborted) throw error;
      lastError = error;
      trackLog.d(`SABR fetch failed (${candidate.client}): ${String(error)}`, candidate.videoId);
    }
  }
  throw lastError instanceof Error ? lastError : new Error(String(lastError));
}

/**
 * The whole audio file of [videoId], for analysis and downloads: walks YouTube
 * clients for a direct audio URL first (VISIONOS serves direct ranges without
 * SABR), excludes any failing client, and falls back to `SabrStream` when direct
 * URLs refuse or only SABR is offered.
 */
export async function fetchTrackAudio(
  videoId: string,
  signal?: AbortSignal,
  { maxBytes = MAX_BYTES, onProgress, premium = false, preferM4a = false, maxBitrate, allowLocal = true }: FetchAudioOptions = {},
): Promise<TrackAudio> {
  if (allowLocal) {
    const { resolveLocalDownload } = await import('@/playback/downloadedStore');
    const local = await resolveLocalDownload(videoId).catch(() => null);
    if (local) {
      const res = await fetch(local.url, { signal, credentials: 'omit' });
      if (res.ok) {
        const bytes = await res.arrayBuffer();
        if (bytes.byteLength > 0) {
          onProgress?.(bytes.byteLength, bytes.byteLength);
          return {
            bytes,
            musicVideo: false,
            mime: res.headers.get('content-type') || (local.ext === 'flac' ? 'audio/flac' : 'audio/mp4'),
          };
        }
      }
    }
  }
  const skipUnsigned = new Set<PlayerClientName>();
  const skipSigned = new Set<PlayerClientName>();
  const resolved = await resolveDirectOrSabr(videoId, undefined, premium, preferM4a, maxBitrate, skipUnsigned, skipSigned);
  if (resolved.kind === 'sabr') {
    return fetchSabrWithFallbacks(resolved.fallbacks, signal, maxBytes, onProgress, preferM4a, maxBitrate);
  }

  let source = resolved;
  let parts: Uint8Array[] = [];
  let at = 0;
  let total = source.total;
  let refusals = 0;
  let refreshedSameClient = false;

  for (;;) {
    const { url } = source;
    const end = total ? Math.min(total, at + CHUNK_BYTES) - 1 : at + CHUNK_BYTES - 1;
    url.searchParams.set('range', `${at}-${end}`);
    let response: Response;
    let fetchError: unknown = null;
    try {
      response = await fetch(url, { signal, credentials: 'omit' });
    } catch (error) {
      if (signal?.aborted) throw error;
      fetchError = error;
      response = null as unknown as Response;
    }

    if (!response || !response.ok) {
      const status = response ? response.status : 0;
      const retryable = refusals < MAX_REFUSALS + 1;
      if (retryable && !signal?.aborted) {
        refusals++;
        const canRefreshSame = status === 403 && at > 0 && !refreshedSameClient;
        if (canRefreshSame) {
          refreshedSameClient = true;
        } else {
          excludeClient(videoId, source.client, status ? `audio fetch HTTP ${status}` : String(fetchError), source.signed);
          (source.signed ? skipSigned : skipUnsigned).add(source.client);
          refreshedSameClient = false;
        }
        const retried = await resolveDirectOrSabr(
          videoId,
          canRefreshSame ? source.itag : undefined,
          premium,
          preferM4a,
          maxBitrate,
          skipUnsigned,
          skipSigned,
        );
        if (retried.kind === 'sabr') {
          return fetchSabrWithFallbacks(retried.fallbacks, signal, maxBytes, onProgress, preferM4a, maxBitrate);
        }
        if (retried.client !== source.client || retried.itag !== source.itag || !canRefreshSame) {
          parts = [];
          at = 0;
          total = retried.total;
        } else if (!total) {
          total = retried.total;
        }
        source = retried;
        continue;
      }
      if (fetchError) throw fetchError instanceof Error ? fetchError : new Error(String(fetchError));
      throw new Error(`audio fetch HTTP ${status} at byte ${at}`);
    }
    if (!total) total = totalFromContentRange(response.headers.get('content-range'));
    const part = new Uint8Array(await response.arrayBuffer());
    parts.push(part);
    at += part.byteLength;
    onProgress?.(at, total);
    if (part.byteLength === 0 || (total ? at >= total : part.byteLength < CHUNK_BYTES) || at > maxBytes) break;
  }

  return { bytes: concatParts(parts, at), musicVideo: source.musicVideo, mime: source.mime };
}

/**
 * Fetches audio bytes from an active addon stream (for `src:` tracks or as an
 * Automix fallback when YouTube refuses every client on a track).
 */
export async function fetchAddonTrackAudio(
  videoId: string,
  tags: { title?: string; artist?: string | null },
  signal?: AbortSignal,
  maxBytes = ADDON_MAX_BYTES,
): Promise<TrackAudio> {
  const stream = isAddonKey(videoId)
    ? await streamForKey(videoId, { fresh: true })
    : tags.title?.trim()
      ? await addonStreamFor({ title: tags.title, artist: tags.artist ?? undefined }, signal)
      : null;
  if (!stream) throw new Error('no addon audio found for analysis');

  const fallbackMime = stream.format.codec === 'flac' ? 'audio/flac' : 'audio/mp4';

  if (stream.transport === 'dash' || stream.transport === 'hls') {
    const assembled = await fetchManifestAudio(stream.url, stream.transport, stream.format.codec, () => {}, signal, maxBytes);
    const bytes = assembled.bytes.byteLength > maxBytes ? assembled.bytes.slice(0, maxBytes) : assembled.bytes;
    return {
      bytes: concatParts([bytes], bytes.byteLength),
      musicVideo: false,
      mime: assembled.ext === 'flac' ? 'audio/flac' : fallbackMime,
    };
  }

  const response = await fetch(proxied(stream.url), { signal, credentials: 'omit' });
  if (!response.ok || !response.body) throw new Error(`addon audio HTTP ${response.status}`);
  const reader = response.body.getReader();
  const parts: Uint8Array[] = [];
  let read = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (value?.byteLength) {
      parts.push(value);
      read += value.byteLength;
      if (read > maxBytes) {
        await reader.cancel().catch(() => {});
        break;
      }
    }
  }
  if (read === 0) throw new Error('addon audio stream returned 0 bytes');
  return {
    bytes: concatParts(parts, read),
    musicVideo: false,
    mime: response.headers.get('content-type') || fallbackMime,
  };
}
