import type { Channel } from "../analysis/types.ts";
import { lowerBound, STRONG } from "../sound/sounds.ts";
import type { EditorState } from "../state/state.svelte.ts";
import {
  SOUND_ROW,
  SOUNDS_Y,
  type Grid,
  type Hit,
  type KeyHit,
} from "./layout.ts";

export function hitAt(hits: Hit[], x: number, y: number): Hit | null {
  for (let i = hits.length - 1; i >= 0; i--) {
    const h = hits[i];
    if (x >= h.x0 && x <= h.x1 && y >= h.y0 && y <= h.y1) return h;
  }
  return null;
}

export function keyHitAt(
  keyHits: KeyHit[],
  x: number,
  y: number,
): KeyHit | null {
  let best: KeyHit | null = null;
  let bestDx = Infinity;
  for (const h of keyHits)
    if (x >= h.x0 && x <= h.x1 && y >= h.y0 && y <= h.y1) {
      const dx = Math.abs((h.x0 + h.x1) / 2 - x);
      if (dx < bestDx) {
        best = h;
        bestDx = dx;
      }
    }
  return best;
}

export function cellAt(g: Grid, y: number): [number, number] | null {
  const c = Math.floor((y - g.header) / g.lane);
  if (c < 0 || c > 3) return null;
  const r = Math.floor((y - g.header - c * g.lane - 2) / g.row);
  return [c, 2 - Math.max(0, Math.min(2, r))];
}

export function soundAt(
  s: EditorState,
  cursorX: number,
  x: number,
  y: number,
): { channel: Channel; index: number } | null {
  const row = Math.floor((y - SOUNDS_Y) / SOUND_ROW);
  const channel = s.song.soundChannels[row];
  if (y < SOUNDS_Y || !channel) return null;
  const beat = s.beat + (x - cursorX) / s.pxPerBeat;
  const t = s.beatToTime(beat);
  const slack = (5 / s.pxPerBeat) * (60 / s.bpmAt(beat));
  const { times, strengths } = channel;
  let best = -1;
  let bestDx = 5;
  for (
    let i = lowerBound(times, t - slack);
    i < times.length && times[i] <= t + slack;
    i++
  ) {
    const dx = Math.abs(
      cursorX + (s.timeToBeat(times[i]) - s.beat) * s.pxPerBeat - x,
    );
    if (dx <= bestDx && (strengths[i] >= STRONG || best < 0)) {
      best = i;
      bestDx = dx;
    }
  }
  return { channel, index: best };
}
