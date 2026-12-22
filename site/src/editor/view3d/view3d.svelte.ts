import type { EditorState } from "../state/state.svelte.ts";
import {
  ORTHO_BACK_SCALE,
  type EditorScene,
  type EditorView,
  type EditorViewport,
  type PreviewNotes,
} from "../../app/page/editor-view.ts";
import { logicalKey } from "../key-layout.ts";
import { readJson, readStored, writeJson, writeStored } from "../storage.ts";
import { WheelSteps } from "../wheel.ts";
import {
  EditCamera,
  VIEWS,
  type CameraFields,
  type ViewName,
} from "./camera.ts";
import { Gizmo, type GizmoMode, type GizmoSpace } from "./gizmo.ts";
import { Projector } from "./math.ts";
import { NotesTool } from "./notes3d.ts";
import { EnvTool } from "./env3d.svelte.ts";
import { LightsTool } from "./lights3d.svelte.ts";

const CAMERA_KEY = "bsrEditor.camera3d";
const TRACK_KEY = "bsrEditor.track3d";
const WIREFRAME_WALLS_KEY = "bsrEditor.wireframeWalls";
const TRANSPARENT_PASSED_KEY = "bsrEditor.transparentPassedNotes";
const DOT_ANGLE_TICK_KEY = "bsrEditor.dotAngleTick";
const SHOW_HINTS_KEY = "bsrEditor.showHints";
const BOX_SELECT_ACTIVE_KEY = "bsrEditor.boxSelectActiveOnly";
const ARROW_SEEK_MODE_KEY = "bsrEditor.arrowSeekMode";
const PREFER_OPAQUE_NOTES_KEY = "bsrEditor.preferOpaqueNotes";
const PREFER_NON_WALLS_KEY = "bsrEditor.preferNonWalls";
const ORTHO_BACK_SCALE_KEY = "bsrEditor.orthoBackScale";
const CLICK_SLOP = 4;
const TRACK_AHEAD = 60;
const TRACK_BEHIND = 12;

const clampOrthoBack = (scale: number) => Math.max(0.12, Math.min(0.65, scale));

export type LaneMode = "animated" | "static" | "auto";
export type TrackUnit = "beat" | "second";
export type ArrowSeekMode = "snap" | "seconds";

export interface Tool3D {
  down(e: PointerEvent, x: number, y: number): boolean;
  drag(e: PointerEvent, x: number, y: number): void;
  up(e: PointerEvent, x: number, y: number, moved: boolean): void;
  hover(x: number, y: number): void;
  middleClick?(e: PointerEvent, x: number, y: number): boolean;
  wheel?(e: WheelEvent, x: number, y: number): boolean;
  draw(ctx: CanvasRenderingContext2D, p: Projector): void;
  key(e: KeyboardEvent): boolean;
  keyUp?(e: KeyboardEvent): void;
  cancel(): void;
  leave(): void;
}

const IDLE: Tool3D = {
  down: () => false,
  drag() {},
  up() {},
  hover() {},
  draw() {},
  key: () => false,
  cancel() {},
  leave() {},
};

type Nav = {
  kind: "look" | "orbit" | "pan";
  x: number;
  y: number;
  moved: number;
  button: number;
};

const views = new WeakMap<EditorState, View3D>();

export function view3dOf(s: EditorState): View3D {
  let v = views.get(s);
  if (!v) views.set(s, (v = new View3D(s)));
  return v;
}

