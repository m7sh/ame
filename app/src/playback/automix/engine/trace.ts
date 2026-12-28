/**
 * Dev-only, opt-in trace of an Automix transition, for diagnosing a mix that
 * jumps or stops: in the dev app's console run
 *
 *   localStorage.setItem('bc:automix-trace', '1')
 *
 * then reproduce. Lines are prefixed `[automix-trace]`. Turn it off again with
 * localStorage.removeItem('bc:automix-trace').
 */
export function trace(...parts: unknown[]): void {
  if (!import.meta.env.DEV) return;
  try {
    if (localStorage.getItem('bc:automix-trace') !== '1') return;
  } catch {
    return;
  }
  console.debug('[automix-trace]', ...parts);
}

/** A readable one-line state of an <audio> element. */
export function audioState(audio: HTMLAudioElement): string {
  const round = (n: number) => (Number.isFinite(n) ? n.toFixed(2) : String(n));
  return `t=${round(audio.currentTime)} dur=${round(audio.duration)} ${audio.paused ? 'paused' : 'playing'} rate=${round(audio.playbackRate)}${audio.ended ? ' ENDED' : ''}`;
}
