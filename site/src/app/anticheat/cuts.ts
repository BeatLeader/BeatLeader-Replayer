// The player's check of every cut (Player.inspect_cuts) as the panel lists it.
import type { Mark } from "./inspected.ts";

export type CutFlag = "outside" | "direction" | "slow" | "saber" | "unmatched";

export interface Blade {
  // the song time of the frame it cut on
  time: number;
  // millimetres between the blade's sweep and the note's box; below 0 it went that far in
  gap: number;
  limit: number;
  scale: number | null;
  // degrees off the arrow; null: any direction counts
  direction: number | null;
  placeError: number | null;
  turnError: number | null;
}

export interface Cut {
  event: number;
  time: number;
  hand: 0 | 1 | null;
  kind: "good" | "bad" | "miss" | "bomb" | "unknown";
  flags: CutFlag[];
  note: {
    time: number;
    line: number;
    layer: number;
    color: number;
    direction: number;
    kind: "note" | "bomb" | "chain" | "link";
  } | null;
  cut: {
    speed: number;
    distance: number;
    deviation: number;
    timing: number;
    before: number;
    after: number;
    speedOk: boolean;
    directionOk: boolean;
    saberOk: boolean;
  } | null;
  blade: Blade | null;
}

export interface CutReport {
  rules: {
    proMode: boolean;
    oldDots: boolean;
    directionTolerance: number;
    hitboxLimit: number;
    minSpeed: number;
  };
  placement: {
    heightShift: number;
    turnSpread: number;
    turn: "head" | "own" | "upright";
    // good cuts only the recorded angles would put outside: above 0 the angles are wrong
    contradicted: number;
  };
  measured: number;
  otherSabers: boolean;
  otherPlaces: boolean;
  counts: Record<CutFlag, number>;
  cuts: Cut[];
}

export type CutFilter = "all" | CutFlag | "bad" | "miss";
export type CutOrder = "time" | "gap" | "direction" | "speed" | "distance";

export const FLAG_NAMES: Record<CutFlag, string> = {
  outside: "Outside the hitbox",
  direction: "Wrong direction",
  slow: "Too slow",
  saber: "Wrong saber",
  unmatched: "No matching frame",
};

const FINDINGS: CutFlag[] = ["outside", "direction", "slow", "saber"];

export const flagged = (cut: Cut): boolean =>
  cut.flags.some((flag) => FINDINGS.includes(flag));

export const cutTime = (cut: Cut): number => cut.blade?.time ?? cut.time;

function matches(cut: Cut, filter: CutFilter): boolean {
  if (filter === "all") return true;
  if (filter === "bad") return cut.kind === "bad" || cut.kind === "bomb";
  if (filter === "miss") return cut.kind === "miss";
  return cut.flags.includes(filter);
}

// The furthest from normal first; without a value last.
const RANKS: Record<Exclude<CutOrder, "time">, (cut: Cut) => number | null> = {
  gap: (cut) => cut.blade && cut.blade.gap,
  direction: (cut) =>
    cut.blade?.direction == null ? null : Math.abs(cut.blade.direction),
  speed: (cut) => (cut.cut ? -cut.cut.speed : null),
  distance: (cut) => (cut.cut ? Math.abs(cut.cut.distance) : null),
};

export function listed(
  cuts: Cut[],
  filter: CutFilter,
  hand: 0 | 1 | null,
  order: CutOrder,
): Cut[] {
  const kept = cuts.filter(
    (cut) => matches(cut, filter) && (hand === null || cut.hand === hand),
  );
  if (order === "time") return kept.sort((a, b) => cutTime(a) - cutTime(b));
  const rank = RANKS[order];
  return kept.sort((a, b) => (rank(b) ?? -Infinity) - (rank(a) ?? -Infinity));
}

// The cut a report's mark is about: the same note, else the nearest one of that hand at its time.
export function cutOfMark(cuts: Cut[], mark: Mark): Cut | null {
  if (mark.kind !== "note") return null;
  const note = mark.note;
  let best: Cut | null = null;
  let bestScore = Infinity;
  for (const cut of cuts) {
    const away = Math.abs(cut.time - mark.time);
    if (away > 0.25) continue;
    const same =
      !!note &&
      !!cut.note &&
      cut.note.line === note.line &&
      cut.note.layer === note.layer &&
      cut.note.color === note.color &&
      Math.abs(cut.note.time - note.time) < 0.02;
    const otherHand =
      mark.hand !== null && cut.hand !== null && cut.hand !== mark.hand;
    const score = away + (same ? 0 : 1) + (otherHand ? 1 : 0);
    if (score < bestScore) [best, bestScore] = [cut, score];
  }
  return best;
}

// The next one after (or before) `time` in song order; the frame it was cut on counts as reached.
export function neighbour(
  cuts: Cut[],
  time: number,
  steps: 1 | -1,
  wanted: (cut: Cut) => boolean,
): Cut | null {
  const near = 0.0005;
  let best: Cut | null = null;
  for (const cut of cuts) {
    if (!wanted(cut)) continue;
    const at = cutTime(cut);
    if (steps > 0 ? at <= time + near : at >= time - near) continue;
    if (!best || (steps > 0 ? at < cutTime(best) : at > cutTime(best)))
      best = cut;
  }
  return best;
}
