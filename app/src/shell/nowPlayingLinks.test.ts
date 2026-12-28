import { beforeEach, describe, expect, it, vi } from 'vitest';
import { queryClient } from '@/lib/queryClient';

const api = vi.hoisted(() => ({
  fetchTrackLinks: vi.fn(),
  findArtistPageId: vi.fn(),
}));

vi.mock('@/data/music/api', () => ({
  fetchTrackLinks: api.fetchTrackLinks,
  findArtistPageId: api.findArtistPageId,
}));

import { artistPageFor } from './nowPlayingLinks';

beforeEach(() => {
  queryClient.clear();
  api.fetchTrackLinks.mockReset();
  api.findArtistPageId.mockReset();
});

describe('artistPageFor', () => {
  it('opens a linked channel directly, without a lookup', async () => {
    await expect(artistPageFor('video-direct', { name: 'Linked', id: 'UC_LINKED' })).resolves.toBe(
      '/artist/UC_LINKED',
    );
    expect(api.fetchTrackLinks).not.toHaveBeenCalled();
    expect(api.findArtistPageId).not.toHaveBeenCalled();
  });

  it('uses the watch entry channel that answers to the exact name', async () => {
    api.fetchTrackLinks.mockResolvedValue({
      artists: [
        { name: 'Near Match', id: 'UC_NEAR' },
        { name: 'Exact Name', id: 'UC_EXACT' },
      ],
    });
    await expect(artistPageFor('video-linked', { name: 'Exact Name', id: null })).resolves.toBe(
      '/artist/UC_EXACT',
    );
    expect(api.findArtistPageId).not.toHaveBeenCalled();
  });

  it('falls back to an exact artist search', async () => {
    api.fetchTrackLinks.mockResolvedValue({ artists: [] });
    api.findArtistPageId.mockResolvedValue('UC_FOUND');
    await expect(artistPageFor('video-search', { name: 'Some Artist', id: null })).resolves.toBe(
      '/artist/UC_FOUND',
    );
    expect(api.findArtistPageId).toHaveBeenCalledWith('Some Artist');
  });

  it('opens the name search when nothing answers to it', async () => {
    api.fetchTrackLinks.mockResolvedValue({ artists: [] });
    api.findArtistPageId.mockResolvedValue(null);
    await expect(artistPageFor('video-none', { name: 'Nobody Known', id: null })).resolves.toBe(
      '/search?q=Nobody%20Known',
    );
  });

  it('survives a failed watch-entry lookup', async () => {
    api.fetchTrackLinks.mockRejectedValue(new Error('offline'));
    api.findArtistPageId.mockResolvedValue(null);
    await expect(artistPageFor('video-offline', { name: 'Offline Artist', id: null })).resolves.toBe(
      '/search?q=Offline%20Artist',
    );
  });
});
