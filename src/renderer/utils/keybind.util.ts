export interface KeybindEventLike {
  key: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

const MODIFIER_KEYS = new Set(['Control', 'Shift', 'Alt', 'Meta']);

const NAMED_KEYS: Record<string, string> = {
  ' ': 'Space',
  Spacebar: 'Space',
  Escape: 'Escape',
  Esc: 'Escape',
  Enter: 'Enter',
  Tab: 'Tab',
  Backspace: 'Backspace',
  Delete: 'Delete',
  Insert: 'Insert',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  CapsLock: 'Capslock',
  NumLock: 'Numlock',
  ScrollLock: 'Scrolllock',
  PrintScreen: 'PrintScreen',
  Pause: 'Pause',
};

const DISPLAY_LABELS: Record<string, string> = {
  Ctrl: 'Ctrl',
  Control: 'Ctrl',
  Meta: '⌘',
  Super: '⌘',
};

/** Emits the canonical accelerator string stored for a pressed key combo. */
export function keybindFromEvent(event: KeybindEventLike): string {
  const tokens: string[] = [];

  if (event.ctrlKey) tokens.push('Control');
  if (event.shiftKey) tokens.push('Shift');
  if (event.altKey) tokens.push('Alt');
  if (event.metaKey) tokens.push('Super');

  if (!MODIFIER_KEYS.has(event.key)) {
    tokens.push(NAMED_KEYS[event.key] ?? event.key.toUpperCase());
  }

  return tokens.join('+');
}

/** Splits canonical (or legacy) keybind strings into friendly UI tokens. */
export function keybindDisplayTokens(keybind: string): string[] {
  return keybind
    .split('+')
    .map((token) => token.trim())
    .filter(Boolean)
    .map((token) => DISPLAY_LABELS[token] ?? token);
}
