// @vitest-environment happy-dom
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import '@uimaxbai/am-lyrics/am-lyrics.js';

/**
 * am-lyrics animates a word by splitting it into one `<span class="char">`
 * per code point. For Devanagari and Gurmukhi that separates a letter from its
 * matras/virama, and each span is shaped alone: the mark has no base left, so
 * the browser draws a dotted circle and the conjunct falls apart. The host is
 * patched (patches/@uimaxbai__am-lyrics) to keep these scripts whole.
 */

const ttml = (body: string, lang = 'hi') =>
  `<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" ` +
  `xml:lang="${lang}" itunes:timing="Word"><head><metadata></metadata></head>` +
  `<body><div><p begin="0.000" end="3.000">${body}</p></div></body></tt>`;

async function render(documentXml: string) {
  const el = document.createElement('am-lyrics') as HTMLElement & {
    ttml: string;
    interpolate: boolean;
    autoScroll: boolean;
    currentTime: number;
    updateComplete: Promise<unknown>;
    shadowRoot: ShadowRoot;
  };
  el.ttml = documentXml;
  el.interpolate = true;
  el.autoScroll = true;
  el.currentTime = 500;
  document.body.append(el);
  await el.updateComplete;
  await el.updateComplete;
  return el;
}

const charSpans = (el: { shadowRoot: ShadowRoot }) =>
  [...el.shadowRoot.querySelectorAll('.char')].map((span) => span.textContent);

// happy-dom's Animation rejects when am-lyrics cancels it on disconnect, which
// Vitest reports as an unhandled error. The test reads the DOM, not motion, so
// a no-op animation is enough.
const fakeAnimation = {
  cancel: () => {},
  finish: () => {},
  play: () => {},
  pause: () => {},
  finished: Promise.resolve(),
  currentTime: 0,
  playState: 'finished',
  effect: null,
  onfinish: null,
  addEventListener: () => {},
  removeEventListener: () => {},
};
beforeAll(() => {
  vi.spyOn(Element.prototype, 'animate').mockReturnValue(fakeAnimation as never);
});
afterAll(() => {
  vi.restoreAllMocks();
});

afterEach(() => {
  document.body.replaceChildren();
});

describe('Indic lyrics shaping', () => {
  it('keeps Hindi matras attached to their letters', async () => {
    const el = await render(ttml('<span begin="0.000" end="1.500">कि</span> <span begin="1.500" end="3.000">है</span>'));
    expect(charSpans(el)).toEqual([]);
    expect(el.shadowRoot.textContent).toContain('कि');
    expect(el.shadowRoot.textContent).toContain('है');
  });

  it('keeps Marathi conjuncts whole', async () => {
    const el = await render(
      ttml('<span begin="0.000" end="1.500">क्ष</span> <span begin="1.500" end="3.000">ज्ञ</span>', 'mr'),
    );
    expect(charSpans(el)).toEqual([]);
    expect(el.shadowRoot.textContent).toContain('क्ष');
    expect(el.shadowRoot.textContent).toContain('ज्ञ');
  });

  it('keeps Punjabi vowel signs attached to their letters', async () => {
    const el = await render(
      ttml('<span begin="0.000" end="1.500">ਸਤਿ</span> <span begin="1.500" end="3.000">ਕ੍ਰਿਪਾ</span>', 'pa'),
    );
    expect(charSpans(el)).toEqual([]);
    expect(el.shadowRoot.textContent).toContain('ਸਤਿ');
    expect(el.shadowRoot.textContent).toContain('ਕ੍ਰਿਪਾ');
  });

  it('still animates Latin lyrics character by character', async () => {
    const el = await render(ttml('<span begin="0.000" end="1.500">hello</span>'));
    expect(charSpans(el)).toEqual(['h', 'e', 'l', 'l', 'o']);
  });
});
