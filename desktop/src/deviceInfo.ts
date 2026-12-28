import { readFileSync } from 'node:fs';
import os from 'node:os';

export interface DeviceLabelInput {
  platform?: NodeJS.Platform;
  release?: string;
  arch?: string;
  macSystemVersion?: string;
  linuxOsRelease?: string | null;
}

/** Parses `/etc/os-release` key=value lines into an unquoted lookup map. */
function parseLinuxOsRelease(raw: string): Record<string, string> {
  const fields: Record<string, string> = {};
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    const eq = trimmed.indexOf('=');
    if (eq <= 0) continue;
    const key = trimmed.slice(0, eq).trim();
    let value = trimmed.slice(eq + 1).trim();
    if ((value.startsWith('"') && value.endsWith('"')) || (value.startsWith("'") && value.endsWith("'"))) {
      value = value.slice(1, -1);
    }
    fields[key] = value;
  }
  return fields;
}

function readLinuxOsRelease(): string | null {
  try {
    return readFileSync('/etc/os-release', 'utf8');
  } catch {
    return null;
  }
}

function formatLinuxLabel(release: string, osReleaseRaw: string | null | undefined): string {
  const fields = osReleaseRaw ? parseLinuxOsRelease(osReleaseRaw) : {};
  const normalize = (s: string | undefined) => (s ?? '').trim().toLowerCase().replace(/\s+/g, '-');
  const distro = normalize(fields.ID || fields.NAME);
  const codename = normalize(fields.VERSION_CODENAME);
  const version = (fields.VERSION_ID ?? '').trim().replace(/\s+/g, '-');
  const parts = [
    'Linux',
    ...(distro && distro !== 'linux' ? [distro] : []),
    ...(codename ? [codename] : []),
    ...(version ? [version] : []),
  ];
  if (parts.length > 1) return parts.join('-');
  return release ? `Linux-${release}` : 'Linux';
}

/** Formats a concise OS/version tag (`Windows-11 (26300)`, `macOS-15.3.1`, `Linux-ubuntu-noble-24.04`). */
export function formatDeviceLabel({
  platform = process.platform,
  release = os.release(),
  macSystemVersion,
  linuxOsRelease,
}: DeviceLabelInput = {}): string {
  if (platform === 'win32') {
    const parts = release.split('.');
    const major = parts[0] ? Number(parts[0]) : NaN;
    const build = parts[2] ? Number(parts[2]) : NaN;
    if (major === 10 && Number.isFinite(build)) {
      return `Windows-${build >= 22000 ? '11' : '10'} (${build})`;
    }
    return release ? `Windows-${release}` : 'Windows';
  }
  if (platform === 'darwin') {
    const ver = macSystemVersion?.trim() || release;
    return ver ? `macOS-${ver}` : 'macOS';
  }
  if (platform === 'linux') {
    const raw = linuxOsRelease === undefined ? readLinuxOsRelease() : linuxOsRelease;
    return formatLinuxLabel(release, raw);
  }
  return release ? `${platform}-${release}` : platform;
}

/** Formats the `[BITCHORD DESKTOP ...]` header prepended to copied debug logs. */
export function formatDesktopLogHeading(appVersion: string, input: DeviceLabelInput = {}): string {
  const arch = input.arch ?? process.arch;
  const label = formatDeviceLabel(input);
  const parts = [label, ...(appVersion ? [`v${appVersion}`] : []), ...(arch ? [arch] : [])];
  return `[BITCHORD DESKTOP ${parts.join(' | ')}]`;
}

/** Detects the current desktop machine's log heading once in the Electron main process. */
export function detectDesktopLogHeading(appVersion: string): string {
  const getSysVer = (process as NodeJS.Process & { getSystemVersion?: () => string }).getSystemVersion;
  const macSystemVersion = process.platform === 'darwin' && typeof getSysVer === 'function' ? getSysVer() : undefined;
  return formatDesktopLogHeading(appVersion, { macSystemVersion });
}
