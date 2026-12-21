import type { Lane } from "../lights/lanes.ts";
import type { Key, KeyRef } from "../lights/keys.ts";
import type { Kind, Obj } from "../state/model.ts";
import type { EditorState } from "../state/state.svelte.ts";
import type { Colors } from "./colors.ts";

export const RULER = 18;
export const WAVE = 64;
export const MARKS = 14;
export const SOUND_ROW = 12;
export const SOUNDS_Y = RULER + WAVE;
export const ROW_NATURAL = 18;
export const ROW_LEAST = 10;
export const LANE_H = 18;
export const LABEL_W = 210;
export const ARROW_W = 16;

export const heightFor = (header: number, row: number) =>
  header + 4 * (row * 3 + 3) + 2;

export const headerFor = (soundRows: number) =>
  RULER + WAVE + soundRows * SOUND_ROW + MARKS;

export const bodyFor = (height: number, header: number) =>
  Math.max(0, height - header - 2);

export const cursorFor = (width: number) => Math.round(width * 0.25);

export interface ShownRow {
  lane: Lane;
  y: number;
  labelW: number;
}

export function maxScrollFor(lanes: Lane[], body: number): number {
  let sum = 0;
  for (let i = lanes.length - 1; i >= 0; i--) {
    sum += lanes[i].h;
    if (sum > body) return i + 1;
  }
  return 0;
}

export function rowsFor(
  lanes: Lane[],
  scroll: number,
  header: number,
  body: number,
): ShownRow[] {
  const out: ShownRow[] = [];
  let y = header;
  for (let i = scroll; i < lanes.length; i++) {
    if (y + lanes[i].h > header + body) break;
    out.push({ lane: lanes[i], y, labelW: 0 });
    y += lanes[i].h;
  }
  return out;
}

export function visible(
  list: Obj[],
  from: number,
  to: number,
  margin = 0,
): Obj[] {
  let lo = 0;
  let hi = list.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (list[mid].b < from - margin) lo = mid + 1;
    else hi = mid;
  }
  const out: Obj[] = [];
  for (let i = lo; i < list.length && list[i].b <= to; i++) out.push(list[i]);
  return out;
}

export interface Hit {
  kind: Kind;
  id: number;
  obj?: Obj;
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export interface KeyHit {
  refs: KeyRef[];
  keys: Key[];
  lane: Lane;
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export interface Frame {
  ctx: CanvasRenderingContext2D;
  s: EditorState;
  C: Colors;
  font: string;
  header: number;
  from: number;
  to: number;
  w: number;
  X: (b: number) => number;
  at: (kind: Kind, o: Obj) => Obj;
  hits: Hit[];
  keyHits: KeyHit[];
}

export function outline(
  f: Frame,
  key: string,
  x: number,
  y: number,
  ww: number,
  hh: number,
) {
  const { ctx } = f;
  if (f.s.selection.has(key)) {
    ctx.strokeStyle = f.C.select;
    ctx.lineWidth = 2;
    ctx.strokeRect(x - 2, y - 2, ww + 4, hh + 4);
    ctx.lineWidth = 1;
  }
}
