import type { Kind, Obj } from "../state/model.ts";
import type { EditorGrid } from "../../app/page/editor-view.ts";
import type { EditorState } from "../state/state.svelte.ts";
import {
  add,
  dot,
  rayBox,
  rotate,
  scale,
  sub,
  type Mat4,
  type Projector,
  type Vec3,
} from "./math.ts";

// scene object rows: [kind, beat, x, y, color or wall width, arc tail beat, world x16, center x3, half x3, arc points]
export const MARK_KINDS: Kind[] = ["note", "bomb", "chain", "wall", "arc"];
export const NOTE_ROW = 0;
export const BOMB_ROW = 1;
export const CHAIN_ROW = 2;
export const WALL_ROW = 3;
export const ARC_ROW = 4;
const ARC_POINTS = 28;

// cut directions 0..7 as (x, y) on the grid
const DIRS: [number, number][] = [
  [0, 1],
  [0, -1],
  [-1, 0],
  [1, 0],
  [-1, 1],
  [1, 1],
  [-1, -1],
  [1, -1],
];
export const LAYER_Y = [0.85, 1.4, 1.9];
export const LINE = 0.6;
export const LAYER = 0.53;
export const lineX = (x: number) => (x - 1.5) * LINE;
export const WALL_FLOOR = 0.1;
export const WALL_ROWS = 5;
export const wallRowY = (row: number) => WALL_FLOOR + (row + 0.5) * LINE;
const PICK_PX = 14;

export interface GridFrame {
  right: Vec3;
  up: Vec3;
  forward: Vec3;
  cutZ: number;
  jumpY: number;
}

export function gridFrame(g: EditorGrid): GridFrame {
  const q = g.rotation;
  const right = rotate(q, [1, 0, 0]);
  const forward = rotate(q, [0, 0, 1]);
  const c0: Vec3 = [g.cells[0], g.cells[1], g.cells[2]];
  return {
    right,
    up: [0, 1, 0],
    forward,
    cutZ: dot(c0, forward),
    jumpY: g.cells[1] - LAYER_Y[0],
  };
}

export const gridPoint = (
  f: GridFrame,
  x: number,
  y: number,
  z: number,
): Vec3 => add(add(scale(f.right, x), scale(f.up, y)), scale(f.forward, z));

export function directionOf(dx: number, dy: number): number {
  let best = 0,
    bestDot = -Infinity;
  const l = Math.hypot(dx, dy) || 1;
  DIRS.forEach(([x, y], i) => {
    const d = (x * dx + y * dy) / (Math.hypot(x, y) * l);
    if (d > bestDot) {
      bestDot = d;
      best = i;
    }
  });
  return best;
}

export const unitDir = (d: number): [number, number] => {
  const v = DIRS[d];
  if (!v) return [0, 0];
  const l = Math.hypot(v[0], v[1]);
  return [v[0] / l, v[1] / l];
};

export function curvePoints(o: number[]): Vec3[] {
  const out: Vec3[] = [];
  for (let i = ARC_POINTS; i + 2 < o.length; i += 3)
    out.push([o[i], o[i + 1], o[i + 2]]);
  return out;
}

export const rowOrigin = (o: number[]): Vec3 => [o[18], o[19], o[20]];
export const rowWorld = (o: number[]): Mat4 => o.slice(6, 22);
export function rowBounds(o: number[]): [Vec3, Vec3] {
  const c = o.slice(22, 25) as Vec3,
    h = o.slice(25, 28) as Vec3;
  return [sub(c, h), add(c, h)];
}

const near = (v: number, w: number) => Math.abs(v - w) < 2e-3;

export function objectOf(
  lists: Record<Kind, Obj[]>,
  o: number[],
): { kind: Kind; obj: Obj | null } {
  const kind = MARK_KINDS[o[0]];
  const [, b, x, y, a, tb] = o;
  const matches = lists[kind].filter(
    (n) =>
      near(n.b, b) &&
      n.x === x &&
      n.y === y &&
      (kind === "bomb" ||
        (kind === "wall" ? n.w === a : (n.c ?? -1) === a)) &&
      (kind !== "arc" || near(n.tb, tb)),
  );
  if (matches.length <= 1 || kind !== "arc") {
    return { kind, obj: matches[0] ?? null };
  }
  const pts = curvePoints(o);
  const tail = pts[pts.length - 1];
  if (!tail) return { kind, obj: matches[0] };
  const w = rowWorld(o);
  const dx = tail[0] - w[12];
  const dy = tail[1] - w[13];
  const dz = tail[2] - w[14];
  const lx = dx * w[0] + dy * w[1] + dz * w[2];
  const ly = dx * w[4] + dy * w[5] + dz * w[6];
  let best = matches[0];
  let bestD = Infinity;
  for (const n of matches) {
    const ty = LAYER_Y[Math.max(0, Math.min(2, Math.round(n.ty)))];
    const dist = Math.hypot(lx - lineX(n.tx), ly - ty);
    if (dist < bestD) {
      bestD = dist;
      best = n;
    }
  }
  return { kind, obj: best };
}

export function noteRow(objects: number[][], n: Obj): number[] | null {
  return (
    objects.find(
      (o) =>
        o[0] === NOTE_ROW &&
        near(o[1], n.b) &&
        o[2] === n.x &&
        o[3] === n.y &&
        o[4] === (n.c ?? -1),
    ) ?? null
  );
}

export function pickRow(
  p: Projector,
  objects: number[][],
  x: number,
  y: number,
  only?: number,
  priority?: (obj: number[]) => number,
): { index: number; t: number } | null {
  const [o, d] = p.ray(x, y);
  let best: { index: number; t: number; tier: number } | null = null;
  for (let index = 0; index < objects.length; index++) {
    const obj = objects[index];
    if (only !== undefined && obj[0] !== only) continue;
    let t: number | null = null;
    if (obj[0] === ARC_ROW) {
      const pts = curvePoints(obj);
      for (let i = 0; i + 1 < pts.length; i++) {
        const pa = p.project(pts[i]),
          pb = p.project(pts[i + 1]);
        if (pa[2] <= 0.01 || pb[2] <= 0.01) continue;
        const dx = pb[0] - pa[0],
          dy = pb[1] - pa[1];
        const l2 = dx * dx + dy * dy || 1;
        const k = Math.max(
          0,
          Math.min(1, ((x - pa[0]) * dx + (y - pa[1]) * dy) / l2),
        );
        if (Math.hypot(x - pa[0] - k * dx, y - pa[1] - k * dy) < PICK_PX) {
          const depth = pa[2] + k * (pb[2] - pa[2]);
          if (t === null || depth < t) t = depth;
        }
      }
    } else {
      const [min, max] = rowBounds(obj);
      t = rayBox(rowWorld(obj), min, max, o, d);
    }
    if (t !== null) {
      const tier = priority ? priority(obj) : 0;
      if (!best || tier < best.tier || (tier === best.tier && t < best.t)) {
        best = { index, t, tier };
      }
    }
  }
  return best ? { index: best.index, t: best.t } : null;
}

export function placedDirection(
  s: EditorState,
  color: number,
  beat: number,
  dragged: number | null | undefined,
): number {
  return (
    dragged ??
    (s.autoDirection
      ? (s.suggestedDirection(color, beat) ?? s.direction)
      : s.direction)
  );
}
