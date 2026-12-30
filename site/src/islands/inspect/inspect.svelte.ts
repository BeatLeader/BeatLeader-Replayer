// The Inspect tool: every cut against its note's box, markers for the sabers and the head, a flat view turned freely,
// and what an anticheat file adds to that: its findings and the recordings to compare with (docs/anticheat.md).
import {
  cutOfMark,
  cutTime,
  flagged,
  listed,
  neighbour,
  type Cut,
  type CutFilter,
  type CutOrder,
  type CutReport,
} from "../../app/anticheat/cuts.ts";
import {
  defaultView,
  panned,
  SIDES,
  turned,
  zoomed,
  type Follow,
  type FreeView,
  type Side,
} from "../../app/anticheat/free-view.ts";
import type {
  Finding,
  Inspected,
  Mark,
} from "../../app/anticheat/inspected.ts";

const OPTIONS_KEY = "bsr.inspect";
const CHECK_EVERY_MS = 250;
const MOTION_EVERY_MS = 80;
const DISTANCE_PARTS = 360;
// a part of the play is watched from a moment before it
const LEAD_IN = 0.15;

export type Markers = "models" | "dots" | "blades";
export type Figures = "none" | "flagged" | "all";
export type Tab = "cuts" | "findings" | "compare" | "view";

export interface SceneOptions {
  markers: Markers;
  boxes: boolean;
  cuts: Figures;
  // seconds a cut's figure stays
  hold: number;
  // seconds of the way behind the play and ahead of it
  path: number;
  ahead: number;
  frames: boolean;
  hilts: boolean;
  floor: boolean;
  links: boolean;
  placeNotes: boolean;
}

export interface FlatOptions {
  objectsOnly: boolean;
  grid: boolean;
}

export const SCENE_DEFAULTS: SceneOptions = {
  markers: "models",
  boxes: false,
  cuts: "flagged",
  hold: 0.6,
  path: 0,
  ahead: 0,
  frames: false,
  hilts: false,
  floor: false,
  links: true,
  placeNotes: true,
};

type Point = [number, number, number];

export interface Motion {
  time: number;
  frame: number;
  frames: number;
  frameTime: number;
  gap: number | null;
  head: Point;
  hands: {
    hilt: Point;
    tip: Point;
    speed: number | null;
    turn: number | null;
  }[];
  ghosts: ({
    tips: [number, number];
    hilts: [number, number];
    head: number;
    angles: [number, number];
  } | null)[];
}

export interface Ghost {
  // its place among the file's recordings
  recording: number;
  shown: boolean;
  // seconds added to the play's time
  offset: number;
  // [seconds, left, right, head] in millimetres
  distances: Float32Array;
}

// The part of the wasm player the tool drives.
export interface InspectPlayer {
  set_inspection(json: string): void;
  set_free_view(json: string): void;
  inspect_cuts(): string | undefined;
  inspect_pick(event: number): void;
  add_ghost(
    bsor: Uint8Array,
    r: number,
    g: number,
    b: number,
    offset: number,
  ): number;
  set_ghost(index: number, shown: boolean, offset: number): void;
  clear_ghosts(): void;
  ghost_distances(index: number, parts: number): Float32Array;
  inspect_motion(): string;
  step_frame(time: number, steps: number): number;
}

export interface InspectActions {
  // the page's load, whether or not it can be inspected yet
  load(): object | null;
  // the replay to inspect; null: a preview, a live stream, still loading
  replay(): object | null;
  currentTime(): number;
  duration(): number;
  pause(): void;
  // so that the scene stands at `time` itself
  show(time: number): void;
  // plays another recording of the open file from here
  playRecording(index: number): void;
  // another replay took the open file's place
  released(): void;
  changed(open: boolean): void;
}

interface Attached {
  owner: object;
  inspected: Inspected;
  // each recording as BSOR
  motions: Uint8Array[];
  playing: number;
  mark: number | null;
}

