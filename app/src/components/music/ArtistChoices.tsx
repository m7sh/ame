import { ChevronLeft } from 'lucide-react';
import { MenuHeader, MenuItem, MenuSeparator } from '@/components/Menu';
import { ArtistIcon } from '@/components/icons/MenuIcons';
import { useCachedArtist } from '@/data/music/queries';
import type { ArtistRef } from '@/data/music/types';
import { Artwork } from './Artwork';

/**
 * The artist's page picture when that page is already cached, else the glyph. Opening
 * the picker never fetches: a full artist page per collaborator for a 20px avatar costs
 * too much on a slow connection.
 */
function ArtistPortrait({ id }: { id: string }) {
  const artist = useCachedArtist(id);
  const src = artist.data?.heroImage ?? null;
  if (!src) return <ArtistIcon size={17} />;
  return <Artwork src={src} displayWidth={20} radius={9_999} className="size-5" eager />;
}

function ArtistAvatar({ artist }: { artist: ArtistRef }) {
  return artist.id ? <ArtistPortrait id={artist.id} /> : <ArtistIcon size={17} />;
}

/**
 * Which credited artist of a collaboration to open, as a submenu of the track
 * menu. The phone shows this as a dialog (ArtistPickerDialog.kt); here it is
 * the same in-menu step as "Add to playlist" and "Sleep timer", so the menu's
 * own keyboard handling and dismissal apply. Each row is a credit's name and,
 * once its page answers, that page's picture.
 */
export function ArtistChoices({
  artists,
  onBack,
  onPick,
}: {
  artists: ArtistRef[];
  onBack: () => void;
  onPick: (artist: ArtistRef) => void;
}) {
  return (
    <>
      <MenuItem icon={<ChevronLeft size={14} />} onSelect={onBack}>
        Back
      </MenuItem>
      <MenuSeparator />
      <MenuHeader>Open artist</MenuHeader>
      {artists.map((artist, index) => (
        <MenuItem
          key={`${artist.id ?? artist.name}-${index}`}
          icon={<ArtistAvatar artist={artist} />}
          onSelect={() => onPick(artist)}
        >
          {artist.name}
        </MenuItem>
      ))}
    </>
  );
}