export class View3D {
  on = $state(false);
  fields: CameraFields = $state({
    x: 0,
    y: 0,
    z: 0,
    yaw: 0,
    pitch: 0,
    fov: 60,
  });
  hint = $state("");
  gizmoMode: GizmoMode = $state("translate");
  gizmoSpace: GizmoSpace = $state("world");
  laneMode: LaneMode = $state("animated");
  trackScale = $state(4);
  trackUnit: TrackUnit = $state("beat");
  trackRealistic = $state(false);
  wireframeWalls = $state(false);
  transparentPassedNotes = $state(false);
  dotAngleTick = $state(true);
  showHints = $state(true);
  boxSelectActiveOnly = $state(false);
  arrowSeekMode: ArrowSeekMode = $state("snap");
  preferOpaqueNotes = $state(false);
  preferNonWalls = $state(false);
  orthoBackScale = $state(ORTHO_BACK_SCALE);
  orthoBackOn = $state(false);
  shiftHeld = $state(false);
  ctrlHeld = $state(false);
  altShiftHeld = $state(false);
  readonly camera = new EditCamera();
  readonly gizmo = new Gizmo();
  readonly notes: NotesTool;
  readonly env: EnvTool;
  readonly lights: LightsTool;
  scene: EditorScene | null = null;
  viewport: EditorViewport | null = null;
  projector: Projector | null = null;
  pointer: [number, number] | null = null;
  #canvas: HTMLCanvasElement | null = null;
  #host: HTMLElement | null = null;
  #raf = 0;
  #last = 0;
  #sent = -1;
  #stored = -1;
  #storeAt = 0;
  #keys = new Set<string>();
  #nav: Nav | null = null;
  #press: { x: number; y: number; tool: boolean; button: number } | null = null;
  #toolDrag = false;
  #notesBefore: PreviewNotes | null = null;
  #trackSent: string | null = null;
  #wheelSteps = new WheelSteps();

  readonly s: EditorState;

  constructor(s: EditorState) {
    this.s = s;
    this.notes = new NotesTool(this);
    this.env = new EnvTool(this);
    this.lights = new LightsTool(this);
    const saved = readJson<Partial<CameraFields> | null>(CAMERA_KEY, null);
    if (saved) this.camera.setFields(saved);
    else this.camera.view("behind");
    this.fields = this.camera.fields();
    const lanes = readJson<{
      mode?: string;
      scale?: number;
      unit?: string;
      realistic?: boolean;
    }>(TRACK_KEY, {});
    if (
      lanes.mode === "animated" ||
      lanes.mode === "static" ||
      lanes.mode === "auto"
    )
      this.laneMode = lanes.mode;
    if (lanes.unit === "beat" || lanes.unit === "second")
      this.trackUnit = lanes.unit;
    if (lanes.scale && lanes.scale > 0) this.trackScale = lanes.scale;
    this.trackRealistic = !!lanes.realistic;
    this.wireframeWalls = readStored(WIREFRAME_WALLS_KEY) === "1";
    this.transparentPassedNotes = readStored(TRANSPARENT_PASSED_KEY) === "1";
    this.dotAngleTick = readStored(DOT_ANGLE_TICK_KEY) !== "0";
    this.showHints = readStored(SHOW_HINTS_KEY) !== "0";
    this.boxSelectActiveOnly = readStored(BOX_SELECT_ACTIVE_KEY) === "1";
    this.arrowSeekMode =
      readStored(ARROW_SEEK_MODE_KEY) === "seconds" ? "seconds" : "snap";
    this.preferOpaqueNotes = readStored(PREFER_OPAQUE_NOTES_KEY) === "1";
    this.preferNonWalls = readStored(PREFER_NON_WALLS_KEY) === "1";
    const back = parseFloat(readStored(ORTHO_BACK_SCALE_KEY) ?? "");
    if (Number.isFinite(back)) this.orthoBackScale = clampOrthoBack(back);
  }

  get api(): EditorView {
    return this.s.preview.api;
  }

  get overlay(): HTMLCanvasElement | null {
    return this.#canvas;
  }

  get tool(): Tool3D {
    const mode = this.s.mode;
    if (mode === "environment") return this.env;
    if (mode === "notes") return this.notes;
    if (mode === "lights") return this.lights;
    return IDLE;
  }

