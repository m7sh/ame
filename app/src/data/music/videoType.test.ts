import { describe, expect, it } from 'vitest';
import {
  classifyRow,
  hasArtistLink,
  hasWatchTarget,
  isEpisodeRow,
  isWideThumbnail,
  musicVideoTypeFromRaw,
  musicVideoTypeOn,
  statedMusicVideoTypes,
  statedVideo,
} from './videoType';

const ATV = 'MUSIC_VIDEO_TYPE_ATV';
const OMV = 'MUSIC_VIDEO_TYPE_OMV';
const UGC = 'MUSIC_VIDEO_TYPE_UGC';
const PODCAST = 'MUSIC_VIDEO_TYPE_PODCAST_EPISODE';

const watch = (type: string) => ({
  payload: { watchEndpointMusicSupportedConfigs: { watchEndpointMusicConfig: { musicVideoType: type } } },
});
const square = { contents: [{ url: 'square.jpg', width: 400, height: 400 }] };
const wide = { contents: [{ url: 'wide.jpg', width: 400, height: 225 }] };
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

describe('statedMusicVideoTypes', () => {
  it('reads the navigation endpoint, the play button and title links', () => {
    const types = statedMusicVideoTypes({
      endpoint: watch(ATV),
      overlay: { content: { endpoint: watch(OMV) } },
      thumbnail_overlay: { content: { endpoint: watch(UGC) } },
      flex_columns: [{ title: { runs: [{ text: 'T', endpoint: watch(PODCAST) }] } }],
    });
    expect(types).toEqual([ATV, OMV, UGC, PODCAST]);
  });

  it('reads a promoted card onTap endpoint', () => {
    expect(statedMusicVideoTypes({ on_tap: watch(OMV) })).toEqual([OMV]);
  });

  it('says nothing when no endpoint states a type', () => {
    expect(statedMusicVideoTypes({ endpoint: { payload: { videoId: 'x' } } })).toEqual([]);
    expect(musicVideoTypeOn(null)).toBeNull();
  });
});

describe('statedVideo', () => {
  it('maps ATV to audio and OMV/UGC to video', () => {
    expect(statedVideo([ATV])).toBe(false);
    expect(statedVideo([OMV])).toBe(true);
    expect(statedVideo([UGC])).toBe(true);
    expect(statedVideo([PODCAST])).toBeNull();
    expect(statedVideo([])).toBeNull();
  });
});

describe('classifyRow', () => {
  const base = { types: [] as string[], episode: false, rowType: null, wideArtwork: false };

  it('lets metadata override a misleading thumbnail', () => {
    expect(classifyRow({ ...base, types: [OMV], wideArtwork: false })).toBe('video');
    expect(classifyRow({ ...base, types: [ATV], wideArtwork: true })).toBe('song');
  });

  it('falls back to the thumbnail shape when nothing is stated', () => {
    expect(classifyRow({ ...base, wideArtwork: true })).toBe('video');
    expect(classifyRow({ ...base, wideArtwork: false })).toBe('song');
  });

  it('treats a podcast-typed artist upload as a video, even with square art', () => {
    expect(classifyRow({ ...base, types: [PODCAST] })).toBe('video');
  });

  it('keeps a genuine episode audio, even with widescreen art', () => {
    expect(classifyRow({ ...base, types: [PODCAST], episode: true, wideArtwork: true })).toBe('episode');
  });

  it('keeps a row the parser called video a video', () => {
    expect(classifyRow({ ...base, rowType: 'video', types: [ATV] })).toBe('video');
  });

  it('keeps a row the parser called song a song, whatever its art, when nothing is stated', () => {
    expect(classifyRow({ ...base, rowType: 'song', wideArtwork: true })).toBe('song');
    expect(classifyRow({ ...base, rowType: 'song', types: [OMV], wideArtwork: false })).toBe('video');
  });

  it('keeps a non-music-track row with no artist link an episode, even without the word Episode', () => {
    expect(classifyRow({ ...base, types: [PODCAST], podcastRow: true, wideArtwork: true })).toBe('episode');
  });
});

describe('hasArtistLink', () => {
  it('finds an artist byline and ignores a show link', () => {
    expect(hasArtistLink({ flex_columns: [{ title: { runs: [{ text: 'A', endpoint: { payload: { browseId: 'UC_ARTIST' } } }] } }] })).toBe(true);
    expect(hasArtistLink({ flex_columns: [{ title: { runs: [showRun] } }] })).toBe(false);
    expect(hasArtistLink({ subtitle: { runs: [{ text: 'May 31 • 45 min' }] } })).toBe(false);
  });
});

describe('hasWatchTarget', () => {
  it('is true for a stated type or a videoId, false for a browse-only card', () => {
    expect(hasWatchTarget({ overlay: { content: { endpoint: watch(OMV) } } })).toBe(true);
    expect(hasWatchTarget({ endpoint: { payload: { videoId: 'abc' } } })).toBe(true);
    expect(hasWatchTarget({ endpoint: { payload: { browseId: 'FEmusic_moods_and_genres_category' } } })).toBe(false);
  });
});

describe('isEpisodeRow', () => {
  it('detects the Episode word and a link to a podcast show', () => {
    expect(isEpisodeRow({ subtitle: { runs: [{ text: 'Episode' }, { text: ' • ' }, { text: 'May 31' }] } })).toBe(true);
    expect(isEpisodeRow({ flex_columns: [{ title: { runs: [showRun] } }] })).toBe(true);
  });

  it('does not call an artist-linked upload an episode', () => {
    expect(
      isEpisodeRow({
        flex_columns: [
          {
            title: {
              runs: [
                { text: '3 min 14 sec' },
                {
                  text: 'Ankita Nandy',
                  endpoint: { payload: { browseId: 'UC_ARTIST' } },
                },
              ],
            },
          },
        ],
      }),
    ).toBe(false);
  });
});

describe('isWideThumbnail', () => {
  it('judges the largest thumbnail and tolerates missing art', () => {
    expect(isWideThumbnail(wide)).toBe(true);
    expect(isWideThumbnail(square)).toBe(false);
    expect(isWideThumbnail([{ width: 120, height: 90 }, { width: 640, height: 480 }])).toBe(true);
    expect(isWideThumbnail(null)).toBe(false);
    expect(isWideThumbnail({ contents: [] })).toBe(false);
  });
});

describe('musicVideoTypeFromRaw', () => {
  it('finds the type under a raw navigation endpoint', () => {
    expect(
      musicVideoTypeFromRaw({
        navigationEndpoint: {
          watchEndpoint: {
            watchEndpointMusicSupportedConfigs: {
              watchEndpointMusicConfig: { musicVideoType: OMV },
            },
          },
        },
      }),
    ).toBe(OMV);
    expect(musicVideoTypeFromRaw({ watchEndpoint: { videoId: 'x' } })).toBeNull();
  });
});