function rgb(color: string): Point {
  const value = parseInt(color.slice(1), 16);
  return [value >> 16, (value >> 8) & 255, value & 255].map(
    (c) => c / 255,
  ) as Point;
}

function storedOptions(): { scene: SceneOptions; flat: FlatOptions } {
  const flat = { objectsOnly: true, grid: true };
  const scene = { ...SCENE_DEFAULTS };
  try {
    const stored = JSON.parse(localStorage.getItem(OPTIONS_KEY) || "{}");
    for (const [target, source] of [
      [scene, stored.scene],
      [flat, stored.flat],
    ] as [Record<string, unknown>, Record<string, unknown> | undefined][])
      for (const key of Object.keys(target))
        if (source && typeof source[key] === typeof target[key])
          target[key] = source[key];
  } catch {}
  return { scene, flat };
}

export class InspectTool {
  open = $state(false);
  // out of the way: the scene stays as it is
  collapsed = $state(false);
  available = $state(false);
  tab = $state<Tab>("cuts");

  scene = $state<SceneOptions>(SCENE_DEFAULTS);
  flat = $state<FlatOptions>({ objectsOnly: true, grid: true });
  // the flat view; null: the page's camera
  view = $state.raw<FreeView | null>(null);

  report = $state.raw<CutReport | null>(null);
  error = $state("");
  filter = $state<CutFilter>("all");
  hand = $state<0 | 1 | null>(null);
  order = $state<CutOrder>("time");
  picked = $state.raw<Cut | null>(null);

  inspected = $state.raw<Inspected | null>(null);
  playing = $state(0);
  ghosts = $state<Ghost[]>([]);
  finding = $state.raw<Finding | null>(null);
  mark = $state.raw<Mark | null>(null);

  motion = $state.raw<Motion | null>(null);
  duration = $state(0);
  time = $state(0);

