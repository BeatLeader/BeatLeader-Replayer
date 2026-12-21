import { WALL_COLUMNS, type Kind, type Obj } from "./model.ts";

export interface NudgeRules {
  v2: boolean;
  maxWallY: number;
}

type Range = readonly [min: number, max: number];

interface End {
  x: "x" | "tx";
  y: "y" | "ty";
  noodle: string;
}

export interface Ends {
  head: boolean;
  tail: boolean;
}

type Custom = Record<string, unknown>;

export const NUDGED_KINDS: Kind[] = ["note", "bomb", "wall", "arc", "chain"];

const NOTE_COLUMNS: Range = [0, 3];
const NOTE_ROWS: Range = [0, 2];
const TAIL: End = { x: "tx", y: "ty", noodle: "tailCoordinates" };
const BOTH: Ends = { head: true, tail: true };
const PRECISE = 1000;

export const isPrecise = (v: number) => v >= PRECISE || v <= -PRECISE;

// Mapping Extensions: lanes left of 1000 go on from -1000 down, layers count straight through
function preciseLane(v: number, by: number): number {
  const lane = (v <= -PRECISE ? v + 2 * PRECISE : v) + by * PRECISE;
  return lane >= PRECISE ? lane : lane - 2 * PRECISE;
}

function preciseLayer(v: number, by: number): number {
  const layer = v + by * PRECISE;
  return isPrecise(layer) ? layer : v;
}

const inRange = (v: number, [min, max]: Range) => v >= min && v <= max;

function plain(v: number, by: number, range: Range): number {
  const to = v + by;
  return !inRange(v, range) || inRange(to, range) ? to : v;
}

function stepped(v: number, by: number, range: Range, lane: boolean): number {
  if (!isPrecise(v)) return plain(v, by, range);
  return lane ? preciseLane(v, by) : preciseLayer(v, by);
}

function wallRows(o: Obj, maxWallY: number): Range {
  const h = o.h;
  const top = Number.isInteger(h) && h >= 1 && h <= 5 ? 5 - h : maxWallY;
  return [0, Math.min(maxWallY, top)];
}

export const customOf = (o: Obj): Custom | null =>
  o.customData && typeof o.customData === "object"
    ? { ...(o.customData as Custom) }
    : null;

export const headKey = (v2: boolean) => (v2 ? "_position" : "coordinates");

function coordsOf(custom: Custom | null, key: string): unknown[] | null {
  const noodle = custom?.[key];
  return Array.isArray(noodle) ? [...noodle] : null;
}

function endsOf(
  kind: Kind,
  o: Obj,
  rules: NudgeRules,
  which: Ends,
): [End, [Range, Range]][] {
  const wall = kind === "wall";
  const out: [End, [Range, Range]][] = [];
  if (which.head)
    out.push([
      { x: "x", y: "y", noodle: headKey(rules.v2) },
      [
        wall ? WALL_COLUMNS : NOTE_COLUMNS,
        wall ? wallRows(o, rules.maxWallY) : NOTE_ROWS,
      ],
    ]);
  if (which.tail && (kind === "arc" || kind === "chain"))
    out.push([TAIL, [NOTE_COLUMNS, NOTE_ROWS]]);
  return out;
}

function moveEnd(
  o: Obj,
  custom: Custom | null,
  end: End,
  by: [number, number],
  ranges: [Range, Range],
) {
  const coords = coordsOf(custom, end.noodle);
  [end.x, end.y].forEach((field, axis) => {
    if (!by[axis]) return;
    const c = coords?.[axis];
    if (coords && typeof c === "number") coords[axis] = c + by[axis];
    else o[field] = stepped(o[field], by[axis], ranges[axis], axis === 0);
  });
  if (custom && coords) custom[end.noodle] = coords;
}

export function nudged(
  kind: Kind,
  obj: Obj,
  dx: number,
  dy: number,
  rules: NudgeRules,
  which: Ends = BOTH,
): Obj {
  const o = { ...obj };
  const custom = customOf(o);
  for (const [end, ranges] of endsOf(kind, o, rules, which))
    moveEnd(o, custom, end, [dx, dy], ranges);
  if (custom) o.customData = custom;
  return o;
}

// a group moves together: values on the grid stay on it
export function gridLimits(
  moving: Iterable<Ends & { kind: Kind; obj: Obj }>,
  rules: NudgeRules,
) {
  const limits = { dc0: -3, dc1: 3, dl0: -2, dl1: 2 };
  for (const { kind, obj, head, tail } of moving) {
    const custom = customOf(obj);
    for (const [end, ranges] of endsOf(kind, obj, rules, { head, tail })) {
      const coords = coordsOf(custom, end.noodle);
      [end.x, end.y].forEach((field, axis) => {
        const v = obj[field];
        const range = ranges[axis];
        if (typeof coords?.[axis] === "number" || !inRange(v, range)) return;
        const [lo, hi] = axis
          ? (["dl0", "dl1"] as const)
          : (["dc0", "dc1"] as const);
        limits[lo] = Math.max(limits[lo], range[0] - v);
        limits[hi] = Math.min(limits[hi], range[1] - v);
      });
    }
  }
  return limits;
}
