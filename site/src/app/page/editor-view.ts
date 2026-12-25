import { hotkey_seek_step } from "../pkg/bsr_web.js";
import type { DirEntry, FileEntry } from "../library/custom-levels.ts";
import type { ChromeView } from "../../islands/chrome/view.svelte.ts";
import type { PreviewLane } from "../../lib/grid-preview/viewport.ts";
import { canvas } from "./canvas.ts";
import { newLoad, seek, userGesture } from "./loads.ts";
import { openPreview } from "./navigation.ts";
import { editorPreviewNotesChoice, setPreviewNotes } from "./preview.ts";
import { packChannels, type SongChannel } from "../settings/song-view.ts";
import {
  bsr,
  currentTime,
  duration,
  page,
  settings,
  type Load,
} from "./state.ts";

// `file` never rejects: an empty file when the cover did not come
export interface ShownCover {
  name: string;
  file(): Promise<File>;
}

class EditedFolder implements DirEntry {
  readonly kind = "directory" as const;
  readonly name = "Edited map";
  readonly files = new Map<string, File>();
  readonly later = new Map<string, () => Promise<File>>();
  cover: ShownCover | null = null;

  async *entries(): AsyncIterable<[string, FileEntry]> {
    for (const [name, file] of this.files)
      yield [name, { kind: "file", name, getFile: async () => file }];
    for (const [name, read] of this.later) {
      if (this.files.has(name)) continue;
      const getFile = async () => {
        const file = await read();
        this.files.set(name, file);
        this.later.delete(name);
        return file;
      };
      yield [name, { kind: "file", name, getFile }];
    }
    const cover = this.cover;
    const base = (name: string) => name.split("/").pop()!.toLowerCase();
    const names = [...this.files.keys(), ...this.later.keys()];
    if (cover && !names.some((n) => base(n) === base(cover.name)))
      yield [
        cover.name,
        { kind: "file", name: cover.name, getFile: cover.file },
      ];
  }
}

export type PreviewNotes = "cut" | "pass" | "walls" | "zen";

export type PlacementGhost =
  | {
      kind: "red" | "blue" | "bomb";
      x: number;
      y: number;
      direction: number;
      angle: number;
    }
  | {
      kind: "wall";
      b: number;
      x: number;
      y: number;
      w: number;
      h: number;
      d: number;
    }
  | {
      kind: "arc";
      c: number;
      b: number;
      x: number;
      y: number;
      d: number;
      mu: number;
      tb: number;
      tx: number;
      ty: number;
      tc: number;
      tmu: number;
      m: number;
    }
  | {
      kind: "chain";
      c: number;
      b: number;
      x: number;
      y: number;
      d: number;
      tb: number;
      tx: number;
      ty: number;
      sc: number;
      s: number;
    };

const GHOST_KINDS = ["red", "blue", "bomb", "wall", "arc", "chain"] as const;

const GRID_MODES = ["off", "notes", "walls"] as const;
export type GridMode = (typeof GRID_MODES)[number];

export const ORTHO_BACK_SCALE = 0.25;
const QUICK_PREVIEW_FOV = 70;
const QUICK_PREVIEW_POSE = {
  px: 0,
  py: 1.65,
  pz: 1.05,
  rx: (-2.25 * Math.PI) / 180,
  ry: (1.75 * Math.PI) / 180,
};

export type EnvNodeRef = [instance: number, node: number];
export type EnvObject = [id: string, instance: number, node: number];

export interface EditorViewState {
  ready: boolean;
  loading: boolean;
  playing: boolean;
  time: number;
  duration: number;
  rate: number;
  error: string | null;
  reloads: number;
  lastReloadMs: number | null;
}