  readonly cuts = $derived(
    this.report
      ? listed(this.report.cuts, this.filter, this.hand, this.order)
      : [],
  );
  readonly findings = $derived(
    this.inspected?.recordings[this.playing]?.findings ?? [],
  );
  #looked = $state(false);
  // looked at while it stands: no text over the middle of it
  readonly still = $derived(this.open && (this.#looked || this.view !== null));
  // on the timeline: the picked finding's places, else the flagged cuts
  readonly marks = $derived.by((): number[] => {
    if (!this.open) return [];
    if (this.finding) return this.finding.marks.map((mark) => mark.time);
    return (this.report?.cuts ?? []).filter(flagged).map(cutTime);
  });

  readonly #player: InspectPlayer;
  readonly #actions: InspectActions;
  #replay: object | null = null;
  #attached: Attached | null = null;
  #checkedAt = 0;
  #motionAt = 0;
  #highlight: [number, number, number] | null = null;

  constructor(player: InspectPlayer, actions: InspectActions) {
    this.#player = player;
    this.#actions = actions;
    const { scene, flat } = storedOptions();
    this.scene = scene;
    this.flat = flat;
  }

  // An anticheat file's report on `owner`, the load that plays one of its recordings.
  attach(attached: Attached): void {
    this.#attached = attached;
    this.inspected = attached.inspected;
    this.playing = attached.playing;
    this.finding = this.mark = null;
  }

  // Per frame.
  update(now = performance.now()): void {
    if (this.#attached && this.#attached.owner !== this.#actions.load())
      this.#detach();
    const replay = this.#actions.replay();
    this.available = replay !== null;
    if (replay !== this.#replay) this.#replaced(replay);
    if (!this.open || !replay) return;
    this.duration = this.#actions.duration();
    this.time = this.#actions.currentTime();
    this.#keepToCut();
    if (!this.report && now - this.#checkedAt >= CHECK_EVERY_MS) {
      this.#checkedAt = now;
      this.#check();
    }
    if (!this.collapsed && now - this.#motionAt >= MOTION_EVERY_MS) {
      this.#motionAt = now;
      const motion: Motion | null = JSON.parse(this.#player.inspect_motion());
      if (motion?.time !== this.motion?.time) this.motion = motion;
    }
  }

  // A single cut's file starts seconds into the song.
  #keepToCut(): void {
    if (this.inspected?.kind !== "cut") return;
    const first = this.#player.step_frame(0, 0);
    if (this.time < first - 0.02) this.#show(first);
  }

  #detach(): void {
    this.#attached = null;
    this.inspected = null;
    this.ghosts = [];
    this.finding = this.mark = null;
    this.#player.clear_ghosts();
    this.#actions.released();
    if (this.tab === "findings" || this.tab === "compare") this.tab = "cuts";
  }

  #replaced(replay: object | null): void {
    this.#replay = replay;
    this.report = null;
    this.error = "";
    this.motion = null;
    this.#looked = false;
    this.#pickCut(null);
    this.#highlight = null;
    if (!replay) return;
    if (this.#attached) this.#showAttached(this.#attached);
    else if (this.open) this.#apply();
  }

  #showAttached(attached: Attached): void {
    const { inspected, motions, playing, mark } = attached;
    this.#player.clear_ghosts();
    this.ghosts = [];
    motions.forEach((bsor, recording) => {
      if (recording === playing) return;
      const color = rgb(inspected.recordings[recording].color);
      const index = this.#player.add_ghost(bsor, ...color, 0);
      this.ghosts.push({
        recording,
        shown: true,
        offset: 0,
        distances: this.#player.ghost_distances(index, DISTANCE_PARTS),
      });
    });
    if (!this.open) {
      this.tab =
        motions.length > 1
          ? "compare"
          : this.findings.some((finding) => !finding.aid)
            ? "findings"
            : "cuts";
      this.start();
    } else this.#apply();
    attached.mark = null;
    if (mark !== null) this.#markAt(mark);
  }

  // The report's place closest to a link's time.
  #markAt(time: number): void {
    let best: [Finding, Mark] | null = null;
    for (const finding of this.findings)
      for (const mark of finding.marks)
        if (
          !best ||
          Math.abs(mark.time - time) < Math.abs(best[1].time - time) - 1e-4
        )
          best = [finding, mark];
    if (best && Math.abs(best[1].time - time) < 0.5) {
      this.tab = "findings";
      this.finding = best[0];
      this.showMark(best[1]);
    } else {
      this.#show(time);
    }
  }

  #check(): void {
    try {
      const json = this.#player.inspect_cuts();
      if (json === undefined) return;
      this.report = JSON.parse(json);
      const pending = this.mark;
      if (pending) this.#pickCut(cutOfMark(this.report!.cuts, pending));
      else if (this.inspected?.kind === "cut")
        this.#pickCut(this.report!.cuts.find((cut) => cut.blade) ?? null);
    } catch (e) {
      this.error = String((e as Error)?.message || e);
      this.#checkedAt = Infinity;
    }
  }

  toggle(): void {
    if (this.open) this.close();
    else this.start();
  }

  start(): void {
    if (!this.#actions.replay()) return;
    this.open = true;
    this.collapsed = false;
    this.#checkedAt = 0;
    this.#apply();
    this.#actions.changed(true);
  }

  close(): void {
    if (!this.open) return;
    this.open = false;
    this.view = null;
    this.#highlight = null;
    this.#pickCut(null);
    this.#player.set_inspection("null");
    this.#player.set_free_view("null");
    this.#actions.changed(false);
  }

  setScene(options: Partial<SceneOptions>): void {
    Object.assign(this.scene, options);
    this.#store();
    this.#apply();
  }

  setFlat(options: Partial<FlatOptions>): void {
    Object.assign(this.flat, options);
    this.#store();
    this.#applyView();
  }

  #store(): void {
    localStorage.setItem(
      OPTIONS_KEY,
      JSON.stringify({ scene: this.scene, flat: this.flat }),
    );
  }

