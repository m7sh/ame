// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ArtistRef } from '@/data/music/types';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const portraits = vi.hoisted(() => ({ byId: {} as Record<string, string | null>, asked: [] as string[] }));

vi.mock('@/data/music/queries', () => ({
  useCachedArtist: (id: string) => {
    portraits.asked.push(id);
    const image = portraits.byId[id];
    return { data: image === undefined ? undefined : { heroImage: image } };
  },
}));

import { ArtistChoices } from './ArtistChoices';

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  portraits.byId = {};
  portraits.asked = [];
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const names = () => [...document.querySelectorAll('[role=menuitem]')].map((b) => b.textContent);
const rowButton = (name: string) =>
  [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((b) => b.textContent === name)!;
const click = (el: Element) => act(() => (el as HTMLElement).click());

const collaboration: ArtistRef[] = [
  { name: 'First Artist', id: 'UC_FIRST' },
  { name: 'Second Artist', id: 'UC_SECOND' },
];

describe('ArtistChoices', () => {
  it('lists every credited artist after Back', () => {
    act(() => root.render(<ArtistChoices artists={collaboration} onBack={() => {}} onPick={() => {}} />));
    expect(names()).toEqual(['Back', 'First Artist', 'Second Artist']);
  });

  it('shows each artist page picture when one is available', () => {
    portraits.byId = { UC_FIRST: 'https://example.com/first.jpg', UC_SECOND: 'https://example.com/second.jpg' };
    act(() => root.render(<ArtistChoices artists={collaboration} onBack={() => {}} onPick={() => {}} />));
    expect(document.querySelectorAll('img')).toHaveLength(2);
    expect(portraits.asked).toEqual(['UC_FIRST', 'UC_SECOND']);
  });

  it('falls back gracefully when an artist has no picture', () => {
    portraits.byId = { UC_FIRST: null, UC_SECOND: 'https://example.com/second.jpg' };
    act(() => root.render(<ArtistChoices artists={collaboration} onBack={() => {}} onPick={() => {}} />));
    expect(document.querySelectorAll('img')).toHaveLength(1);
    expect(rowButton('First Artist').querySelector('svg')).not.toBeNull();
  });

  it('handles a credit with no channel without asking for a page', () => {
    const artists = [{ name: 'Unknown Credit', id: null }, collaboration[1]!];
    act(() => root.render(<ArtistChoices artists={artists} onBack={() => {}} onPick={() => {}} />));
    expect(names()).toContain('Unknown Credit');
    expect(portraits.asked).not.toContain('');
    expect(rowButton('Unknown Credit').querySelector('svg')).not.toBeNull();
  });

  it('picks the first artist as itself', () => {
    const onPick = vi.fn();
    act(() => root.render(<ArtistChoices artists={collaboration} onBack={() => {}} onPick={onPick} />));
    click(rowButton('First Artist'));
    expect(onPick).toHaveBeenCalledWith(collaboration[0]);
  });

  it('picks another credited artist, not the first', () => {
    const onPick = vi.fn();
    act(() => root.render(<ArtistChoices artists={collaboration} onBack={() => {}} onPick={onPick} />));
    click(rowButton('Second Artist'));
    expect(onPick).toHaveBeenCalledWith(collaboration[1]);
    expect(onPick).not.toHaveBeenCalledWith(collaboration[0]);
  });

  it('goes back without navigating', () => {
    const onBack = vi.fn();
    const onPick = vi.fn();
    act(() => root.render(<ArtistChoices artists={collaboration} onBack={onBack} onPick={onPick} />));
    click(rowButton('Back'));
    expect(onBack).toHaveBeenCalledOnce();
    expect(onPick).not.toHaveBeenCalled();
  });
});
