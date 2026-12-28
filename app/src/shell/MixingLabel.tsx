import type { MouseEvent, Ref } from 'react';
import { usePlayer } from '@/state/player';
import { useUi } from '@/state/ui';
import { MIXING_CHARS } from './mixSync';

interface MixingLabelProps {
  labelRef: Ref<HTMLSpanElement>;
  compact?: boolean;
  className?: string;
}

/**
 * Animated "Mixing" indicator shared by the full-screen scrubber and the
 * miniplayer LCD; opens the Automix overview when an Automix blend is active.
 */
export function MixingLabel({ labelRef, compact = false, className = '' }: MixingLabelProps) {
  const onClick = (e: MouseEvent<HTMLSpanElement>) => {
    if (!e.currentTarget.hasAttribute('data-active') || !usePlayer.getState().automix) return;
    e.stopPropagation();
    useUi.getState().setAutomixOverviewOpen(true);
  };

  return (
    <span
      ref={labelRef}
      role="button"
      tabIndex={-1}
      onClick={onClick}
      data-compact={compact ? '' : undefined}
      className={`pointer-events-none opacity-0 will-change-[opacity,transform] data-active:pointer-events-auto data-active:cursor-pointer ${className}`}
      aria-hidden="true"
    >
      <span className="inline-flex items-baseline text-primary">
        {MIXING_CHARS.map((c, idx) => (
          <span key={idx} className="mix-char inline-block will-change-transform">
            {c.ch}
          </span>
        ))}
      </span>
    </span>
  );
}
