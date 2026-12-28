import type { YTMusic, YTNodes } from 'youtubei.js/web';
import type {
  AlbumPage,
  AlbumRef,
  ArtistPage,
  ArtistRef,
  BrowseLink,
  BrowsePage,
  Category,
  CategoryGroup,
  HeaderInfo,
  ItemKind,
  MusicItem,
  PlaylistPage,
  SearchResults,
  Shelf,
  ShelfLayout,
  Suggestions,
  Track,
} from './types';
import {
  classifyRow,
  hasArtistLink,
  hasWatchTarget,
  isEpisodeRow,
  isWideThumbnail,
  statedMusicVideoTypes,
  type ClassifiedRow,
  type PlayableNode,
} from './videoType';

// YouTube.js node → view model. Every function tolerates missing fields: a
// node YouTube stops sending becomes an empty value, never a thrown error,
// and the fixture tests (mappers.test.ts) catch a mapping that goes empty.

type AnyNode = { type: string } & Record<string, unknown>;
type Thumb = { url: string; width: number; height: number };
type TextLike = { text?: string; runs?: { text: string; bold?: boolean }[] } | undefined | null;

type DescriptionRun = { text: string; endpoint?: { payload?: { url?: string } } };

const text = (value: TextLike | string | undefined): string =>
  typeof value === 'string' ? value : (value?.text ?? '').trim();

