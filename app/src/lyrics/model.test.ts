// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { normalizedSyllables, type LyricSyllable } from './model';
import { parseTtml } from './parse';
import { writeTtml } from './ttml';

const part = (startChar: number, endChar: number, startMs = 0, endMs = 100): LyricSyllable => ({
  startMs,
  endMs,
  startChar,
  endChar,
});

describe('normalizedSyllables', () => {
  it('never starts a syllable inside a Devanagari letter and its matra', () => {
    // "कि" is क + ि: a boundary between them would draw the matra alone.
    expect(normalizedSyllables([part(0, 1), part(1, 2)], 'कि')).toEqual([]);
  });

  it('keeps the timing of a part that snaps to the end of the word', () => {
    // "aकि": the matra's part snaps to the end and is merged into "कि", not dropped.
    expect(normalizedSyllables([part(0, 1, 0, 100), part(1, 2, 100, 200), part(2, 3, 200, 400)], 'aकि')).toEqual([
      { startMs: 0, endMs: 100, startChar: 0, endChar: 1 },
      { startMs: 100, endMs: 400, startChar: 1, endChar: 3 },
    ]);
  });

  it('keeps a conjunct together', () => {
    // "क्ष" is क + ् + ष, one grapheme cluster.
    expect(normalizedSyllables([part(0, 2), part(2, 3)], 'क्ष')).toEqual([]);
  });

  it('keeps a mark with the letter before it while still splitting real boundaries', () => {
    // "aकि": a | क + ि. The second boundary lands inside कि and moves past it.
    const spans = normalizedSyllables([part(0, 1), part(1, 2), part(2, 3)], 'aकि');
    expect(spans.map((s) => [s.startChar, s.endChar])).toEqual([
      [0, 1],
      [1, 3],
    ]);
  });

  it('preserves ordinary Latin syllable splits', () => {
    const spans = normalizedSyllables([part(0, 2), part(2, 5)], 'hello');
    expect(spans.map((s) => [s.startChar, s.endChar])).toEqual([
      [0, 2],
      [2, 5],
    ]);
  });

  it('handles Gurmukhi clusters', () => {
    // "ਸਤਿ" is ਸ + ਤਿ: the vowel sign stays with ਤ.
    const spans = normalizedSyllables([part(0, 1), part(1, 2), part(2, 3)], 'ਸਤਿ');
    expect(spans.map((s) => [s.startChar, s.endChar])).toEqual([
      [0, 1],
      [1, 3],
    ]);
  });

  it('keeps a Gurmukhi conjunct together across its virama', () => {
    // "ਕ੍ਰਿਪਾ" segments as ਕ੍ + ਰਿ + ਪਾ; a span may not start at ਰ, or ਕ੍ loses its join.
    const spans = normalizedSyllables(
      [part(0, 2), part(2, 4), part(4, 6)],
      'ਕ੍ਰਿਪਾ',
    );
    expect(spans.map((s) => [s.startChar, s.endChar])).toEqual([
      [0, 4],
      [4, 6],
    ]);
  });
});

describe('Indic TTML round trip', () => {
  it('does not split a letter from its matra when writing TTML back out', () => {
    const ttml =
      '<tt xmlns="http://www.w3.org/ns/ttml"><body><div>' +
      '<p begin="0.000" end="2.000"><span begin="0.000" end="1.000">क</span><span begin="1.000" end="2.000">ि</span></p>' +
      '</div></body></tt>';
    const [line] = parseTtml(ttml).filter((l) => l.text);
    expect(line!.text).toBe('कि');
    expect(line!.words[0]!.syllables).toEqual([]);
    const written = writeTtml([line!]);
    expect(written).toContain('कि');
    expect(written).not.toMatch(/क<\/span>[^<]*<span[^>]*>ि/);
  });
});
