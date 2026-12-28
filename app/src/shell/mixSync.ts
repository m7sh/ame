/**
 * Shared Automix / crossfade animation clock and DOM drivers, keeping the
 * full-screen "Mixing" text, miniplayer "Mixing" badge, seek bar pulse, and
 * floating player pill glow phase-locked together.
 */

/** How long the fill takes to glide out to full width, and back, around a blend. */
const COVER_SEC = 0.7;
/** How long the beat pulse takes to swell in as a blend starts and settle as it ends. */
const PULSE_FADE_SEC = 0.9;
/** Opacity between beats, as a share of the fill's own: low enough to read, never gone. */
const PULSE_REST = 0.1;
/** Share of the remaining phase error corrected each frame; small enough to be invisible. */
const PHASE_PULL = 0.06;
/** Breathing period when the mix's tempo isn't known. */
const BREATH_SEC = 1.8;
/** Center-outward water-ripple period when no beat grid is active (crossfades). */
export const RIPPLE_FALLBACK_SEC = 1.5;
/** Beats spanned by one center-outward ripple cycle when beat-locked. */
const BEATS_PER_RIPPLE = 2;

/** Characters of "Mixing" with normalized center-outward wave lags (0 / 110ms / 220ms over 1.5s). */
export const MIXING_CHARS = [
  { ch: 'M', lag: 220 / 1500 },
  { ch: 'i', lag: 110 / 1500 },
  { ch: 'x', lag: 0 },
  { ch: 'i', lag: 0 },
  { ch: 'n', lag: 110 / 1500 },
  { ch: 'g', lag: 220 / 1500 },
] as const;

/** The FastOutSlowIn-like ease the phone's tweens use, over a linear 0..1. */
export const mixEase = (x: number) => x * x * (3 - 2 * x);

/** A breath on each beat: a raised cosine squared, peaking on the beat. */
const beatShape = (phase: number) => {
  const c = 0.5 + 0.5 * Math.cos(2 * Math.PI * phase);
  return c * c;
};

export interface MixPulseState {
  cover: number;
  depth: number;
  phase: number;
  ripple: number;
  locked: boolean;
  rateInit: boolean;
  lastBeat: number;
  beatRate: number;
  last: number | null;
}

export interface MixFrame {
  cover: number;
  depth: number;
  alpha: number;
  ripplePhase: number;
  active: boolean;
  qualityFade: number;
  mixFade: number;
}

export function createMixPulse(): MixPulseState {
  return {
    cover: 0,
    depth: 0,
    phase: 0,
    ripple: 0,
    locked: false,
    rateInit: false,
    lastBeat: 0,
    beatRate: 1 / 0.6,
    last: null,
  };
}

function wrap01(x: number): number {
  const r = x % 1;
  return r < 0 ? r + 1 : r;
}

/**
 * Advances one frame of the mix pulse: the seek fill expands across the bar
 * while a blend runs, breathes on the beat (or 1.8s fallback), and drives a
 * phase-locked center-outward ripple peaking on every second downbeat (or 1.5s
 * fallback for crossfades).
 */
export function stepMixPulse(
  p: MixPulseState,
  now: number,
  beat: { phase: number | null } | null,
  paused: boolean,
): MixFrame {
  const dt = p.last === null ? 0 : Math.min(0.1, Math.max(0, (now - p.last) / 1000));
  p.last = now;
  p.cover = Math.min(1, Math.max(0, p.cover + (beat ? dt : -dt) / COVER_SEC));
  p.depth = Math.min(1, Math.max(0, p.depth + (beat && !paused ? dt : -dt) / PULSE_FADE_SEC));

  if (beat?.phase != null) {
    if (!p.locked) {
      p.phase = beat.phase;
      p.lastBeat = beat.phase;
      p.ripple = wrap01(beat.phase / BEATS_PER_RIPPLE + 0.25);
      p.locked = true;
      p.rateInit = false;
    } else {
      if (dt > 0) {
        const measured = wrap01(beat.phase - p.lastBeat);
        if (measured > 0 && measured < 0.5) {
          const instantRate = Math.min(4, Math.max(0.5, measured / dt));
          p.beatRate = p.rateInit ? p.beatRate * 0.85 + instantRate * 0.15 : instantRate;
          p.rateInit = true;
        }
      }
      p.lastBeat = beat.phase;
      const freeStep = dt * p.beatRate;
      p.phase += freeStep;
      const error = ((((beat.phase - p.phase) % 1) + 1.5) % 1) - 0.5;
      const totalStep = freeStep + error * PHASE_PULL;
      p.phase += error * PHASE_PULL;
      p.ripple = wrap01(p.ripple + totalStep / BEATS_PER_RIPPLE);
    }
  } else {
    p.phase += dt / BREATH_SEC;
    p.ripple = wrap01(p.ripple + dt / RIPPLE_FALLBACK_SEC);
    // No beat to follow, whether a crossfade (no phase) or no blend at all: the next blend
    // re-locks to its own beat and measures its own tempo, rather than keeping this one's.
    p.locked = false;
    p.rateInit = false;
  }
  p.phase = wrap01(p.phase);

  const cover = mixEase(p.cover);
  const depth = mixEase(p.depth);
  const pulsed = PULSE_REST + (1 - PULSE_REST) * beatShape(p.phase);
  const active = p.cover > 0 || p.depth > 0;
  // Stage quality badge out (cover 0..0.42) before "Mixing" fades in (cover 0.45..1) so they never overlap.
  const qualityFade = active ? mixEase(Math.max(0, Math.min(1, 1 - cover / 0.42))) : 1;
  const mixFade = active ? mixEase(Math.max(0, Math.min(1, (cover - 0.45) / 0.55))) : 0;
  return { cover, depth, alpha: 1 + (pulsed - 1) * depth, ripplePhase: p.ripple, active, qualityFade, mixFade };
}

