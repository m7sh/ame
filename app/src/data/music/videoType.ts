/**
 * Whether a YouTube Music row is a catalogue track or a music video, from
 * what the row itself states rather than from its artwork's shape.
 *
 * Ported from the phone's InnertubeParser (BitChord #1993): YouTube marks
 * every watch endpoint with a `musicVideoType` (ATV for the song, OMV/UGC for
 * a video upload), but it puts that mark in more than one place. Playlist and
 * search rows carry it on the play button's watch endpoint, promoted search
 * cards on their `onTap` endpoint, and shelf cards on their top-level
 * navigation endpoint. Reading only one of them leaves a square music-video
 * still classified as a song. Artwork is the last resort, not the first.
 *
 * A `PODCAST_EPISODE` mark is not a podcast by itself: YouTube also stamps
 * ordinary music uploads on a non-music audio track page with it. Only a row
 * that says "Episode" or links to a podcast show is an episode; any other row
 * carrying the mark is a video.
 */

export const MUSIC_VIDEO_TYPE_ATV = 'MUSIC_VIDEO_TYPE_ATV';
export const MUSIC_VIDEO_TYPE_OMV = 'MUSIC_VIDEO_TYPE_OMV';
export const MUSIC_VIDEO_TYPE_UGC = 'MUSIC_VIDEO_TYPE_UGC';
export const MUSIC_VIDEO_TYPE_PODCAST_EPISODE = 'MUSIC_VIDEO_TYPE_PODCAST_EPISODE';

/** The parts of a NavigationEndpoint this reads. */
export interface EndpointLike {
  payload?: Record<string, unknown> | null;
}

interface RunLike {
  text?: string;
  endpoint?: EndpointLike | null;
}

interface TextLike {
  runs?: readonly RunLike[] | null;
}

/** The fields a playable row shares across row, card and shelf shapes. */
export interface PlayableNode {
  endpoint?: EndpointLike | null;
  on_tap?: EndpointLike | null;
  overlay?: { content?: { endpoint?: EndpointLike | null } | null } | null;
  thumbnail_overlay?: { content?: { endpoint?: EndpointLike | null } | null } | null;
  flex_columns?: readonly { title?: TextLike | null }[];
  subtitle?: TextLike | null;
  thumbnail?: unknown;
}

/** `musicVideoType` on a watch endpoint, if it states one. */
export function musicVideoTypeOn(endpoint: EndpointLike | null | undefined): string | null {
  const config = (endpoint?.payload as
    | {
        watchEndpointMusicSupportedConfigs?: {
          watchEndpointMusicConfig?: { musicVideoType?: unknown };
        };
      }
    | undefined)?.watchEndpointMusicSupportedConfigs?.watchEndpointMusicConfig;
  return typeof config?.musicVideoType === 'string' ? config.musicVideoType : null;
}

/** Every type a row states, from its navigation endpoint, play button and title links. */
export function statedMusicVideoTypes(node: PlayableNode): string[] {
  const found: string[] = [];
  const add = (endpoint: EndpointLike | null | undefined) => {
    const type = musicVideoTypeOn(endpoint);
    if (type) found.push(type);
  };
  add(node.endpoint);
  add(node.on_tap);
  add(node.overlay?.content?.endpoint);
  add(node.thumbnail_overlay?.content?.endpoint);
  for (const column of node.flex_columns ?? []) {
    for (const run of column.title?.runs ?? []) add(run.endpoint);
  }
  return [...new Set(found)];
}

/** True for a video upload, false for a catalogue track, null when no stated type says. */
export function statedVideo(types: readonly string[]): boolean | null {
  if (types.includes(MUSIC_VIDEO_TYPE_OMV) || types.includes(MUSIC_VIDEO_TYPE_UGC)) return true;
  if (types.includes(MUSIC_VIDEO_TYPE_ATV)) return false;
  return null;
}

export function hasPodcastType(types: readonly string[]): boolean {
  return types.includes(MUSIC_VIDEO_TYPE_PODCAST_EPISODE);
}

/** A row's runs: every flex column's title, plus its subtitle. */
function rowRuns(node: PlayableNode): RunLike[] {
  const runs: RunLike[] = [];
  for (const column of node.flex_columns ?? []) runs.push(...(column.title?.runs ?? []));
  runs.push(...(node.subtitle?.runs ?? []));
  return runs;
}

/**
 * Whether the row is billed as an episode: it says "Episode", or one of its
 * runs links to a podcast show. A row stamped PODCAST_EPISODE without either
 * is a music upload, not an episode.
 */
