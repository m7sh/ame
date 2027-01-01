// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from 'vitest';
import { pickAmbientMood, resolveAmbientEffect, useAmbientEffects } from './ambientEffects';

describe('ambientEffects', () => {
  beforeEach(() => {
    localStorage.clear();
    useAmbientEffects.setState({ mode: 'auto', intensity: 'normal' });
  });

  it('picks mood from track metadata in auto mode', () => {
    expect(pickAmbientMood({ title: 'Prologue', artist: 'John Williams', album: "Harry Potter and the Sorcerer's Stone (Original Motion Picture Soundtrack)" })).toBe('embers');
    expect(pickAmbientMood({ title: 'Let It Snow', artist: 'Various Artists', album: 'Christmas Classics' })).toBe('snow');
    expect(pickAmbientMood({ title: 'Midnight Starlight', artist: 'Synth Lab', album: 'Galaxy' })).toBe('starlight');
    expect(pickAmbientMood({ title: 'Sunday Morning', artist: 'Acoustic Trio', album: 'Cafe Vibes' })).toBe('fireflies');
    expect(pickAmbientMood(null)).toBe('fireflies');
  });

  it('respects explicit mode overrides and off', () => {
    expect(resolveAmbientEffect('off', { title: 'Prologue', album: 'Soundtrack' })).toBeNull();
    expect(resolveAmbientEffect('snow', { title: 'Prologue', album: 'Soundtrack' })).toBe('snow');
    expect(resolveAmbientEffect('auto', { title: 'Christmas at Hogwarts' })).toBe('snow');
  });

  it('persists mode and intensity changes', () => {
    useAmbientEffects.getState().setMode('embers');
    useAmbientEffects.getState().setIntensity('vivid');
    const saved = JSON.parse(localStorage.getItem('ame:ambient-effects') ?? '{}') as Record<string, unknown>;
    expect(saved).toEqual({ mode: 'embers', intensity: 'vivid' });
  });
});