// ---- Shared clock & subscriber hub across mounted player chrome ---------------------------

type MixFrameListener = (frame: MixFrame) => void;

const sharedPulse = createMixPulse();
let sharedConsumers = 0;
let lastFrameNow: number | null = null;
let lastFrame: MixFrame | null = null;
const listeners = new Set<MixFrameListener>();

export function acquireMixClock(): () => void {
  sharedConsumers += 1;
  return () => {
    sharedConsumers = Math.max(0, sharedConsumers - 1);
    if (sharedConsumers === 0) {
      Object.assign(sharedPulse, createMixPulse());
      lastFrameNow = null;
      lastFrame = null;
    }
  };
}

export function stepSharedMix(
  now: number,
  beat: { phase: number | null } | null,
  paused: boolean,
): MixFrame {
  if (lastFrame !== null && lastFrameNow === now) return lastFrame;
  lastFrameNow = now;
  const frame = stepMixPulse(sharedPulse, now, beat, paused);
  lastFrame = frame;
  for (const listener of listeners) listener(frame);
  return frame;
}

export function resetSharedMixBroadcast(): void {
  if (lastFrame && !lastFrame.active) return;
  const idle: MixFrame = {
    cover: 0,
    depth: 0,
    alpha: 1,
    ripplePhase: sharedPulse.ripple,
    active: false,
    qualityFade: 1,
    mixFade: 0,
  };
  lastFrame = idle;
  for (const listener of listeners) listener(idle);
}

export function subscribeMixFrame(listener: MixFrameListener): () => void {
  listeners.add(listener);
  if (lastFrame) listener(lastFrame);
  return () => {
    listeners.delete(listener);
  };
}

// ---- Water-ripple waveform & DOM writers ---------------------------------------------------

export interface RippleSample {
  y: number;
  sx: number;
  sy: number;
  opacity: number;
  glow: number;
}

const RIPPLE_STOPS = [
  { t: 0.0, y: 0.6, sx: 0.97, sy: 1.02, opacity: 0.56, glow: 0 },
  { t: 0.25, y: -1.9, sx: 1.06, sy: 1.08, opacity: 1.0, glow: 1 },
  { t: 0.55, y: 0.9, sx: 1.03, sy: 0.95, opacity: 0.72, glow: 0 },
  { t: 0.8, y: -0.3, sx: 0.99, sy: 1.01, opacity: 0.62, glow: 0 },
  { t: 1.0, y: 0.6, sx: 0.97, sy: 1.02, opacity: 0.56, glow: 0 },
] as const;

const lerp = (a: number, b: number, u: number) => a + (b - a) * u;

/** Samples the center-outward ripple curve at normalized phase [t] (modulo 1). */
export function sampleMixRipple(t: number): RippleSample {
  const phase = wrap01(t);
  let i = 0;
  while (i < RIPPLE_STOPS.length - 2 && phase >= RIPPLE_STOPS[i + 1]!.t) i++;
  const a = RIPPLE_STOPS[i]!;
  const b = RIPPLE_STOPS[i + 1]!;
  const span = b.t - a.t || 1;
  const local = (phase - a.t) / span;
  const u = 0.5 - 0.5 * Math.cos(Math.PI * local);
  return {
    y: lerp(a.y, b.y, u),
    sx: lerp(a.sx, b.sx, u),
    sy: lerp(a.sy, b.sy, u),
    opacity: lerp(a.opacity, b.opacity, u),
    glow: lerp(a.glow, b.glow, u),
  };
}

