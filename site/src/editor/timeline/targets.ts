import type { Lane } from "../lights/lanes.ts";
import type { EditorState } from "../state/state.svelte.ts";
import {
  ARROW_W,
  cursorFor,
  MARKS,
  rowsFor,
  RULER,
  SOUNDS_Y,
  WAVE,
  type ShownRow,
} from "./layout.ts";

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface TimelineView {
  canvas: HTMLCanvasElement;
  width: number;
  header: number;
  body: number;
  lanes: Lane[];
  rows: ShownRow[];
  scrollRow: number;
  maxScroll: number;
}

export const shownTimelines = new WeakMap<EditorState, () => TimelineView>();

export interface Span {
  width: number;
  beat: number;
  pxPerBeat: number;
  snap: number;
}

export type Beat = number | `+${number}` | `-${number}`;

export const beatOf = (b: Beat, cursor: number) =>
  typeof b === "number" ? b : cursor + parseFloat(b);

const SPOT = 12;

export const beatX = (v: Span, beat: number) =>
  cursorFor(v.width) + (beat - v.beat) * v.pxPerBeat;

function around(
  v: Span,
  beat: number,
  most: number,
  y: number,
  h: number,
  from: number,
): Rect | null {
  const x = beatX(v, beat);
  const w = Math.min(most, v.pxPerBeat / v.snap);
  if (x - w / 2 < from || x + w / 2 > v.width) return null;
  return { x: x - w / 2, y, w, h };
}

export const rulerRect = (v: Span, beat: number) =>
  around(v, beat, SPOT, 1, RULER - 2, 0);

export type HeaderPart = "song" | "sounds" | "marks";

export function headerRect(
  width: number,
  header: number,
  part: HeaderPart,
): Rect | null {
  const sounds = header - SOUNDS_Y - MARKS;
  const [y, h] =
    part === "song"
      ? [RULER, WAVE]
      : part === "sounds"
        ? [SOUNDS_Y, sounds]
        : [SOUNDS_Y + sounds, MARKS];
  return h > 0 ? { x: 0, y, w: width, h } : null;
}

export const namesLane = (lane: Lane, name: string, prop?: string) =>
  prop === undefined
    ? lane.kind !== "prop" && lane.label === name
    : lane.kind === "prop" && lane.group?.name === name && lane.label === prop;

export const laneRect = (v: Span, row: ShownRow, beat: number) =>
  row.labelW
    ? around(v, beat, SPOT, row.y + 1, row.lane.h - 2, row.labelW)
    : null;

export function labelRect(row: ShownRow, arrow = false): Rect | null {
  if (!row.labelW) return null;
  const toggle = row.lane.kind === "track" ? ARROW_W : 0;
  const [y, h] = [row.y + 1, row.lane.h - 2];
  if (arrow) return toggle ? { x: 0, y, w: toggle, h } : null;
  return row.labelW > toggle
    ? { x: toggle, y, w: row.labelW - toggle, h }
    : null;
}

export function scrollToShow(
  lanes: Lane[],
  index: number,
  scroll: number,
  header: number,
  body: number,
  maxScroll: number,
): number {
  if (index < scroll) return index;
  for (let at = scroll; at <= maxScroll; at++)
    if (rowsFor(lanes, at, header, body).some((r) => r.lane === lanes[index]))
      return at;
  return scroll;
}
