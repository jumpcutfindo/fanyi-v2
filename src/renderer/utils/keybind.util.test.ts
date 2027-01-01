import { describe, expect, it } from 'vitest';
import { keybindDisplayTokens, keybindFromEvent } from './keybind.util';

describe('keybind util', () => {
  it('When capturing modifier keys, then it produces a canonical accelerator', () => {
    expect(
      keybindFromEvent({
        key: 'a',
        ctrlKey: true,
        shiftKey: true,
        altKey: false,
        metaKey: false,
      })
    ).toBe('Control+Shift+A');
  });

  it('When capturing Meta, named keys, and punctuation, then it uses canonical tokens', () => {
    expect(
      keybindFromEvent({
        key: ' ',
        ctrlKey: false,
        shiftKey: false,
        altKey: false,
        metaKey: true,
      })
    ).toBe('Super+Space');
    expect(
      keybindFromEvent({
        key: 'ArrowUp',
        ctrlKey: true,
        shiftKey: false,
        altKey: false,
        metaKey: false,
      })
    ).toBe('Control+Up');
    expect(
      keybindFromEvent({
        key: ';',
        ctrlKey: true,
        shiftKey: false,
        altKey: false,
        metaKey: false,
      })
    ).toBe('Control+;');
  });

  it('When displaying keybind tokens, then it maps canonical and legacy labels for the UI', () => {
    expect(keybindDisplayTokens('Control+Super+Space')).toEqual([
      'Ctrl',
      '⌘',
      'Space',
    ]);
    expect(keybindDisplayTokens('Ctrl + Meta + A')).toEqual(['Ctrl', '⌘', 'A']);
  });
});
