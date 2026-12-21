import { ORTHO_BACK_SCALE } from "../app/page/editor-view.ts";
import { objectName } from "./labels.ts";
import { lightGroups } from "./lights/groups.ts";
import { trackUi } from "./lights/track-ui.svelte.ts";
import { sharedPanes } from "./panes.svelte.ts";
import { songViewToggles, type SongViewPart } from "./sound/songview.svelte.ts";
import { DEFAULT_SOUNDS } from "./sound/sounds.ts";
import { WALL_COLUMNS } from "./state/model.ts";
import type { EditorState } from "./state/state.svelte.ts";
import { LABEL_W } from "./timeline/layout.ts";
import {
  beatOf,
  beatX,
  headerRect,
  labelRect,
  laneRect,
  namesLane,
  rulerRect,
  scrollToShow,
  shownTimelines,
  type Beat,
  type HeaderPart,
  type Rect,
  type Span,
  type TimelineView,
} from "./timeline/targets.ts";
import type { Handle } from "./view3d/gizmo.ts";
import { transformPoint, type Projector, type Vec3 } from "./view3d/math.ts";
import {
  gridFrame,
  gridPoint,
  LAYER_Y,
  lineX,
  WALL_ROWS,
  wallRowY,
} from "./view3d/note-grid.ts";
import { view3dOf, type View3D } from "./view3d/view3d.svelte.ts";

export type TimelineTarget =
  | { ruler: Beat }
  | { header: HeaderPart }
  | { beat: Beat; track: string; prop?: string }
  | { label: string; prop?: string; arrow?: boolean };

export type HandleName = `${"move" | "rotate" | "scale"}-${"x" | "y" | "z"}`;

export type View3dTarget =
  | { at?: [number, number] }
  | { grid: { lane: number; row: number } }
  | { light: { group: string; index: number } }
  | { gizmo: HandleName }
  | { object: string };

export type Target = { timeline: TimelineTarget } | { view3d: View3dTarget };

export interface Recording {
  rect(target: Target): Rect | null;
  reveal(target: Target): Promise<Rect | null>;
  resetUi(): void;
  idle(timeoutMs?: number): Promise<void>;
}

const UI = {
  sideWidth: 400,
  timelineHeight: 326,
  pxPerBeat: 80,
  snap: 4,
  trackScale: 2,
};
const SONG_VIEW_3D: Record<SongViewPart, boolean> = {
  grid: true,
  spectrogram: true,
  channels: true,
  relief: false,
};
const EDGE = 8;
const SPOT = 8;
const FRACTIONS = [0.5, 0.35, 0.65, 0.2, 0.8, 0.05, 0.95];
const MAX_SPOTS = 400;

const frame = () => new Promise<number>((r) => requestAnimationFrame(r));

export function withRecording(s: EditorState): EditorState & Recording {
  const hooks: Recording = {
    rect: (t) => rectOf(s, t),
    reveal: (t) => reveal(s, t),
    resetUi: () => resetUi(s),
    idle: (ms) => idle(s, ms),
  };
  return Object.assign(s, hooks);
}

function rectOf(s: EditorState, t: Target): Rect | null {
  if ("timeline" in t) return timelineRect(s, t.timeline);
  return view3dRect(s, t.view3d);
}

function shown(el: Element, r: Rect): Rect | null {
  if (r.w <= 0 || r.h <= 0) return null;
  const hit = document.elementFromPoint(r.x + r.w / 2, r.y + r.h / 2);
  return hit && el.contains(hit) ? r : null;
}

const spanOf = (s: EditorState, v: TimelineView): Span => ({
  width: v.width,
  beat: s.beat,
  pxPerBeat: s.pxPerBeat,
  snap: s.snap,
});

function onCanvas(v: TimelineView, r: Rect | null): Rect | null {
  if (!r) return null;
  const c = v.canvas.getBoundingClientRect();
  return shown(v.canvas, { x: c.left + r.x, y: c.top + r.y, w: r.w, h: r.h });
}

function timelineRect(s: EditorState, t: TimelineTarget): Rect | null {
  const v = shownTimelines.get(s)?.();
  if (!v) return null;
  if ("header" in t)
    return onCanvas(v, headerRect(v.width, v.header, t.header));
  const span = spanOf(s, v);
  if ("ruler" in t)
    return onCanvas(v, rulerRect(span, beatOf(t.ruler, s.beat)));
  const name = "track" in t ? t.track : t.label;
  const row = v.rows.find((r) => namesLane(r.lane, name, t.prop));
  if (!row) return null;
  return onCanvas(
    v,
    "track" in t
      ? laneRect(span, row, beatOf(t.beat, s.beat))
      : labelRect(row, t.arrow),
  );
}

function absolute(t: TimelineTarget, cursor: number): TimelineTarget {
  if ("ruler" in t) return { ruler: beatOf(t.ruler, cursor) };
  if ("beat" in t) return { ...t, beat: beatOf(t.beat, cursor) };
  return t;
}

