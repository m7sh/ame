// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import {
  acquireMixClock,
  applyMixingCharsStyle,
  applyPlayerBarMixStyle,
  createMixPulse,
  MIXING_CHARS,
  resetSharedMixBroadcast,
  RIPPLE_FALLBACK_SEC,
  sampleMixRipple,
  stepMixPulse,
  stepSharedMix,
  subscribeMixFrame,
} from './mixSync';

describe('mixSync ripple & beat clock', () => {
  it('re-locks to the next blend’s beat after a blend ends', () => {
    const pulse = createMixPulse();
    stepMixPulse(pulse, 1000, { phase: 0.4 }, false);
    stepMixPulse(pulse, 1025, { phase: 0.45 }, false);
    // The blend ends: no beat at all.
    stepMixPulse(pulse, 1050, null, false);
    expect(pulse.locked).toBe(false);
    expect(pulse.rateInit).toBe(false);
    // The next blend starts on a downbeat: the ripple aligns to it, as on the first blend.
    const next = stepMixPulse(pulse, 1075, { phase: 0 }, false);
    expect(next.ripplePhase).toBeCloseTo(0.25, 5);
  });

  it('peaks center-outward ripple on downbeats when beat phase is provided', () => {
    const pulse = createMixPulse();
    // 120 BPM (0.5s per beat): initial lock on downbeat (beat.phase = 0) aligns ripplePhase to 0.25 peak.
    const f0 = stepMixPulse(pulse, 1000, { phase: 0 }, false);
    expect(f0.ripplePhase).toBeCloseTo(0.25, 5);
    const peak = sampleMixRipple(f0.ripplePhase);
    expect(peak.opacity).toBeCloseTo(1, 5);
    expect(peak.glow).toBeCloseTo(1, 5);
    expect(peak.y).toBeCloseTo(-1.9, 5);

    // Advance 1 full beat (500ms at 120 BPM in 25ms frames): halfway through the 2-beat ripple cycle -> 0.75.
    let frame = f0;
    for (let t = 1025; t <= 1500; t += 25) {
      const beatPhase = ((t - 1000) / 500) % 1;
      frame = stepMixPulse(pulse, t, { phase: beatPhase }, false);
    }
    expect(frame.ripplePhase).toBeCloseTo(0.75, 2);
    expect(frame.active).toBe(true);

    // Advance 1 more beat (1000ms total = 2 beats): ripple returns cleanly to 0.25 peak on the downbeat.
    for (let t = 1525; t <= 2000; t += 25) {
      const beatPhase = ((t - 1000) / 500) % 1;
      frame = stepMixPulse(pulse, t, { phase: beatPhase }, false);
    }
    expect(frame.ripplePhase).toBeCloseTo(0.25, 2);
  });

  it('uses the 1.5s fallback cycle when no beat phase is available (plain crossfades)', () => {
    const pulse = createMixPulse();
    const start = stepMixPulse(pulse, 1000, { phase: null }, false);
    expect(start.ripplePhase).toBeCloseTo(0, 5);

    // Step in 25ms slices (< 100ms clamp) to reach 0.25 of RIPPLE_FALLBACK_SEC (375ms).
    let frame = start;
    for (let t = 1025; t <= 1000 + RIPPLE_FALLBACK_SEC * 250; t += 25) {
      frame = stepMixPulse(pulse, t, { phase: null }, false);
    }
    expect(frame.ripplePhase).toBeCloseTo(0.25, 2);
  });

  it('syncs character ripple and player bar overlay to the exact same shared frame', () => {
    const release = acquireMixClock();
    const received: number[] = [];
    const unsub = subscribeMixFrame((f) => received.push(f.ripplePhase));

    const label = document.createElement('span');
    for (const c of MIXING_CHARS) {
      const ch = document.createElement('span');
      ch.className = 'mix-char';
      ch.textContent = c.ch;
      label.append(ch);
    }

    const overlay = document.createElement('div');
    overlay.innerHTML = '<div data-mix-core></div><div data-mix-wave></div><div data-mix-rim></div>';

    // Advance past cover=0.45 so mixFade > 0 and depth builds up.
    let frame = stepSharedMix(1000, { phase: null }, false);
    for (let t = 1050; t <= 1700; t += 50) {
      frame = stepSharedMix(t, { phase: null }, false);
    }

    expect(received.at(-1)).toBeCloseTo(frame.ripplePhase, 6);
    applyMixingCharsStyle(label, frame.ripplePhase, frame.depth, true, false);
    applyPlayerBarMixStyle(overlay, frame, true, false);

    const chars = [...label.querySelectorAll<HTMLElement>('.mix-char')];
    // Center chars ('x', 'i') share identical style; outer chars ('M', 'g') share symmetric lag.
    expect(chars[2]!.style.transform).toBe(chars[3]!.style.transform);
    expect(chars[0]!.style.transform).toBe(chars[5]!.style.transform);
    expect(chars[2]!.style.transform).not.toBe(chars[0]!.style.transform);

    expect(Number(overlay.style.opacity)).toBeGreaterThan(0.5);
    const core = overlay.querySelector<HTMLElement>('[data-mix-core]')!;
    const wave = overlay.querySelector<HTMLElement>('[data-mix-wave]')!;
    const rim = overlay.querySelector<HTMLElement>('[data-mix-rim]')!;
    expect(core.style.opacity).not.toBe('');
    expect(wave.style.transform).toContain('scaleX(');
    expect(rim.style.opacity).not.toBe('');

    // Reduced motion removes character motion and leaves a calm static glow.
    applyMixingCharsStyle(label, frame.ripplePhase, frame.depth, true, true);
    expect(chars[2]!.style.transform).toBe('');
    applyPlayerBarMixStyle(overlay, frame, true, true);
    expect(wave.style.opacity).toBe('0');

    unsub();
    release();
    resetSharedMixBroadcast();
  });
});
