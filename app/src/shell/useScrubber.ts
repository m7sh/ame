import { useEffect, useRef, useState } from 'react';
import { getAudio as localAudio, getMixBeat, getPlayhead, isCrossfading, isRemote, usePlayer } from '@/state/player';
import {
  acquireMixClock,
  applyMixingCharsStyle,
  prefersReducedMotion,
  resetSharedMixBroadcast,
  stepSharedMix,
} from './mixSync';

/** This computer's audio, or none while a phone is the one playing (BitChord Connect): then the playhead and length are the phone's. */
const getAudio = () => (isRemote() ? null : localAudio());

export function clock(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '0:00';
  const s = Math.floor(seconds);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export interface UseScrubberOptions {
  /** Fade out elapsed/remaining timestamps while "Mixing" replaces them (fullscreen); miniplayer keeps them hover-only. */
  hideTimestampsDuringMix?: boolean;
}

/**
 * A seek line drawn from the media clock each frame while playing, scaling the
 * fill bar directly and updating the time spans once per second: no React state
 * per frame. Shared by the LCD and the full-screen player.
 */
export function useScrubber(pausedByHost = false, { hideTimestampsDuringMix = true }: UseScrubberOptions = {}) {
  const bar = useRef<HTMLDivElement>(null);
  const elapsed = useRef<HTMLSpanElement>(null);
  const remaining = useRef<HTMLSpanElement>(null);
  /** "Mixing", in the times' or badge's place while a blend runs (the phone's MixingLabel). */
  const mixLabel = useRef<HTMLSpanElement>(null);
  /** Quality badge wrapper so it transitions out smoothly without colliding with "Mixing". */
  const qualityLabel = useRef<HTMLSpanElement>(null);
  const status = usePlayer((s) => s.status);
  const deck = usePlayer((s) => s.deck);
  const mixing = usePlayer((s) => s.mixing);
  const exclusiveActive = usePlayer((s) => Boolean(s.exclusiveState?.active));
  const nowPlaying = usePlayer((s) => s.nowPlaying);
  const seek = usePlayer((s) => s.seek);
  const [dragging, setDragging] = useState<number | null>(null);

  useEffect(() => {
    const release = acquireMixClock();
    return () => {
      release();
      resetSharedMixBroadcast();
    };
  }, []);

  useEffect(() => {
    const audio = getAudio();
    const element = bar.current;
    if (!element || (!audio && !nowPlaying)) return;
    let frame = 0;
    let lastElapsed = '';
    let lastRemaining = '';
    let lastMixActive = false;
    const reducedMotion = prefersReducedMotion();
    const draw = () => {
      const duration =
        audio && Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (nowPlaying?.durationSec ?? 0);
      // during a loop mix the element is paused under the decks: the mix's own playhead
      const head = getPlayhead();
      const paused = head?.paused ?? audio?.paused ?? true;
      const time = dragging !== null && duration > 0 ? dragging * duration : (head?.sec ?? audio?.currentTime ?? 0);
      const base = Math.min(1, Math.max(0, duration > 0 ? time / duration : 0));
      // An Automix blend reports its beat; a plain crossfade has none, so the pulse
      // breathes freely while it steps. A cancelled or failed fade stops feeding it.
      // The pulse is shared by every scrubber on screen, so it is stepped from the mix alone:
      // a drag on one of them must not pull the others' "Mixing" and glow down mid-blend.
      const beat = getMixBeat() ?? (isCrossfading() ? { phase: null } : null);
      const mix = stepSharedMix(performance.now(), beat, paused);
      // Only the dragged bar gives up the mix's cover, to show where the drag is.
      const progress = dragging !== null ? base : base + (1 - base) * mix.cover;
      element.style.transform = `scaleX(${progress})`;
      if (mix.active || lastMixActive) {
        element.style.opacity = mix.active ? String(mix.alpha) : '';
        if (mixLabel.current) {
          if (hideTimestampsDuringMix) {
            for (const span of [elapsed.current, remaining.current]) {
              if (span) span.style.opacity = mix.active ? String(1 - mix.cover) : '';
            }
          }
          if (qualityLabel.current) {
            qualityLabel.current.style.opacity = mix.active ? String(mix.qualityFade) : '';
            qualityLabel.current.style.transform = mix.active
              ? `translateY(${(1 - mix.qualityFade) * 3}px) scale(${0.96 + mix.qualityFade * 0.04})`
              : '';
            if (mix.active && mix.qualityFade < 0.2) qualityLabel.current.dataset.hidden = '';
            else delete qualityLabel.current.dataset.hidden;
          }
          mixLabel.current.style.opacity = mix.active ? String(mix.mixFade) : '0';
          mixLabel.current.style.transform = mix.active
            ? `translateY(${(1 - mix.mixFade) * -3}px) scale(${0.96 + mix.mixFade * 0.04})`
            : '';
          if (mix.active) mixLabel.current.dataset.visible = '';
          else delete mixLabel.current.dataset.visible;
          if (mix.active && mix.mixFade > 0.2) mixLabel.current.dataset.active = '';
          else delete mixLabel.current.dataset.active;
          applyMixingCharsStyle(
            mixLabel.current,
            mix.ripplePhase,
            mix.depth,
            mix.active && mix.mixFade > 0.05,
            reducedMotion,
          );
        }
        lastMixActive = mix.active;
      }
      const nextElapsed = clock(time);
      if (elapsed.current && nextElapsed !== lastElapsed) {
        lastElapsed = nextElapsed;
        elapsed.current.textContent = nextElapsed;
      }
      const nextRemaining = `-${clock((duration || 0) - time)}`;
      if (remaining.current && nextRemaining !== lastRemaining) {
        lastRemaining = nextRemaining;
        remaining.current.textContent = nextRemaining;
      }
      if (!pausedByHost && (audio || isRemote()) && (!paused || dragging !== null || mix.active || beat)) {
        frame = requestAnimationFrame(draw);
      }
    };
    draw();
    const resetMixStyles = () => {
      element.style.opacity = '';
      if (mixLabel.current) {
        if (hideTimestampsDuringMix) {
          for (const span of [elapsed.current, remaining.current]) {
            if (span) span.style.opacity = '';
          }
        }
        if (qualityLabel.current) {
          qualityLabel.current.style.opacity = '';
          qualityLabel.current.style.transform = '';
          delete qualityLabel.current.dataset.hidden;
        }
        mixLabel.current.style.opacity = '0';
        mixLabel.current.style.transform = '';
        delete mixLabel.current.dataset.visible;
        delete mixLabel.current.dataset.active;
        applyMixingCharsStyle(mixLabel.current, 0, 0, false, reducedMotion);
      }
    };
    if (pausedByHost || !audio) {
      return () => {
        cancelAnimationFrame(frame);
        resetMixStyles();
      };
    }
    const onSeeked = () => {
      cancelAnimationFrame(frame);
      draw();
    };
    audio.addEventListener('seeked', onSeeked);
    return () => {
      cancelAnimationFrame(frame);
      audio.removeEventListener('seeked', onSeeked);
      resetMixStyles();
    };
  }, [status, deck, dragging, mixing, exclusiveActive, pausedByHost, hideTimestampsDuringMix, nowPlaying?.videoId, nowPlaying?.durationSec]);

  const fractionAt = (event: React.PointerEvent<HTMLElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    return Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
  };

  const handlers = {
    onPointerDown: (e: React.PointerEvent<HTMLElement>) => {
      if (!getAudio() && !usePlayer.getState().nowPlaying?.durationSec) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      setDragging(fractionAt(e));
    },
    onPointerMove: (e: React.PointerEvent<HTMLElement>) => {
      if (dragging !== null) setDragging(fractionAt(e));
    },
    onPointerUp: (e: React.PointerEvent<HTMLElement>) => {
      if (dragging === null) return;
      const audio = getAudio();
      const duration =
        audio && Number.isFinite(audio.duration) && audio.duration > 0
          ? audio.duration
          : (usePlayer.getState().nowPlaying?.durationSec ?? 0);
      if (duration > 0) seek(fractionAt(e) * duration);
      setDragging(null);
    },
    onPointerCancel: () => setDragging(null),
  };

  return { bar, elapsed, remaining, mixLabel, qualityLabel, dragging: dragging !== null, handlers };
}
