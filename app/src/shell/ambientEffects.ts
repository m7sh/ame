import { create } from 'zustand';

export type AmbientEffectMode = 'auto' | 'embers' | 'fireflies' | 'snow' | 'starlight' | 'off';
export type AmbientIntensity = 'subtle' | 'normal' | 'vivid';
export type ResolvedAmbientMood = Exclude<AmbientEffectMode, 'auto' | 'off'>;

export interface AmbientEffectsPrefs {
  mode: AmbientEffectMode;
  intensity: AmbientIntensity;
  setMode: (mode: AmbientEffectMode) => void;
  setIntensity: (intensity: AmbientIntensity) => void;
}

const STORAGE_KEY = 'ame:ambient-effects';

const VALID_MODES = new Set<AmbientEffectMode>(['auto', 'embers', 'fireflies', 'snow', 'starlight', 'off']);
const VALID_INTENSITIES = new Set<AmbientIntensity>(['subtle', 'normal', 'vivid']);

function loadPrefs(): { mode: AmbientEffectMode; intensity: AmbientIntensity } {
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}') as {
      mode?: unknown;
      intensity?: unknown;
    };
    const mode = typeof raw.mode === 'string' && VALID_MODES.has(raw.mode as AmbientEffectMode)
      ? (raw.mode as AmbientEffectMode)
      : 'auto';
    const intensity =
      typeof raw.intensity === 'string' && VALID_INTENSITIES.has(raw.intensity as AmbientIntensity)
        ? (raw.intensity as AmbientIntensity)
        : 'normal';
    return { mode, intensity };
  } catch {
    return { mode: 'auto', intensity: 'normal' };
  }
}

function savePrefs(mode: AmbientEffectMode, intensity: AmbientIntensity): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ mode, intensity }));
  } catch {
    // Ignore storage errors in private or restricted environments.
  }
}

const initial = loadPrefs();

export const useAmbientEffects = create<AmbientEffectsPrefs>()((set, get) => ({
  mode: initial.mode,
  intensity: initial.intensity,
  setMode: (mode) => {
    savePrefs(mode, get().intensity);
    set({ mode });
  },
  setIntensity: (intensity) => {
    savePrefs(get().mode, intensity);
    set({ intensity });
  },
}));

const SNOW_RE = /\b(christmas|xmas|snow|snowfall|winter|frost|sleigh|carol|noel|solstice|december|blizzard|icicle|yuletide)\b/i;
const EMBER_RE = /\b(soundtrack|orchestra|orchestral|symphony|score|ost|potter|hogwarts|sorcerer|quidditch|diagon|prologue|overture|requiem|nocturne|ghibli|disney|fantasy|magic|candle|ember|flame|fire|fireplace|hearth|autumn|bonfire|medieval|celtic|suite|film|motion picture)\b/i;
const STAR_RE = /\b(star|stars|starlight|moon|moonlight|night|midnight|galaxy|cosmic|nebula|aurora|space|orbit|sky|constellation|lullaby|horizon|celestial|comet|meteor|twilight|astronomy|astral)\b/i;

export interface AmbientTrackHint {
  title?: string | null;
  artist?: string | null;
  album?: string | null;
}

/** Chooses a matching visual atmosphere from track metadata when mode is `'auto'`. */
export function pickAmbientMood(track: AmbientTrackHint | null | undefined): ResolvedAmbientMood {
  if (!track) return 'fireflies';
  const haystack = `${track.title ?? ''} ${track.artist ?? ''} ${track.album ?? ''}`;
  if (SNOW_RE.test(haystack)) return 'snow';
  if (EMBER_RE.test(haystack)) return 'embers';
  if (STAR_RE.test(haystack)) return 'starlight';
  return 'fireflies';
}

export function resolveAmbientEffect(
  mode: AmbientEffectMode,
  track: AmbientTrackHint | null | undefined,
): ResolvedAmbientMood | null {
  if (mode === 'off') return null;
  if (mode === 'auto') return pickAmbientMood(track);
  return mode;
}

export function parseRgbColor(input: string | null | undefined, fallback: [number, number, number]): [number, number, number] {
  if (!input) return fallback;
  const trimmed = input.trim();
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(trimmed);
  if (hex) {
    const raw = hex[1]!;
    if (raw.length === 3) {
      return [
        parseInt(raw[0]! + raw[0]!, 16),
        parseInt(raw[1]! + raw[1]!, 16),
        parseInt(raw[2]! + raw[2]!, 16),
      ];
    }
    return [
      parseInt(raw.slice(0, 2), 16),
      parseInt(raw.slice(2, 4), 16),
      parseInt(raw.slice(4, 6), 16),
    ];
  }
  const rgb = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/i.exec(trimmed);
  if (rgb) {
    return [
      Math.max(0, Math.min(255, Number(rgb[1]))),
      Math.max(0, Math.min(255, Number(rgb[2]))),
      Math.max(0, Math.min(255, Number(rgb[3]))),
    ];
  }
  return fallback;
}