async function reveal(s: EditorState, t: Target): Promise<Rect | null> {
  if ("timeline" in t) {
    t = { timeline: absolute(t.timeline, s.beat) };
    await revealTimeline(s, t.timeline);
  }
  await frame();
  await frame();
  return rectOf(s, t);
}

async function revealTimeline(s: EditorState, t: TimelineTarget) {
  if ("track" in t || "label" in t) {
    const name = "track" in t ? t.track : t.label;
    for (;;) {
      const v = shownTimelines.get(s)?.();
      const index = v
        ? v.lanes.findIndex((l) => namesLane(l, name, t.prop))
        : -1;
      if (!v || index < 0) return;
      const want = scrollToShow(
        v.lanes,
        index,
        v.scrollRow,
        v.header,
        v.body,
        v.maxScroll,
      );
      if (want === v.scrollRow) break;
      s.laneScroll = v.scrollRow + Math.sign(want - v.scrollRow);
      await frame();
    }
  }
  if ("label" in t || "header" in t) return;
  const beat = beatOf("ruler" in t ? t.ruler : t.beat, s.beat);
  const v = shownTimelines.get(s)?.();
  if (!v) return;
  const from = s.mode === "lights" && !("ruler" in t) ? LABEL_W : 0;
  const x = beatX(spanOf(s, v), beat);
  if (x < from + EDGE || x > v.width - EDGE) s.seekBeat(beat);
}

function view3dRect(s: EditorState, t: View3dTarget): Rect | null {
  if ("grid" in t) return gridSpot(s, t.grid.lane, t.grid.row);
  if ("light" in t) return lightSpot(s, t.light.group, t.light.index);
  if ("gizmo" in t) return gizmoSpot(s, t.gizmo);
  if ("object" in t) return objectSpot(s, t.object);
  const vp = s.preview.api.viewport();
  return vp.width > 1 && vp.height > 1
    ? { x: vp.left, y: vp.top, w: vp.width, h: vp.height }
    : null;
}

function editing(s: EditorState): { v: View3D; p: Projector } | null {
  const v = view3dOf(s);
  return v.on && v.projector ? { v, p: v.projector } : null;
}

function firstSpot(
  v: View3D,
  spots: [number, number][],
  ok: (x: number, y: number) => boolean,
): Rect | null {
  const canvas = v.overlay;
  if (!canvas) return null;
  const c = canvas.getBoundingClientRect();
  for (const [x, y] of spots.slice(0, MAX_SPOTS)) {
    const [cx, cy] = [c.left + x, c.top + y];
    if (document.elementFromPoint(cx, cy) !== canvas || !ok(x, y)) continue;
    return { x: cx - SPOT / 2, y: cy - SPOT / 2, w: SPOT, h: SPOT };
  }
  return null;
}

function boxSpots(p: Projector, rows: number[][]): [number, number][] {
  const out: [number, number, number][] = [];
  for (const r of rows) {
    const world = r.slice(2, 18);
    const [lo, hi] = [r.slice(18, 21), r.slice(21, 24)];
    for (const fx of FRACTIONS)
      for (const fy of FRACTIONS)
        for (const fz of FRACTIONS) {
          const local: Vec3 = [
            lo[0] + (hi[0] - lo[0]) * fx,
            lo[1] + (hi[1] - lo[1]) * fy,
            lo[2] + (hi[2] - lo[2]) * fz,
          ];
          const [x, y, z] = p.project(transformPoint(world, local));
          if (
            z > 0.05 &&
            x >= EDGE &&
            y >= EDGE &&
            x <= p.width - EDGE &&
            y <= p.height - EDGE
          )
            out.push([
              x,
              y,
              Math.abs(fx - 0.5) + Math.abs(fy - 0.5) + Math.abs(fz - 0.5),
            ]);
        }
  }
  return out.sort((a, b) => a[2] - b[2]).map(([x, y]) => [x, y]);
}

function gridSpot(s: EditorState, lane: number, row: number): Rect | null {
  const e = editing(s);
  const scene = e?.v.scene;
  if (!e || !scene || s.mode !== "notes") return null;
  const walls = s.tool === "wall";
  const [lo, hi] = walls ? WALL_COLUMNS : [0, 3];
  const rows = walls ? WALL_ROWS : LAYER_Y.length;
  if (!Number.isInteger(lane) || lane < lo || lane > hi) return null;
  if (!Number.isInteger(row) || row < 0 || row >= rows) return null;
  const f = gridFrame(scene.grid);
  const height = walls ? wallRowY(row) : LAYER_Y[row];
  const [x, y, z] = e.p.project(
    gridPoint(f, lineX(lane), height + f.jumpY, f.cutZ),
  );
  return z > 0.05 ? firstSpot(e.v, [[x, y]], () => true) : null;
}

