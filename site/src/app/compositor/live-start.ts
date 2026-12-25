// When a live map's song starts: who it waits for and how long. No imports at run time, so node tests can load it.
import type { LivePlayer } from "./protocol.ts";

// How a live map starts: with waitForAll, once every live player is ready on it (at most waitSeconds)
export interface LiveStart {
  waitForAll: boolean;
  waitSeconds?: number;
}

export interface StartingPlayer extends LivePlayer {
  map: string;
}

// Players started together ("wait for all") finish loading close together: the song waits this long for the rest
const GATHER_MS = 3000;
// A stream whose first frame is this far into the song was joined partway (a reload), so the others already play
const JOINED_LATE = 5;

const WAITING = ["connecting", "reconnecting", "waiting"];
export function streaming(p: LivePlayer): boolean {
  return !!(
    p.ready &&
    p.live &&
    !p.live.ended &&
    !WAITING.includes(p.live.status as string)
  );
}

// Whether the owner's live map still waits for the other live players before its song starts: by default the ones
// already loading it, for a few seconds; with waitForAll every one that doesn't stream another map, up to waitSeconds.
export function waitsForPlayers(
  owner: { map: string; first: number; waitedMs: number },
  others: StartingPlayer[],
  { waitForAll, waitSeconds = 30 }: LiveStart,
): boolean {
  if (!waitForAll)
    return (
      owner.waitedMs <= GATHER_MS &&
      others.some((p) => !p.ready && p.map === owner.map)
    );
  const late = owner.first > JOINED_LATE;
  if (owner.waitedMs > (late ? GATHER_MS : waitSeconds * 1000)) return false;
  return others.some(
    (p) =>
      !(p.ready && p.map === owner.map) &&
      !(streaming(p) && p.map !== owner.map),
  );
}