export function prefersReducedMotion(): boolean {
  return typeof window !== 'undefined' && typeof window.matchMedia === 'function'
    ? window.matchMedia('(prefers-reduced-motion: reduce)').matches
    : false;
}

/** Updates `.mix-char` elements inside [container] in sync with the shared ripple phase. */
export function applyMixingCharsStyle(
  container: HTMLElement,
  ripplePhase: number,
  amplitude: number,
  active: boolean,
  reducedMotion: boolean,
): void {
  const chars = container.querySelectorAll<HTMLElement>('.mix-char');
  if (!active || reducedMotion) {
    for (const el of chars) {
      el.style.transform = '';
      el.style.opacity = '';
      el.style.textShadow = '';
    }
    return;
  }
  const compact = container.hasAttribute('data-compact');
  const liftScale = compact ? 0.72 : 1;
  chars.forEach((el, idx) => {
    const lag = MIXING_CHARS[idx]?.lag ?? 0;
    const s = sampleMixRipple(ripplePhase - lag);
    const y = s.y * liftScale * amplitude;
    const sx = 1 + (s.sx - 1) * amplitude;
    const sy = 1 + (s.sy - 1) * amplitude;
    const opacity = 1 + (s.opacity - 1) * amplitude;
    const glow = s.glow * amplitude;
    el.style.transform = `translate3d(0, ${y.toFixed(2)}px, 0) scale(${sx.toFixed(3)}, ${sy.toFixed(3)})`;
    el.style.opacity = opacity.toFixed(3);
    el.style.textShadow =
      glow > 0.02
        ? `0 0 ${(8 * glow).toFixed(2)}px color-mix(in srgb, var(--systemPrimary) ${(48 * glow).toFixed(1)}%, transparent)`
        : '';
  });
}

/** Updates the floating PlayerBar glass pill's synced center-outward aura, wave, and rim shimmer. */
export function applyPlayerBarMixStyle(
  overlay: HTMLElement,
  frame: MixFrame,
  visible: boolean,
  reducedMotion: boolean,
): void {
  if (!visible || !frame.active || frame.mixFade <= 0.005) {
    overlay.style.opacity = '0';
    return;
  }
  overlay.style.opacity = frame.mixFade.toFixed(3);
  const core = overlay.querySelector<HTMLElement>('[data-mix-core]');
  const wave = overlay.querySelector<HTMLElement>('[data-mix-wave]');
  const rim = overlay.querySelector<HTMLElement>('[data-mix-rim]');

  if (reducedMotion) {
    if (core) {
      core.style.opacity = '0.45';
      core.style.transform = 'scaleX(1)';
    }
    if (wave) wave.style.opacity = '0';
    if (rim) rim.style.opacity = '0.4';
    return;
  }

  const amp = frame.depth;
  const center = sampleMixRipple(frame.ripplePhase);
  const outer = sampleMixRipple(frame.ripplePhase - 140 / 1500);
  // Normalize 0.56..1.0 ripple intensity to 0..1 crest for clean overlay modulation.
  const centerCrest = Math.max(0, Math.min(1, (center.opacity - 0.56) / 0.44)) * amp;
  const outerCrest = Math.max(0, Math.min(1, (outer.opacity - 0.56) / 0.44)) * amp;
  // Expanding radial ring travels outward from center after the peak (phase shifted to start at 0.25).
  const expand = wrap01(frame.ripplePhase - 0.25);

  if (core) {
    core.style.opacity = (0.28 + 0.72 * centerCrest).toFixed(3);
    core.style.transform = `scale(${(0.84 + 0.34 * centerCrest).toFixed(3)}, ${(0.9 + 0.2 * centerCrest).toFixed(3)})`;
  }
  if (wave) {
    const waveAlpha = Math.sin(Math.PI * Math.min(1, expand * 1.15)) * (0.25 + 0.75 * amp);
    wave.style.opacity = Math.max(0, waveAlpha).toFixed(3);
    wave.style.transform = `scaleX(${(0.28 + 0.82 * expand).toFixed(3)})`;
  }
  if (rim) {
    rim.style.opacity = (0.22 + 0.78 * Math.max(centerCrest, outerCrest * 0.85)).toFixed(3);
  }
}
