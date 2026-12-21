import type { Kind, Obj } from "./model.ts";
import { customOf, headKey, isPrecise } from "./nudge.ts";

const MIRRORED_DIRECTION = [0, 1, 3, 2, 5, 4, 7, 6, 8, 9];

// Mapping Extensions' NoteData.Mirror: precise lanes mirror around the centre,
// those past the left edge counting down from -1000
export function mirroredLane(x: number): number {
  if (!isPrecise(x)) return 3 - x;
  const i = x <= -1000 ? x + 2000 : x;
  return i >= 4000 ? 3000 - i : 5000 - i;
}

// Mapping Extensions' ObstacleData.Mirror: precise lanes and widths in 1000ths
export function mirroredWallLane(x: number, w: number): number {
  if (!isPrecise(x) && !isPrecise(w)) return 4 - x - w;
  const lane = x <= -1000 ? x + 1000 : x >= 1000 ? x - 1000 : x * 1000;
  const width = !isPrecise(w) ? w * 1000 : w >= 1000 ? w - 1000 : w + 1000;
  const l = 4000 - lane - width;
  return l < 0 ? l - 1000 : l + 1000;
}

export function mirroredCut(d: number): number {
  if (d >= 1000 && d <= 1360) return 2360 - d;
  if (d >= 2000 && d <= 2360) return 4360 - d;
  return MIRRORED_DIRECTION[d] ?? d;
}

const numberAt = (list: unknown, i: number): number | null =>
  Array.isArray(list) && typeof list[i] === "number" ? list[i] : null;

// Noodle's left-handed mirror: lanes -x - 1, a wall's -(x + width); rotations about y and z turn back
function mirrorNoodle(
  kind: Kind,
  obj: Obj,
  o: Obj,
  custom: Record<string, unknown>,
  v2: boolean,
) {
  const flipX = (key: string, to: (x: number) => number) => {
    const x = numberAt(custom[key], 0);
    if (x !== null)
      custom[key] = [to(x), ...(custom[key] as unknown[]).slice(1)];
  };
  const lane = (x: number) => -x - 1;
  const head = headKey(v2);
  if (kind === "wall") {
    const width = numberAt(custom[v2 ? "_scale" : "size"], 0);
    if (numberAt(custom[head], 0) !== null)
      flipX(head, (x) => -(x + (width ?? obj.w)));
    else if (
      width !== null &&
      width !== obj.w &&
      !isPrecise(obj.x) &&
      !isPrecise(obj.w)
    ) {
      // sized by Noodle, placed by its lane
      const to = 4 - obj.x - width;
      if (Number.isInteger(to)) o.x = to;
      else {
        const coords = custom[head];
        custom[head] = [
          to - 2,
          ...(Array.isArray(coords) ? coords.slice(1) : [obj.y]),
        ];
      }
    }
  } else flipX(head, lane);
  if (kind === "arc" || kind === "chain") flipX("tailCoordinates", lane);
  if (kind === "note" || kind === "bomb") flipX(v2 ? "_flip" : "flip", lane);
  for (const key of v2
    ? ["_rotation", "_localRotation"]
    : ["worldRotation", "localRotation"]) {
    const r = custom[key];
    if (typeof r === "number") custom[key] = -r;
    else if (Array.isArray(r) && r.length === 3)
      custom[key] = [r[0], -r[1], -r[2]];
  }
  if (v2 && typeof custom._cutDirection === "number")
    custom._cutDirection = -custom._cutDirection;
}

export function mirrored(kind: Kind, obj: Obj, v2: boolean): Obj {
  const o = { ...obj };
  if (kind === "note" || kind === "arc" || kind === "chain") {
    o.x = mirroredLane(o.x);
    if (o.c === 0 || o.c === 1) o.c = 1 - o.c;
    o.d = mirroredCut(o.d);
    if ("a" in o) o.a = -o.a;
  }
  if (kind === "arc" || kind === "chain") {
    o.tx = mirroredLane(o.tx);
    if ("tc" in o) o.tc = mirroredCut(o.tc);
    if (kind === "arc") o.m = o.m === 1 ? 2 : o.m === 2 ? 1 : o.m;
  }
  if (kind === "bomb") o.x = mirroredLane(o.x);
  if (kind === "wall") o.x = mirroredWallLane(o.x, o.w);
  const custom = customOf(o);
  if (custom) {
    mirrorNoodle(kind, obj, o, custom, v2);
    o.customData = custom;
  }
  return o;
}
