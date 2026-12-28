import { mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

let musicDir = '';
let userDataDir = '';
let failMusicWrite = false;

vi.mock('electron', () => ({
  app: {
    getPath: (name: string) => (name === 'music' ? musicDir : userDataDir),
  },
}));

vi.mock('node:fs', async () => {
  const actual = await vi.importActual<typeof import('node:fs')>('node:fs');
  return {
    ...actual,
    writeFileSync: ((file: Parameters<typeof actual.writeFileSync>[0], ...rest: unknown[]) => {
      if (failMusicWrite && String(file).startsWith(musicDir)) {
        throw Object.assign(new Error(`ENOENT: no such file or directory, open '${String(file)}'`), { code: 'ENOENT' });
      }
      return (actual.writeFileSync as (...args: unknown[]) => unknown)(file, ...rest);
    }) as typeof actual.writeFileSync,
  };
});

beforeEach(() => {
  musicDir = mkdtempSync(join(tmpdir(), 'bitchord-cfg-music-'));
  userDataDir = mkdtempSync(join(tmpdir(), 'bitchord-cfg-user-'));
  failMusicWrite = false;
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  rmSync(musicDir, { recursive: true, force: true });
  rmSync(userDataDir, { recursive: true, force: true });
});

describe('configStore', () => {
  it('writes settings to Music/BitChord/config/settings.json on flush', async () => {
    const { configFlush, configGet, configSet } = await import('./configStore');
    configSet({ theme: 'dark', volume: 0.8 });
    configFlush();

    const disk = JSON.parse(readFileSync(join(musicDir, 'BitChord', 'config', 'settings.json'), 'utf8'));
    expect(disk).toEqual({ theme: 'dark', volume: 0.8 });
    expect(configGet()).toEqual({ theme: 'dark', volume: 0.8 });
  });

  it('falls back to userData/config/settings.json without throwing when Music write raises ENOENT in timer', async () => {
    failMusicWrite = true;
    const { configSet } = await import('./configStore');
    configSet({ quality: 'high' });

    expect(() => vi.advanceTimersByTime(300)).not.toThrow();

    const fallbackFile = join(userDataDir, 'config', 'settings.json');
    expect(JSON.parse(readFileSync(fallbackFile, 'utf8'))).toEqual({ quality: 'high' });

    vi.resetModules();
    const reloaded = await import('./configStore');
    expect(reloaded.configGet()).toEqual({ quality: 'high' });
  });

  it('does not throw from timer flush even when both Music and userData writes fail', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    // Put a regular file at userData/config so mkdirSync fails too.
    writeFileSync(join(userDataDir, 'config'), 'blocked');
    failMusicWrite = true;

    const { configSet } = await import('./configStore');
    configSet({ offline: true });

    expect(() => vi.advanceTimersByTime(300)).not.toThrow();
    expect(errSpy).toHaveBeenCalled();
    errSpy.mockRestore();
  });

  it('prefers the newer config file when both primary and fallback exist', async () => {
    const primaryFile = join(musicDir, 'BitChord', 'config', 'settings.json');
    const fallbackFile = join(userDataDir, 'config', 'settings.json');
    mkdirSync(join(musicDir, 'BitChord', 'config'), { recursive: true });
    mkdirSync(join(userDataDir, 'config'), { recursive: true });
    writeFileSync(primaryFile, JSON.stringify({ theme: 'dark' }));
    writeFileSync(fallbackFile, JSON.stringify({ theme: 'light' }));
    const oldTime = new Date(1_700_000_000_000);
    const newTime = new Date(1_700_000_100_000);
    utimesSync(primaryFile, oldTime, oldTime);
    utimesSync(fallbackFile, newTime, newTime);

    const { configGet } = await import('./configStore');
    expect(configGet()).toEqual({ theme: 'light' });
  });

  it('does not throw from FileStorage debounced flush when disk write fails', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    const { FileStorage } = await import('./storage');
    const blocked = join(userDataDir, 'storage-dir');
    writeFileSync(blocked, 'file-not-dir');
    const store = new FileStorage(join(blocked, 'bitchord-desktop.json'));
    await store.set({ closeToTray: false });

    expect(() => vi.advanceTimersByTime(300)).not.toThrow();
    expect(errSpy).toHaveBeenCalled();
    errSpy.mockRestore();
  });
});
