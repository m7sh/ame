import { useMemo } from 'react';
import { useParams } from 'react-router';
import { AlbumActions, useTrackListControls } from '@/components/music/AlbumActions';
import { DetailHeader } from '@/components/music/DetailHeader';
import { playList, shuffleList } from '@/components/music/play';
import { Shelves } from '@/components/music/ShelfView';
import { LoadError, NeedsExtension } from '@/components/music/States';
import { TrackList } from '@/components/music/TrackList';
import { useAlbumMotion, useTrackMotion } from '@/data/apple/motionArt';
import { useAlbum, useYouTubeReady } from '@/data/music/queries';
import { useArtworkColor } from '@/lib/artworkColor';
import { usePageTint } from '@/lib/usePageTint';
import { AlbumSkeleton } from '@/skeletons/PageSkeletons';
import { usePlayer } from '@/state/player';
import { detailFooter } from './pageStyles';

/** An album (report §3): header, numbered tracks, footer, "more" shelves. */
export default function AlbumPage() {
  const id = decodeURIComponent(useParams().id ?? '');
  const { missing } = useYouTubeReady();
  const album = useAlbum(id);
  usePageTint(useArtworkColor(album.data?.thumbnail));
  const albumArtists = album.data?.artists.map((a) => a.name).join(', ') ?? '';
  const albumMotion = useAlbumMotion(album.data?.title, albumArtists);
  const nowPlaying = usePlayer((s) => s.nowPlaying);
  const activeSourceId = usePlayer((s) => (s.nowPlaying ? (s.queue[s.index]?.source?.id ?? null) : null));
  const activeAlbumName = usePlayer((s) => s.queue[s.index]?.track?.album?.name ?? null);
  const playingThisAlbum = Boolean(
    album.data &&
      nowPlaying &&
      (activeSourceId === album.data.id ||
        (activeAlbumName && activeAlbumName.trim().toLowerCase() === album.data.title.trim().toLowerCase())),
  );
  const trackMotion = useTrackMotion(
    playingThisAlbum ? nowPlaying?.title : null,
    playingThisAlbum ? (nowPlaying?.artist || albumArtists) : null,
    playingThisAlbum ? album.data?.title ?? null : null,
    playingThisAlbum ? nowPlaying?.videoId : null,
  );
  const motion = trackMotion ?? albumMotion;

  const data = album.data;
  const numberedTracks = useMemo(
    () => (data?.tracks ?? []).map((track, i) => (track.index != null ? track : { ...track, index: i + 1 })),
    [data?.tracks],
  );
  const controls = useTrackListControls(numberedTracks);

  if (missing) return <NeedsExtension />;
  if (album.isError) return <LoadError error={album.error} onRetry={() => void album.refetch()} />;
  if (!data) return <AlbumSkeleton />;

  const artists = data.artists.map((a) => a.name).join(', ');
  // Album tracks carry no artist or artwork of their own; the queue credits the album's.
  const context = {
    source: { title: data.title, type: 'album' as const, id: data.id },
    fallbackArtwork: data.thumbnail,
    fallbackArtists: data.artists,
  };

  return (
    <>
      <DetailHeader
        info={data}
        source={context.source}
        canPlay={controls.sortedTracks.length > 0}
        motion={motion}
        onPlay={() => playList(controls.sortedTracks, 0, context)}
        onShuffle={() => shuffleList(controls.sortedTracks, context)}
        rightActions={
          <AlbumActions
            albumId={data.id}
            albumTitle={data.title}
            tracks={controls.sortedTracks}
            context={context}
            sort={controls.sortOrder}
            onChangeSort={controls.setSortOrder}
            searchOpen={controls.searchOpen}
            searchQuery={controls.searchQuery}
            matchCount={controls.visibleTracks.length}
            totalCount={controls.sortedTracks.length}
            onOpenSearch={controls.openSearch}
            onSearchChange={controls.setSearchQuery}
            onCloseSearch={controls.closeSearch}
          />
        }
      />
      {controls.visibleTracks.length > 0 ? (
        <TrackList
          tracks={controls.visibleTracks}
          variant="album"
          fallbackArtwork={data.thumbnail}
          fallbackArtists={data.artists}
          source={context.source}
          onPlayTrack={
            controls.normalizedQuery
              ? (track) => {
                  const index = controls.playableTracks.findIndex(
                    (candidate) => candidate.videoId === track.videoId && candidate.index === track.index,
                  );
                  playList(controls.playableTracks, Math.max(0, index), context);
                }
              : undefined
          }
        />
      ) : (
        <div className="mx-(--body-gutter) py-10 text-center type-body text-secondary">
          No songs matching “{controls.searchQuery.trim()}”
        </div>
      )}
      <footer className={detailFooter}>
        <p>{data.subtitle}</p>
        <p>{data.meta}</p>
        {artists && <p>{artists}</p>}
      </footer>
      {data.more.length > 0 && (
        // "More By" and friends sit on the alternate shelf background (report §3, section--alternate).
        <div className="bg-shelf pb-5">
          <Shelves shelves={data.more} />
        </div>
      )}
    </>
  );
}
