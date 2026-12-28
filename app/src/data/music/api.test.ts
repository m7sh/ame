import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { Parser } from 'youtubei.js';

const executeMock = vi.fn();

vi.mock('@/playback/youtube/innertube', () => ({
  getInnertube: vi.fn(),
  getMusicClient: vi.fn(async () => ({ actions: { execute: executeMock } })),
  getSignedInnertube: vi.fn(),
}));

import { fetchHome } from './api';

const homeFixture = JSON.parse(
  readFileSync(fileURLToPath(new URL('../../../../fixtures/innertube/browse-home.json', import.meta.url)), 'utf8'),
);

describe('fetchHome', () => {
  beforeEach(() => {
    executeMock.mockReset();
  });

  it('loads home shelves and continuations even when MusicGridCarouselShelfView is present', async () => {
    const firstPage = structuredClone(homeFixture);
    const carousel =
      firstPage.contents.singleColumnBrowseResultsRenderer.tabs[0].tabRenderer.content.sectionListRenderer.contents[0];
    firstPage.contents.singleColumnBrowseResultsRenderer.tabs[0].tabRenderer.content.sectionListRenderer.contents.unshift({
      musicGridCarouselShelfViewModel: {
        header: { sectionHeaderViewModel: { headline: { content: 'Speed dial' } } },
        contents: [{ unknownGridItemViewModel: { title: 'Ignored' } }],
      },
    });

    const secondPage = {
      continuationContents: {
        sectionListContinuation: {
          contents: [
            {
              musicGridCarouselShelfViewModel: {
                header: { sectionHeaderViewModel: { headline: { content: 'More' } } },
                contents: [{ unknownGridItemViewModel: { title: 'Ignored' } }],
              },
            },
            carousel,
          ],
        },
      },
    };

    executeMock
      .mockResolvedValueOnce(Parser.parseResponse(firstPage))
      .mockResolvedValueOnce(Parser.parseResponse(secondPage));

    const page1 = await fetchHome();
    expect(executeMock).toHaveBeenCalledWith('/browse', { browseId: 'FEmusic_home', client: 'YTMUSIC', parse: true });
    expect(page1.data.length).toBeGreaterThan(1);
    expect(page1.next).not.toBeNull();

    const page2 = await page1.next!();
    expect(executeMock).toHaveBeenNthCalledWith(2, '/browse', {
      continuation: expect.any(String),
      client: 'YTMUSIC',
      parse: true,
    });
    expect(page2.data.length).toBe(1);
    expect(page2.next).toBeNull();
  });
});