export interface EditorView {
  readonly folder: DirEntry;
  begin(): PreviewNotes;
  open(files: File[], mode: string, difficulty: string, time: number): void;
  adopt(cover: ShownCover | null): void;
  update(files: File[], mode: string, difficulty: string): void;
  fill(
    files: File[],
    later: { name: string; file: () => Promise<File> }[],
  ): void;
  showsEdits(): boolean;
  release(): void;
  play(): void;
  pause(): void;
  seek(time: number): void;
  rate(rate: number): void;
  time(): number;
  state(): EditorViewState;
  notes(choice: PreviewNotes): void;
  // per object [kind, beat, x, y, color or wall width, arc tail beat]
  marks(items: Float32Array): void;
  muteSong(mute: boolean): void;
  // [x, y, z, qx, qy, qz, qw, vertical fov °]; null gives the viewer's back
  camera(pose: Float32Array | null): void;
  cameraState(): number[];
  viewport(): EditorViewport;
  scene(): EditorScene | null;
  // [metres per beat, beats ahead, beats behind]
  track(layout: Float32Array | null): void;
  ghost(ghost: PlacementGhost | null): void;
  grid(mode: GridMode, minCol?: number, maxCol?: number, zOffset?: number): void;
  wireframeWalls(on: boolean): void;
  transparentPassedNotes(on: boolean): void;
  dotAngleTick(on: boolean): void;
  // in Chroma's order
  envObjects(): EnvObject[];
  envMatch(id: string, method: string): number[] | null;
  envEntries(): EnvNodeRef[][];
  // ray [origin x 3, direction x 3]; nearest first
  envPick(
    ray: Float32Array,
    max: number,
  ): [
    index: number,
    id: string,
    instance: number,
    node: number,
    distance: number,
  ][];
  // [instance, node, world x 16, min x 3, max x 3]
  envBoxes(refs: Uint32Array): number[][];
  // world x 16, parent world x 16, local x 16; empty for no such node
  envNode(instance: number, node: number): number[];
  // per node [instance, node, local x 16]
  envHold(items: Float32Array): void;
  envRelease(): void;
  lightElements(): EditorLightElement[];
  lightPick(
    ray: Float32Array,
    max: number,
  ): [group: number, element: number, distance: number][];
  // [group, element, world x 16, min x 3, max x 3]
  lightBoxes(groups: Int32Array): number[][];
  songView(view: SongViewSwitches | null): void;
  songSource(source: SongViewSource | null): void;
  songChannels(channels: SongChannel[]): void;
  songViewState(): Record<string, unknown>;
  orthoBackScale(scale: number): void;
  orthoBackShown(): boolean;
  setTimelinePreview(
    time: number,
    x: number,
    y: number,
    width: number,
    height: number,
    lane: PreviewLane,
    resolution: number,
  ): void;
  clearTimelinePreview(): void;
  skipSeconds(fine: boolean, rate: number): number;
  chromeUi(): ChromeView | null;
}

export interface SongViewSwitches {
  grid: boolean;
  spectrogram: boolean;
  channels: boolean;
  relief: boolean;
  divisions: number;
  waveform?: boolean;
}

export interface SongViewSource {
  samples: Float32Array;
  rate: number;
}

export interface EditorViewport {
  left: number;
  top: number;
  width: number;
  height: number;
  pixelWidth: number;
  pixelHeight: number;
}

export interface EditorGrid {
  beat: number;
  // [x, y, z] per cell x + 4 y
  cells: number[];
  rotation: [number, number, number, number];
  njs: number;
  hjd: number;
  // at the cursor: song seconds per beat, metres along the track per beat
  spb: number;
  perBeat: number;
}

export interface EditorScene {
  time: number;
  grid: EditorGrid;
  // [kind (0 note, 1 bomb, 2 chain, 3 wall, 4 arc), beat, x, y, color or wall width, arc tail beat, world x 16,
  // center x 3, half x 3, arc curve points x 3...]
  objects: number[][];
}

export interface EditorLightElement {
  node: number;
  name: string;
  world: number[];
  parent: number[];
  // [translation x 3, rotation x 4, scale x 3]
  rest: number[];
  now: number[];
  axes: [
    group: number,
    element: number,
    axis: number,
    translation: boolean,
    mirror: boolean,
    // ° or m
    value: number,
    translationMin: number,
    translationMax: number,
    distributionMin: number,
    distributionMax: number,
  ][];
}

const noteChoice = (): PreviewNotes => editorPreviewNotesChoice();

