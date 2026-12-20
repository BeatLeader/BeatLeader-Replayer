import type { KeyRef } from "../lights/keys.ts";
import { selKey, type Kind, type Obj } from "../state/model.ts";

export interface Moving {
  kind: Kind;
  obj: Obj;
  head: boolean;
  tail: boolean;
}

export interface MoveDrag {
  type: "move";
  x0: number;
  y0: number;
  cell0: [number, number] | null;
  moving: Map<string, Moving>;
  selected: number;
  db: number;
  dc: number;
  dl: number;
  dbMin: number;
  dc0: number;
  dc1: number;
  dl0: number;
  dl1: number;
  started: boolean;
  click: string | null;
}

export interface KeysDrag {
  type: "keys";
  x0: number;
  y0: number;
  db: number;
  dbMin: number;
  started: boolean;
  moving: Set<string>;
  click: KeyRef[] | null;
}

export interface RectDrag {
  type: "rect";
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  add: boolean;
  click?: number;
}

export type Drag =
  | { type: "seek"; x0: number; b0: number; started: boolean }
  | { type: "wall"; b0: number; c0: number; b1: number; c1: number }
  | RectDrag
  | KeysDrag
  | MoveDrag;

export function shifted(m: Moving, db: number, dc: number, dl: number): Obj {
  const o = { ...m.obj };
  if (m.head) {
    o.b += db;
    if (dc) o.x += dc;
    if (dl) o.y += dl;
  }
  if (m.tail && "tb" in o) {
    o.tb += db;
    if (dc) o.tx += dc;
    if (dl) o.ty += dl;
  }
  return o;
}

export function attach(
  lists: Record<Kind, Obj[]>,
  moving: Map<string, Moving>,
) {
  const spot = (b: number, x: number, y: number) => `${b}|${x}|${y}`;
  const notes = new Set<string>();
  for (const m of moving.values())
    if (m.kind === "note") notes.add(spot(m.obj.b, m.obj.x, m.obj.y));
  if (!notes.size) return;
  for (const kind of ["arc", "chain"] as const)
    for (const o of lists[kind]) {
      const key = selKey(kind, o.id);
      if (moving.has(key)) continue;
      const head = notes.has(spot(o.b, o.x, o.y));
      const tail = kind === "arc" && notes.has(spot(o.tb, o.tx, o.ty));
      if (head || tail)
        moving.set(key, {
          kind,
          obj: o,
          head: head || kind === "chain",
          tail: tail || kind === "chain",
        });
    }
}

export function moveLimits(moving: Map<string, Moving>, onGrid: boolean) {
  let dbMin = -Infinity;
  let [dc0, dc1, dl0, dl1] = [-3, 3, -2, 2];
  const fit = (x: number, y: number, w = 1) => {
    if (Number.isInteger(x) && x >= 0 && x + w <= 4) {
      dc0 = Math.max(dc0, -x);
      dc1 = Math.min(dc1, 4 - w - x);
    }
    if (Number.isInteger(y) && y >= 0 && y <= 2) {
      dl0 = Math.max(dl0, -y);
      dl1 = Math.min(dl1, 2 - y);
    }
  };
  for (const m of moving.values()) {
    const o = m.obj;
    if (m.head) {
      dbMin = Math.max(dbMin, -o.b);
      if (onGrid) fit(o.x, o.y, m.kind === "wall" ? Math.max(1, o.w) : 1);
    }
    if (m.tail && "tb" in o) fit(o.tx, o.ty);
  }
  return { dbMin, dc0, dc1, dl0, dl1 };
}

export function moveLabel(d: MoveDrag): string {
  const parts = [];
  if (d.db)
    parts.push(
      `${d.db > 0 ? "+" : ""}${+d.db.toFixed(3)} beat${Math.abs(d.db) === 1 ? "" : "s"}`,
    );
  const steps = (n: number, unit: string, plus: string, minus: string) =>
    `${Math.abs(n)} ${unit}${Math.abs(n) > 1 ? "s" : ""} ${n > 0 ? plus : minus}`;
  if (d.dc) parts.push(steps(d.dc, "column", "right", "left"));
  if (d.dl) parts.push(steps(d.dl, "row", "up", "down"));
  const what = d.selected === 1 ? "1 object" : `${d.selected} objects`;
  return `Move ${what}: ${parts.join(", ") || "no change"}`;
}
