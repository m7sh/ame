import { beforeEach, describe, expect, it, vi } from 'vitest';

const schemes = new Map<string, { plugin: unknown; priority: number }>();

vi.mock('shaka-player/dist/shaka-player.compiled', () => ({
  default: {
    net: {
      NetworkingEngine: {
        PluginPriority: { FALLBACK: 1, PREFERRED: 2, APPLICATION: 3 },
        RequestType: { MANIFEST: 0, SEGMENT: 1 },
        registerScheme: (scheme: string, plugin: unknown, priority = 3) => {
          const existing = schemes.get(scheme);
          if (!existing || priority >= existing.priority) {
            schemes.set(scheme, { plugin, priority });
          }
        },
        unregisterScheme: (scheme: string) => {
          schemes.delete(scheme);
        },
      },
      HttpFetchPlugin: {
        isSupported: () => true,
        parse: function HttpFetchPluginParse() {},
      },
    },
  },
}));

import shaka from 'shaka-player/dist/shaka-player.compiled';
import { ShakaPlayerAdapter } from './ShakaPlayerAdapter';

function fakePlayer() {
  const engine = {
    registerRequestFilter: vi.fn(),
    unregisterRequestFilter: vi.fn(),
    registerResponseFilter: vi.fn(),
    unregisterResponseFilter: vi.fn(),
  };
  return { getNetworkingEngine: () => engine } as unknown as shaka.Player;
}

describe('ShakaPlayerAdapter scheme lifecycle', () => {
  beforeEach(() => {
    schemes.clear();
  });

  it('restores HttpFetchPlugin on http and https when disposed instead of leaving schemes unregistered', () => {
    const adapter = new ShakaPlayerAdapter();
    adapter.initialize(fakePlayer(), {} as never, {} as never);
    expect(schemes.get('http')?.priority).toBe(2);
    expect(schemes.get('https')?.priority).toBe(2);

    adapter.dispose();
    expect(schemes.get('http')?.plugin).toBe(shaka.net.HttpFetchPlugin.parse);
    expect(schemes.get('https')?.plugin).toBe(shaka.net.HttpFetchPlugin.parse);
    expect(schemes.get('http')?.priority).toBe(1);
    expect(schemes.get('https')?.priority).toBe(1);
  });

  it('does not clobber a newer active adapter when an older deck disposes', () => {
    const deckA = new ShakaPlayerAdapter();
    const deckB = new ShakaPlayerAdapter();
    deckA.initialize(fakePlayer(), {} as never, {} as never);
    deckB.initialize(fakePlayer(), {} as never, {} as never);
    const activePlugin = schemes.get('https')?.plugin;

    deckA.dispose();
    expect(schemes.get('https')?.plugin).toBe(activePlugin);
    expect(schemes.get('https')?.priority).toBe(2);

    deckB.dispose();
    expect(schemes.get('https')?.plugin).toBe(shaka.net.HttpFetchPlugin.parse);
  });
});
