// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { waitForAudioSeek } from './player';

describe('waitForAudioSeek', () => {
  it('waits for both seeked and HAVE_FUTURE_DATA (canplay) before resolving ready', async () => {
    const listeners = new Map<string, Set<() => void>>();
    const audio = {
      currentTime: 0,
      seeking: true,
      readyState: 1, // HAVE_METADATA
      addEventListener(ev: string, fn: () => void) {
        if (!listeners.has(ev)) listeners.set(ev, new Set());
        listeners.get(ev)!.add(fn);
      },
      removeEventListener(ev: string, fn: () => void) {
        listeners.get(ev)?.delete(fn);
      },
    };
    const emit = (ev: string) => {
      for (const fn of listeners.get(ev) ?? []) fn();
    };

    let settled: boolean | null = null;
    const promise = waitForAudioSeek(audio as unknown as HTMLAudioElement, 12.5, 500).then((ok) => {
      settled = ok;
      return ok;
    });

    expect(audio.currentTime).toBe(12.5);
    // seeked fires first while readyState is still HAVE_METADATA: must keep waiting for canplay.
    audio.seeking = false;
    emit('seeked');
    await Promise.resolve();
    expect(settled).toBeNull();

    // canplay arrives once decoded frames are buffered: resolves true.
    audio.readyState = 3; // HAVE_FUTURE_DATA
    emit('canplay');
    await expect(promise).resolves.toBe(true);
  });

  it('resolves false on timeout when decoded frames never become ready', async () => {
    const audio = {
      currentTime: 0,
      seeking: true,
      readyState: 1,
      addEventListener() {},
      removeEventListener() {},
    };
    await expect(waitForAudioSeek(audio as unknown as HTMLAudioElement, 5, 20)).resolves.toBe(false);
  });
});
