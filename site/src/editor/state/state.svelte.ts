import type { PreviewNotes, ShownCover } from "../../app/page/editor-view.ts";
import { isVideoSong, type NewMapRequest } from "#lib/new-map.ts";
import type { SongAnalysis, ChannelId, StemId } from "../analysis/types.ts";
import { trackUi } from "../lights/track-ui.svelte.ts";
import type { EditorHost, ShownMap } from "../mount.ts";
import { Preview } from "../preview.ts";
import type { VideoSong } from "../song/video.svelte.ts";
import { openingOfQuery } from "../source.ts";
import { readStored, writeStored } from "../storage.ts";
import { docs, editorOfFiles, editorWasm, type Editor } from "../wasm.ts";
import * as edits from "./edits.ts";
import {
  ENVIRONMENT_COLORS,
  ENVIRONMENTS,
  type EnvInfo,
} from "./environments.ts";
import {
  bookmarkHex,
  DEFAULT_BOOKMARK_HEX,
  DEFAULT_PRESET,
  emptyLists,
  hexToRgba,
  KINDS,
  openingDifficulty,
  SNAPS,
  type Bookmark,
  type DiffInfo,
  type History,
  type InfoDoc,
  type Kind,
  type LightLane,
  type Mode,
  type Obj,
  type ObjFields,
  type PresetSettings,
  type SaveFormat,
  type Tool,
  type Want,
} from "./model.ts";
import { AutoSave } from "./autosave.svelte.ts";
import { jpgOrPng } from "./cover.ts";
import { allFiles, mapFiles, reloadFiles, saveZip } from "./files.ts";
import { createMap, type CreationLog } from "./new-map.ts";
import { PartialMap } from "./partial.svelte.ts";
import { SaveTracker } from "./save-tracker.ts";
import { Shared } from "./shared.svelte.ts";
import { Song, type SongView } from "./song.svelte.ts";
import {
  beatToTime,
  bpmAt,
  timeToBeat,
  Timing,
  type TempoRegion,
} from "./timing.svelte.ts";

const NO_MAP = "Open a map or start a new one from a song.";
const SNAP_AFTER_PLAY = "bsrEditor.snapAfterPlay";

interface PreviewState {
  ready: boolean;
  loading: boolean;
  lastReloadMs: number | null;
  error: string | null;
}

const LIGHTS_PREVIEW_NOTES_KEY = "bsrEditor.lightsPreviewNotes";
const NOTES_PREVIEW_NOTES_KEY = "bsrEditor.previewNotes";

function parsePreviewNotes(
  raw: string | null,
  fallback: PreviewNotes,
): PreviewNotes {
  return raw === "cut" || raw === "pass" || raw === "walls" || raw === "zen"
    ? raw
    : fallback;
}

export class EditorState {
  editor: Editor | null = $state.raw(null);
  lists: Record<Kind, Obj[]> = $state.raw(emptyLists());
  bookmarks: Bookmark[] = $state.raw([]);
  bookmarkDialog: {
    index: number | null;
    b: number;
    n: string;
    color: string;
  } | null = $state(null);
  info: InfoDoc | null = $state.raw(null);
  format: SaveFormat = $state("legacy");
  diffs: DiffInfo[] = $state.raw([]);
  tempo: TempoRegion[] = $state.raw([{ beat: 0, time: 0, bpm: 120 }]);
  history: History = $state.raw({
    undo: null,
    redo: null,
    revision: 0,
    state: 0,
  });
  warnings: string[] = $state.raw([]);
  title = $state("");
  coverRevision = $state(0);
  #shownCover: ShownCover | null = null;
  #status = $state(NO_MAP);
  #statusTimer = 0;
  #runs = $state(0);

