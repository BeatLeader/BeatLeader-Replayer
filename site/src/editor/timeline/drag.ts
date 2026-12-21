import type { KeyRef } from "../lights/keys.ts";
import { selKey, type Kind, type Obj } from "../state/model.ts";
import type { Ends } from "../state/nudge.ts";

export interface Moving extends Ends {
  kind: Kind;
  obj: Obj;
}

export interface MoveDrag {
  type: "move";
  x0: number;
  y0: number;
  moving: Map<string, Moving>;
  selected: number;
  db: number;
  dbMin: number;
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
  | RectDrag
  | KeysDrag
  | MoveDrag;

export function shifted(m: Moving, db: number): Obj {
  const o = { ...m.obj };
  if (m.head) o.b += db;
  if (m.tail && "tb" in o) o.tb += db;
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

export function earliestShift(moving: Iterable<Moving>): number {
  let dbMin = -Infinity;
  for (const m of moving) if (m.head) dbMin = Math.max(dbMin, -m.obj.b);
  return dbMin;
}

export function moveLabel(d: Pick<MoveDrag, "selected" | "db">): string {
  const what = d.selected === 1 ? "1 object" : `${d.selected} objects`;
  const by = d.db
    ? `${d.db > 0 ? "+" : ""}${+d.db.toFixed(3)} beat${Math.abs(d.db) === 1 ? "" : "s"}`
    : "no change";
  return `Move ${what}: ${by}`;
}
