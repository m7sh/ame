import { describe, expect, it } from 'vitest';
import { mapResponsiveItem, mapSearch, mapTrack, mapTwoRowItem } from './mappers';

const ATV = 'MUSIC_VIDEO_TYPE_ATV';
const OMV = 'MUSIC_VIDEO_TYPE_OMV';
const PODCAST = 'MUSIC_VIDEO_TYPE_PODCAST_EPISODE';

const watch = (type: string) => ({
  payload: { watchEndpointMusicSupportedConfigs: { watchEndpointMusicConfig: { musicVideoType: type } } },
});
const thumb = (width: number, height: number) => ({
  contents: [{ url: `https://img/${width}x${height}.jpg`, width, height }],
});
const artistRun = (name: string) => ({
  text: name,
  endpoint: { payload: { browseId: 'UC_ARTIST', browseEndpointContextSupportedConfigs: { browseEndpointContextMusicConfig: { pageType: 'MUSIC_PAGE_TYPE_ARTIST' } } } },
});
const showRun = {
  text: 'A show',
  endpoint: {
    payload: {
      browseEndpointContextSupportedConfigs: {
        browseEndpointContextMusicConfig: { pageType: 'MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE' },
      },
    },
  },
};

function responsive(overrides: Record<string, unknown> = {}) {
  return {
    type: 'MusicResponsiveListItem',
    id: 'vid00000001',
    item_type: 'endpoint',
    title: 'A title',
    flex_columns: [{ title: { runs: [{ text: 'A title' }] } }],
    thumbnail: thumb(400, 400),
    ...overrides,
  } as unknown as never;
}

describe('track row classification', () => {
  it('reads a square music video as a video from its play button', () => {
    const node = responsive({
      overlay: { content: { endpoint: watch(OMV) } },
      thumbnail: thumb(400, 400),
    });
    expect(mapTrack(node)?.video).toBe(true);
    expect(mapResponsiveItem(node)?.kind).toBe('video');
    expect(mapResponsiveItem(node)?.wide).toBe(true);
  });

  it('reads a widescreen catalogue track as a song', () => {
    const node = responsive({
      endpoint: watch(ATV),
      thumbnail: thumb(400, 225),
    });
    expect(mapTrack(node)?.video).toBe(false);
    expect(mapResponsiveItem(node)?.kind).toBe('song');
    expect(mapResponsiveItem(node)?.wide).toBe(false);
  });

  it('falls back to the thumbnail shape with no stated type', () => {
    expect(mapTrack(responsive({ thumbnail: thumb(400, 225) }))?.video).toBe(true);
    expect(mapTrack(responsive({ thumbnail: thumb(400, 400) }))?.video).toBe(false);
  });

  it('keeps an artist-linked podcast-typed upload as a playable video', () => {
    const node = responsive({
      item_type: 'non_music_track',
      overlay: { content: { endpoint: watch(PODCAST) } },
      flex_columns: [
        { title: { runs: [{ text: 'A title' }] } },
        { title: { runs: [{ text: '3 min 14 sec' }, { text: ' • ' }, artistRun('Ankita Nandy')] } },
      ],
    });
    const track = mapTrack(node);
    expect(track?.video).toBe(true);
    expect(track?.artists).toEqual([{ name: 'Ankita Nandy', id: 'UC_ARTIST' }]);
    expect(mapResponsiveItem(node)?.kind).toBe('video');
  });

  it('keeps a genuine podcast episode audio and out of the queue', () => {
    const node = responsive({
      item_type: 'non_music_track',
      overlay: { content: { endpoint: watch(PODCAST) } },
      thumbnail: thumb(400, 225),
      flex_columns: [
        { title: { runs: [{ text: 'An episode' }] } },
        { title: { runs: [{ text: 'Episode' }, { text: ' • ' }, { text: 'May 31' }, { text: ' • ' }, showRun] } },
      ],
    });
    expect(mapTrack(node)).toBeNull();
    expect(mapResponsiveItem(node)?.kind).toBe('episode');
    expect(mapResponsiveItem(node)?.wide).toBe(false);
  });
});

describe('shelf card classification', () => {
  const twoRow = (overrides: Record<string, unknown> = {}) => ({
    type: 'MusicTwoRowItem',
    id: 'vid00000002',
    item_type: 'song',
    title: { text: 'A card' },
    subtitle: { runs: [{ text: 'Song' }, { text: ' • ' }, { text: 'An artist' }] },
    thumbnail: [{ url: 'https://img/card.jpg', width: 400, height: 225 }],
    ...overrides,
  } as unknown as never);

  it('lets the card endpoint say video where the art is square', () => {
    const item = mapTwoRowItem(twoRow({ endpoint: watch(OMV), thumbnail: [{ width: 400, height: 400 }] }));
    expect(item?.kind).toBe('video');
    expect(item?.wide).toBe(true);
  });

  it('lets the card endpoint say song where the art is widescreen', () => {
    const item = mapTwoRowItem(twoRow({ endpoint: watch(ATV) }));
    expect(item?.kind).toBe('song');
    expect(item?.wide).toBe(false);
  });
});

describe('promoted search card classification', () => {
  const card = (overrides: Record<string, unknown> = {}) => ({
    type: 'MusicCardShelf',
    title: { text: 'A card' },
    subtitle: { runs: [{ text: 'Video' }] },
    on_tap: { payload: { videoId: 'vid00000003' } },
    thumbnail: thumb(400, 400),
    contents: [],
    subtitle_badges: [],
    ...overrides,
  });

  it('reads a square promoted music video as a video', () => {
    const results = mapSearch({ contents: [card({ on_tap: { payload: { videoId: 'vid00000003', ...watch(OMV).payload } } })] } as never);
    expect(results.top[0]?.kind).toBe('video');
    expect(results.top[0]?.wide).toBe(true);
    expect(results.videos).toHaveLength(1);
  });

  it('reads a widescreen promoted catalogue track as a song', () => {
    const results = mapSearch({
      contents: [card({ subtitle: { runs: [{ text: 'Song' }] }, on_tap: { payload: { videoId: 'vid00000004', ...watch(ATV).payload } }, thumbnail: thumb(400, 225) })],
    } as never);
    expect(results.top[0]?.kind).toBe('song');
    expect(results.top[0]?.wide).toBe(false);
    expect(results.songs).toHaveLength(1);
  });
});