  #apply(): void {
    this.#player.set_inspection(
      JSON.stringify({ on: true, ...this.scene, highlight: this.#highlight }),
    );
    this.#applyView();
  }

  #applyView(): void {
    this.#player.set_free_view(
      this.view ? JSON.stringify({ ...this.view, ...this.flat }) : "null",
    );
  }

  setView(view: FreeView | null): void {
    this.view = view;
    this.#applyView();
  }

  toggleView(): void {
    this.setView(this.view ? null : defaultView());
  }

  look(side: Side): void {
    const [yaw, pitch] = SIDES[side];
    this.setView({ ...(this.view ?? defaultView()), yaw, pitch });
  }

  follow(follow: Follow): void {
    const from = this.view ?? defaultView();
    const { yaw, pitch } = from;
    this.setView({ ...defaultView(follow), yaw, pitch, depth: from.depth });
  }

  pan(dx: number, dy: number, height: number): void {
    if (this.view) this.setView(panned(this.view, dx, dy, height));
  }

  turn(dx: number, dy: number): void {
    if (this.view) this.setView(turned(this.view, dx, dy));
  }

  zoom(factor: number, x = 0, y = 0): void {
    if (this.view) this.setView(zoomed(this.view, factor, x, y));
  }

  #show(time: number): void {
    this.#looked = true;
    this.#actions.show(time);
  }

  #pickCut(cut: Cut | null): void {
    this.picked = cut;
    this.#player.inspect_pick(cut ? cut.event : -1);
  }

  // The scene stops on the frame the note was cut on.
  pick(cut: Cut | null): void {
    this.#pickCut(cut);
    if (!cut) return;
    this.#actions.pause();
    this.#show(cutTime(cut));
  }

  // The next flagged cut; the next one of the list's filter when it has one.
  step(steps: 1 | -1): void {
    const cuts = this.report?.cuts;
    if (!cuts) return;
    const wanted = new Set(
      this.filter === "all" && this.hand === null
        ? cuts.filter(flagged)
        : listed(cuts, this.filter, this.hand, "time"),
    );
    const from = this.picked
      ? cutTime(this.picked)
      : this.#actions.currentTime();
    const next = neighbour(cuts, from, steps, (cut) => wanted.has(cut));
    if (next) this.pick(next);
  }

  stepFrame(steps: number): void {
    this.#actions.pause();
    this.#show(this.#player.step_frame(this.#actions.currentTime(), steps));
  }

  setFinding(finding: Finding | null): void {
    this.finding = this.finding === finding ? null : finding;
    if (!this.finding) this.showMark(null);
  }

  showMark(mark: Mark | null): void {
    this.mark = mark;
    const part = mark && mark.kind !== "note" && mark.hand !== null;
    this.#highlight = part
      ? [mark.time, Math.max(mark.end, mark.time + 0.02), mark.hand!]
      : null;
    this.#pickCut(
      mark && this.report ? cutOfMark(this.report.cuts, mark) : null,
    );
    if (this.open) this.#apply();
    if (!mark) return;
    this.#actions.pause();
    const at = this.picked ? cutTime(this.picked) : mark.time;
    this.#show(mark.end > mark.time ? Math.max(0, mark.time - LEAD_IN) : at);
  }

  setGhost(
    index: number,
    change: Partial<Pick<Ghost, "shown" | "offset">>,
  ): void {
    const ghost = this.ghosts[index];
    if (!ghost) return;
    const moved = change.offset !== undefined && change.offset !== ghost.offset;
    Object.assign(ghost, change);
    this.#player.set_ghost(index, ghost.shown, ghost.offset);
    if (moved)
      ghost.distances = this.#player.ghost_distances(index, DISTANCE_PARTS);
    this.motion = null;
  }

  seek(time: number): void {
    this.#show(time);
  }

  playRecording(index: number): void {
    if (index !== this.playing) this.#actions.playRecording(index);
  }
}