function unwrapDescriptionUrl(raw: string): string {
  try {
    const parsed = new URL(raw);
    if (/(^|\.)youtube\.com$/i.test(parsed.hostname) && parsed.pathname === '/redirect') {
      const q = parsed.searchParams.get('q');
      if (q && /^https?:\/\//i.test(q)) return q;
    }
  } catch {
    // Keep original URL string if unparseable.
  }
  return raw;
}

/**
 * Joins description runs while restoring full `urlEndpoint` URLs whenever
 * YouTube truncates the visible link text with `...`.
 */
function descriptionText(value: TextLike | string | undefined): string {
  if (typeof value === 'string') return value;
  const runs = value?.runs as DescriptionRun[] | undefined;
  if (!runs?.length) return (value?.text ?? '').trim();
  return runs
    .map((run) => {
      const url = run.endpoint?.payload?.url;
      if (url && /^https?:\/\//i.test(url) && /^(https?:\/\/|www\.)/i.test(run.text.trim())) {
        return unwrapDescriptionUrl(url);
      }
      return run.text;
    })
    .join('')
    .trim();
}

function largest(thumbs: Thumb[] | undefined | null): string | null {
  if (!thumbs?.length) return null;
  return [...thumbs].sort((a, b) => (b.width ?? 0) - (a.width ?? 0))[0]?.url ?? null;
}

function thumbnailOf(node: { thumbnail?: unknown }): string | null {
  const t = node.thumbnail as { contents?: Thumb[] } | Thumb[] | null | undefined;
  if (!t) return null;
  return largest(Array.isArray(t) ? t : t.contents);
}

/** The parser's own row type, when it stated one. */
function rowTypeOf(itemType: string | undefined): 'song' | 'video' | null {
  return itemType === 'song' || itemType === 'video' ? itemType : null;
}

/**
 * A row YouTube.js could not bill to an artist, though its byline links one:
 * non-music-track rows are parsed for their id and title only. Reads the
 * channel links out of the row's own runs, in byline order.
 */
function creditedArtistsFromColumns(node: YTNodes.MusicResponsiveListItem): ArtistRef[] {
  const out: ArtistRef[] = [];
  const seen = new Set<string>();
  for (const column of node.flex_columns ?? []) {
    for (const run of column.title?.runs ?? []) {
      if (!('endpoint' in run) || !run.endpoint) continue;
      const browseId = (run.endpoint.payload as { browseId?: string } | undefined)?.browseId;
      if (!browseId?.startsWith('UC') || seen.has(browseId)) continue;
      const name = typeof run.text === 'string' ? run.text.trim() : '';
      if (!name) continue;
      seen.add(browseId);
      out.push({ name, id: browseId });
    }
  }
  return out;
}

/** Whether a mapped kind is a playable row whose song/video shape can still be read from metadata. */
function isPlayableKind(kind: ItemKind): boolean {
  return kind === 'song' || kind === 'video' || kind === 'episode' || kind === 'unknown';
}

/**
 * A playable row's song/video/episode shape, from what it states; null for anything else.
 * An 'unknown' row is read only when it has something to play ([requireWatch]), so a
 * mood, genre or show card isn't turned into a song.
 */
function classifyPlayable(
  node: PlayableNode,
  base: ItemKind,
  itemType: string | undefined,
  requireWatch: boolean,
): ClassifiedRow | null {
  if (!isPlayableKind(base)) return null;
  if (base === 'unknown' && requireWatch && !hasWatchTarget(node)) return null;
  return classifyRow({
    types: statedMusicVideoTypes(node),
    episode: isEpisodeRow(node),
    rowType: rowTypeOf(itemType),
    podcastRow: base === 'episode' && !hasArtistLink(node),
    wideArtwork: isWideThumbnail(node.thumbnail),
  });
}

function explicitOf(badges: unknown): boolean {
  if (!Array.isArray(badges)) return false;
  return badges.some((b: { label?: string; icon_type?: string }) =>
    /explicit/i.test(b?.label ?? '') || /EXPLICIT/.test(b?.icon_type ?? ''),
  );
}

function linkOf(endpoint: unknown): BrowseLink | null {
  const payload = (endpoint as { payload?: { browseId?: string; params?: string } } | undefined)?.payload;
  return payload?.browseId ? { browseId: payload.browseId, params: payload.params ?? null } : null;
}

function artistsOf(list: { name: string; channel_id?: string | undefined }[] | undefined): ArtistRef[] {
  return (list ?? []).filter((a) => a.name).map((a) => ({ name: a.name, id: a.channel_id ?? null }));
}

function kindOf(itemType: string | undefined, id: string | undefined): ItemKind {
  switch (itemType) {
    case 'song':
      return 'song';
    case 'video':
      return 'video';
    case 'album':
      return 'album';
    case 'playlist':
      return 'playlist';
    case 'artist':
    case 'library_artist':
      return 'artist';
    case 'non_music_track':
      return 'episode';
    case 'podcast_show':
      return 'podcast';
  }
  if (id?.startsWith('MPREb_')) return 'album';
  if (id?.startsWith('VL') || id?.startsWith('PL')) return 'playlist';
  if (id?.startsWith('UC')) return 'artist';
  return 'unknown';
}

/** The second line, as YouTube's own subtitle where it has one, else built from the parts. */
function subtitleFor(kind: ItemKind, artists: ArtistRef[], album: AlbumRef | null, given: string, extra: string | undefined) {
  if (given) return given;
  const names = artists.map((a) => a.name).join(', ');
  if (kind === 'song') return [names, album?.name].filter(Boolean).join(' • ');
  if (kind === 'video') return [names, extra].filter(Boolean).join(' • ');
  return names;
}

export function mapResponsiveItem(node: YTNodes.MusicResponsiveListItem): MusicItem | null {
  // Library artist rows have no id of their own in YouTube.js, only a link to
  // MPLAUC…, the library's view of the UC… channel; they open as the artist.
  const linked = linkOf(node.endpoint)?.browseId;
  const id = node.id ?? (linked?.startsWith('MPLAUC') ? linked.slice(4) : linked);
  if (!id) return null;
  const base = kindOf(node.item_type, id);
  // A playable row's type can be wrong or absent while YouTube's own metadata
  // still says what it is (a square music-video still, a podcast-typed music
  // upload). Only rows that are actually playable are reclassified.
  const classified = classifyPlayable(node, base, node.item_type, true);
  const kind = classified ?? base;
  const statedArtists = artistsOf(node.artists ?? node.authors ?? (node.author ? [node.author] : undefined));
  // Non-music-track rows are parsed for their id and title only; a
  // podcast-typed music upload still links its artist in the byline runs.
  const artists = statedArtists.length ? statedArtists : creditedArtistsFromColumns(node);
  const album: AlbumRef | null = node.album ? { name: node.album.name, id: node.album.id ?? null } : null;
  const title = (kind === 'artist' ? node.name : undefined) ?? node.title ?? node.name ?? '';
  return {
    kind,
    id,
    title,
    subtitle: subtitleFor(kind, artists, album, text(node.subtitle), node.views),
    artists,
    album,
    thumbnail: thumbnailOf(node),
    // Metadata wins over art: a square music-video still is still a video,
    // and a widescreen catalogue still is still a song.
    wide: classified ? classified === 'video' : kind === 'video' || isWideThumbnail(node.thumbnail),
    durationSec: node.duration?.seconds ?? null,
    explicit: explicitOf(node.badges),
  };
}

export function mapTwoRowItem(node: YTNodes.MusicTwoRowItem): MusicItem | null {
  const id = node.id ?? linkOf(node.endpoint)?.browseId ?? (node.endpoint?.payload as { videoId?: string })?.videoId;
  if (!id) return null;
  const base = kindOf(node.item_type, id);
  const classified = classifyPlayable(node, base, node.item_type, true);
  const kind = classified ?? base;
  const artists = artistsOf(node.artists ?? (node.author ? [node.author] : undefined));
  return {
    kind,
    id,
    title: text(node.title),
    subtitle: text(node.subtitle),
    artists,
    album: null,
    thumbnail: thumbnailOf(node),
    wide: classified ? classified === 'video' : kind === 'video' || isWideThumbnail(node.thumbnail),
    durationSec: null,
    explicit: explicitOf(node.badges),
  };
}

export function mapItem(node: unknown): MusicItem | null {
  const n = node as AnyNode | null;
  if (n?.type === 'MusicResponsiveListItem') return mapResponsiveItem(n as unknown as YTNodes.MusicResponsiveListItem);
  if (n?.type === 'MusicTwoRowItem') return mapTwoRowItem(n as unknown as YTNodes.MusicTwoRowItem);
  return null;
}

export function mapTrack(node: unknown): Track | null {
  const n = node as YTNodes.MusicResponsiveListItem;
  if ((n as unknown as AnyNode)?.type !== 'MusicResponsiveListItem' || !n.id) return null;
  const base = kindOf(n.item_type, n.id);
  const classified = classifyPlayable(n, base, n.item_type, false);
  if (!classified) return null;
  // A real podcast episode is listened to, not queued as a song. An
  // artist-linked upload stamped PODCAST_EPISODE is a music video and stays.
  if (classified === 'episode') return null;
  const index = Number.parseInt(text(n.index), 10);
  const plays = n.flex_columns
    ?.map((c) => text(c.title))
    .find((t) => /\b(plays|views)$/i.test(t));
  const statedArtists = artistsOf(n.artists ?? n.authors);
  return {
    videoId: n.id,
    title: n.title ?? '',
    artists: statedArtists.length ? statedArtists : creditedArtistsFromColumns(n),
    album: n.album ? { name: n.album.name, id: n.album.id ?? null } : null,
    durationSec: n.duration?.seconds ?? null,
    explicit: explicitOf(n.badges),
    thumbnail: thumbnailOf(n),
    index: Number.isFinite(index) ? index : null,
    plays: plays ?? n.views ?? null,
    video: classified === 'video',
    ...menuActions(n.menu),
  };
}

/**
 * What a row's own ⋯ menu offers that the app needs an id for: YouTube puts
 * "Remove from playlist" (its entry's setVideoId) only on rows of a playlist
 * the account can edit, and "Remove from history" (a feedback token) only on
 * History's rows. Read from the parsed menu's raw endpoint payloads.
 */
function menuActions(menu: unknown): Pick<Track, 'removal' | 'historyToken'> {
  let removal: Track['removal'] = null;
  let labelled: string | null = null;
  let anyToken: string | null = null;
  const seen = new Set<unknown>();
  const label = (o: Record<string, unknown>): string => {
    const t = o.text as unknown;
    if (typeof t === 'string') return t;
    if (t && typeof t === 'object' && typeof (t as { text?: unknown }).text === 'string') return (t as { text: string }).text;
    return '';
  };
  const walk = (node: unknown, depth: number, underHistory: boolean) => {
    if (!node || typeof node !== 'object' || depth > 14 || seen.has(node)) return;
    seen.add(node);
    const o = node as Record<string, unknown>;
    if (Array.isArray(o.actions) && typeof o.playlistId === 'string') {
      for (const action of o.actions as (Record<string, unknown> | null)[]) {
        if (action?.action === 'ACTION_REMOVE_VIDEO' && typeof action.setVideoId === 'string') {
          removal = { playlistId: o.playlistId, setVideoId: action.setVideoId };
        }
      }
    }
    const history = underHistory || /history/i.test(label(o));
    if (typeof o.feedbackToken === 'string') {
      anyToken ??= o.feedbackToken;
      if (history) labelled ??= o.feedbackToken;
    }
    for (const value of Object.values(o)) walk(value, depth + 1, history);
  };
  walk(menu, 0, false);
  return { removal, historyToken: labelled ?? anyToken };
}

/** Which layout a shelf of these items gets (report §2). */
function layoutFor(items: MusicItem[], fromList: boolean): ShelfLayout {
  if (!items.length) return 'square';
  const first = items[0]!;
  if (fromList && (first.kind === 'song' || first.kind === 'video')) return 'tracks';
  if (items.every((i) => i.kind === 'artist')) return 'circle';
  if (items.filter((i) => i.wide).length > items.length / 2) return 'video';
  return 'square';
}

function mapShelfItems(
  raw: readonly unknown[],
  title: string,
  strapline: string | null,
  seeAll: BrowseLink | null,
  fromList = (raw[0] as AnyNode | undefined)?.type === 'MusicResponsiveListItem',
): Shelf | null {
  const items = raw.map(mapItem).filter((i): i is MusicItem => !!i);
  if (!items.length || !title) return null;
  return { title, strapline, layout: layoutFor(items, fromList), items, seeAll };
}

export function mapShelf(node: unknown): Shelf | null {
  const n = node as AnyNode;
  if (n?.type === 'MusicCarouselShelf') {
    const shelf = n as unknown as YTNodes.MusicCarouselShelf;
    return mapShelfItems(
      shelf.contents,
      text(shelf.header?.title),
      text(shelf.header?.strapline) || null,
      linkOf(shelf.header?.more_content?.endpoint),
    );
  }
  if (n?.type === 'MusicShelf') {
    const shelf = n as unknown as YTNodes.MusicShelf;
    return mapShelfItems(
      shelf.contents,
      text(shelf.title),
      null,
      linkOf(shelf.endpoint) ?? linkOf(shelf.bottom_button?.endpoint),
      true,
    );
  }
  if (n?.type === 'MusicGridCarouselShelfView' || n?.type === 'GridShelfView') {
    const raw = Array.isArray(n.contents) ? n.contents : Array.isArray(n.items) ? n.items : [];
    const header = n.header as
      | { title?: TextLike | string; headline?: TextLike | string; strapline?: TextLike | string; more_content?: { endpoint?: unknown } }
      | undefined;
    return mapShelfItems(
      raw,
      text(header?.title) || text(header?.headline),
      text(header?.strapline) || null,
      linkOf(header?.more_content?.endpoint),
    );
  }
  return null;
}

export function mapShelves(sections: readonly unknown[] | undefined): Shelf[] {
  return (sections ?? []).map(mapShelf).filter((s): s is Shelf => !!s && !!s.title);
}

// ---- Pages ---------------------------------------------------------------------

export function mapHome(feed: Pick<YTMusic.HomeFeed, 'sections'>): Shelf[] {
  return mapShelves(feed.sections);
}

export interface HomePageResult {
  shelves: Shelf[];
  continuation: string | null;
}

/**
 * Extracts shelves and continuation from a parsed `FEmusic_home` browse response
 * directly instead of `YTMusic.HomeFeed`, whose `.as(MusicCarouselShelf, ...)`
 * throws whenever YouTube Music includes newer shelf nodes such as
 * `MusicGridCarouselShelfView`.
 */
export function mapHomeResponse(response: unknown): HomePageResult {
  const r = response as {
    contents?: { is_node?: boolean; item?: () => AnyNode };
    contents_memo?: Map<string, unknown[]>;
    continuation_contents?: { contents?: unknown[]; continuation?: string | null };
    continuation_contents_memo?: Map<string, unknown[]>;
  } | null | undefined;

  const resolve = (raw: unknown, memo: Map<string, unknown[]> | undefined, continuation: unknown): HomePageResult => {
    const token = typeof continuation === 'string' && continuation ? continuation : null;
    const shelves = mapShelves(Array.isArray(raw) ? raw : []);
    if (shelves.length || !memo) return { shelves, continuation: token };
    const fallback = [...(memo.get('MusicCarouselShelf') ?? []), ...(memo.get('MusicShelf') ?? [])];
    return { shelves: fallback.length ? mapShelves(fallback) : [], continuation: token };
  };

  if (r?.continuation_contents) {
    return resolve(r.continuation_contents.contents, r.continuation_contents_memo, r.continuation_contents.continuation);
  }

  const root = r?.contents?.is_node ? r.contents.item?.() : undefined;
  let sectionList: (AnyNode & { contents?: unknown[]; continuation?: string | null }) | undefined;
  if (root?.type === 'SingleColumnBrowseResults') {
    const tabs = (root.tabs as AnyNode[] | undefined) ?? [];
    const selected = tabs.find((t) => t.selected === true) ?? tabs[0];
    const content = selected?.content as AnyNode | undefined;
    if (content?.type === 'SectionList') sectionList = content;
  } else if (root?.type === 'SectionList') {
    sectionList = root;
  }
  sectionList ??= r?.contents_memo?.get('SectionList')?.[0] as
    | (AnyNode & { contents?: unknown[]; continuation?: string | null })
    | undefined;

  return resolve(sectionList?.contents, r?.contents_memo, sectionList?.continuation);
}

/** The "Add to Library" toggle among a header's buttons: a ToggleButton whose endpoint likes a playlist. */
function libraryToggle(header: YTNodes.MusicResponsiveHeader | null | undefined): HeaderInfo['library'] {
  for (const button of (header?.buttons ?? []) as unknown as AnyNode[]) {
    if (button.type !== 'ToggleButton') continue;
    const target = (endpoint: unknown) =>
      (endpoint as { payload?: { target?: { playlistId?: string } } } | undefined)?.payload?.target?.playlistId;
    const playlistId = target(button.endpoint) ?? target(button.toggled_endpoint);
    if (playlistId) return { playlistId, saved: button.is_toggled === true };
  }
  return null;
}

function headerInfo(header: YTNodes.MusicResponsiveHeader | null | undefined): HeaderInfo {
  const strapline = header?.strapline_text_one as unknown as { text?: string; runs?: { text: string; endpoint?: unknown }[] } | undefined;
  const artists: ArtistRef[] = (strapline?.runs ?? [])
    .filter((run) => run.text.trim() && !/^[•,&]$|^ (•|&) $/.test(run.text.trim()))
    .map((run) => ({ name: run.text.trim(), id: linkOf(run.endpoint)?.browseId ?? null }))
    .filter((a) => a.name !== '•' && a.name !== ',' && a.name !== '&');
  return {
    title: text(header?.title),
    subtitle: text(header?.subtitle),
    meta: text(header?.second_subtitle),
    description: descriptionText(header?.description?.description as TextLike) || null,
    thumbnail: thumbnailOf(header ?? {}),
    artists,
    explicit: explicitOf(header?.subtitle_badge),
    library: libraryToggle(header),
  };
}

export function mapAlbum(id: string, album: Pick<YTMusic.Album, 'header' | 'contents' | 'sections' | 'url'>): AlbumPage {
  const listId = album.url ? new URL(album.url).searchParams.get('list') : null;
  return {
    id,
    ...headerInfo(album.header as YTNodes.MusicResponsiveHeader | undefined),
    tracks: album.contents.map(mapTrack).filter((t): t is Track => !!t),
    playlistId: listId,
    more: mapShelves(album.sections),
  };
}

export function mapPlaylist(id: string, playlist: { header?: unknown; items: readonly unknown[] }): PlaylistPage {
  const header = playlist.header as YTNodes.MusicResponsiveHeader | undefined;
  return {
    id,
    ...headerInfo(header?.type === 'MusicResponsiveHeader' ? header : undefined),
    tracks: playlist.items.map(mapTrack).filter((t): t is Track => !!t),
  };
}

export function mapPlaylistTracks(items: readonly unknown[]): Track[] {
  return items.map(mapTrack).filter((t): t is Track => !!t);
}

export function mapArtist(id: string, artist: Pick<YTMusic.Artist, 'header' | 'sections'>): ArtistPage {
  const header = artist.header as (YTNodes.MusicImmersiveHeader | YTNodes.MusicVisualHeader) | undefined;
  const sections = artist.sections as unknown as AnyNode[];
  const topShelf = sections.find((s) => s.type === 'MusicShelf') as YTNodes.MusicShelf | undefined;
  const subscribe = (header as YTNodes.MusicImmersiveHeader | undefined)?.subscription_button as
    | { subscriber_count?: TextLike; short_subscriber_count?: TextLike }
    | null
    | undefined;
  return {
    id,
    name: text(header?.title),
    description: header && 'description' in header ? descriptionText(header.description) || null : null,
    heroImage: thumbnailOf(header ?? {}),
    audience: text(subscribe?.subscriber_count) || null,
    topSongs: (topShelf?.contents ?? []).map(mapTrack).filter((t): t is Track => !!t),
    topSongsSeeAll: linkOf(topShelf?.endpoint) ?? linkOf(topShelf?.bottom_button?.endpoint),
    shelves: mapShelves(sections.filter((s) => s.type !== 'MusicShelf')),
  };
}

/**
 * YouTube Music's search page is a top-result card followed by single-item
 * sections of every kind, interleaved. Apple groups results by kind, so they
 * are grouped here, in the order YouTube ranked them.
 */
export function mapSearch(search: { contents?: readonly unknown[] | null }): SearchResults {
  const results: SearchResults = { top: [], songs: [], artists: [], albums: [], playlists: [], videos: [] };
  const seen = new Set<string>();
  const add = (item: MusicItem | null) => {
    if (!item || seen.has(item.id)) return;
    seen.add(item.id);
    const bucket =
      item.kind === 'song' ? results.songs
      : item.kind === 'artist' ? results.artists
      : item.kind === 'album' ? results.albums
      : item.kind === 'playlist' ? results.playlists
      : item.kind === 'video' ? results.videos
      : null;
    bucket?.push(item);
  };

  for (const section of (search.contents ?? []) as AnyNode[]) {
    if (section.type === 'MusicCardShelf') {
      const card = section as unknown as YTNodes.MusicCardShelf;
      const link = linkOf(card.on_tap);
      const videoId = (card.on_tap?.payload as { videoId?: string } | undefined)?.videoId;
      const id = link?.browseId ?? videoId;
      if (id) {
        const subtitle = text(card.subtitle);
        const base = kindOf(/^Artist/i.test(subtitle) ? 'artist' : /^Album|^Single|^EP/i.test(subtitle) ? 'album' : /^Playlist/i.test(subtitle) ? 'playlist' : videoId ? (/^Video/i.test(subtitle) ? 'video' : 'song') : undefined, id);
        // Only a song or video card is read again: one the subtitle bills as an
        // artist, album or playlist keeps that kind, even with a watch endpoint.
        const classified = videoId && (base === 'song' || base === 'video')
          ? classifyRow({
              types: statedMusicVideoTypes(card),
              episode: isEpisodeRow(card),
              rowType: /^Video/i.test(subtitle) ? 'video' : null,
              wideArtwork: isWideThumbnail(card.thumbnail),
            })
          : null;
        const kind = classified ?? base;
        const item: MusicItem = {
          kind,
          id,
          title: text(card.title),
          subtitle,
          artists: [],
          album: null,
          thumbnail: thumbnailOf(card),
          wide: classified ? classified === 'video' : false,
          durationSec: null,
          explicit: explicitOf(card.subtitle_badges),
        };
        results.top.push(item);
        add(item);
      }
      for (const inner of card.contents ?? []) add(mapItem(inner));
      continue;
    }
    for (const node of ((section.contents as unknown[] | undefined) ?? [])) add(mapItem(node));
  }

  // Apple's Top Results: the card, then the leading result of each kind.
  for (const group of [results.songs, results.albums, results.artists, results.playlists]) {
    const first = group.find((i) => !results.top.some((t) => t.id === i.id));
    if (first && results.top.length < 6) results.top.push(first);
  }
  return results;
}

export function mapSuggestions(sections: readonly unknown[]): Suggestions {
  const out: Suggestions = { queries: [], items: [] };
  for (const section of sections as AnyNode[]) {
    for (const node of ((section.contents as AnyNode[] | undefined) ?? [])) {
      if (node.type === 'SearchSuggestion') {
        const suggestion = (node as unknown as YTNodes.SearchSuggestion).suggestion as unknown as {
          text?: string;
          runs?: { text: string; bold?: boolean }[];
        };
        const runs = suggestion.runs ?? [{ text: suggestion.text ?? '', bold: false }];
        // YouTube bolds the part that was typed.
        const typed = runs.filter((r) => r.bold).map((r) => r.text).join('');
        const rest = runs.filter((r) => !r.bold).map((r) => r.text).join('');
        out.queries.push({ text: suggestion.text ?? typed + rest, typed, rest });
      } else {
        const item = mapItem(node);
        if (item) out.items.push(item);
      }
    }
  }
  return out;
}

/** ARGB integer (YouTube's stripe colour) → CSS. */
export function argbToCss(argb: number): string {
  const r = (argb >>> 16) & 0xff;
  const g = (argb >>> 8) & 0xff;
  const b = argb & 0xff;
  return `rgb(${r}, ${g}, ${b})`;
}

/**
 * Moods & genres, from the raw browse response: YouTube.js drops the stripe
 * colour each button carries, and it's what colours the tiles.
 */
export function mapCategories(raw: unknown): CategoryGroup[] {
  const groups: CategoryGroup[] = [];
  const walk = (node: unknown) => {
    if (Array.isArray(node)) return node.forEach(walk);
    if (!node || typeof node !== 'object') return;
    const grid = (node as Record<string, unknown>).gridRenderer as
      | { header?: { gridHeaderRenderer?: { title?: { runs?: { text: string }[] } } }; items?: unknown[] }
      | undefined;
    if (grid?.items) {
      const categories: Category[] = [];
      for (const entry of grid.items) {
        const button = (entry as { musicNavigationButtonRenderer?: Record<string, unknown> }).musicNavigationButtonRenderer as
          | {
              buttonText?: { runs?: { text: string }[] };
              solid?: { leftStripeColor?: number };
              clickCommand?: { browseEndpoint?: { browseId?: string; params?: string } };
            }
          | undefined;
        const browse = button?.clickCommand?.browseEndpoint;
        if (!button || !browse?.browseId) continue;
        categories.push({
          title: button.buttonText?.runs?.map((r) => r.text).join('') ?? '',
          color: argbToCss(button.solid?.leftStripeColor ?? 0xff444444),
          link: { browseId: browse.browseId, params: browse.params ?? null },
        });
      }
      if (categories.length) {
        groups.push({ title: grid.header?.gridHeaderRenderer?.title?.runs?.map((r) => r.text).join('') ?? '', categories });
      }
      return;
    }
    Object.values(node).forEach(walk);
  };
  walk(raw);
  return groups;
}

/**
 * The cover a category tile borrows: the first real artwork on the page the
 * tile opens, as on the phone (YtMusicRepository.moodGenreArtwork). The
 * moods page itself carries no artwork, only titles and stripe colours, so
 * the tile takes its cover from the category's own shelves — playlists
 * first, then a See All grid, then track rows. The shape comes with it:
 * the URL as served is small, so the caller asks the CDN for the size it
 * displays (sizedArtwork) — for square covers, not wide video stills.
 */
export function firstBrowseArtwork(page: BrowsePage): { thumbnail: string; wide: boolean } | null {
  for (const shelf of page.shelves) {
    for (const item of shelf.items) if (item.thumbnail) return { thumbnail: item.thumbnail, wide: item.wide };
  }
  for (const item of page.grid) if (item.thumbnail) return { thumbnail: item.thumbnail, wide: item.wide };
  for (const track of page.tracks) if (track.thumbnail) return { thumbnail: track.thumbnail, wide: false };
  return null;
}

/** A See All, mood or genre page: shelves, or a single grid, or a track list. */
export function mapBrowse(page: { header?: unknown; sections?: readonly unknown[] }, fallbackTitle: string): BrowsePage {
  const sections = (page.sections ?? []) as AnyNode[];
  const grid: MusicItem[] = [];
  const tracks: Track[] = [];
  for (const section of sections) {
    if (section.type === 'Grid' || section.type === 'GridRenderer') {
      for (const item of (section.items as unknown[] | undefined) ?? (section.contents as unknown[] | undefined) ?? []) {
        const mapped = mapItem(item);
        if (mapped) grid.push(mapped);
      }
    } else if (section.type === 'MusicPlaylistShelf' || section.type === 'MusicShelf') {
      for (const item of (section.contents as unknown[] | undefined) ?? []) {
        const t = mapTrack(item);
        if (t) {
          tracks.push(t);
          continue;
        }
        // Library artists and albums arrive as list rows, not tiles.
        const other = mapItem(item);
        if (other && other.kind !== 'song' && other.kind !== 'video') grid.push(other);
      }
    }
  }
  const header = page.header as { title?: TextLike } | undefined;
  return {
    title: text(header?.title) || fallbackTitle,
    shelves: mapShelves(sections),
    grid,
    tracks,
  };
}
