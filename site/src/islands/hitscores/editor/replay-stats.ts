// The replay's good cuts and miss / bad-cut / bomb counts for the editor's bars, gathered in 10 s windows per frame.
import { ReplayCuts } from "../../../app/pkg/bsr_web.js";
import type { Gameplay } from "../../../app/hud/hsv-edit.ts";

export interface Cut {
  gameplay: Gameplay;
  total: number;
  before: number;
  center: number;
  after: number;
  td: number;
}

export type Stats =
  | { state: "none" }
  | { state: "pending" }
  | { state: "ready"; cuts: Cut[]; misses: number; bad: number; bombs: number };
type Counts = Omit<Extract<Stats, { state: "ready" }>, "state">;

// the guarded player answers undefined once the device is lost or the engine panicked
export interface StatsPlayer {
  timeline?(): string;
  hit_scores(t: number, window: number): Float32Array | undefined;
}

let stats: Counts | null = null;
let statsKey: string | null = null;
let statsRunning = false;
let statsWaiter: (() => void) | null = null;

// `onReady` runs once they are in.
export function replayStats(
  player: StatsPlayer | null,
  onReady?: () => void,
): Stats {
  let tl: { accuracy?: number[][]; frames?: number } | null = null;
  try {
    tl = player && player.timeline ? JSON.parse(player.timeline()) : null;
  } catch (e) {
    tl = null;
  }
  if (!tl || !Array.isArray(tl.accuracy) || !tl.accuracy.length)
    return { state: "none" };
  const first = tl.accuracy[0][0];
  const last = tl.accuracy[tl.accuracy.length - 1][0];
  const key = `${tl.accuracy.length}|${first}|${last}|${tl.frames}`;
  if (key === statsKey && stats) return { state: "ready", ...stats };
  statsWaiter = onReady || null;
  if (key === statsKey && statsRunning) return { state: "pending" };
  statsKey = key;
  stats = null;
  statsRunning = true;
  const gathered = new ReplayCuts();
  const end = last + 3;
  let T = first - 2;
  const step = () => {
    if (statsKey !== key) return;
    let recs: Float32Array | undefined;
    try {
      recs = player!.hit_scores(T + 10, 10);
    } catch (e) {
      statsRunning = false;
      return;
    }
    if (!recs) {
      statsRunning = false;
      return;
    }
    gathered.add(recs);
    T += 10;
    if (T <= end) {
      requestAnimationFrame(step);
      return;
    }
    const values = gathered.cuts();
    const cuts = gathered.gameplays().map((gameplay, i): Cut => {
      const [total, before, center, after, td] = values.subarray(
        i * 5,
        i * 5 + 5,
      );
      return {
        gameplay: gameplay as Gameplay,
        total,
        before,
        center,
        after,
        td,
      };
    });
    stats = {
      cuts,
      misses: gathered.misses(),
      bad: gathered.bad(),
      bombs: gathered.bombs(),
    };
    gathered.free();
    statsRunning = false;
    const f = statsWaiter;
    statsWaiter = null;
    if (f) f();
  };
  requestAnimationFrame(step);
  return { state: "pending" };
}
