// Switches without a stop: a new replay staged beside the load that plays, swapped in on one frame.
import type { Player } from "../pkg/bsr_web.js";

// Frames arrive faster than the song plays; the player's LIGHT_LEAD (1.5 s) moves the light show onto later frames.
export const SWAP_LEAD = 2;

export interface StagedLoad {
  stage: "pending" | "committed" | "promoted" | "cancelled" | null;
  stageFresh?: boolean;
  stagedSession?: unknown;
  envDone?: boolean;
  live?: { due?(): boolean };
}

export interface ReplayStatus {
  framesComplete?: boolean;
  lastFrameTime?: number | null;
}

// A call while nothing is staged is dropped: it would land in the playing session.
export function stagedPlayer(player: Player, load: StagedLoad): Player {
  return new Proxy(player, {
    get(target, key) {
      const v: unknown = Reflect.get(target, key);
      if (typeof v !== "function") return v;
      return (...args: unknown[]) => {
        if (load.stage === "cancelled") return undefined;
        if (load.stage !== "pending") return v.apply(target, args);
        if (key === "swap_replay")
          return target.stage_replay(...(args as [string, string]));
        if (key === "reset" && load.stageFresh)
          return target.stage_load(...(args as [string, string]));
        if (!target.stage_focus(true)) return undefined;
        try {
          return v.apply(target, args);
        } finally {
          target.stage_focus(false);
        }
      };
    },
  });
}

export function framesCover(
  status: ReplayStatus | null | undefined,
  time: number,
): boolean {
  if (!status) return false;
  if (status.framesComplete) return true;
  return (
    typeof status.lastFrameTime === "number" &&
    status.lastFrameTime >= time + SWAP_LEAD
  );
}

export function commitWait(
  load: StagedLoad | null | undefined,
  status: ReplayStatus | null | undefined,
  time: number,
  objectsLoaded: boolean,
): string | null {
  if (!load || load.stage !== "pending") return "not staged";
  if (!load.stagedSession) return "setup";
  if (!load.envDone) return "environment";
  if (!objectsLoaded) return "objects";
  if (load.live) return load.live.due && load.live.due() ? null : "due";
  if (!framesCover(status, time)) return "frames";
  return null;
}
