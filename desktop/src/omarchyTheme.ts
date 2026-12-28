import { existsSync, readFileSync, watch, type FSWatcher } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';

export interface OmarchyThemePalette {
  mode: 'dark' | 'light';
  accent: string;
  selection: string;
  muted: string;
  background: string;
  darkBackground: string;
  darkerBackground: string;
  lighterBackground: string;
  foreground: string;
  darkForeground: string;
  lightForeground: string;
  brightForeground: string;
  red: string;
  yellow: string;
  orange: string;
  green: string;
  cyan: string;
  blue: string;
  magenta: string;
  sourcePath: string;
}

const HEX_RE = /^#[0-9a-fA-F]{6}$/;

function candidatePaths(): string[] {
  const home = homedir();
  const stateHome = process.env.XDG_STATE_HOME || join(home, '.local', 'state');
  const configHome = process.env.XDG_CONFIG_HOME || join(home, '.config');
  return [
    join(stateHome, 'omarchy', 'current', 'theme', 'colors.toml'),
    join(configHome, 'omarchy', 'current', 'theme', 'colors.toml'),
  ];
}

function parseHex(map: Map<string, string>, key: string, fallback: string): string {
  const val = map.get(key);
  return val && HEX_RE.test(val) ? val.toLowerCase() : fallback;
}

export function parseOmarchyColorsToml(content: string, sourcePath: string): OmarchyThemePalette | null {
  const map = new Map<string, string>();
  for (const rawLine of content.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const match = /^([a-zA-Z0-9_]+)\s*=\s*["']([^"']+)["']/.exec(line);
    if (!match) continue;
    map.set(match[1]!, match[2]!.trim());
  }

  const background = parseHex(map, 'background', '');
  const foreground = parseHex(map, 'foreground', '');
  if (!background || !foreground) return null;

  const modeRaw = map.get('mode')?.toLowerCase();
  const mode: 'dark' | 'light' = modeRaw === 'light' ? 'light' : 'dark';
  const accent = parseHex(map, 'accent', parseHex(map, 'blue', foreground));
  const selection = parseHex(map, 'selection', parseHex(map, 'lighter_background', background));
  const muted = parseHex(map, 'muted', parseHex(map, 'dark_foreground', foreground));
  const darkBackground = parseHex(map, 'dark_background', background);
  const darkerBackground = parseHex(map, 'darker_background', darkBackground);
  const lighterBackground = parseHex(map, 'lighter_background', selection);
  const darkForeground = parseHex(map, 'dark_foreground', muted);
  const lightForeground = parseHex(map, 'light_foreground', foreground);
  const brightForeground = parseHex(map, 'bright_foreground', lightForeground);

  return {
    mode,
    accent,
    selection,
    muted,
    background,
    darkBackground,
    darkerBackground,
    lighterBackground,
    foreground,
    darkForeground,
    lightForeground,
    brightForeground,
    red: parseHex(map, 'red', '#e85f6f'),
    yellow: parseHex(map, 'yellow', accent),
    orange: parseHex(map, 'orange', '#ff8e7c'),
    green: parseHex(map, 'green', '#32d74b'),
    cyan: parseHex(map, 'cyan', accent),
    blue: parseHex(map, 'blue', accent),
    magenta: parseHex(map, 'magenta', accent),
    sourcePath,
  };
}

export function readOmarchyTheme(): OmarchyThemePalette | null {
  for (const filePath of candidatePaths()) {
    try {
      if (!existsSync(filePath)) continue;
      const content = readFileSync(filePath, 'utf8');
      const parsed = parseOmarchyColorsToml(content, filePath);
      if (parsed) return parsed;
    } catch {
      // Try next candidate path.
    }
  }
  return null;
}

/** Watches Omarchy's active theme directory and invokes [onChange] whenever the palette changes. */
export function watchOmarchyTheme(onChange: (palette: OmarchyThemePalette | null) => void): () => void {
  let watchers: FSWatcher[] = [];
  let timer: NodeJS.Timeout | null = null;
  let lastKey = JSON.stringify(readOmarchyTheme());

  const clearWatchers = () => {
    for (const w of watchers) {
      try {
        w.close();
      } catch {
        // Ignore close errors.
      }
    }
    watchers = [];
  };

  const attachWatchers = () => {
    clearWatchers();
    const dirs = new Set<string>();
    for (const filePath of candidatePaths()) {
      const themeDir = dirname(filePath);
      const currentDir = dirname(themeDir);
      if (existsSync(currentDir)) dirs.add(currentDir);
      if (existsSync(themeDir)) dirs.add(themeDir);
    }
    for (const dir of dirs) {
      try {
        watchers.push(
          watch(dir, { persistent: false }, () => {
            if (timer) clearTimeout(timer);
            timer = setTimeout(() => {
              const next = readOmarchyTheme();
              const nextKey = JSON.stringify(next);
              if (nextKey !== lastKey) {
                lastKey = nextKey;
                onChange(next);
                attachWatchers();
              }
            }, 80);
          }),
        );
      } catch {
        // Directory may be transient during a theme swap.
      }
    }
  };

  attachWatchers();

  return () => {
    if (timer) clearTimeout(timer);
    clearWatchers();
  };
}
