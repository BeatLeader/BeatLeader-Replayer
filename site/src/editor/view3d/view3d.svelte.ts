import type { EditorState } from "../state/state.svelte.ts";
import type {
  EditorScene,
  EditorView,
  EditorViewport,
  PreviewNotes,
} from "../../app/page/editor-view.ts";
import {
  EditCamera,
  VIEWS,
  type CameraFields,
  type ViewName,
} from "./camera.ts";
import { Gizmo, type GizmoMode, type GizmoSpace } from "./gizmo.ts";
import { Projector, type Vec3 } from "./math.ts";
import { NotesTool } from "./notes3d.ts";
import { EnvTool } from "./env3d.svelte.ts";
import { LightsTool } from "./lights3d.svelte.ts";

const CAMERA_KEY = "bsrEditor.camera3d";
const TRACK_KEY = "bsrEditor.track3d";
const WIREFRAME_WALLS_KEY = "bsrEditor.wireframeWalls";
const TRANSPARENT_PASSED_KEY = "bsrEditor.transparentPassedNotes";
const ORTHO_BACK_SCALE_KEY = "bsrEditor.orthoBackScale";
const CLICK_SLOP = 4;
const TRACK_AHEAD = 60;
const TRACK_BEHIND = 12;

export type LaneMode = "animated" | "static" | "auto";

export interface Tool3D {
  down(e: PointerEvent, x: number, y: number): boolean;
  drag(e: PointerEvent, x: number, y: number): void;
  up(e: PointerEvent, x: number, y: number, moved: boolean): void;
  hover(x: number, y: number): void;
  rightClick(x: number, y: number): void;
  middleClick?(x: number, y: number): boolean;
  wheel?(e: WheelEvent, x: number, y: number): boolean;
  draw(ctx: CanvasRenderingContext2D, p: Projector): void;
  key(e: KeyboardEvent): boolean;
  keyUp?(e: KeyboardEvent): void;
  cancel(): void;
  focus(): Vec3 | null;
  leave(): void;
}

