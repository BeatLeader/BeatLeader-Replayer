const TOKENS = {
  text: "--text",
  dim: "--dim",
  faint: "--faint",
  accent: "--accent",
  accent2: "--accent2",
  border: "--glass-border",
  bg: "--page-bg",
  red: "--red",
  blue: "--blue",
  select: "--select",
  key: "--key",
  gridBar: "--tl-grid-bar",
  gridBeat: "--tl-grid-beat",
  gridSub: "--tl-grid-sub",
  song: "--tl-song",
  strip: "--tl-strip",
  row: "--tl-row",
  rowAlt: "--tl-row-alt",
  label: "--tl-label",
  pick: "--tl-pick",
  onsetLow: "--tl-onset-low",
  onsetMid: "--tl-onset-mid",
  onsetHigh: "--tl-onset-high",
  bpm: "--tl-bpm",
  wall: "--tl-wall",
  bomb: "--tl-bomb",
  bombEdge: "--tl-bomb-edge",
  event: "--tl-event",
  off: "--tl-off",
  boost: "--tl-boost",
  rotation: "--tl-rotation",
  translation: "--tl-translation",
  fx: "--tl-fx",
} as const;

export type Colors = Record<keyof typeof TOKENS, string>;

// a canvas takes no var(): the computed colors
export function readColors(el: HTMLElement): Colors {
  const probe = document.createElement("span");
  probe.hidden = true;
  el.append(probe);
  const out = {} as Colors;
  for (const [key, name] of Object.entries(TOKENS)) {
    probe.style.color = `var(${name})`;
    out[key as keyof Colors] = getComputedStyle(probe).color;
  }
  probe.remove();
  return out;
}

export function readFont(el: HTMLElement, fallback: string): string {
  return getComputedStyle(el).getPropertyValue("--font").trim() || fallback;
}

export function withAlpha(color: string, alpha: number): string {
  const [r, g, b] = (color.match(/[\d.]+/g) ?? []).map(Number);
  return `rgba(${r},${g},${b},${alpha.toFixed(3)})`;
}

export function noteColor(C: Colors, c: number): string {
  return c === 0 ? C.red : c === 1 ? C.blue : C.text;
}
