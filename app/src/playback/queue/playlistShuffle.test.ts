// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { InfiniteData } from '@tanstack/react-query';
import type { Paged } from '@/data/music/api';
import type { PlaylistPage, Track } from '@/data/music/types';
import { queryClient } from '@/lib/queryClient';
import { shuffleList } from '@/components/music/play';
import { drainPlaylist, playlistQuery } from '@/data/music/queries';
import { usePlayer } from '@/state/player';

vi.mock('@/extension/useExtension', () => ({
  extensionQueryKey: ['extension', 'detect'],
  useExtension: () => ({ state: 'present', extension: { info: { capabilities: ['yt'] } } }),
}));

vi.mock('@/data/music/api', () => ({
  fetchAlbum: vi.fn(),
  fetchArtist: vi.fn(),
  fetchBrowse: vi.fn(),
  fetchCategories: vi.fn(),
  fetchExplore: vi.fn(),
  fetchHome: vi.fn(),
  fetchLibrary: vi.fn(),
  fetchLibraryPlaylists: vi.fn(),
  fetchLikeStatus: vi.fn(),
  fetchPlaylist: vi.fn(),
  fetchPlaylistOptions: vi.fn(),
  fetchSearch: vi.fn(),
  fetchSuggestions: vi.fn(),
  setListSaved: vi.fn(),
  setTrackLiked: vi.fn(),
  setTrackDisliked: vi.fn(),
  removeFromPlaylist: vi.fn(),
  removeFromHistory: vi.fn(),
}));

function makeTracks(start: number, count: number): Track[] {
  return Array.from({ length: count }, (_, i) => ({
    videoId: `vid-${start + i}`,
    title: `Song ${start + i}`,
    artists: [{ id: 'UC_1', name: 'Artist' }],
    album: null,
    durationSec: 180,
    explicit: false,
    thumbnail: null,
    index: start + i,
    plays: null,
  }));
}

describe('large playlist shuffle & continuation drain', () => {
  const source = { title: 'Liked Music', type: 'playlist' as const, id: 'VLLM' };

  beforeEach(() => {
    queryClient.clear();
    usePlayer.setState({
      queue: [],
      index: -1,
      nowPlaying: null,
      status: 'idle',
      shuffle: false,
      repeat: 'off',
      autoplay: true,
    });
  });

  it('appends remaining playlist pages into shuffled context and removes premature autoplay entries', () => {
    const page1 = makeTracks(1, 5);
    usePlayer.getState().toggleShuffle();
    usePlayer.getState().playTracks(page1, 0, source);

    // Simulate AutoPlay having added radio tracks at the end of page 1 before continuations arrived.
    const before = usePlayer.getState().queue;
    expect(before).toHaveLength(5);
    usePlayer.setState({
      queue: [
        ...before,
        {
          entryId: 'ap-1',
          tier: 'autoplay',
          source: { title: 'Radio', type: 'radio', id: 'RD1' },
          track: makeTracks(9000, 1)[0]!,
        },
      ],
    });

    const page2 = makeTracks(6, 50);
    usePlayer.getState().appendContextTracks(page2, source);

    const updated = usePlayer.getState().queue;
    expect(updated).toHaveLength(55);
    expect(updated.every((e) => e.tier === 'context')).toBe(true);
    expect(updated.some((e) => e.track.videoId === 'vid-55')).toBe(true);

    // Turning shuffle off restores canonical playlist order across all appended tracks.
    usePlayer.getState().toggleShuffle();
    const unshuffledUpcomingIds = usePlayer.getState().queue.slice(1).map((e) => e.track.videoId);
    const page2Ids = page2.map((t) => t.videoId);
    for (const id of page2Ids) expect(unshuffledUpcomingIds).toContain(id);
    // Page 2 tracks follow page 1 tracks in canonical order.
    const lastPage1Pos = Math.max(
      ...page1
        .filter((t) => t.videoId !== usePlayer.getState().queue[0]!.track.videoId)
        .map((t) => unshuffledUpcomingIds.indexOf(t.videoId)),
    );
    const firstPage2Pos = Math.min(...page2Ids.map((id) => unshuffledUpcomingIds.indexOf(id)));
    expect(firstPage2Pos).toBeGreaterThan(lastPage1Pos);
  });

  it('drains continuation pages when shuffling a large playlist and re-shuffles without repeating the playing song', async () => {
    const page1 = makeTracks(1, 100);
    const page2 = makeTracks(101, 100);
    const page3 = makeTracks(201, 50);

    const nextPage3 = async (): Promise<Paged<Track[]>> => ({ data: page3, next: null });
    const nextPage2 = async (): Promise<Paged<Track[]>> => ({ data: page2, next: nextPage3 });

    const header: PlaylistPage = {
      id: 'VLLM',
      title: 'Liked Music',
      subtitle: 'Playlist',
      meta: '250 songs',
      description: null,
      thumbnail: null,
      artists: [],
      explicit: false,
      library: null,
      tracks: page1,
    };

    queryClient.setQueryData<InfiniteData<{ header: PlaylistPage | null; tracks: Track[]; next: (() => Promise<Paged<Track[]>>) | null }, unknown>>(
      playlistQuery('VLLM').queryKey,
      {
        pages: [{ header, tracks: page1, next: nextPage2 }],
        pageParams: [null],
      },
    );

    shuffleList(page1, { source });
    await vi.waitFor(() => {
      expect(usePlayer.getState().queue).toHaveLength(250);
    });

    const firstPlayingId = usePlayer.getState().queue[0]!.track.videoId;
    usePlayer.setState({
      nowPlaying: {
        videoId: firstPlayingId,
        title: 'Current',
        artist: 'Artist',
        artworkUrl: null,
        durationSec: 180,
        streamInfo: null,
        stream: null,
      },
    });

    // Ensure standalone drainPlaylist is a clean no-op once fully cached.
    await drainPlaylist('VLLM');

    const allDrained = queryClient.getQueryData<InfiniteData<{ header: PlaylistPage | null; tracks: Track[]; next: unknown }, unknown>>(
      playlistQuery('VLLM').queryKey,
    )!.pages.flatMap((p) => p.tracks);
    expect(allDrained).toHaveLength(250);

    // Hitting shuffle again draws from all 250 tracks and switches away from the current track.
    shuffleList(allDrained, { source });
    const secondPlayingId = usePlayer.getState().queue[0]!.track.videoId;
    expect(secondPlayingId).not.toBe(firstPlayingId);
    expect(usePlayer.getState().queue).toHaveLength(250);
  });
});