  attach(host: HTMLElement, canvas: HTMLCanvasElement) {
    this.#host = host;
    this.#canvas = canvas;
    const onContext = (e: Event) => e.preventDefault();
    canvas.addEventListener("pointerdown", this.#down);
    canvas.addEventListener("pointermove", this.#move);
    canvas.addEventListener("pointerup", this.#up);
    canvas.addEventListener("pointercancel", this.#cancel);
    canvas.addEventListener("pointerleave", this.#leave);
    canvas.addEventListener("wheel", this.#wheel, { passive: false });
    canvas.addEventListener("contextmenu", onContext);
    addEventListener("keydown", this.#keydown, { capture: true });
    addEventListener("keyup", this.#keyup, { capture: true });
    addEventListener("blur", this.#blur);
    this.#sent = -1;
    this.#trackSent = null;
    if (this.on) {
      this.#notesBefore = this.s.previewNotes;
      if (this.s.previewNotes !== "pass")
        this.s.setPreviewNotes("pass", false);
      this.api.wireframeWalls(this.wireframeWalls);
      this.api.transparentPassedNotes(this.transparentPassedNotes);
      this.api.dotAngleTick(this.dotAngleTick);
      this.api.orthoBackScale(this.orthoBackScale);
      this.#start();
    }
    return () => {
      canvas.removeEventListener("pointerdown", this.#down);
      canvas.removeEventListener("pointermove", this.#move);
      canvas.removeEventListener("pointerup", this.#up);
      canvas.removeEventListener("pointercancel", this.#cancel);
      canvas.removeEventListener("pointerleave", this.#leave);
      canvas.removeEventListener("wheel", this.#wheel);
      canvas.removeEventListener("contextmenu", onContext);
      removeEventListener("keydown", this.#keydown, { capture: true });
      removeEventListener("keyup", this.#keyup, { capture: true });
      removeEventListener("blur", this.#blur);
      cancelAnimationFrame(this.#raf);
      this.#raf = 0;
      this.#unlockPointer();
      this.#host = this.#canvas = null;
    };
  }

  toggle(on = !this.on) {
    if (on === this.on) return;
    this.on = on;
    const s = this.s;
    if (on) {
      this.#notesBefore = s.previewNotes;
      if (s.previewNotes !== "pass") s.setPreviewNotes("pass", false);
      this.api.wireframeWalls(this.wireframeWalls);
      this.api.transparentPassedNotes(this.transparentPassedNotes);
      this.api.dotAngleTick(this.dotAngleTick);
      this.#sent = -1;
      this.#start();
    } else {
      this.tool.cancel();
      this.#unlockPointer();
      this.notes.leave();
      this.env.leave();
      this.lights.leave();
      cancelAnimationFrame(this.#raf);
      this.#raf = 0;
      this.api.camera(null);
      this.api.ghost(null);
      this.api.grid("off");
      this.api.wireframeWalls(false);
      this.api.transparentPassedNotes(false);
      this.#sendTrack();
      if (this.#notesBefore && s.previewNotes === "pass")
        s.setPreviewNotes(this.#notesBefore, false);
      this.#notesBefore = null;
      this.hint = "";
    }
  }

  view(name: ViewName) {
    this.camera.view(name);
  }

  setWireframeWalls(on: boolean) {
    this.wireframeWalls = on;
    writeStored(WIREFRAME_WALLS_KEY, on ? "1" : "0");
    if (this.on) this.api.wireframeWalls(on);
  }

  setTransparentPassedNotes(on: boolean) {
    this.transparentPassedNotes = on;
    writeStored(TRANSPARENT_PASSED_KEY, on ? "1" : "0");
    if (this.on) this.api.transparentPassedNotes(on);
  }

  setDotAngleTick(on: boolean) {
    this.dotAngleTick = on;
    writeStored(DOT_ANGLE_TICK_KEY, on ? "1" : "0");
    if (this.on) this.api.dotAngleTick(on);
  }

  setShowHints(on: boolean) {
    this.showHints = on;
    writeStored(SHOW_HINTS_KEY, on ? "1" : "0");
  }

  setBoxSelectActiveOnly(on: boolean) {
    this.boxSelectActiveOnly = on;
    writeStored(BOX_SELECT_ACTIVE_KEY, on ? "1" : "0");
  }

  setArrowSeekMode(mode: ArrowSeekMode) {
    this.arrowSeekMode = mode;
    writeStored(ARROW_SEEK_MODE_KEY, mode);
  }

  setPreferOpaqueNotes(on: boolean) {
    this.preferOpaqueNotes = on;
    writeStored(PREFER_OPAQUE_NOTES_KEY, on ? "1" : "0");
  }

  setPreferNonWalls(on: boolean) {
    this.preferNonWalls = on;
    writeStored(PREFER_NON_WALLS_KEY, on ? "1" : "0");
  }

  setOrthoBackScale(scale: number) {
    this.orthoBackScale = clampOrthoBack(scale);
    this.api.orthoBackScale(this.orthoBackScale);
    writeStored(ORTHO_BACK_SCALE_KEY, String(this.orthoBackScale));
  }

  get trackActive(): boolean {
    return (
      this.laneMode === "static" ||
      (this.laneMode === "auto" && !this.s.playing)
    );
  }

  setLaneMode(
    mode: LaneMode,
    scale = this.trackScale,
    realistic = this.trackRealistic,
    unit: TrackUnit = this.trackUnit,
  ) {
    this.laneMode = mode;
    this.trackUnit = unit;
    const maxScale = unit === "second" ? 100 : 40;
    this.trackScale = Math.max(0.1, Math.min(maxScale, scale));
    this.trackRealistic = realistic;
    writeJson(TRACK_KEY, {
      mode: this.laneMode,
      scale: this.trackScale,
      unit: this.trackUnit,
      realistic: this.trackRealistic,
    });
    this.#sendTrack();
  }

  setTrackUnit(unit: TrackUnit) {
    if (unit === this.trackUnit) return;
    const spb = this.scene?.grid?.spb;
    let next = this.trackScale;
    if (spb && spb > 0 && Number.isFinite(spb)) {
      next = unit === "second" ? this.trackScale / spb : this.trackScale * spb;
      next = Math.round(next * 100) / 100;
    }
    this.setLaneMode(this.laneMode, next, this.trackRealistic, unit);
  }

  #sendTrack() {
    const active = this.on && this.trackActive;
    const spb = this.scene?.grid?.spb;
    let l =
      this.trackUnit === "second" && spb && spb > 0 && Number.isFinite(spb)
        ? Math.max(0.1, Math.min(40, this.trackScale * spb))
        : this.trackScale;
    if (active && this.trackRealistic && this.scene?.grid) {
      const realistic = this.scene.grid.njs * this.scene.grid.spb;
      if (realistic > 0 && Number.isFinite(realistic)) {
        l = Math.max(0.1, Math.min(40, realistic));
        const shown =
          this.trackUnit === "second" ? this.scene.grid.njs : l;
        const rounded = Math.round(shown * 100) / 100;
        if (Math.abs(this.trackScale - rounded) > 1e-3)
          this.trackScale = rounded;
      }
    }
    const layout = active ? [l, TRACK_AHEAD / l, TRACK_BEHIND / l] : null;
    const key = layout ? layout.join(",") : "";
    if (this.#trackSent === key) return;
    this.#trackSent = key;
    this.api.track(layout ? Float32Array.from(layout) : null);
  }

  setFields(f: Partial<CameraFields>) {
    this.camera.setFields(f);
  }

  #start() {
    if (this.#raf || !this.#canvas) return;
    this.#last = performance.now();
    this.#raf = requestAnimationFrame(this.#frame);
  }

  #frame = (now: number) => {
    this.#raf = 0;
    if (!this.on || !this.#canvas) return;
    const dt = Math.min(0.1, (now - this.#last) / 1000);
    this.#last = now;
    const api = this.api;
    if (this.#nav?.kind === "look") this.camera.fly(dt, this.#keys);
    if (this.camera.revision !== this.#sent) {
      this.#sent = this.camera.revision;
      api.camera(this.camera.packed());
      this.fields = this.camera.fields();
    }
    this.#sendTrack();
    if (this.camera.revision !== this.#stored && now > this.#storeAt) {
      this.#stored = this.camera.revision;
      this.#storeAt = now + 500;
      writeJson(CAMERA_KEY, this.camera.fields());
    }
    this.scene = api.scene();
    const backOn = api.orthoBackShown();
    if (backOn !== this.orthoBackOn) {
      this.orthoBackOn = backOn;
      if (backOn) api.orthoBackScale(this.orthoBackScale);
    }
    this.#layout(api);
    this.#draw();
    this.#raf = requestAnimationFrame(this.#frame);
  };

  #layout(api: EditorView) {
    const canvas = this.#canvas!;
    const host = this.#host;
    const vp = api.viewport();
    this.viewport = vp;
    if (!host || vp.width < 2 || vp.height < 2) {
      this.projector = null;
      return;
    }
    const h = host.getBoundingClientRect();
    const left = vp.left - h.left;
    const top = vp.top - h.top;
    const style = canvas.style;
    const px = (n: number) => `${Math.round(n * 100) / 100}px`;
    if (style.left !== px(left)) style.left = px(left);
    if (style.top !== px(top)) style.top = px(top);
    if (style.width !== px(vp.width)) style.width = px(vp.width);
    if (style.height !== px(vp.height)) style.height = px(vp.height);
    const dpr = devicePixelRatio || 1;
    const w = Math.round(vp.width * dpr),
      hh = Math.round(vp.height * dpr);
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== hh) canvas.height = hh;
    this.projector = new Projector(
      this.camera.pose(),
      vp.width,
      vp.height,
      vp.pixelWidth / Math.max(1, vp.pixelHeight),
    );
  }

  #draw() {
    const canvas = this.#canvas!;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const p = this.projector;
    if (!p) return;
    const dpr = canvas.width / p.width;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.tool.draw(ctx, p);
  }

  #at(e: PointerEvent | WheelEvent): [number, number] {
    const r = this.#canvas!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }

  #syncModifiers(e: {
    shiftKey: boolean;
    ctrlKey: boolean;
    metaKey: boolean;
    altKey: boolean;
  }) {
    this.shiftHeld = e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey;
    this.ctrlHeld = (e.ctrlKey || e.metaKey) && !e.altKey;
    this.altShiftHeld = e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey;
  }

  #down = (e: PointerEvent) => {
    this.#syncModifiers(e);
    const [x, y] = this.#at(e);
    this.pointer = [x, y];
    if (e.button === 2) {
      e.preventDefault();
      if (
        e.altKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        this.projector &&
        this.tool.down(e, x, y)
      ) {
        this.#canvas!.setPointerCapture(e.pointerId);
        this.#press = { x, y, tool: true, button: 2 };
        this.#toolDrag = true;
        return;
      }
      this.#canvas!.setPointerCapture(e.pointerId);
      this.#lockPointer();
      this.#nav = { kind: "look", x, y, moved: 0, button: 2 };
      return;
    }
    if (e.button === 1) {
      e.preventDefault();
      if (this.projector && this.tool.middleClick?.(e, x, y)) return;
      this.#canvas!.setPointerCapture(e.pointerId);
      this.#nav = {
        kind: e.shiftKey ? "pan" : "orbit",
        x,
        y,
        moved: 0,
        button: 1,
      };
      return;
    }
    if (e.button !== 0) return;
    const taken = this.projector ? this.tool.down(e, x, y) : false;
    if (taken) {
      this.#canvas!.setPointerCapture(e.pointerId);
      this.#press = { x, y, tool: true, button: 0 };
      this.#toolDrag = true;
      return;
    }
    if (e.altKey) {
      this.#canvas!.setPointerCapture(e.pointerId);
      this.#nav = {
        kind: e.shiftKey ? "pan" : "orbit",
        x,
        y,
        moved: 0,
        button: 0,
      };
    }
  };

  #move = (e: PointerEvent) => {
    this.#syncModifiers(e);
    if ((this.#nav || this.#toolDrag) && e.buttons === 0) {
      this.#cancel();
    }
    const [x, y] = this.#at(e);
    this.pointer = [x, y];
    const nav = this.#nav;
    if (nav) {
      const locked =
        nav.kind === "look" &&
        !!this.#canvas &&
        document.pointerLockElement === this.#canvas;
      const dx = locked ? e.movementX : x - nav.x;
      const dy = locked ? e.movementY : y - nav.y;
      if (!locked) {
        nav.x = x;
        nav.y = y;
      }
      nav.moved += Math.abs(dx) + Math.abs(dy);
      if (nav.kind === "look") this.camera.look(dx, dy);
      else if (nav.kind === "orbit") this.camera.orbit(dx, dy);
      else if (this.projector)
        this.camera.pan(dx, dy, this.projector.pixelSize(this.camera.pivot()));
      return;
    }
    if (!this.projector) return;
    if (this.#toolDrag) this.tool.drag(e, x, y);
    else this.tool.hover(x, y);
  };

  #up = (e: PointerEvent) => {
    this.#syncModifiers(e);
    if (this.#canvas?.hasPointerCapture(e.pointerId)) {
      this.#canvas.releasePointerCapture(e.pointerId);
    }
    const nav = this.#nav;
    if (nav && e.button === nav.button) {
      this.#nav = null;
      this.#keys.clear();
      this.#unlockPointer();
      return;
    }
    const [x, y] = this.#at(e);
    if (this.#toolDrag && e.button === (this.#press?.button ?? 0)) {
      const press = this.#press;
      const moved =
        !!press && Math.hypot(x - press.x, y - press.y) >= CLICK_SLOP;
      this.#toolDrag = false;
      this.#press = null;
      if (this.projector) this.tool.up(e, x, y, moved);
    }
  };

  #cancel = () => {
    this.#nav = null;
    this.#keys.clear();
    this.#unlockPointer();
    if (this.#toolDrag) this.tool.cancel();
    this.#toolDrag = false;
    this.#press = null;
  };

  #lockPointer() {
    if (/Firefox\//i.test(navigator.userAgent)) return;
    const canvas = this.#canvas;
    if (!canvas?.requestPointerLock) return;
    try {
      Promise.resolve(canvas.requestPointerLock()).catch(() => {});
    } catch {
      // ignore pointer lock failures
    }
  }

  #unlockPointer() {
    if (this.#canvas && document.pointerLockElement === this.#canvas) {
      document.exitPointerLock?.();
    }
  }

  #leave = () => {
    if (!this.#toolDrag && !this.#nav) {
      this.pointer = null;
      this.tool.hover(-1, -1);
    }
  };

  #wheel = (e: WheelEvent) => {
    this.#syncModifiers(e);
    const [x, y] = this.#at(e);
    this.pointer = [x, y];
    if (this.projector && this.tool.wheel?.(e, x, y)) {
      e.preventDefault();
      return;
    }
    if (e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    const steps = this.#wheelSteps.steps(e, e.altKey ? "dolly" : "seek");
    if (!steps) return;
    const s = this.s;
    if (e.altKey) this.camera.dolly(steps);
    else s.stepBeat(-steps);
  };

  #keydown = (e: KeyboardEvent) => {
    this.#syncModifiers(e);
    if (e.key === "Alt") {
      const target = e.target as HTMLElement | null;
      const field =
        !!target && /^(INPUT|SELECT|TEXTAREA)$/.test(target.tagName);
      if (!field && this.s.editor) e.preventDefault();
    }
    if (this.#key(e)) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  };

  #keyup = (e: KeyboardEvent) => {
    this.#syncModifiers(e);
    this.#keys.delete(logicalKey(e));
    this.tool.keyUp?.(e);
  };

  #blur = () => {
    this.shiftHeld = false;
    this.ctrlHeld = false;
    this.altShiftHeld = false;
    this.#cancel();
  };

  #key(e: KeyboardEvent): boolean {
    const target = e.target as HTMLElement | null;
    const field = !!target && /^(INPUT|SELECT|TEXTAREA)$/.test(target.tagName);
    if (field || !this.s.editor) return false;
    const key = logicalKey(e);
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
    if (key === "tab" && plain && !e.shiftKey) {
      this.toggle();
      return true;
    }
    if (!this.on) return this.s.mode === "environment" && this.env.key(e);
    if (
      this.#nav?.kind === "look" &&
      !e.metaKey &&
      !e.altKey &&
      /^(w|a|s|d|q|e| |control)$/.test(key)
    ) {
      this.#keys.add(key);
      return true;
    }
    return this.tool.key(e);
  }
}

export { VIEWS };
