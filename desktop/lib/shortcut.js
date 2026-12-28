'use strict';

/**
 * Push-to-talk hotkey helpers for the desktop shell.
 * - parseHotkey / electronAccelerator are pure and unit-testable.
 * - createGlobalPtt uses uiohook-napi for true hold-to-talk (keydown + keyup)
 *   in any application while the HUD is hidden or unfocused. Electron's
 *   globalShortcut has no key-up event, so main.js uses it only as a toggle
 *   fallback when the native hook cannot load.
 */

function parseHotkey(text) {
  const parts = String(text || 'Ctrl+Shift+Space')
    .split('+')
    .map((s) => s.trim())
    .filter(Boolean);
  const mods = { ctrl: false, shift: false, alt: false, meta: false };
  let key = 'space';
  for (const part of parts) {
    const p = part.toLowerCase();
    if (p === 'ctrl' || p === 'control') mods.ctrl = true;
    else if (p === 'shift') mods.shift = true;
    else if (p === 'alt' || p === 'option') mods.alt = true;
    else if (p === 'meta' || p === 'cmd' || p === 'command' || p === 'win' || p === 'windows' || p === 'super') mods.meta = true;
    else key = p === 'spacebar' ? 'space' : p;
  }
  return { key, mods };
}

const KEY_ALIASES = {
  space: 'Space',
  enter: 'Enter',
  return: 'Enter',
  tab: 'Tab',
  escape: 'Escape',
  esc: 'Escape',
  backspace: 'Backspace',
  delete: 'Delete',
  del: 'Delete',
  insert: 'Insert',
  home: 'Home',
  end: 'End',
  pageup: 'PageUp',
  pagedown: 'PageDown',
  up: 'ArrowUp',
  down: 'ArrowDown',
  left: 'ArrowLeft',
  right: 'ArrowRight',
  arrowup: 'ArrowUp',
  arrowdown: 'ArrowDown',
  arrowleft: 'ArrowLeft',
  arrowright: 'ArrowRight',
  semicolon: 'Semicolon',
  equal: 'Equal',
  comma: 'Comma',
  minus: 'Minus',
  period: 'Period',
  slash: 'Slash',
  backquote: 'Backquote',
  bracketleft: 'BracketLeft',
  backslash: 'Backslash',
  bracketright: 'BracketRight',
  quote: 'Quote',
  '`': 'Backquote',
  '-': 'Minus',
  '=': 'Equal',
  '[': 'BracketLeft',
  ']': 'BracketRight',
  '\\': 'Backslash',
  ';': 'Semicolon',
  "'": 'Quote',
  ',': 'Comma',
  '.': 'Period',
  '/': 'Slash',
};

function uiohookKeyName(key) {
  const lower = String(key || '').toLowerCase();
  if (KEY_ALIASES[lower]) return KEY_ALIASES[lower];
  if (/^[a-z]$/.test(lower)) return lower.toUpperCase();
  if (/^[0-9]$/.test(lower)) return lower;
  if (/^f([1-9]|1[0-9]|2[0-4])$/.test(lower)) return lower.toUpperCase();
  if (/^numpad[0-9]$/.test(lower)) return `Numpad${lower.slice(6)}`;
  return null;
}

function uiohookKeycode(key, keys) {
  const name = uiohookKeyName(key);
  if (!name || !keys) return null;
  const code = keys[name];
  return typeof code === 'number' ? code : null;
}

function modifierKeycodes(keys) {
  if (!keys) return new Set();
  return new Set(
    [keys.Ctrl, keys.CtrlRight, keys.Shift, keys.ShiftRight, keys.Alt, keys.AltRight, keys.Meta, keys.MetaRight].filter(
      (code) => typeof code === 'number'
    )
  );
}

function matchesUiohookKeydown(event, spec, keys) {
  if (!event || !spec) return false;
  const code = uiohookKeycode(spec.key, keys);
  if (code === null || event.keycode !== code) return false;
  return (
    !!event.ctrlKey === spec.mods.ctrl &&
    !!event.shiftKey === spec.mods.shift &&
    !!event.altKey === spec.mods.alt &&
    !!event.metaKey === spec.mods.meta
  );
}

function matchesUiohookKeyup(event, spec, keys) {
  if (!event || !spec) return false;
  if (event.keycode === uiohookKeycode(spec.key, keys)) return true;
  // Releasing a modifier that belongs to the combination also ends push-to-talk.
  if (spec.mods.ctrl && (event.keycode === keys.Ctrl || event.keycode === keys.CtrlRight)) return true;
  if (spec.mods.shift && (event.keycode === keys.Shift || event.keycode === keys.ShiftRight)) return true;
  if (spec.mods.alt && (event.keycode === keys.Alt || event.keycode === keys.AltRight)) return true;
  if (spec.mods.meta && (event.keycode === keys.Meta || event.keycode === keys.MetaRight)) return true;
  return false;
}

