// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { UpdateSnapshot } from '@/desktop';

const { updates, emit } = vi.hoisted(() => {
  let listener: ((snapshot: UpdateSnapshot) => void) | null = null;
  return {
    updates: {
      snapshot: vi.fn(async () => null as UpdateSnapshot | null),
      check: vi.fn(),
      download: vi.fn(async () => {}),
      cancel: vi.fn(async () => {}),
      install: vi.fn(async () => true),
      openRelease: vi.fn(async () => {}),
      onChange: vi.fn((callback: (snapshot: UpdateSnapshot) => void) => {
        listener = callback;
        return () => {
          listener = null;
        };
      }),
    },
    emit: (snapshot: UpdateSnapshot) => listener?.(snapshot),
  };
});

vi.mock('@/desktop', () => ({ desktop: { platform: 'win32', updates, openExternal: vi.fn() } }));

const { SoftwareUpdateHost } = await import('./UpdateDialog');
const { parseBlocks } = await import('./ReleaseNotes');
const { openUpdateDialog, resetSoftwareUpdateForTests } = await import('./softwareUpdate');

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;

const snapshot = (download: UpdateSnapshot['download'] = { state: 'idle' }, version = '1.12'): UpdateSnapshot => ({
  currentVersion: '1.11.0',
  installKind: 'nsis',
  download,
  available: {
    version,
    releaseUrl: `https://github.com/TeamBitChord/BitChord-PC/releases/tag/v${version}`,
    notes: '## Fixes\n- **Bit-Perfect** works again\n- See https://example.com',
    asset: { name: `BitChord-${version}.0-win-x64.exe`, url: 'https://example.com/a.exe', size: 1, sha256: null },
  },
});

beforeEach(() => {
  resetSoftwareUpdateForTests();
  vi.clearAllMocks();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => root.render(<SoftwareUpdateHost />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const dialog = () => document.querySelector('[role=alertdialog]');
const button = (label: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === label)!;
const click = (el: Element) => act(() => (el as HTMLElement).click());
const push = (value: UpdateSnapshot) => act(() => emit(value));

describe('SoftwareUpdateHost', () => {
  it('stays hidden until a newer release is found', () => {
    expect(dialog()).toBeNull();
  });

  it('asks when an update is found, with the release notes', () => {
    push(snapshot());
    expect(dialog()?.textContent).toContain('Software Update');
    expect(dialog()?.textContent).toContain('ame 1.12 is available to download. You have 1.11.0.');
    expect(dialog()?.querySelector('strong')?.textContent).toBe('Bit-Perfect');
    click(button('Download Now'));
    expect(updates.download).toHaveBeenCalledOnce();
  });

  it('shows progress while downloading, and Cancel stops it', () => {
    push(snapshot({ state: 'downloading', fraction: 0.4 }));
    expect(dialog()?.textContent).toContain('Downloading ame 1.12…');
    expect(document.querySelector('[role=progressbar]')?.getAttribute('aria-valuenow')).toBe('40');
    click(button('Cancel'));
    expect(updates.cancel).toHaveBeenCalledOnce();
  });

  it('offers Install Now once downloaded', () => {
    push(snapshot({ state: 'ready' }));
    expect(dialog()?.textContent).toContain('ame will close, update and open again.');
    click(button('Install Now'));
    expect(updates.install).toHaveBeenCalledOnce();
  });

  it('offers Try Again and the release page after a failure', () => {
    push(snapshot({ state: 'failed', message: 'The download failed its SHA-256 check.' }));
    expect(dialog()?.textContent).toContain('The download failed its SHA-256 check.');
    click(button('Open Releases Page'));
    expect(updates.openRelease).toHaveBeenCalledOnce();
    click(button('Try Again'));
    expect(updates.download).toHaveBeenCalledOnce();
  });

  it('asks once per release: Remind Me Later holds until a newer one, and the sidebar reopens it', () => {
    push(snapshot());
    click(button('Remind Me Later'));
    expect(dialog()).toBeNull();
    push(snapshot({ state: 'idle' }));
    expect(dialog()).toBeNull();
    act(() => openUpdateDialog());
    expect(dialog()).not.toBeNull();
    click(button('Remind Me Later'));
    push(snapshot({ state: 'idle' }, '1.13'));
    expect(dialog()?.textContent).toContain('ame 1.13');
  });

  it('runs in-place update directly for source installs', () => {
    const sourceSnap = (download: UpdateSnapshot['download'] = { state: 'idle' }): UpdateSnapshot => ({
      currentVersion: '1.0.0',
      installKind: 'source',
      download,
      available: {
        version: '1.0.1',
        releaseUrl: 'https://github.com/m7sh/ame/releases/tag/v1.0.1',
        notes: '- Fix updater',
        asset: null,
      },
    });
    push(sourceSnap());
    expect(dialog()?.textContent).toContain('ame will pull the latest update, rebuild and restart automatically.');
    click(button('Update & Restart'));
    expect(updates.install).toHaveBeenCalledOnce();
    expect(updates.download).not.toHaveBeenCalled();

    push(sourceSnap({ state: 'downloading', fraction: null }));
    expect(dialog()?.textContent).toContain('Updating ame 1.0.1 and rebuilding…');

    push(sourceSnap({ state: 'failed', message: 'Build failed' }));
    expect(dialog()?.textContent).toContain('Couldn’t update ame 1.0.1.');
    click(button('Try Again'));
    expect(updates.install).toHaveBeenCalledTimes(2);
  });
});

describe('parseBlocks', () => {
  it('reads headings, lists and paragraphs, and drops HTML comments', () => {
    expect(parseBlocks("<!-- template -->\n## What's Changed\n* One\n* Two\n  continued\n\nFull text\nhere")).toEqual([
      { kind: 'heading', text: "What's Changed" },
      { kind: 'list', items: ['One', 'Two continued'] },
      { kind: 'paragraph', text: 'Full text here' },
    ]);
  });
});