export function isEpisodeRow(node: PlayableNode): boolean {
  return rowRuns(node).some((run) => {
    if ((run.text ?? '').trim().toLowerCase() === 'episode') return true;
    const pageType = (run.endpoint?.payload as
      | {
          browseEndpointContextSupportedConfigs?: {
            browseEndpointContextMusicConfig?: { pageType?: unknown };
          };
        }
      | undefined)?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType;
    return typeof pageType === 'string' && pageType.includes('PODCAST_SHOW');
  });
}

/** Whether one of the row's runs links to an artist's channel: the byline of an artist's upload. */
export function hasArtistLink(node: PlayableNode): boolean {
  return rowRuns(node).some((run) => {
    const payload = run.endpoint?.payload as
      | {
          browseId?: unknown;
          browseEndpointContextSupportedConfigs?: {
            browseEndpointContextMusicConfig?: { pageType?: unknown };
          };
        }
      | undefined;
    const pageType = payload?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType;
    if (typeof pageType === 'string') return pageType.includes('ARTIST') || pageType.includes('USER_CHANNEL');
    return typeof payload?.browseId === 'string' && payload.browseId.startsWith('UC');
  });
}

/** Whether a row or card has something to play: a stated type, or a watch endpoint with a video. */
export function hasWatchTarget(node: PlayableNode): boolean {
  if (statedMusicVideoTypes(node).length) return true;
  const videoIdOn = (endpoint: EndpointLike | null | undefined) =>
    typeof (endpoint?.payload as { videoId?: unknown } | undefined)?.videoId === 'string';
  return (
    videoIdOn(node.endpoint) ||
    videoIdOn(node.on_tap) ||
    videoIdOn(node.overlay?.content?.endpoint) ||
    videoIdOn(node.thumbnail_overlay?.content?.endpoint)
  );
}

/** The largest thumbnail is wider than tall (a video still) rather than square (cover art). */
export function isWideThumbnail(thumbnail: unknown): boolean {
  const raw = thumbnail as { contents?: { width?: number; height?: number }[] } | { width?: number; height?: number }[] | null | undefined;
  const list = Array.isArray(raw) ? raw : raw?.contents;
  if (!list?.length) return false;
  const largest = [...list].sort((a, b) => (Number(b.width) || 0) - (Number(a.width) || 0))[0];
  const width = Number(largest?.width) || 0;
  const height = Number(largest?.height) || 0;
  return width > 0 && height > 0 && width > height * 1.2;
}

export type ClassifiedRow = 'song' | 'video' | 'episode';

export interface RowKindInput {
  /** Types stated anywhere on the row (statedMusicVideoTypes). */
  types: readonly string[];
  /** The row is billed as an episode (isEpisodeRow). */
  episode: boolean;
  /** The parser's own row type, when it gave one. */
  rowType?: 'song' | 'video' | null;
  /**
   * The parser typed the row a non-music track (a podcast episode), and no run links
   * it to an artist: it stays an episode even when it never says "Episode" (show
   * pages, other languages). An artist-billed one is a music upload.
   */
  podcastRow?: boolean;
  /** The largest thumbnail is wider than tall. */
  wideArtwork: boolean;
}

/**
 * A playable row as the phone reads it: a real episode stays audio; otherwise
 * YouTube's stated type wins over the art, and a podcast-typed music upload
 * billed to an artist is a video. Art decides only when nothing was stated.
 */
export function classifyRow({ types, episode, rowType, podcastRow, wideArtwork }: RowKindInput): ClassifiedRow {
  if (episode || podcastRow) return 'episode';
  if (rowType === 'video') return 'video';
  const stated = statedVideo(types);
  if (stated !== null) return stated ? 'video' : 'song';
  if (hasPodcastType(types)) return 'video';
  // The parser's own "song", with nothing stated against it, beats the art's shape.
  if (rowType === 'song') return 'song';
  return wideArtwork ? 'video' : 'song';
}

/**
 * The first `musicVideoType` anywhere under a raw Innertube object. Watch
 * queues hand back unparsed rows, where the mark sits under a
 * `navigationEndpoint` the typed API does not expose.
 */
export function musicVideoTypeFromRaw(value: unknown, depth = 0): string | null {
  if (!value || typeof value !== 'object' || depth > 12) return null;
  const record = value as Record<string, unknown>;
  const config = (record.watchEndpointMusicSupportedConfigs as
    | { watchEndpointMusicConfig?: { musicVideoType?: unknown } }
    | undefined)?.watchEndpointMusicConfig;
  if (typeof config?.musicVideoType === 'string') return config.musicVideoType;
  for (const child of Object.values(record)) {
    const found = musicVideoTypeFromRaw(child, depth + 1);
    if (found) return found;
  }
  return null;
}