export function editorView(): EditorView {
  const folder = new EditedFolder();
  const source = () => ({
    local: { dir: folder, folder: folder.name, kind: "test", watch: false },
  });
  const edited = (load: Load | null) =>
    load?.previewSource?.local?.dir === folder;
  let reloads = 0;
  let reloadStarted: number | null = null;
  let lastReloadMs: number | null = null;
  let queued: { mode: string; difficulty: string } | null = null;
  let notesBefore: PreviewNotes = "cut";
  let cameraBefore: ReturnType<NonNullable<typeof page.cameras>["getPose"]> | null =
    null;
  let marks: Float32Array = new Float32Array(0);
  // a reload's new session has no marks
  let marked: unknown = null;
  const applyMarks = () => {
    const load = page.load;
    if (!load || !load.session || page.pending) return;
    marked = load;
    page.player.set_editor_marks(marks);
  };

  const reload = (mode: string, difficulty: string) => {
    const load = page.load;
    if (!load || !load.session || page.pending) {
      queued = { mode, difficulty };
      return;
    }
    queued = null;
    reloads++;
    reloadStarted = performance.now();
    const next = newLoad(
      (loader) =>
        loader.loadPreview(source(), {
          mode,
          difficulty,
          passThrough: page.previewPassThrough,
          zen: page.previewZen,
        }),
      {
        preview: true,
        startTime: currentTime(),
        mapView: load.mapView,
        // staged as the live view stages its next map: a swap would keep this one
        keepSong: true,
        liveStage: true,
      },
    );
    next.previewSource = source();
    next.loader.mapHash = load.loader.mapHash;
  };

  let ticking: ReturnType<typeof setInterval> | null = null;
  const tick = () => {
    const load = page.load;
    if (reloadStarted !== null && load && load.session && !page.pending) {
      lastReloadMs = performance.now() - reloadStarted;
      reloadStarted = null;
    }
    if (queued && load && load.session && !page.pending)
      reload(queued.mode, queued.difficulty);
    if (load !== marked) applyMarks();
    page.player?.set_editor_playing(!!page.song?.playing);
  };

  return {
    folder,
    begin() {
      ticking ??= setInterval(tick, 50);
      if (page.cameras) {
        cameraBefore = page.cameras.getPose();
        page.cameras.setPose(QUICK_PREVIEW_POSE);
        page.cameras.fovOverride = QUICK_PREVIEW_FOV;
        page.cameras.update(0);
      }
      notesBefore = noteChoice();
      return notesBefore;
    },
    open(files, mode, difficulty, time) {
      folder.files.clear();
      folder.later.clear();
      folder.cover = null;
      for (const file of files) folder.files.set(file.name, file);
      queued = null;
      const load = openPreview(source(), {
        mode,
        difficulty,
        startTime: time,
        updateUrl: false,
      });
      load.gesture = false;
    },
    adopt(cover) {
      folder.files.clear();
      folder.later.clear();
      folder.cover = cover;
      queued = null;
      marked = null;
    },
    update(files, mode, difficulty) {
      for (const file of files) folder.files.set(file.name, file);
      reload(mode, difficulty);
    },
    fill(files, later) {
      for (const file of files)
        if (!folder.files.has(file.name)) folder.files.set(file.name, file);
      for (const { name, file } of later)
        if (!folder.files.has(name)) folder.later.set(name, file);
    },
    showsEdits: () => edited(page.load),
    release() {
      if (ticking !== null) clearInterval(ticking);
      ticking = null;
      queued = null;
      marks = new Float32Array(0);
      marked = null;
      const player = page.player;
      player.set_editor_playing(false);
      player.set_editor_marks(marks);
      player.set_editor_camera(new Float32Array(0));
      player.set_editor_track(new Float32Array(0));
      player.set_editor_ghost(new Float32Array(0));
      player.set_editor_grid(0, 0, 3, 0);
      player.set_editor_wireframe_walls(false);
      player.set_editor_transparent_passed_notes(false);
      player.set_editor_dot_angle_tick(true);
      player.set_side_view_scale(0, ORTHO_BACK_SCALE);
      player.set_editor_song_view(new Float32Array(0));
      player.editor_env_release();
      page.song?.muteOwn(false);
      if (page.cameras) {
        page.cameras.fovOverride = null;
        if (cameraBefore) {
          page.cameras.setPose(cameraBefore);
          cameraBefore = null;
        }
        page.cameras.update(0);
      }
      if (noteChoice() !== notesBefore) setPreviewNotes(notesBefore);
    },
    play() {
      const load = page.load;
      page.embeddedTransport.playing = true;
      page.player?.set_editor_playing(true);
      if (!load) return;
      load.gesture = true;
      if (load.started) page.song.resume();
      else if (load.ready) userGesture();
    },
    pause() {
      const load = page.load;
      page.embeddedTransport.playing = false;
      page.player?.set_editor_playing(false);
      if (load) load.gesture = false;
      if (page.song.playing) page.song.pause();
    },
    seek(time) {
      const load = page.load;
      if (!load) return;
      if (load.started) seek(time);
      else load.startTime = time;
    },
    rate(rate) {
      page.ui.speedHandler(rate);
    },
    time: () => currentTime(),
    state() {
      const load = page.load;
      return {
        ready: !!(load && load.session),
        loading: !!page.pending || !!(load && !load.session),
        playing: !!(load && load.started && page.song.playing),
        time: currentTime(),
        duration: duration(),
        rate: page.song ? page.song.speed : 1,
        error: bsr.error ? String(bsr.error) : null,
        reloads,
        lastReloadMs,
      };
    },
    notes(choice) {
      if (choice !== noteChoice()) setPreviewNotes(choice);
    },
    marks(items) {
      marks = items;
      applyMarks();
    },
    muteSong(mute) {
      page.song?.muteOwn(mute);
    },
    camera(pose) {
      page.player.set_editor_camera(pose ?? new Float32Array(0));
      if (!pose) page.cameras?.update(0);
    },
    cameraState: () => Array.from(page.player.camera_state()).slice(0, 8),
    viewport() {
      const r = canvas.getBoundingClientRect();
      return {
        left: r.left,
        top: r.top,
        width: r.width,
        height: r.height,
        pixelWidth: canvas.width,
        pixelHeight: canvas.height,
      };
    },
    scene() {
      if (!page.load?.session) return null;
      return JSON.parse(page.player.editor_scene());
    },
    track(layout) {
      page.player.set_editor_track(layout ?? new Float32Array(0));
    },
    ghost(g) {
      const kind = g ? GHOST_KINDS.indexOf(g.kind) : -1;
      page.player.set_editor_ghost(
        new Float32Array(
          !g
            ? []
            : g.kind === "wall"
              ? [kind, g.b, g.x, g.y, g.w, g.h, g.d]
              : g.kind === "arc"
                ? [
                    kind,
                    g.c,
                    g.b,
                    g.x,
                    g.y,
                    g.d,
                    g.mu,
                    g.tb,
                    g.tx,
                    g.ty,
                    g.tc,
                    g.tmu,
                    g.m,
                  ]
                : g.kind === "chain"
                  ? [
                      kind,
                      g.c,
                      g.b,
                      g.x,
                      g.y,
                      g.d,
                      g.tb,
                      g.tx,
                      g.ty,
                      g.sc,
                      g.s,
                    ]
                  : [kind, g.x, g.y, g.direction, g.angle],
        ),
      );
    },
    grid(mode, minCol = 0, maxCol = 3, zOffset = 0) {
      page.player.set_editor_grid(
        GRID_MODES.indexOf(mode),
        minCol,
        maxCol,
        zOffset,
      );
    },
    wireframeWalls(on) {
      page.player.set_editor_wireframe_walls(on);
    },
    transparentPassedNotes(on) {
      page.player.set_editor_transparent_passed_notes(on);
    },
    dotAngleTick(on) {
      page.player.set_editor_dot_angle_tick(on);
    },
    envObjects: () => JSON.parse(page.player.editor_env_objects()),
    envEntries: () => JSON.parse(page.player.editor_env_entries()),
    envMatch: (id, method) =>
      JSON.parse(page.player.editor_env_match(id, method)),
    envPick: (ray, max) => JSON.parse(page.player.editor_env_pick(ray, max)),
    envBoxes: (refs) => JSON.parse(page.player.editor_env_boxes(refs)),
    envNode: (instance, node) =>
      Array.from(page.player.editor_env_node(instance, node)),
    envHold(items) {
      page.player.editor_env_hold(items);
    },
    envRelease() {
      page.player.editor_env_release();
    },
    lightElements: () => JSON.parse(page.player.editor_light_elements()),
    lightPick: (ray, max) =>
      JSON.parse(page.player.editor_light_pick(ray, max)),
    lightBoxes: (groups) => JSON.parse(page.player.editor_light_boxes(groups)),
    songView(view) {
      page.player.set_editor_song_view(
        new Float32Array(
          view
            ? [
                +view.grid,
                +view.spectrogram,
                +view.channels,
                +view.relief,
                view.divisions,
                +(view.waveform ?? false),
              ]
            : [],
        ),
      );
    },
    songSource(source) {
      page.player.set_song_view_source(
        source ? source.samples : new Float32Array(0),
        source?.rate ?? 0,
      );
    },
    songChannels(channels) {
      page.player.set_song_channels(...packChannels(page.player, channels));
    },
    songViewState: () => JSON.parse(page.player.song_view_state()),
    orthoBackScale(scale) {
      page.player.set_side_view_scale(0, scale);
    },
    orthoBackShown: () => !!settings.get("orthographicBackEnabled"),
    setTimelinePreview(time, x, y, width, height, lane, resolution) {
      page.player.set_timeline_preview(
        time,
        x,
        y,
        width,
        height,
        lane.animated,
        lane.speed,
        lane.perSecond,
        resolution,
      );
    },
    clearTimelinePreview() {
      page.player.clear_timeline_preview();
    },
    skipSeconds(fine, rate) {
      return hotkey_seek_step(
        rate,
        settings.num(fine ? "skipSecondsShift" : "skipSeconds"),
      );
    },
    chromeUi: () => page.ui ?? null,
  };
}
