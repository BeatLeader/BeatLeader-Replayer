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

export interface Grid {
  header: number;
  row: number;
  lane: number;
}

export const heightFor = (header: number, row: number) =>
  header + 4 * (row * 3 + 3) + 2;

export const clampCol = (x: number) => Math.max(0, Math.min(3, Math.round(x)));
export const clampLayer = (y: number) =>
  Math.max(0, Math.min(2, Math.round(y)));

export const cellY = (g: Grid, x: number, y: number) =>
  g.header + clampCol(x) * g.lane + 2 + (2 - clampLayer(y)) * g.row;

export interface ShownRow {
  lane: Lane;
  y: number;
  labelW: number;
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
  grid: Grid;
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