function lightSpot(s: EditorState, name: string, index: number): Rect | null {
  const e = editing(s);
  const group = lightGroups(s).find((g) => g.name === name);
  if (!e || !group || s.mode !== "lights") return null;
  const { v, p } = e;
  const rows = (v.api.lightBoxes(Int32Array.from([group.id])) ?? []).filter(
    (r) => r[1] === index,
  );
  const handles = v.lights.shownGizmo();
  return firstSpot(v, boxSpots(p, rows), (x, y) => {
    if (handles?.gizmo.hit(p, x, y, handles.pose)) return false;
    const hit = v.lights.lightAt(x, y);
    return hit?.group === group.id && hit.element === index;
  });
}

function objectSpot(s: EditorState, name: string): Rect | null {
  const e = editing(s);
  if (!e || s.mode !== "environment") return null;
  const { v, p } = e;
  const objects = v.api.envObjects() ?? [];
  const object =
    objects.find(([id]) => id === name) ??
    objects.find(([id]) => objectName(id) === name);
  if (!object) return null;
  const [id, instance, node] = object;
  const rows = v.api.envBoxes(Uint32Array.from([instance, node])) ?? [];
  const handles = v.env.shownGizmo();
  return firstSpot(v, boxSpots(p, rows), (x, y) => {
    if (handles?.gizmo.hit(p, x, y, handles.pose)) return false;
    const [o, d] = p.ray(x, y);
    const hits = v.api.envPick(Float32Array.from([...o, ...d]), 1) ?? [];
    return hits[0]?.[1] === id;
  });
}

function gizmoSpot(s: EditorState, name: HandleName): Rect | null {
  const e = editing(s);
  if (!e) return null;
  const { v, p } = e;
  const shownGizmo =
    s.mode === "lights"
      ? v.lights.shownGizmo()
      : s.mode === "environment"
        ? v.env.shownGizmo()
        : null;
  if (!shownGizmo) return null;
  const { gizmo, pose } = shownGizmo;
  const [kind, axisName] = name.split("-");
  if (gizmo.mode !== (kind === "move" ? "translate" : kind)) return null;
  const axis = "xyz".indexOf(axisName);
  const handle: Handle =
    kind === "rotate" ? { type: "ring", axis } : { type: "axis", axis };
  return firstSpot(v, gizmo.spots(p, pose, handle), () => true);
}

function resetUi(s: EditorState) {
  const panes = sharedPanes();
  if (!panes.sideOpen) panes.toggleSide();
  if (!panes.timelineOpen) panes.toggleTimeline();
  panes.sideWidth = UI.sideWidth;
  panes.saveSide();
  panes.timelineHeight = UI.timelineHeight;
  panes.saveTimeline();
  s.mode = "notes";
  s.tool = "red";
  s.direction = 1;
  s.autoDirection = true;
  s.snap = UI.snap;
  s.pxPerBeat = UI.pxPerBeat;
  s.laneScroll = 0;
  trackUi.open = new Set();
  s.songView = "spectrogram";
  s.songSource = "mix";
  s.sounds = [...DEFAULT_SOUNDS];
  s.setRate(1);
  const v = view3dOf(s);
  v.toggle(false);
  v.view("behind");
  v.setLaneMode("animated", UI.trackScale, false);
  v.setWireframeWalls(false);
  v.setTransparentPassedNotes(false);
  v.setOrthoBackScale(ORTHO_BACK_SCALE);
  v.gizmoMode = "translate";
  v.gizmoSpace = "world";
  v.lights.mode = "rotate";
  for (const [part, on] of Object.entries(SONG_VIEW_3D))
    if (songViewToggles[part as SongViewPart] !== on)
      songViewToggles.toggle(part as SongViewPart);
  s.setPreviewNotes("cut");
}

function busyWith(s: EditorState, decoding: boolean): string[] {
  const out: string[] = [];
  if (s.busy) out.push(s.status || "busy");
  if (s.creating) out.push("creating the map");
  if (s.previewScheduled) out.push("preview reload scheduled");
  if (s.editor) {
    const st = s.preview.state();
    if (!st.ready || st.loading) out.push("preview loading");
  }
  if (decoding) out.push("decoding the song");
  if (s.song.analysisProgress) out.push("song analysis");
  if (s.song.wave && !s.song.spectrogram) out.push("spectrogram");
  return out;
}

async function idle(s: EditorState, timeoutMs = 120000): Promise<void> {
  const until = performance.now() + timeoutMs;
  let watched: Promise<unknown> | null = null;
  let decoding = false;
  let calm = 0;
  for (;;) {
    if (s.song.decoded !== watched) {
      const w = (watched = s.song.decoded);
      decoding = true;
      const done = () => {
        if (watched === w) decoding = false;
      };
      w.then(done, done);
    }
    const busy = busyWith(s, decoding);
    calm = busy.length ? 0 : calm + 1;
    if (calm >= 2) return;
    if (performance.now() > until)
      throw new Error(
        `Not idle after ${timeoutMs} ms: ${busy.join(", ") || "settling"}.`,
      );
    await frame();
  }
}
