import { app, ipcMain, net, shell, type BrowserWindow } from 'electron';
import { spawn, type ChildProcess } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createWriteStream, existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import { chmod, copyFile, rename, rm } from 'node:fs/promises';
import { once } from 'node:events';
import { join } from 'node:path';
import { openExternally } from './windows';
import { LATEST_RELEASE_API, RELEASES_PAGE, readRelease, tagNamesVersion, UPDATE_REPO, type AvailableUpdate, type InstallKind } from './updateRelease';

/**
 * Software updates, as the Android app does them (AppUpdateChecker): the
 * latest release of TeamBitChord/BitChord-PC is checked shortly after launch
 * and every few hours while the app stays open, and the page asks the user
 * (app/src/shell/UpdateDialog.tsx). The installer for this machine is
 * downloaded into the app's own folder, checked against the size and SHA-256
 * GitHub published for it, and run:
 *
 * - Windows: the NSIS installer, silently, as an update; it closes the app,
 *   installs over it and starts it again.
 * - macOS: the DMG is opened and the app quits, so the new one can be dragged
 *   over it.
 * - Linux AppImage: the file replaces the running AppImage and the app restarts.
 * - Linux .deb: installs via pkexec apt-get when available (then restarts), or opens the package.
 * - Linux source install: runs update.sh in place (git pull + rebuild + icon refresh) and restarts.
 */

export type UpdateDownload =
  | { state: 'idle' }
  | { state: 'downloading'; fraction: number | null }
  | { state: 'ready' }
  | { state: 'failed'; message: string };

export interface UpdateSnapshot {
  currentVersion: string;
  available: AvailableUpdate | null;
  download: UpdateDownload;
  /** What Install does here, so the dialog can say so. */
  installKind: InstallKind;
}

type FromPage = (event: { sender: Electron.WebContents; senderFrame?: Electron.WebFrameMain | null }) => boolean;

const FIRST_CHECK_DELAY_MS = 10_000;
const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;
const PROGRESS_INTERVAL_MS = 150;

function detectSourceRepo(): string | null {
  if (app.isPackaged || process.platform !== 'linux') return null;
  const repoRoot = join(app.getAppPath(), '..');
  if (existsSync(join(repoRoot, 'update.sh')) && existsSync(join(repoRoot, '.git'))) return repoRoot;
  return null;
}

const sourceRepo: string | null = detectSourceRepo();
const installKind: InstallKind =
  process.platform === 'win32'
    ? 'nsis'
    : process.platform === 'darwin'
      ? 'dmg'
      : process.env.APPIMAGE
        ? 'appimage'
        : sourceRepo
          ? 'source'
          : 'deb';

let available: AvailableUpdate | null = null;
let download: UpdateDownload = { state: 'idle' };
let readyFile: string | null = null;
let abort: AbortController | null = null;
let updateProc: ChildProcess | null = null;
let updateCancelled = false;
let checking: Promise<void> | null = null;
let push: (snapshot: UpdateSnapshot) => void = () => {};

function buildUpdateEnv(): NodeJS.ProcessEnv {
  const home = process.env.HOME ?? '';
  const extraPaths = [
    home && join(home, '.local', 'share', 'mise', 'shims'),
    home && join(home, '.local', 'share', 'pnpm'),
    home && join(home, '.local', 'bin'),
    '/usr/local/bin',
    '/usr/bin',
    '/bin',
  ].filter(Boolean) as string[];
  const existing = (process.env.PATH ?? '').split(':').filter(Boolean);
  return {
    ...process.env,
    NO_COLOR: '1',
    PATH: [...new Set([...extraPaths, ...existing])].join(':'),
  };
}

function lastErrorLine(output: string, fallback: string): string {
  const lines = output
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  return lines.at(-1)?.slice(0, 220) || fallback;
}

