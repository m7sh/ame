import { useEffect, useMemo, useRef } from 'react';
import { useArtworkColor } from '@/lib/artworkColor';
import { usePlayer } from '@/state/player';
import { useUi } from '@/state/ui';
import {
  parseRgbColor,
  resolveAmbientEffect,
  useAmbientEffects,
  type AmbientIntensity,
  type ResolvedAmbientMood,
} from './ambientEffects';

interface Particle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  alpha: number;
  phase: number;
  speed: number;
  tail: number;
  hueMix: number;
}

interface SparkWisp {
  x: number;
  y: number;
  baseY: number;
  vx: number;
  phase: number;
  wingPhase: number;
  scale: number;
  alpha: number;
  cooldown: number;
  trail: { x: number; y: number; life: number }[];
}

interface ShootingStar {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  length: number;
}

const FRAME_MS = 1000 / 30;
const MAX_DPR = 1.25;

/** Pre-bakes a soft radial glow sprite once per color so hot frames use drawImage instead of allocating gradients. */
function makeGlowSprite(rgb: [number, number, number], coreRgb: [number, number, number] = rgb): HTMLCanvasElement {
  const size = 64;
  const c = document.createElement('canvas');
  c.width = size;
  c.height = size;
  const gctx = c.getContext('2d');
  if (gctx) {
    const half = size / 2;
    const grad = gctx.createRadialGradient(half, half, 0.5, half, half, half);
    grad.addColorStop(0, `rgba(${coreRgb[0]}, ${coreRgb[1]}, ${coreRgb[2]}, 1)`);
    grad.addColorStop(0.38, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0.72)`);
    grad.addColorStop(0.7, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0.16)`);
    grad.addColorStop(1, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0)`);
    gctx.fillStyle = grad;
    gctx.fillRect(0, 0, size, size);
  }
  return c;
}

const INTENSITY_SCALE: Record<AmbientIntensity, { count: number; alpha: number; glow: number }> = {
  subtle: { count: 0.55, alpha: 0.58, glow: 0.65 },
  normal: { count: 1.0, alpha: 0.9, glow: 1.0 },
  vivid: { count: 1.45, alpha: 1.25, glow: 1.35 },
};

function readKeyRgb(): [number, number, number] {
  const raw = getComputedStyle(document.documentElement).getPropertyValue('--keyColor-rgb').trim();
  const parts = raw.split(',').map((v) => Number.parseInt(v.trim(), 10));
  if (parts.length === 3 && parts.every((n) => Number.isFinite(n))) {
    return [parts[0]!, parts[1]!, parts[2]!];
  }
  return [217, 165, 108];
}

function mixRgb(a: [number, number, number], b: [number, number, number], t: number): [number, number, number] {
  return [
    Math.round(a[0] + (b[0] - a[0]) * t),
    Math.round(a[1] + (b[1] - a[1]) * t),
    Math.round(a[2] + (b[2] - a[2]) * t),
  ];
}

function makeParticle(mood: ResolvedAmbientMood, w: number, h: number, randomY = true): Particle {
  const x = Math.random() * w;
  const y = randomY ? Math.random() * h : mood === 'snow' ? -20 : mood === 'embers' ? h + 20 : Math.random() * h;
  switch (mood) {
    case 'embers':
      return {
        x,
        y,
        vx: (Math.random() - 0.5) * 14,
        vy: -(18 + Math.random() * 34),
        size: 1.4 + Math.random() * 2.4,
        alpha: 0.35 + Math.random() * 0.55,
        phase: Math.random() * Math.PI * 2,
        speed: 0.8 + Math.random() * 1.4,
        tail: 12 + Math.random() * 26,
        hueMix: Math.random(),
      };
    case 'snow':
      return {
        x,
        y,
        vx: (Math.random() - 0.5) * 16,
        vy: 14 + Math.random() * 24,
        size: 1.2 + Math.random() * 2.6,
        alpha: 0.25 + Math.random() * 0.5,
        phase: Math.random() * Math.PI * 2,
        speed: 0.6 + Math.random() * 1.1,
        tail: 0,
        hueMix: Math.random(),
      };
    case 'starlight':
      return {
        x,
        y,
        vx: -2 - Math.random() * 4,
        vy: -1 + Math.random() * 2,
        size: 0.9 + Math.random() * 1.9,
        alpha: 0.2 + Math.random() * 0.65,
        phase: Math.random() * Math.PI * 2,
        speed: 1.1 + Math.random() * 2.2,
        tail: 0,
        hueMix: Math.random(),
      };
    case 'fireflies':
    default:
      return {
        x,
        y,
        vx: (Math.random() - 0.5) * 12,
        vy: (Math.random() - 0.5) * 10 - 3,
        size: 2.2 + Math.random() * 4.2,
        alpha: 0.14 + Math.random() * 0.34,
        phase: Math.random() * Math.PI * 2,
        speed: 0.5 + Math.random() * 1.0,
        tail: 0,
        hueMix: Math.random(),
      };
  }
}

function drawSparkWisp(
  ctx: CanvasRenderingContext2D,
  wisp: SparkWisp,
  accent: [number, number, number],
  alphaScale: number,
) {
  if (wisp.alpha <= 0.01) return;
  const gold = mixRgb([255, 214, 122], accent, 0.25);

  // Soft trailing sparkles
  for (const dot of wisp.trail) {
    const a = Math.max(0, dot.life * 0.45 * wisp.alpha * alphaScale);
    ctx.fillStyle = `rgba(${gold[0]}, ${gold[1]}, ${gold[2]}, ${a})`;
    ctx.beginPath();
    ctx.arc(dot.x, dot.y, 1.1 + dot.life * 1.5, 0, Math.PI * 2);
    ctx.fill();
  }

  ctx.save();
  ctx.translate(wisp.x, wisp.y);
  ctx.scale(wisp.scale, wisp.scale);
  const tilt = Math.sin(wisp.phase * 1.4) * 0.14 + (wisp.vx < 0 ? Math.PI * 0.0 : 0);
  ctx.rotate(tilt);

  const baseAlpha = Math.min(0.85, wisp.alpha * alphaScale);

  // Outer warm aura
  const aura = ctx.createRadialGradient(0, 0, 1, 0, 0, 22);
  aura.addColorStop(0, `rgba(${gold[0]}, ${gold[1]}, ${gold[2]}, ${baseAlpha * 0.55})`);
  aura.addColorStop(0.5, `rgba(${gold[0]}, ${gold[1]}, ${gold[2]}, ${baseAlpha * 0.18})`);
  aura.addColorStop(1, `rgba(${gold[0]}, ${gold[1]}, ${gold[2]}, 0)`);
  ctx.fillStyle = aura;
  ctx.beginPath();
  ctx.arc(0, 0, 22, 0, Math.PI * 2);
  ctx.fill();

  // Delicate fluttering light wings (original geometric silhouette)
  const flap = Math.sin(wisp.wingPhase);
  const drawWing = (dir: -1 | 1) => {
    ctx.save();
    ctx.scale(dir, 1);
    ctx.rotate(-0.32 + flap * 0.55);
    const wg = ctx.createLinearGradient(0, 0, 18, -5);
    wg.addColorStop(0, `rgba(255, 244, 214, ${baseAlpha * 0.85})`);
    wg.addColorStop(0.55, `rgba(${gold[0]}, ${gold[1]}, ${gold[2]}, ${baseAlpha * 0.42})`);
    wg.addColorStop(1, `rgba(${gold[0]}, ${gold[1]}, ${gold[2]}, 0)`);
    ctx.fillStyle = wg;
    ctx.beginPath();
    ctx.moveTo(2, 0);
    ctx.quadraticCurveTo(10, -8, 19, -2);
    ctx.quadraticCurveTo(11, 2, 2, 1);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  };
  drawWing(-1);
  drawWing(1);

  // Luminous core orb
  const core = ctx.createRadialGradient(-1, -1, 0.5, 0, 0, 4.8);
  core.addColorStop(0, `rgba(255, 252, 236, ${Math.min(1, baseAlpha * 1.1)})`);
  core.addColorStop(0.6, `rgba(${gold[0]}, ${gold[1]}, ${gold[2]}, ${baseAlpha * 0.95})`);
  core.addColorStop(1, `rgba(${accent[0]}, ${accent[1]}, ${accent[2]}, 0)`);
  ctx.fillStyle = core;
  ctx.beginPath();
  ctx.arc(0, 0, 4.8, 0, Math.PI * 2);
  ctx.fill();

  ctx.restore();
}

/**
 * Ambient playback layer: soft artwork/accent edge glows and subtle animated
 * particles (embers, fireflies, snow, or starlight) behind the workspace while
 * music is playing. Pauses automatically when paused, hidden, or reduced-motion.
 */
export function AmbientBackdrop() {
  const mode = useAmbientEffects((s) => s.mode);
  const intensity = useAmbientEffects((s) => s.intensity);
  const hasTrack = usePlayer((s) => s.nowPlaying !== null);
  const playing = usePlayer((s) => s.status === 'playing');
  const title = usePlayer((s) => s.nowPlaying?.title ?? null);
  const artist = usePlayer((s) => s.nowPlaying?.artist ?? null);
  const album = usePlayer((s) => s.queue[s.index]?.track?.album?.name ?? null);
  const artworkUrl = usePlayer((s) => s.nowPlaying?.artworkUrl ?? null);
  const artworkColor = useArtworkColor(artworkUrl);
  const fullScreenOpen = useUi((s) => s.fullScreenPhase === 'open');

  const canvasRef = useRef<HTMLCanvasElement>(null);
  const mood = useMemo(
    () => resolveAmbientEffect(mode, hasTrack ? { title, artist, album } : null),
    [mode, hasTrack, title, artist, album],
  );

  const scale = INTENSITY_SCALE[intensity];
  const accentHex = artworkColor?.accent ?? 'var(--keyColor)';
  const glowActive = hasTrack && mood !== null && !fullScreenOpen;
  const glowOpacity = glowActive ? (playing ? 0.24 * scale.glow : 0.11 * scale.glow) : 0;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !mood || !hasTrack || fullScreenOpen) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
    if (reduced) {
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      return;
    }

    let width = 0;
    let height = 0;
    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      width = Math.max(1, rect.width);
      height = Math.max(1, rect.height);
      const dpr = Math.min(window.devicePixelRatio || 1, MAX_DPR);
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };
    resize();

    const baseCount = mood === 'embers' ? 24 : mood === 'snow' ? 32 : mood === 'starlight' ? 38 : 20;
    const targetCount = Math.max(8, Math.round(baseCount * scale.count));
    const particles: Particle[] = Array.from({ length: targetCount }, () => makeParticle(mood, width, height, true));
    let wisp: SparkWisp = {
      x: -40,
      y: height * 0.42,
      baseY: height * 0.42,
      vx: 38,
      phase: 0,
      wingPhase: 0,
      scale: 0.9,
      alpha: 0,
      cooldown: 1.8,
      trail: [],
    };
    let star: ShootingStar | null = null;
    let starTimer = 3.5 + Math.random() * 5;

    const observer = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(resize) : null;
    observer?.observe(canvas);

    const accentRgb = parseRgbColor(artworkColor?.accent, readKeyRgb());
    const warmGold: [number, number, number] = mixRgb([255, 194, 102], accentRgb, 0.28);
    const coolWhite: [number, number, number] = mixRgb([244, 246, 255], accentRgb, 0.16);
    const emberSprites = [
      makeGlowSprite(warmGold, [255, 248, 224]),
      makeGlowSprite(mixRgb(warmGold, [255, 138, 72], 0.5), [255, 242, 210]),
    ];
    const fireflySprites = [
      makeGlowSprite(accentRgb),
      makeGlowSprite(mixRgb(accentRgb, warmGold, 0.45)),
    ];

    let raf = 0;
    let timer = 0;
    let last = performance.now();

    const drawFrame = (dt: number) => {
      ctx.clearRect(0, 0, width, height);

      for (let i = 0; i < particles.length; i++) {
        const p = particles[i]!;
        p.phase += dt * p.speed;

        if (playing) {
          if (mood === 'embers') {
            p.y += p.vy * dt;
            p.x += (p.vx + Math.sin(p.phase) * 16) * dt;
            if (p.y < -36 || p.x < -30 || p.x > width + 30) {
              particles[i] = makeParticle(mood, width, height, false);
              continue;
            }
          } else if (mood === 'snow') {
            p.y += p.vy * dt;
            p.x += (p.vx + Math.sin(p.phase) * 18) * dt;
            if (p.y > height + 24) {
              particles[i] = makeParticle(mood, width, height, false);
              continue;
            }
            if (p.x < -20) p.x = width + 18;
            if (p.x > width + 20) p.x = -18;
          } else if (mood === 'starlight') {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            if (p.x < -12) p.x = width + 10;
            if (p.y < -12) p.y = height + 10;
            if (p.y > height + 12) p.y = -10;
          } else {
            p.x += (p.vx + Math.cos(p.phase) * 10) * dt;
            p.y += (p.vy + Math.sin(p.phase * 0.9) * 8) * dt;
            if (p.x < -30) p.x = width + 25;
            if (p.x > width + 30) p.x = -25;
            if (p.y < -30) p.y = height + 25;
            if (p.y > height + 30) p.y = -25;
          }
        }

        const pulse = 0.55 + 0.45 * Math.sin(p.phase * 1.3);
        const alpha = Math.min(0.92, p.alpha * pulse * scale.alpha * (playing ? 1 : 0.45));

        if (mood === 'embers') {
          const col = mixRgb(warmGold, [255, 138, 72], p.hueMix * 0.55);
          const sprite = emberSprites[p.hueMix > 0.5 ? 1 : 0]!;
          const radius = p.size * 3.4;
          // Delicate upward glowing streak (floating ember / candle spark)
          ctx.strokeStyle = `rgba(${col[0]}, ${col[1]}, ${col[2]}, ${alpha * 0.36})`;
          ctx.lineWidth = Math.max(0.9, p.size * 0.58);
          ctx.beginPath();
          ctx.moveTo(p.x, p.y);
          ctx.lineTo(p.x - Math.sin(p.phase) * 2.5, p.y + p.tail);
          ctx.stroke();

          ctx.globalAlpha = alpha;
          ctx.drawImage(sprite, p.x - radius, p.y - radius, radius * 2, radius * 2);
          ctx.globalAlpha = 1;
        } else if (mood === 'snow') {
          ctx.fillStyle = `rgba(${coolWhite[0]}, ${coolWhite[1]}, ${coolWhite[2]}, ${alpha})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.size, 0, Math.PI * 2);
          ctx.fill();
        } else if (mood === 'starlight') {
          const col = mixRgb(coolWhite, accentRgb, p.hueMix * 0.35);
          ctx.fillStyle = `rgba(${col[0]}, ${col[1]}, ${col[2]}, ${alpha})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.size, 0, Math.PI * 2);
          ctx.fill();
        } else {
          const sprite = fireflySprites[p.hueMix > 0.5 ? 1 : 0]!;
          const radius = p.size * 3.6;
          ctx.globalAlpha = alpha * 0.9;
          ctx.drawImage(sprite, p.x - radius, p.y - radius, radius * 2, radius * 2);
          ctx.globalAlpha = 1;
        }
      }

      // Periodically glide a glowing winged spark wisp across the canvas on `embers` mood.
      if (mood === 'embers' && playing) {
        if (wisp.cooldown > 0) {
          wisp.cooldown -= dt;
          if (wisp.cooldown <= 0) {
            const fromLeft = Math.random() > 0.35;
            wisp = {
              x: fromLeft ? -36 : width + 36,
              y: height * (0.26 + Math.random() * 0.42),
              baseY: height * (0.26 + Math.random() * 0.42),
              vx: fromLeft ? 48 + Math.random() * 26 : -(48 + Math.random() * 26),
              phase: 0,
              wingPhase: 0,
              scale: 0.78 + Math.random() * 0.32,
              alpha: 0,
              cooldown: 0,
              trail: [],
            };
          }
        } else {
          wisp.phase += dt * 2.1;
          wisp.wingPhase += dt * 24;
          wisp.x += wisp.vx * dt;
          wisp.y = wisp.baseY + Math.sin(wisp.phase) * 28 + Math.sin(wisp.phase * 2.3) * 8;
          wisp.alpha = Math.min(1, wisp.alpha + dt * 1.4);
          if (Math.random() < 0.55) {
            wisp.trail.push({ x: wisp.x + (Math.random() - 0.5) * 4, y: wisp.y + (Math.random() - 0.5) * 4, life: 1 });
          }
          for (let i = wisp.trail.length - 1; i >= 0; i--) {
            wisp.trail[i]!.life -= dt * 1.35;
            if (wisp.trail[i]!.life <= 0) wisp.trail.splice(i, 1);
          }
          drawSparkWisp(ctx, wisp, accentRgb, scale.alpha);
          if ((wisp.vx > 0 && wisp.x > width + 50) || (wisp.vx < 0 && wisp.x < -50)) {
            wisp.cooldown = 5 + Math.random() * 7;
          }
        }
      }

      // Occasional delicate shooting star on `starlight` mood.
      if (mood === 'starlight' && playing) {
        if (!star) {
          starTimer -= dt;
          if (starTimer <= 0) {
            star = {
              x: width * (0.25 + Math.random() * 0.7),
              y: height * (0.05 + Math.random() * 0.35),
              vx: -(240 + Math.random() * 140),
              vy: 90 + Math.random() * 70,
              life: 0,
              maxLife: 0.75 + Math.random() * 0.45,
              length: 65 + Math.random() * 65,
            };
          }
        } else {
          star.life += dt;
          star.x += star.vx * dt;
          star.y += star.vy * dt;
          const progress = star.life / star.maxLife;
          const a = Math.sin(progress * Math.PI) * 0.65 * scale.alpha;
          const mag = Math.hypot(star.vx, star.vy) || 1;
          const tx = star.x - (star.vx / mag) * star.length;
          const ty = star.y - (star.vy / mag) * star.length;
          const g = ctx.createLinearGradient(star.x, star.y, tx, ty);
          g.addColorStop(0, `rgba(255, 255, 255, ${a})`);
          g.addColorStop(1, 'rgba(255, 255, 255, 0)');
          ctx.strokeStyle = g;
          ctx.lineWidth = 1.4;
          ctx.beginPath();
          ctx.moveTo(star.x, star.y);
          ctx.lineTo(tx, ty);
          ctx.stroke();
          if (star.life >= star.maxLife) {
            star = null;
            starTimer = 6 + Math.random() * 8;
          }
        }
      }
    };

    const tick = (now: number) => {
      raf = 0;
      const dt = Math.min(0.06, Math.max(0.001, (now - last) / 1000));
      last = now;
      if (!document.hidden) drawFrame(dt);
      if (playing && !document.hidden) {
        timer = window.setTimeout(
          () => {
            timer = 0;
            if (!document.hidden) raf = requestAnimationFrame(tick);
          },
          Math.max(0, now + FRAME_MS - 4 - performance.now()),
        );
      }
    };

    // Always draw one subtle resting frame even when paused.
    drawFrame(0.016);
    if (playing && !document.hidden) {
      raf = requestAnimationFrame(tick);
    }

    const onVisibility = () => {
      if (!document.hidden && playing && !raf && !timer) {
        last = performance.now();
        raf = requestAnimationFrame(tick);
      }
    };
    document.addEventListener('visibilitychange', onVisibility);

    return () => {
      if (raf) cancelAnimationFrame(raf);
      if (timer) clearTimeout(timer);
      observer?.disconnect();
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [mood, hasTrack, fullScreenOpen, playing, scale.count, scale.alpha, artworkColor?.accent]);

  if (!mood || !hasTrack || fullScreenOpen) return null;

  return (
    <div className="pointer-events-none absolute inset-0 z-2 overflow-hidden" aria-hidden="true">
      {/* Zero-blur radial-gradient ambient glows (replaces costly GPU blur passes). */}
      <div
        className="absolute -left-24 top-1/6 h-[74vh] w-[520px] transition-[opacity,background] duration-1000 ease-in-out max-sm:hidden"
        style={{
          opacity: glowOpacity,
          background: `radial-gradient(closest-side, ${accentHex} 0%, color-mix(in srgb, ${accentHex} 28%, transparent) 46%, transparent 100%)`,
        }}
      />
      <div
        className="absolute -top-32 right-[12%] h-[520px] w-[680px] transition-[opacity,background] duration-1000 ease-in-out"
        style={{
          opacity: glowOpacity * 0.78,
          background: `radial-gradient(closest-side, ${accentHex} 0%, color-mix(in srgb, ${accentHex} 22%, transparent) 50%, transparent 100%)`,
        }}
      />
      <canvas ref={canvasRef} className="absolute inset-0 size-full" />
    </div>
  );
}
