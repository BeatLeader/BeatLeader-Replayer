const CODE_TO_KEY: Record<string, string> = {
  KeyA: "a",
  KeyB: "b",
  KeyC: "c",
  KeyD: "d",
  KeyE: "e",
  KeyF: "f",
  KeyG: "g",
  KeyH: "h",
  KeyI: "i",
  KeyJ: "j",
  KeyK: "k",
  KeyL: "l",
  KeyM: "m",
  KeyN: "n",
  KeyO: "o",
  KeyP: "p",
  KeyQ: "q",
  KeyR: "r",
  KeyS: "s",
  KeyT: "t",
  KeyU: "u",
  KeyV: "v",
  KeyW: "w",
  KeyX: "x",
  KeyY: "y",
  KeyZ: "z",
  Digit0: "0",
  Digit1: "1",
  Digit2: "2",
  Digit3: "3",
  Digit4: "4",
  Digit5: "5",
  Digit6: "6",
  Digit7: "7",
  Digit8: "8",
  Digit9: "9",
  BracketLeft: "[",
  BracketRight: "]",
  Comma: ",",
  Period: ".",
  Minus: "-",
  Equal: "=",
  Slash: "/",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Backquote: "`",
};

/**
 * Returns a lower-cased logical key for editor shortcuts.
 * Keeps named keys and ASCII characters from the active layout (preserving QWERTY/AZERTY/QWERTZ/Dvorak),
 * and falls back to the physical `e.code` mapping when the layout produces non-ASCII characters
 * (e.g. Russian/Cyrillic, Greek, Hebrew, Arabic) or IME `Process`/`Dead` keys.
 */
export function logicalKey(e: KeyboardEvent): string {
  const k = e.key.toLowerCase();
  if (k === "process" || k === "dead") return CODE_TO_KEY[e.code] ?? k;
  if (k.length !== 1 || (k.charCodeAt(0) >= 0x20 && k.charCodeAt(0) <= 0x7e)) {
    return k;
  }
  return CODE_TO_KEY[e.code] ?? k;
}