const ELECTRON_KEYS = {
  space: 'Space',
  enter: 'Return',
  return: 'Return',
  tab: 'Tab',
  escape: 'Esc',
  esc: 'Esc',
  backspace: 'Backspace',
  delete: 'Delete',
  del: 'Delete',
  insert: 'Insert',
  home: 'Home',
  end: 'End',
  pageup: 'PageUp',
  pagedown: 'PageDown',
  up: 'Up',
  down: 'Down',
  left: 'Left',
  right: 'Right',
  arrowup: 'Up',
  arrowdown: 'Down',
  arrowleft: 'Left',
  arrowright: 'Right',
  '`': '`',
  '-': '-',
  '=': '=',
  '[': '[',
  ']': ']',
  '\\': '\\',
  ';': ';',
  "'": "'",
  ',': ',',
  '.': '.',
  '/': '/',
  ' ': 'Space',
};

function electronKey(key, platform) {
  const lower = String(key || 'space').toLowerCase();
  if (ELECTRON_KEYS[lower]) return ELECTRON_KEYS[lower];
  if (/^[a-z]$/.test(lower)) return lower.toUpperCase();
  if (/^[0-9]$/.test(lower)) return lower;
  if (/^f([1-9]|1[0-9]|2[0-4])$/.test(lower)) return lower.toUpperCase();
  return null;
}

function electronAccelerator(spec, platform = process.platform) {
  if (!spec) return null;
  const mods = [];
  if (spec.mods.ctrl && spec.mods.meta) {
    mods.push(platform === 'darwin' ? 'Control' : 'Control');
    mods.push(platform === 'darwin' ? 'Command' : 'Super');
  } else if (spec.mods.ctrl) {
    mods.push('CommandOrControl');
  } else if (spec.mods.meta) {
    mods.push(platform === 'darwin' ? 'Command' : 'Super');
  }
  if (spec.mods.alt) mods.push('Alt');
  if (spec.mods.shift) mods.push('Shift');
  const key = electronKey(spec.key, platform);
  if (!key) return null;
  return [...mods, key].join('+');
}

function createGlobalPtt({ getHotkey, onStart, onStop, log = () => {}, loadNative = () => require('uiohook-napi') }) {
  let hook = null;
  let keys = null;
  let active = false;
  let reason = '';
  let handlers = null;

  function start() {
    try {
      // Loaded lazily so a missing native library never stops the app.
      const native = loadNative();
      hook = native.uIOhook;
      keys = native.UiohookKey;
    } catch (error) {
      reason = `global keyboard hook is not available (${error.message})`;
      log(reason);
      return { mode: 'unavailable', reason };
    }
    const onKeyDown = (event) => {
      if (active) return;
      const spec = parseHotkey(getHotkey());
      if (!matchesUiohookKeydown(event, spec, keys)) return;
      active = true;
      try {
        onStart();
      } catch (error) {
        log(`push-to-talk start failed: ${error.message}`);
      }
    };
    const onKeyUp = (event) => {
      if (!active) return;
      const spec = parseHotkey(getHotkey());
      if (!matchesUiohookKeyup(event, spec, keys)) return;
      active = false;
      try {
        onStop();
      } catch (error) {
        log(`push-to-talk stop failed: ${error.message}`);
      }
    };
    handlers = { onKeyDown, onKeyUp };
    try {
      hook.on('keydown', onKeyDown);
      hook.on('keyup', onKeyUp);
      hook.start();
      log('global hold-to-talk hook started');
      return { mode: 'hold' };
    } catch (error) {
      reason = `global keyboard hook failed to start (${error.message})`;
      log(reason);
      try {
        hook.off?.('keydown', onKeyDown);
        hook.off?.('keyup', onKeyUp);
      } catch {
        // Ignore.
      }
      try {
        hook.stop?.();
      } catch {
        // Ignore.
      }
      hook = null;
      keys = null;
      handlers = null;
      return { mode: 'unavailable', reason };
    }
  }

  function release() {
    if (!active) return;
    active = false;
    try {
      onStop();
    } catch {
      // Ignore.
    }
  }

  function stop() {
    release();
    if (hook) {
      try {
        if (handlers) {
          hook.off?.('keydown', handlers.onKeyDown);
          hook.off?.('keyup', handlers.onKeyUp);
        }
        hook.stop();
      } catch {
        // Ignore.
      }
    }
    hook = null;
    keys = null;
    handlers = null;
  }

  return {
    start,
    stop,
    release,
    isActive: () => active,
    get mode() {
      return hook ? 'hold' : 'unavailable';
    },
    get reason() {
      return reason;
    },
  };
}

module.exports = {
  parseHotkey,
  uiohookKeyName,
  uiohookKeycode,
  modifierKeycodes,
  matchesUiohookKeydown,
  matchesUiohookKeyup,
  electronKey,
  electronAccelerator,
  createGlobalPtt,
};