function runSourceUpdate(): void {
  if (!sourceRepo || updateProc) return;
  const script = join(sourceRepo, 'update.sh');
  updateCancelled = false;
  setDownload({ state: 'downloading', fraction: null });

  let output = '';
  const append = (chunk: Buffer | string) => {
    output = (output + chunk.toString()).slice(-8192);
  };

  const child = spawn('bash', [script], {
    cwd: sourceRepo,
    env: buildUpdateEnv(),
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  updateProc = child;
  child.stdout?.on('data', append);
  child.stderr?.on('data', append);

  child.on('error', (error) => {
    if (updateProc === child) updateProc = null;
    if (updateCancelled) return;
    setDownload({ state: 'failed', message: error.message || 'Couldn’t start update.sh.' });
  });

  child.on('close', (code) => {
    if (updateProc === child) updateProc = null;
    if (updateCancelled) {
      updateCancelled = false;
      setDownload({ state: 'idle' });
      return;
    }
    if (code === 0) {
      if (/already up to date/i.test(output)) {
        setDownload({
          state: 'failed',
          message: 'No newer commits found on your current branch yet. Try again shortly or run ame --update.',
        });
        return;
      }
      app.relaunch({ execPath: process.execPath, args: process.argv.slice(1) });
      app.quit();
      return;
    }
    setDownload({ state: 'failed', message: lastErrorLine(output, `Update failed (exit ${code ?? 'unknown'}).`) });
  });
}

function hasSystemTool(name: string): boolean {
  return (process.env.PATH ?? '')
    .split(':')
    .filter(Boolean)
    .some((dir) => existsSync(join(dir, name)));
}

const updatesDir = () => join(app.getPath('userData'), 'updates');

function snapshot(): UpdateSnapshot {
  return { currentVersion: app.getVersion(), available, download, installKind };
}

/** The running version's own release notes, for the version number's "What's new" popup. */
export interface VersionNotes {
  version: string;
  notes: string | null;
  releaseUrl: string | null;
}

let notesCache: { version: string; at: number; value: VersionNotes } | null = null;
const NOTES_TTL_MS = 10 * 60 * 1000;

async function versionNotes(): Promise<VersionNotes | null> {
  const version = app.getVersion();
  if (notesCache && notesCache.version === version && Date.now() - notesCache.at < NOTES_TTL_MS) return notesCache.value;
  try {
    // The release tag is not the app version exactly (v1.11 for 1.11.0), so the
    // releases are matched by their numbers.
    const response = await net.fetch(`https://api.github.com/repos/${UPDATE_REPO}/releases?per_page=30`, {
      headers: { Accept: 'application/vnd.github+json', 'X-GitHub-Api-Version': '2022-11-28' },
      cache: 'no-store',
    });
    if (!response.ok) return null;
    const releases = (await response.json()) as unknown;
    if (!Array.isArray(releases)) return null;
    const release = releases.find(
      (raw): raw is Record<string, unknown> =>
        !!raw && typeof raw === 'object' && typeof (raw as Record<string, unknown>).tag_name === 'string' &&
        tagNamesVersion((raw as Record<string, unknown>).tag_name as string, version),
    );
    if (!release) return null;
    const value: VersionNotes = {
      version,
      notes: typeof release.body === 'string' && release.body.trim() ? release.body : null,
      releaseUrl: typeof release.html_url === 'string' ? release.html_url : null,
    };
    notesCache = { version, at: Date.now(), value };
    return value;
  } catch {
    // Offline or rate-limited: the popup says there is nothing to show and offers the releases page.
    return null;
  }
}

function setDownload(next: UpdateDownload): void {
  download = next;
  push(snapshot());
}

/** Asks GitHub for the latest release; a failed check changes nothing and the next one tries again. */
export function checkForUpdate(): Promise<void> {
  checking ??= (async () => {
    try {
      const response = await net.fetch(LATEST_RELEASE_API, {
        headers: { Accept: 'application/vnd.github+json', 'X-GitHub-Api-Version': '2022-11-28' },
        cache: 'no-store',
      });
      // 404: the repository has no release yet.
      if (!response.ok) return;
      const next = readRelease(await response.json(), app.getVersion(), installKind, process.arch);
      if (next?.version === available?.version && next?.asset?.url === available?.asset?.url) return;
      // A newer release than the one being downloaded, or none at all any more.
      if (download.state !== 'idle') cancelDownload();
      readyFile = null;
      available = next;
      download = { state: 'idle' };
      push(snapshot());
    } catch {
      // Offline or rate-limited: try again at the next check.
    } finally {
      checking = null;
    }
  })();
  return checking;
}

/** Leftovers from an earlier session: a finished installer is only ever offered by the session that downloaded it. */
function clearUpdatesDir(): void {
  const dir = updatesDir();
  if (!existsSync(dir)) return;
  for (const name of readdirSync(dir)) rmSync(join(dir, name), { force: true, recursive: true });
}

async function startDownload(): Promise<void> {
  if (installKind === 'source') {
    runSourceUpdate();
    return;
  }
  const update = available;
  const asset = update?.asset;
  if (!update || !asset || download.state === 'downloading') return;
  if (download.state === 'ready' && readyFile && existsSync(readyFile)) return;

  const controller = new AbortController();
  abort = controller;
  const dir = updatesDir();
  mkdirSync(dir, { recursive: true });
  const target = join(dir, asset.name);
  const partial = `${target}.part`;
  setDownload({ state: 'downloading', fraction: 0 });

  const out = createWriteStream(partial);
  try {
    const response = await net.fetch(asset.url, { signal: controller.signal, cache: 'no-store' });
    if (!response.ok || !response.body) throw new Error(`Download failed: HTTP ${response.status}`);
    const total = asset.size ?? (Number(response.headers.get('content-length')) || null);
    const hash = createHash('sha256');
    const reader = response.body.getReader();
    let written = 0;
    let lastReport = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      hash.update(value);
      written += value.byteLength;
      if (!out.write(value)) await once(out, 'drain');
      const now = Date.now();
      if (total && now - lastReport >= PROGRESS_INTERVAL_MS) {
        lastReport = now;
        setDownload({ state: 'downloading', fraction: Math.min(written / total, 1) });
      }
    }
    await new Promise<void>((resolve, reject) => out.end((error?: Error | null) => (error ? reject(error) : resolve())));
    if (asset.size !== null && written !== asset.size) throw new Error('The download is incomplete. Try again.');
    if (asset.sha256 && hash.digest('hex') !== asset.sha256) throw new Error('The download failed its SHA-256 check.');
    await rm(target, { force: true });
    await rename(partial, target);
    if (available !== update) return;
    readyFile = target;
    setDownload({ state: 'ready' });
  } catch (error) {
    out.destroy();
    await rm(partial, { force: true }).catch(() => {});
    if (available !== update) return;
    if (controller.signal.aborted) setDownload({ state: 'idle' });
    else setDownload({ state: 'failed', message: error instanceof Error ? error.message : 'Download failed' });
  } finally {
    if (abort === controller) abort = null;
  }
}

function cancelDownload(): void {
  if (updateProc) {
    updateCancelled = true;
    updateProc.kill('SIGTERM');
    return;
  }
  abort?.abort();
  abort = null;
  if (download.state === 'downloading') setDownload({ state: 'idle' });
}

/** Runs the downloaded installer for this kind of install. Returns false if there is nothing to install. */
async function install(): Promise<boolean> {
  if (installKind === 'source') {
    runSourceUpdate();
    return true;
  }
  const file = readyFile;
  if (download.state !== 'ready' || !file || !existsSync(file)) return false;
  // A development run isn't installed anywhere: show the file instead of installing over the real app.
  if (!app.isPackaged) {
    shell.showItemInFolder(file);
    return true;
  }
  switch (installKind) {
    case 'nsis':
      // What electron-updater passes: install silently as an update, then start the app again.
      spawn(file, ['--updated', '/S', '--force-run'], { detached: true, stdio: 'ignore' }).unref();
      app.quit();
      return true;
    case 'dmg': {
      const error = await shell.openPath(file);
      if (error) throw new Error(error);
      app.quit();
      return true;
    }
    case 'appimage': {
      const current = process.env.APPIMAGE;
      if (!current) return false;
      const staged = `${current}.update`;
      await copyFile(file, staged);
      await chmod(staged, 0o755);
      await rename(staged, current);
      app.relaunch({ execPath: current, args: process.argv.slice(1) });
      app.quit();
      return true;
    }
    case 'deb': {
      if (hasSystemTool('pkexec') && hasSystemTool('apt-get')) {
        await new Promise<void>((resolve, reject) => {
          let stderr = '';
          const child = spawn('pkexec', ['apt-get', 'install', '-y', file], {
            stdio: ['ignore', 'ignore', 'pipe'],
          });
          child.stderr?.on('data', (chunk: Buffer | string) => {
            stderr = (stderr + chunk.toString()).slice(-4096);
          });
          child.on('error', reject);
          child.on('close', (code) => {
            if (code === 0) resolve();
            else reject(new Error(lastErrorLine(stderr, `Package install failed (exit ${code ?? 'unknown'}).`)));
          });
        });
        app.relaunch({ execPath: process.execPath, args: process.argv.slice(1) });
        app.quit();
        return true;
      }
      const error = await shell.openPath(file);
      if (error) throw new Error(error);
      return true;
    }
  }
}

/** The page's door to updates (preload.ts's `bitchordDesktop.updates`), and the checks themselves. */
export function serveUpdates(window: () => BrowserWindow | null, fromPage: FromPage): void {
  push = (value) => {
    const contents = window()?.webContents;
    if (contents && !contents.isDestroyed()) contents.send('bitchord-update:event', value);
  };

  ipcMain.handle('bitchord-update:snapshot', (event) => (fromPage(event) ? snapshot() : null));
  ipcMain.handle('bitchord-update:check', async (event) => {
    if (!fromPage(event)) return null;
    await checkForUpdate();
    return snapshot();
  });
  ipcMain.handle('bitchord-update:download', (event) => {
    if (fromPage(event)) void startDownload();
  });
  ipcMain.handle('bitchord-update:cancel', (event) => {
    if (fromPage(event)) cancelDownload();
  });
  ipcMain.handle('bitchord-update:install', async (event) => {
    if (!fromPage(event)) return false;
    try {
      return await install();
    } catch (error) {
      setDownload({ state: 'failed', message: error instanceof Error ? error.message : 'Couldn’t start the installer' });
      return false;
    }
  });
  ipcMain.handle('bitchord-update:open-release', (event) => {
    if (fromPage(event)) openExternally(available?.releaseUrl ?? RELEASES_PAGE);
  });
  ipcMain.handle('bitchord-update:notes', (event) => (fromPage(event) ? versionNotes() : null));

  try {
    clearUpdatesDir();
  } catch {
    // A file still held open; it's replaced by the next download.
  }
  setTimeout(() => void checkForUpdate(), FIRST_CHECK_DELAY_MS);
  setInterval(() => void checkForUpdate(), CHECK_INTERVAL_MS).unref();
}