const IDLE: Tool3D = {
  down: () => false,
  drag() {},
  up() {},
  hover() {},
  rightClick() {},
  draw() {},
  key: () => false,
  cancel() {},
  focus: () => null,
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
  cameraOpen = $state(false);
  hint = $state("");
  gizmoMode: GizmoMode = $state("translate");
  gizmoSpace: GizmoSpace = $state("world");
  laneMode: LaneMode = $state("animated");
  trackScale = $state(2);
  trackRealistic = $state(false);
  wireframeWalls = $state(false);
  transparentPassedNotes = $state(false);
  orthoBackScale = $state(0.25);
  orthoBackOn = $state(false);
  shiftHeld = $state(false);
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
  #press: { x: number; y: number; tool: boolean } | null = null;
  #toolDrag = false;
  #notesBefore: PreviewNotes | null = null;
  #trackSent: string | null = null;

  readonly s: EditorState;

  constructor(s: EditorState) {
    this.s = s;
    this.notes = new NotesTool(this);
    this.env = new EnvTool(this);
    this.lights = new LightsTool(this);
    try {
      const saved = JSON.parse(localStorage.getItem(CAMERA_KEY) || "null");
      if (saved) this.camera.setFields(saved);
      else this.camera.view("behind");
    } catch {
      this.camera.view("behind");
    }
    this.fields = this.camera.fields();
    try {
      const t = JSON.parse(localStorage.getItem(TRACK_KEY) || "null");
      if (t) {
        if (t.mode === "animated" || t.mode === "static" || t.mode === "auto")
          this.laneMode = t.mode;
        else if (t.on) this.laneMode = "static";
        if (t.scale > 0) this.trackScale = t.scale;
        this.trackRealistic = !!t.realistic;
      }
    } catch {}
    try {
      this.wireframeWalls = localStorage.getItem(WIREFRAME_WALLS_KEY) === "1";
    } catch {}
    try {
      this.transparentPassedNotes =
        localStorage.getItem(TRANSPARENT_PASSED_KEY) === "1";
    } catch {}
    try {
      const s = parseFloat(localStorage.getItem(ORTHO_BACK_SCALE_KEY) || "");
      if (Number.isFinite(s) && s >= 0.1 && s <= 0.7) this.orthoBackScale = s;
    } catch {}
  }

  get api(): EditorView {
    return this.s.preview.api;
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
      if (this.s.previewNotes !== "pass") this.s.setPreviewNotes("pass");
      this.api.wireframeWalls(this.wireframeWalls);
      this.api.transparentPassedNotes(this.transparentPassedNotes);
      this.api.sideViewScale?.(0, this.orthoBackScale);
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
      this.#host = this.#canvas = null;
    };
  }

  toggle(on = !this.on) {
    if (on === this.on) return;
    this.on = on;
    const s = this.s;
    if (on) {
      this.#notesBefore = s.previewNotes;
      if (s.previewNotes !== "pass") s.setPreviewNotes("pass");
      this.api.wireframeWalls(this.wireframeWalls);
      this.api.transparentPassedNotes(this.transparentPassedNotes);
      this.#sent = -1;
      this.#start();
      s.status = "3D edit on: Tab leaves.";
    } else {
      this.tool.cancel();
      this.notes.leave();
      this.env.leave();
      this.lights.leave();
      cancelAnimationFrame(this.#raf);
      this.#raf = 0;
      this.api.camera(null);
      this.api.ghost(null);
      this.api.grid(0);
      this.api.wireframeWalls(false);
      this.api.transparentPassedNotes(false);
      this.#sendTrack();
      if (this.#notesBefore && s.previewNotes === "pass")
        s.setPreviewNotes(this.#notesBefore);
      this.#notesBefore = null;
      this.hint = "";
    }
  }

  view(name: ViewName) {
    this.camera.view(name);
  }

  setWireframeWalls(on: boolean) {
    this.wireframeWalls = on;
    try {
      localStorage.setItem(WIREFRAME_WALLS_KEY, on ? "1" : "0");
    } catch {}
    if (this.on) this.api.wireframeWalls(on);
  }

  setTransparentPassedNotes(on: boolean) {
    this.transparentPassedNotes = on;
    try {
      localStorage.setItem(TRANSPARENT_PASSED_KEY, on ? "1" : "0");
    } catch {}
    if (this.on) this.api.transparentPassedNotes(on);
  }

  setOrthoBackScale(scale: number) {
    const clamped = Math.max(0.12, Math.min(0.65, scale));
    this.orthoBackScale = clamped;
    this.api.sideViewScale?.(0, clamped);
    try {
      localStorage.setItem(ORTHO_BACK_SCALE_KEY, String(clamped));
    } catch {}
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
  ) {
    this.laneMode = mode;
    this.trackScale = Math.max(0.1, Math.min(40, scale));
    this.trackRealistic = realistic;
    localStorage.setItem(
      TRACK_KEY,
      JSON.stringify({
        mode: this.laneMode,
        scale: this.trackScale,
        realistic: this.trackRealistic,
      }),
    );
    this.#sendTrack();
  }

  #sendTrack() {
    const active = this.on && this.trackActive;
    let l = this.trackScale;
    if (active && this.trackRealistic && this.scene?.grid) {
      const realistic = this.scene.grid.njs * this.scene.grid.spb;
      if (realistic > 0 && Number.isFinite(realistic)) {
        l = Math.max(0.1, Math.min(40, realistic));
        const rounded = Math.round(l * 100) / 100;
        if (Math.abs(this.trackScale - rounded) > 1e-3) this.trackScale = rounded;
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

  frameFocus() {
    const p = this.tool.focus();
    if (p) this.camera.frame(p, Math.min(this.camera.focus, 4));
    else if (this.scene) {
      const c = this.scene.grid.cells;
      this.camera.frame(
        [(c[0] + c[33]) / 2, (c[1] + c[34]) / 2, (c[2] + c[35]) / 2],
        4,
      );
    }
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
      localStorage.setItem(CAMERA_KEY, JSON.stringify(this.camera.fields()));
    }
    this.scene = api.scene();
    const backOn = api.sideViewEnabled?.(0) ?? false;
    if (backOn !== this.orthoBackOn) {
      this.orthoBackOn = backOn;
      if (backOn) api.sideViewScale?.(0, this.orthoBackScale);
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
  }

  #down = (e: PointerEvent) => {
    this.#syncModifiers(e);
    const [x, y] = this.#at(e);
    this.pointer = [x, y];
    if (e.button === 2) {
      e.preventDefault();
      this.#canvas!.setPointerCapture(e.pointerId);
      this.#nav = { kind: "look", x, y, moved: 0, button: 2 };
      return;
    }
    if (e.button === 1) {
      e.preventDefault();
      if (this.projector && this.tool.middleClick?.(x, y)) return;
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
      this.#press = { x, y, tool: true };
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
      const dx = x - nav.x,
        dy = y - nav.y;
      nav.x = x;
      nav.y = y;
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
    const [x, y] = this.#at(e);
    const nav = this.#nav;
    if (nav && e.button === nav.button) {
      this.#nav = null;
      this.#keys.clear();
      if (nav.kind === "look" && nav.moved < CLICK_SLOP && this.projector)
        this.tool.rightClick(x, y);
      return;
    }
    if (this.#toolDrag && e.button === 0) {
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
    if (this.#toolDrag) this.tool.cancel();
    this.#toolDrag = false;
    this.#press = null;
  };

  #leave = () => {
    if (!this.#toolDrag && !this.#nav) {
      this.pointer = null;
      this.tool.hover(-1, -1);
    }
  };

  #wheel = (e: WheelEvent) => {
    e.preventDefault();
    this.#syncModifiers(e);
    const [x, y] = this.#at(e);
    this.pointer = [x, y];
    if (this.projector && this.tool.wheel?.(e, x, y)) return;
    if (e.ctrlKey || e.metaKey) {
      const rawDelta =
        Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
      if (rawDelta) this.s.stepSnap(rawDelta < 0 ? 1 : -1, true);
      return;
    }
    const steps =
      Math.sign(e.deltaY) * Math.max(1, Math.round(Math.abs(e.deltaY) / 100));
    if (e.altKey) {
      this.camera.dolly(steps);
      return;
    }
    const s = this.s;
    const step = 1 / s.snap;
    s.seekBeat(Math.max(0, s.snapBeat(s.beat) - steps * step));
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
    this.#keys.delete(e.key.toLowerCase());
    this.tool.keyUp?.(e);
  };

  #blur = () => {
    this.shiftHeld = false;
    this.#cancel();
  };

  #key(e: KeyboardEvent): boolean {
    const target = e.target as HTMLElement | null;
    const field = !!target && /^(INPUT|SELECT|TEXTAREA)$/.test(target.tagName);
    if (field || !this.s.editor) return false;
    const key = e.key.toLowerCase();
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