  #mode: Mode = $state("notes");
  #notesPreviewNotes: PreviewNotes = parsePreviewNotes(
    readStored(NOTES_PREVIEW_NOTES_KEY),
    "cut",
  );
  #lightsPreviewNotes: PreviewNotes = parsePreviewNotes(
    readStored(LIGHTS_PREVIEW_NOTES_KEY),
    "walls",
  );

  get mode(): Mode {
    return this.#mode;
  }

  set mode(next: Mode) {
    if (next === this.#mode) return;
    const wasLights = this.#mode === "lights";
    const isLights = next === "lights";
    this.#mode = next;
    if (wasLights !== isLights) {
      const target = isLights
        ? this.#lightsPreviewNotes
        : this.#notesPreviewNotes;
      this.previewNotes = target;
      if (this.editor) this.preview.notes(target);
    }
  }
  tool: Tool = $state("red");
  direction = $state(1);
  angleOffset = $state(0);
  autoDirection = $state(false);
  snapSlots: [number, number] = $state([4, 3]);
  activeSnapSlot: 0 | 1 = $state(0);
  pxPerBeat = $state(80);
  time = $state(0);
  duration = $state(0);
  playing = $state(false);
  snapAfterPlay = $state(readStored(SNAP_AFTER_PLAY) !== "0");
  relativeStep = $state(readStored("bsrEditor.relativeStep") === "1");
  rate = $state(1);
  #selection: Set<string> = $state.raw(new Set());
  lightLane: LightLane | null = $state.raw(null);
  preset: PresetSettings = $state({ ...DEFAULT_PRESET });
  laneFilter: "used" | "all" = $state("used");
  pendingHead: Obj | null = $state.raw(null);
  laneScroll = $state(0);
  mirrorLights = $state(true);
  previewNotes: PreviewNotes = $state(
    parsePreviewNotes(readStored(NOTES_PREVIEW_NOTES_KEY), "cut"),
  );

  creating: {
    stage: string;
    done: number | null;
    video: VideoSong | null;
  } | null = $state.raw(null);
  // read by the box harness
  creationLog: CreationLog = {};
  readonly preview = new Preview();
  readonly shared = new Shared();
  mapKey: unknown = null;
  previewState: PreviewState = $state.raw({
    ready: false,
    loading: false,
    lastReloadMs: null,
    error: null,
  });
  #previewTimer: ReturnType<typeof setTimeout> | undefined;
  #frame = 0;
  #opening = 0;
  #difficultyRequest = 0;
  #live: Set<Kind> | null = null;
  #liveEdited = false;
  readonly #saved = new SaveTracker();

  readonly #host: EditorHost;
  readonly #parts: PartialMap;
  readonly timing: Timing;
  readonly song: Song;
  readonly autosave: AutoSave;

  constructor(host: EditorHost) {
    this.#host = host;
    try {
      const savedSlots = JSON.parse(
        localStorage.getItem("bsrEditor.snapSlots") || "null",
      );
      if (
        Array.isArray(savedSlots) &&
        savedSlots.length === 2 &&
        savedSlots.every((n) => Number.isInteger(n) && n >= 1)
      ) {
        this.snapSlots = [savedSlots[0], savedSlots[1]];
      }
      const savedActive = localStorage.getItem("bsrEditor.activeSnapSlot");
      if (savedActive === "1") this.activeSnapSlot = 1;
    } catch {}
    this.autosave = new AutoSave(this, host.maps);
    const run = (label: string, task: () => Promise<void>) =>
      this.#run(label, task);
    this.#parts = new PartialMap(this, run);
    this.timing = new Timing(this, run);
    this.song = new Song(this, {
      songFile: (editor) => this.#parts.songFile(editor),
      pageSong: () => this.#parts.pageSong,
      analysisChanged: () => this.timing.followBeats(),
    });
  }

  get status() {
    return this.#status;
  }
  set status(text: string) {
    this.#status = text;
    clearTimeout(this.#statusTimer);
    const fade = () => {
      if (this.busy) this.#statusTimer = window.setTimeout(fade, 2000);
      else if (this.editor) this.#status = "";
    };
    if (text) this.#statusTimer = window.setTimeout(fade, 6000);
  }

  get busy(): boolean {
    return this.#runs > 0;
  }

  get selection() {
    return this.#selection;
  }
  set selection(keys: Set<string>) {
    this.#selection = keys;
    if (trackUi.keys.size) trackUi.keys = new Set();
  }

  get songView(): SongView {
    return this.song.view;
  }
  set songView(view: SongView) {
    this.song.view = view;
  }
  get songSource(): "mix" | StemId {
    return this.song.source;
  }
  set songSource(source: "mix" | StemId) {
    this.song.source = source;
  }
  get sounds(): ChannelId[] {
    return this.song.sounds;
  }
  set sounds(ids: ChannelId[]) {
    this.song.sounds = ids;
  }
  setAnalysis(analysis: SongAnalysis | null) {
    this.song.setAnalysis(analysis);
  }

  get partial(): boolean {
    return this.#parts.partial;
  }
  get choices() {
    return this.#parts.choices;
  }
  laterFiles() {
    return this.#parts.laterFiles();
  }

  get beat(): number {
    return this.timeToBeat(this.time);
  }

  get environment(): EnvInfo | null {
    return ENVIRONMENTS[this.environmentName] || null;
  }

  get environmentName(): string {
    return this.editor ? this.editor.environment() : "";
  }

  timeToBeat(time: number): number {
    return timeToBeat(this.tempo, time);
  }

  beatToTime(beat: number): number {
    return beatToTime(this.tempo, beat);
  }

  bpmAt(beat: number): number {
    return bpmAt(this.tempo, beat);
  }

  get snap(): number {
    return this.snapSlots[this.activeSnapSlot];
  }

  set snap(value: number) {
    this.setSnapSlot(this.activeSnapSlot, value);
  }

  snapBeat(beat: number, snap = this.snap): number {
    return Math.round(beat * snap) / snap;
  }

  get cursorBeat(): number {
    return this.relativeStep
      ? Math.round(this.beat * 1e6) / 1e6
      : this.snapBeat(this.beat);
  }

  setRelativeStep(on: boolean) {
    this.relativeStep = on;
    writeStored("bsrEditor.relativeStep", on ? "1" : "0");
  }

  stepBeat(dir: number) {
    const step = 1 / this.snap;
    const next = this.relativeStep
      ? this.beat + dir * step
      : this.snapBeat(this.beat + dir * step);
    this.seekBeat(Math.max(0, next));
  }

  setSnapSlot(slot: 0 | 1, value: number) {
    if (!Number.isFinite(value)) return;
    const clamped = Math.max(1, Math.round(value));
    if (this.snapSlots[slot] === clamped) return;
    this.snapSlots[slot] = clamped;
    try {
      localStorage.setItem(
        "bsrEditor.snapSlots",
        JSON.stringify(this.snapSlots),
      );
    } catch {}
  }

  selectSnapSlot(slot: 0 | 1) {
    if (this.activeSnapSlot === slot) return;
    this.activeSnapSlot = slot;
    try {
      localStorage.setItem("bsrEditor.activeSnapSlot", String(slot));
    } catch {}
  }

  toggleSnapSlot() {
    this.selectSnapSlot(this.activeSnapSlot === 0 ? 1 : 0);
  }

  stepSnap(delta: number, byFamily = false) {
    if (!byFamily) {
      this.snap = Math.max(1, Math.min(64, this.snap + delta));
      return;
    }
    let n = this.snap;
    if (delta > 0) {
      for (let i = 0; i < delta; i++) {
        if (n >= 64) {
          n = 64;
          break;
        }
        if (n * 2 <= 64) n *= 2;
      }
    } else if (delta < 0) {
      for (let i = 0; i < -delta && n > 1; i++) {
        n = Math.max(1, Math.min(64, Math.round(n / 2)));
      }
    }
    this.snap = n;
  }

  async open(files: { name: string; bytes: Uint8Array }[], want?: Want) {
    const opening = this.#nextOpening();
    await this.#run("Opening the map", async () => {
      const Editor = await editorWasm();
      const zip = files.length === 1 && /\.zip$/i.test(files[0].name);
      const editor = zip
        ? Editor.fromZip(files[0].bytes)
        : editorOfFiles(Editor, files);
      this.#adoptLatest(opening, editor, want);
    });
  }

  async openText(text: string) {
    const { parseMapQuery } = await import("../../app/load/query.ts");
    const q = parseMapQuery(text);
    if ("error" in q) this.status = q.error;
    else this.#host.openSource(openingOfQuery(q));
  }

  async openShown(shown: () => Promise<ShownMap | null>): Promise<boolean> {
    const opening = this.#nextOpening();
    let opened = false;
    await this.#run("Opening the map", async () => {
      const [map, Editor] = await Promise.all([shown(), editorWasm()]);
      if (!map) return;
      const editor =
        map.files instanceof Uint8Array
          ? Editor.fromZip(map.files)
          : editorOfFiles(Editor, map.files);
      opened = this.#adoptLatest(
        opening,
        editor,
        { difficulty: map.difficulty, mode: map.mode, ms: map.time * 1000 },
        map,
      );
    });
    return opened;
  }

  async reshow(
    mode: string | null,
    difficulty: string | null,
    shown: (() => Promise<ShownMap | null>) | null,
  ) {
    const editor = this.editor;
    if (!editor) return;
    const current = this.diffs.find((d) => d.current);
    if (
      mode &&
      difficulty &&
      (current?.characteristic !== mode || current.difficulty !== difficulty)
    ) {
      const loaded = this.diffs.some(
        (d) => d.characteristic === mode && d.difficulty === difficulty,
      );
      if (this.partial && !loaded && shown) {
        const map = await shown();
        if (this.editor !== editor) return;
        if (map?.files instanceof Uint8Array) {
          editor.addZip(map.files);
          this.#parts.whole();
        } else if (map) this.#parts.add(editor, map.files);
      }
      await this.selectDifficulty(mode, difficulty, false);
    }
    if (this.preview.updated && !this.preview.api.showsEdits())
      this.#reloadPreview();
  }

  leave() {
    this.#host.leave();
  }

  home() {
    this.#host.home();
  }

  holds(key: unknown): boolean {
    return !!this.editor && key !== null && key === this.mapKey;
  }

  get unsaved(): boolean {
    return !!this.editor && this.#saved.changed(this.#savedState(this.editor));
  }

  resume() {
    const started = this.preview.api.begin();
    if (!readStored(NOTES_PREVIEW_NOTES_KEY)) {
      this.#notesPreviewNotes = started;
    }
    this.previewNotes =
      this.#mode === "lights"
        ? this.#lightsPreviewNotes
        : this.#notesPreviewNotes;
    this.preview.notes(this.previewNotes);
    if (this.#frame) return;
    this.#frame = requestAnimationFrame(this.#tick);
  }

  suspend() {
    cancelAnimationFrame(this.#frame);
    this.#frame = 0;
    this.song.stop();
  }

  readonly videoId = (text: string) => this.#host.videoId(text);

  get maps() {
    return this.#host.maps;
  }

  async newMap(request: NewMapRequest) {
    const opening = this.#nextOpening();
    const video = isVideoSong(request.song)
      ? (request.song as VideoSong)
      : null;
    const start = performance.now();
    const log: CreationLog = {};
    const mark = (step: string) =>
      (log[step] = Math.round(performance.now() - start));
    this.creationLog = log;
    const latest = () => opening === this.#opening;
    let editor = null as Editor | null;
    await this.#run("Creating the map", async () => {
      try {
        const created = await createMap(request, video, {
          step: (stage, done) => {
            if (!latest()) return;
            this.creating = { stage, done, video: null };
            this.status = `${stage}…${done === null ? "" : ` ${Math.round(done * 100)}%`}`;
          },
          downloading: (v) => {
            if (latest())
              this.creating = {
                stage: "Downloading the song from YouTube",
                done: null,
                video: v,
              };
          },
          mark,
          log,
        });
        if (this.#adoptLatest(opening, created)) editor = created;
        mark("open");
      } finally {
        if (latest()) this.creating = null;
      }
    });
    if (!editor || this.editor !== editor) return;
    if (request.analyze) {
      void this.song.analyze();
      mark("analysis");
    }
    const wave = await this.song.decoded;
    mark("wave");
    if (wave && request.bpm === null && this.editor === editor) {
      await this.timing.detectAndApply(wave);
      mark("tempo");
    }
    console.info("new map", log);
  }

  #nextOpening(): number {
    this.creating = null;
    return ++this.#opening;
  }

  #adoptLatest(
    opening: number,
    editor: Editor,
    want?: Want,
    shown?: ShownMap,
  ): boolean {
    if (opening !== this.#opening) {
      editor.free();
      return false;
    }
    this.#adopt(editor, want, shown);
    return true;
  }

  #adopt(editor: Editor, want?: Want, shown?: ShownMap) {
    this.editor?.free();
    this.editor = editor;
    this.#parts.adopt(shown);
    this.autosave.opened(shown?.local ?? null);
    this.mapKey = shown ? shown.key : this.preview.api.folder;
    editor.setEnvironments(ENVIRONMENT_COLORS);
    // a map read in part misses its other difficulties' files
    this.warnings = this.partial ? [] : docs.warnings(editor);
    this.selection = new Set();
    this.refreshAll();
    const top = openingDifficulty(this.diffs, want);
    if (top) this.selectDifficulty(top.characteristic, top.difficulty, false);
    this.time = (want?.ms ?? 0) / 1000;
    this.laneFilter = (
      ["lightColor", "lightRotation", "lightTranslation", "event"] as Kind[]
    ).some((k) => this.lists[k].length)
      ? "used"
      : "all";
    this.#shownCover = shown?.cover ?? null;
    this.coverRevision++;
    this.#saved.open(this.diffs, this.history.state, this.#savedState(editor));
    this.timing.reset();
    this.song.load();
    if (shown) this.preview.adopt(shown.cover);
    else {
      this.openPreview();
      this.#host.ownMap();
    }
    this.status = this.warnings.length
      ? this.warnings.join(" ")
      : "Map opened.";
  }

  async #run(label: string, task: () => Promise<void>) {
    this.#runs++;
    this.status = `${label}…`;
    try {
      await task();
    } catch (e) {
      this.status = `${label} failed: ${(e as Error).message || e}`;
    } finally {
      this.#runs--;
    }
  }

  close() {
    if (!this.editor) return;
    if (
      this.unsaved &&
      !confirm("Close this map? Changes since the last save are lost.")
    )
      return;
    this.preview.pause();
    this.editor.free();
    this.editor = null;
    this.mapKey = null;
    this.#parts.clear();
    this.autosave.opened(null);
    this.#host.ownMap();
    this.lists = emptyLists();
    this.bookmarks = [];
    this.bookmarkDialog = null;
    this.song.clear();
    this.status = NO_MAP;
  }

  refreshAll() {
    const editor = this.editor;
    if (!editor) return;
    this.info = docs.info(editor);
    this.format = editor.format() as SaveFormat;
    this.diffs = docs.difficulties(editor);
    this.title = this.info
      ? `${this.info.songAuthorName ? this.info.songAuthorName + " – " : ""}${this.info.songName || "Untitled"}`
      : "";
    this.bookmarks = docs.bookmarks(editor);
    this.refresh(KINDS);
  }

  refresh(kinds: readonly Kind[]) {
    const editor = this.editor;
    if (!editor) return;
    const lists = { ...this.lists };
    for (const kind of kinds)
      lists[kind] = docs.list(editor, kind).sort((a, b) => a.b - b.b);
    this.lists = lists;
    if (kinds.includes("bpm") || kinds.length === KINDS.length)
      this.tempo = docs.tempo(editor);
    this.history = docs.history(editor);
    this.diffs = docs.difficulties(editor);
    this.#saved.note(this.diffs, this.history.state);
    this.autosave.touch();
  }

  selectionMarks(): Float32Array {
    return edits.selectionMarks(this);
  }

  find(kind: Kind, id: number): Obj | undefined {
    return this.lists[kind].find((o) => o.id === id);
  }

  selected(): { kind: Kind; obj: Obj }[] {
    const out: { kind: Kind; obj: Obj }[] = [];
    for (const key of this.selection) {
      const [kind, id] = key.split(":");
      const obj = this.find(kind as Kind, +id);
      if (obj) out.push({ kind: kind as Kind, obj });
    }
    return out;
  }

  edit(label: string, change: (editor: Editor) => void, kinds: Kind[]) {
    const editor = this.editor;
    if (!editor) return;
    editor.begin(label);
    try {
      change(editor);
    } catch (e) {
      this.status = `${label}: ${(e as Error).message || e}`;
    }
    if (this.#live) {
      kinds.forEach((k) => this.#live!.add(k));
      this.#liveEdited = true;
    } else editor.commit();
    this.refresh(kinds);
    this.schedulePreview();
  }

  get live(): boolean {
    return this.#live !== null;
  }

  liveStart() {
    this.#live = new Set();
    this.#liveEdited = false;
  }

  liveEnd(cancel: boolean): boolean {
    const kinds = this.#live;
    this.#live = null;
    const editor = this.editor;
    if (!kinds || !this.#liveEdited || !editor) return false;
    if (!cancel) {
      editor.commit();
      this.history = docs.history(editor);
      this.#saved.note(this.diffs, this.history.state);
      this.autosave.touch();
      return true;
    }
    editor.discard();
    this.refresh([...kinds]);
    this.schedulePreview();
    return true;
  }

  add(kind: Kind, obj: ObjFields, label = "Add"): number | null {
    let id: number | null = null;
    this.edit(label, (e) => (id = e.add(kind, JSON.stringify(obj))), [kind]);
    return id;
  }

  update(kind: Kind, obj: Obj, label = "Change") {
    this.updateMany(kind, [obj], label);
  }

  updateMany(kind: Kind, objs: Obj[], label = "Change") {
    if (!objs.length) return;
    this.edit(
      label,
      (e) =>
        objs.forEach(({ id, ...rest }) =>
          e.set(kind, id, JSON.stringify(rest)),
        ),
      [kind],
    );
  }

  saveAsPreset(kind: Kind, obj: Obj) {
    this.shared.savePreset(kind, JSON.parse(JSON.stringify(obj.e)));
    if (kind === "lightColor") this.preset.colorPreset = "mine";
    else if (kind === "lightRotation") this.preset.rotationPreset = "mine";
    else if (kind === "lightTranslation")
      this.preset.translationPreset = "mine";
    this.status = "Saved as my preset.";
  }

  removeSelected() {
    edits.removeSelected(this);
  }

  nudgeSelected(dx: number, dy: number) {
    edits.nudgeSelected(this, dx, dy);
  }

  moveSelected(db: number) {
    edits.moveSelected(this, db);
  }

  copySelected() {
    edits.copySelected(this);
  }

  paste(at = this.cursorBeat) {
    edits.paste(this, at);
  }

  pasteIntoLane(at = this.cursorBeat) {
    edits.pasteIntoLane(this, at);
  }

  mirrorSelected() {
    edits.mirrorSelected(this);
  }

  swapSelectedColors() {
    edits.swapSelectedColors(this);
  }

  setDirection(d: number, angleOffset = 0) {
    edits.setDirection(this, d, angleOffset);
  }

  pressDotKey() {
    const plainDot = this.direction === 8 && this.angleOffset === 0;
    this.setDirection(8, plainDot ? -45 : 0);
  }

  placeOnCell(
    kind: "note" | "bomb",
    fields: ObjFields & Pick<Obj, "b" | "x" | "y">,
  ) {
    edits.placeOnCell(this, kind, fields);
  }

  suggestedDirection(color: number, beat: number): number | null {
    return edits.suggestedDirection(this, color, beat);
  }

  undo() {
    this.#step(this.editor?.undo(), "Undid");
  }

  redo() {
    this.#step(this.editor?.redo(), "Redid");
  }

  #step(step: string | undefined, verb: string) {
    if (!step) return;
    const { label, kinds } = docs.step(step);
    if (this.editor) this.bookmarks = docs.bookmarks(this.editor);
    this.refresh(kinds);
    this.flushPreview();
    this.status = `${verb}: ${label}`;
  }

  openNewBookmark() {
    if (!this.editor) return;
    this.bookmarkDialog = {
      index: null,
      b: +this.cursorBeat.toFixed(4),
      n: "",
      color: DEFAULT_BOOKMARK_HEX,
    };
  }

  openEditBookmark(index: number) {
    const bm = this.bookmarks[index];
    if (!bm) return;
    this.bookmarkDialog = {
      index,
      b: +bm.b.toFixed(4),
      n: bm.n,
      color: bookmarkHex(bm.c),
    };
  }

  saveBookmark(index: number | null, b: number, n: string, hex: string) {
    const editor = this.editor;
    if (!editor || !Number.isFinite(b) || b < 0) return;
    const next = [...this.bookmarks];
    const entry: Bookmark = { b, n: n.trim(), c: hexToRgba(hex) };
    if (index === null) next.push(entry);
    else if (index >= 0 && index < next.length) next[index] = entry;
    this.#commitBookmarks(next, index === null ? "Add bookmark" : "Edit bookmark");
    this.bookmarkDialog = null;
  }

  deleteBookmark(index: number) {
    if (!this.editor || index < 0 || index >= this.bookmarks.length) return;
    const next = this.bookmarks.filter((_, i) => i !== index);
    this.#commitBookmarks(next, "Delete bookmark");
    this.bookmarkDialog = null;
  }

  #commitBookmarks(list: Bookmark[], label: string) {
    const editor = this.editor;
    if (!editor) return;
    editor.begin(label);
    try {
      editor.setBookmarks(JSON.stringify(list));
    } catch (e) {
      this.status = `${label}: ${(e as Error).message || e}`;
    }
    editor.commit();
    this.bookmarks = docs.bookmarks(editor);
    this.history = docs.history(editor);
    this.diffs = docs.difficulties(editor);
    this.#saved.note(this.diffs, this.history.revision);
    this.flushPreview();
    this.status = `${label}.`;
  }

  setFormat(format: SaveFormat) {
    if (!this.editor) return;
    this.editor.setFormat(format);
    this.refreshAll();
    this.#reloadPreview();
  }

  setInfo(info: InfoDoc) {
    if (!this.editor) return;
    const envBefore = this.editor.environment();
    this.editor.setInfo(JSON.stringify(info));
    const envChanged = envBefore !== this.editor.environment();
    this.refreshAll();
    if (envChanged) this.openPreview();
    else this.schedulePreview();
  }

  #savedState(editor: Editor): string {
    return `${editor.info()}\n${this.coverRevision}`;
  }

  savePoint(): () => void {
    const editor = this.editor;
    if (!editor) return () => {};
    const point = this.#saved.point(
      this.diffs,
      this.history.state,
      this.#savedState(editor),
    );
    return () => {
      if (this.editor === editor) this.#saved.reach(point);
    };
  }

  // a map opened in part shows BeatSaver's copy of its cover until its zip is in
  async coverBlob(): Promise<Blob | null> {
    const editor = this.editor;
    const name = this.info?.coverImageFilename;
    if (!editor || !name) return null;
    const bytes = editor.file(name);
    if (bytes) return new Blob([bytes as BlobPart]);
    const shown = this.#shownCover;
    if (!shown || shown.name.toLowerCase() !== name.toLowerCase()) return null;
    const file = await shown.file();
    return file.size ? file : null;
  }

  async pickCover(file: File) {
    const editor = this.editor;
    if (!editor) return;
    let picked: { bytes: Uint8Array; converted: boolean };
    try {
      picked = await jpgOrPng(file);
    } catch {
      this.status = "That file is not an image.";
      return;
    }
    if (this.editor !== editor) return;
    const name = editor.setCover(picked.bytes);
    if (picked.converted)
      this.status = `Cover converted to ${/\.png$/.test(name) ? "PNG" : "JPG"}.`;
    this.#coverChanged();
  }

  removeCover() {
    if (!this.editor) return;
    this.editor.removeCover();
    this.#coverChanged();
  }

  #coverChanged() {
    this.coverRevision++;
    this.refreshAll();
    this.schedulePreview();
  }

  async selectDifficulty(
    characteristic: string,
    difficulty: string,
    preview = true,
  ) {
    const editor = this.editor;
    if (!editor) return;
    const request = ++this.#difficultyRequest;
    if (!editor.select(characteristic, difficulty)) {
      if (!this.partial) return;
      await this.#parts.fetchDifficulty(editor, characteristic, difficulty);
      if (
        this.editor !== editor ||
        request !== this.#difficultyRequest ||
        !editor.select(characteristic, difficulty)
      )
        return;
    }
    this.selection = new Set();
    this.refreshAll();
    if (preview) this.#reloadPreview();
  }

  addDifficulty(characteristic: string, difficulty: string, copy: boolean) {
    if (!this.editor) return;
    try {
      this.editor.addDifficulty(characteristic, difficulty, copy);
      this.refreshAll();
      this.#reloadPreview();
    } catch (e) {
      this.status = String(e);
    }
  }

  removeDifficulty(characteristic: string, difficulty: string) {
    if (!this.editor) return;
    try {
      this.editor.removeDifficulty(characteristic, difficulty);
      this.refreshAll();
      this.#reloadPreview();
    } catch (e) {
      this.status = String(e);
    }
  }

  mapFiles(every = false): File[] {
    return mapFiles(this.editor!, every);
  }

  allFiles(every = false): File[] {
    return allFiles(this.editor!, every);
  }

  openPreview() {
    if (!this.editor) return;
    const current = this.diffs.find((d) => d.current);
    if (!current) return;
    this.preview.open(
      this.allFiles(),
      current.characteristic,
      current.difficulty,
      this.time,
    );
    this.preview.notes(this.previewNotes);
  }

  get previewScheduled(): boolean {
    return this.#previewTimer !== undefined;
  }

  #reloadPreview() {
    clearTimeout(this.#previewTimer);
    this.#previewTimer = undefined;
    const current = this.diffs.find((d) => d.current);
    if (!this.editor || !current) return;
    this.preview.update(
      reloadFiles(this.editor, this.info),
      current.characteristic,
      current.difficulty,
    );
  }

  schedulePreview() {
    clearTimeout(this.#previewTimer);
    this.#previewTimer = setTimeout(() => this.#reloadPreview(), 250);
  }

  flushPreview() {
    this.#reloadPreview();
  }

  async detectTiming() {
    await this.timing.detect(this.song.wave);
  }

  applyTiming(bpm: number, firstBeat: number, regions: TempoRegion[] = []) {
    this.timing.apply(bpm, firstBeat, regions);
  }

  setSnapAfterPlay(on: boolean) {
    this.snapAfterPlay = on;
    writeStored(SNAP_AFTER_PLAY, on ? "1" : "0");
  }

  pause(snap = this.snapAfterPlay) {
    const { time } = this.preview.state();
    this.preview.pause();
    this.playing = false;
    this.time = time;
    if (snap) this.seekBeat(this.snapBeat(this.beat));
  }

  togglePlay() {
    if (this.playing) this.pause();
    else this.preview.play();
  }

  seek(time: number) {
    this.time = Math.max(0, time);
    this.preview.seek(this.time);
  }

  seekBeat(beat: number) {
    this.seek(this.beatToTime(Math.max(0, beat)));
  }

  setRate(rate: number) {
    if (!Number.isFinite(rate)) return;
    const clamped = Math.max(0.05, Math.min(4, Math.round(rate * 1000) / 1000));
    this.rate = clamped;
    this.preview.rate(clamped);
  }

  stepRate(delta: number) {
    this.setRate(Math.round((this.rate + delta) * 100) / 100);
  }

  setPreviewNotes(choice: PreviewNotes, persist = true) {
    this.previewNotes = choice;
    if (persist) {
      if (this.#mode === "lights") {
        this.#lightsPreviewNotes = choice;
        writeStored(LIGHTS_PREVIEW_NOTES_KEY, choice);
      } else {
        this.#notesPreviewNotes = choice;
        writeStored(NOTES_PREVIEW_NOTES_KEY, choice);
      }
    }
    this.preview.notes(choice);
  }

  #tick = () => {
    const { playing, time, duration, ready, loading, lastReloadMs, error } =
      this.preview.state();
    const wasPlaying = this.playing;
    if (playing || !this.preview.seekPending()) this.time = time;
    if (duration > 0 && Number.isFinite(duration)) this.duration = duration;
    this.playing = playing;
    if (
      wasPlaying &&
      !playing &&
      this.snapAfterPlay &&
      !this.preview.seekPending()
    ) {
      this.seekBeat(this.snapBeat(this.beat));
    }
    const shown = this.previewState;
    if (
      ready !== shown.ready ||
      loading !== shown.loading ||
      lastReloadMs !== shown.lastReloadMs ||
      error !== shown.error
    )
      this.previewState = { ready, loading, lastReloadMs, error };
    this.song.follow();
    this.#frame = requestAnimationFrame(this.#tick);
  };

  // the mirror holds no cover or other files: a map read in part saves once its zip is in
  async whole(editor: Editor): Promise<boolean> {
    if (!this.partial) return true;
    let whole = false;
    await this.#run(
      "Saving once the rest of the map is in: downloading its zip",
      async () => {
        whole = await this.#parts.complete(editor);
      },
    );
    return whole;
  }

  async download() {
    const editor = this.editor;
    if (!editor) return;
    if (this.partial) {
      const whole = await this.whole(editor);
      if (this.editor !== editor) return;
      if (!whole) {
        this.status = "The map's zip did not download: not saved.";
        return;
      }
    }
    const { name, warnings } = saveZip(editor, this.info?.songName);
    this.#saved.save(this.diffs, this.history.state, this.#savedState(editor));
    this.status = warnings.length
      ? `Saved ${name}. ${warnings.join(" ")}`
      : `Saved ${name}.`;
  }
}
