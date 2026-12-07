// The overlay mode (?overlay=1): the player in a BeatLeader page's iframe, whole or collapsed into a mini view.
import { flushSync, mount } from "svelte";
import type { Summary } from "../details/info-types.ts";
import type { Ui } from "../ui/ui.svelte.ts";
import type { OverlayMode } from "../view.svelte.ts";
import GlassPatches from "./GlassPatches.svelte";
import MiniChrome from "./MiniChrome.svelte";
import {
  BAR_HEIGHT,
  fitMini,
  loadMini,
  rememberMode,
  rememberedMode,
  resizeDrag,
  resizeTo,
  saveMini,
  startMode,
  type MiniBox,
  type ResizeDirection,
  type ResizeDrag,
} from "./mini-view.ts";
import {
  ALLOWED_ORIGIN,
  CAPABILITIES,
  PROTOCOL,
  VERSION,
  isHostMessage,
  type HostOpen,
  type PlayerMessage,
} from "./protocol.ts";
import { MOVING, Regions, glassPatches, type GlassPatch } from "./regions.ts";

const REPORT_MS = 100;
const TOUCHED_MS = 2500;

interface OverlayActions {
  open(message: HostOpen): void;
  close(): void;
  source(): { scoreId?: string; link?: string; playlistId?: string } | null;
  summary(): Summary;
  barHeight(): number;
}

function originOf(url: string): string | null {
  try {
    return new URL(url).origin;
  } catch {
    return null;
  }
}

const ENABLED =
  new URLSearchParams(location.search).get("overlay") === "1" &&
  window.parent !== window;
// Before the wasm and the GPU load, so a player starting collapsed never shows its whole-page stage first (ui.css hides
// the stage until .overlayReady).
if (ENABLED) {
  const root = document.documentElement;
  if (startMode() === "collapsed") {
    root.classList.add("collapsed");
    loadMini(BAR_HEIGHT);
  }
  root.classList.add("overlayReady");
}

export class Overlay {
  readonly enabled = ENABLED;
  mode: OverlayMode = "expanded";
  hostOrigin: string | null = null;
  // the mini view's resize grip: the corner facing the page's centre
  grip = $state("se");
  patches = $state<GlassPatch[]>([]);
  // the mini view's chrome shows while touched
  touched = $state(false);

  readonly #ui: Ui;
  readonly #actions: OverlayActions;
  readonly #regions = new Regions();
  #layoutKey = "";
  #scoreKey = "";
  // 'collapsed' while a fullscreen entered from the mini view lasts
  #fullscreenFrom: OverlayMode | null = null;
  #scheduled = false;
  #mini: MiniBox = { relativeWidth: 0, x: 0, y: 0, w: 0, h: 0 };
  #touchTimer: ReturnType<typeof setTimeout> | undefined;
  #drag: { x: number; y: number } | null = null;
  #resize: ResizeDrag | null = null;

  constructor(ui: Ui, actions: OverlayActions) {
    this.#ui = ui;
    this.#actions = actions;
    if (!this.enabled) return;
    ui.overlay = this;
    const root = document.documentElement;
    root.classList.add("overlay");
    mount(GlassPatches, { target: document.body, props: { overlay: this } });
    const stage = document.getElementById("stage")!;
    mount(MiniChrome, {
      target: stage,
      props: { overlay: this, icons: ui.icons },
    });
    flushSync();
    // the embedding page's origin when the browser tells it, else the first allowed host message's; after the page
    // reloaded itself (src/app/page/navigation.ts reloadInOverlay) ?overlayHost= has it
    const ancestor =
      location.ancestorOrigins && location.ancestorOrigins.length
        ? location.ancestorOrigins[0]
        : new URLSearchParams(location.search).get("overlayHost") ||
          originOf(document.referrer);
    this.hostOrigin =
      ancestor && ALLOWED_ORIGIN.test(ancestor) ? ancestor : null;
    this.#mini = loadMini(this.#actions.barHeight());
    window.addEventListener("message", (event) => this.#receive(event));
    window.addEventListener("resize", () => {
      this.#clampMini();
      this.#schedule();
    });
    ui.onPanels(() => this.#schedule());
    const timeline = document.getElementById("timeline")!;
    for (const type of ["mouseenter", "mouseleave", "pointerdown", "pointerup"])
      timeline.addEventListener(type, () => this.#schedule());
    // an element starting to enter or leave (also a notification's timed exit) is reported from its first frame
    document.addEventListener(
      "transitionrun",
      (event) =>
        (event.target as Element).closest?.(MOVING) && this.#schedule(),
      true,
    );
    stage.addEventListener(
      "dblclick",
      () => this.mode === "collapsed" && this.setMode("expanded", true),
    );
    stage.addEventListener(
      "touchstart",
      () => {
        this.touched = true;
        clearTimeout(this.#touchTimer);
        this.#touchTimer = setTimeout(() => (this.touched = false), TOUCHED_MS);
      },
      { passive: true },
    );
    this.#collapseAfterFullscreen();
    this.setMode(startMode());
    setInterval(() => this.#report(), REPORT_MS);
    this.#sendReady();
  }

  #send(message: PlayerMessage) {
    if (!this.enabled || !this.hostOrigin) return;
    window.parent.postMessage(
      { protocol: PROTOCOL, version: VERSION, ...message },
      this.hostOrigin,
    );
  }

  #sendReady() {
    this.#send({
      type: "ready",
      capabilities: CAPABILITIES,
      mode: this.mode === "closed" ? rememberedMode() || "expanded" : this.mode,
    });
  }

  #receive(event: MessageEvent) {
    if (event.source !== window.parent || !ALLOWED_ORIGIN.test(event.origin))
      return;
    const message: unknown = event.data;
    if (!isHostMessage(message)) return;
    // once fixed, another origin cannot take over
    if (!this.hostOrigin) this.hostOrigin = event.origin;
    else if (event.origin !== this.hostOrigin) return;
    switch (message.type) {
      case "ping":
        this.#sendReady();
        this.#layoutKey = "";
        this.#report();
        this.#scoreKey = "";
        this.reportScore();
        break;
      case "open":
        if (message.mode === "collapsed" || message.mode === "expanded") {
          this.#fullscreenFrom = null;
          this.setMode(message.mode);
        } else if (this.mode === "closed")
          this.setMode(rememberedMode() || "expanded");
        this.#actions.open(message);
        break;
      case "collapse":
        this.#fullscreenFrom = null;
        this.setMode("collapsed");
        break;
      case "expand":
        this.#fullscreenFrom = null;
        this.setMode("expanded");
        break;
      case "close":
        this.#actions.close();
        this.setMode("closed");
        this.#send({ type: "closed" });
        break;
      case "host":
        this.#setHostGlass(
          Array.isArray(message.capabilities) &&
            message.capabilities.includes("glass"),
        );
        break;
    }
  }

  // With a glass host the panels are as translucent as on the player's own page and lose their own backdrop-filter
  // (.hostGlassed): Chrome composites a same-site iframe with its parent, which would blur the host's page twice; a
  // cross-site iframe's blur sees nothing there.
  #setHostGlass(on: boolean) {
    if (on === this.#regions.hostGlass) return;
    this.#regions.hostGlass = on;
    document.documentElement.classList.toggle("hostGlass", on);
    if (!on)
      document
        .querySelectorAll(".hostGlassed")
        .forEach((el) => el.classList.remove("hostGlassed"));
    this.#layoutKey = "";
    this.#report();
  }

  // The bar's collapse button: the viewer's own choice.
  toggleCollapsed(): void {
    this.setMode(this.mode === "collapsed" ? "expanded" : "collapsed", true);
  }

  closeRequest(): void {
    this.#send({ type: "closeRequest" });
  }

  // `remember`: the viewer's own choice. Leaving the expanded view ends a fullscreen first (a clipped iframe in
  // fullscreen would show the bar and the mini view on black).
  setMode(mode: OverlayMode, remember = false): void {
    if (!this.enabled) return;
    if (remember) rememberMode(mode);
    if (mode !== "expanded" && this.#ui.inFullscreen()) {
      this.#fullscreenFrom = null;
      this.#ui.exitFullscreen();
    }
    this.mode = mode;
    this.#ui.overlayMode = mode;
    const root = document.documentElement;
    root.classList.toggle("collapsed", mode === "collapsed");
    root.classList.toggle("closedOverlay", mode === "closed");
    this.#ui.placeDetails(mode === "collapsed");
    this.#ui.keepShown = mode === "collapsed";
    this.#ui.updateShowControls();
    if (mode === "collapsed") this.#clampMini();
    flushSync();
    this.#layoutKey = "";
    this.#report();
    // the canvas resized: report again once laid out
    requestAnimationFrame(() => this.#report());
  }

  // Neither the expanding nor the collapsing back is kept as the viewer's mode, and a mode set meanwhile cancels the
  // way back.
  #collapseAfterFullscreen() {
    this.#ui.beforeFullscreen = () => {
      if (this.mode !== "collapsed") return null;
      this.#fullscreenFrom = "collapsed";
      this.setMode("expanded");
      return () => this.#fullscreenEnded();
    };
    this.#ui.onFullscreenChange((on) => !on && this.#fullscreenEnded());
  }

  #fullscreenEnded() {
    const from = this.#fullscreenFrom;
    this.#fullscreenFrom = null;
    if (from === "collapsed" && this.mode === "expanded")
      this.setMode("collapsed");
  }

  #clampMini() {
    const box = this.#mini;
    const bar = this.#actions.barHeight();
    fitMini(box, bar);
    const right = box.x + box.w / 2 < window.innerWidth / 2;
    const down = box.y + box.h / 2 < (window.innerHeight - bar) / 2;
    this.grip = (down ? "s" : "n") + (right ? "e" : "w");
  }

  expand(): void {
    this.setMode("expanded", true);
  }

  dragStart(event: PointerEvent): void {
    if (this.mode !== "collapsed" || event.button > 0) return;
    event.preventDefault();
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    this.#drag = {
      x: event.clientX - this.#mini.x,
      y: event.clientY - this.#mini.y,
    };
    document.documentElement.classList.add("dragging");
  }

  dragMove(event: PointerEvent): void {
    if (!this.#drag) return;
    this.#mini.x = event.clientX - this.#drag.x;
    this.#mini.y = event.clientY - this.#drag.y;
    this.#clampMini();
    this.#report();
  }

  dragEnd(event: PointerEvent): void {
    if (!this.#drag) return;
    this.#drag = null;
    try {
      (event.currentTarget as Element).releasePointerCapture(event.pointerId);
    } catch {
      // not captured
    }
    document.documentElement.classList.remove("dragging");
    saveMini(this.#mini);
    this.#report();
  }

  resizeStart(event: PointerEvent, direction: ResizeDirection): void {
    if (this.mode !== "collapsed" || event.button > 0) return;
    event.preventDefault();
    event.stopPropagation();
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    this.#resize = resizeDrag(this.#mini, direction, event.pointerId);
    document.documentElement.classList.add("resizing");
  }

  resizeMove(event: PointerEvent): void {
    if (!this.#resize || event.pointerId !== this.#resize.pointerId) return;
    resizeTo(
      this.#mini,
      this.#resize,
      event.clientX,
      event.clientY,
      this.#actions.barHeight(),
    );
    this.#clampMini();
    this.#report();
  }

  resizeEnd(event: PointerEvent): void {
    if (!this.#resize || event.pointerId !== this.#resize.pointerId) return;
    this.#resize = null;
    document.documentElement.classList.remove("resizing");
    saveMini(this.#mini);
    this.#report();
  }

  #schedule() {
    if (!this.enabled || this.#scheduled) return;
    this.#scheduled = true;
    requestAnimationFrame(() => {
      this.#scheduled = false;
      this.#report();
    });
  }

  // While a region's element enters or leaves, the layout is sent every frame.
  #report() {
    if (!this.enabled) return;
    const regions = this.#regions.read(this.mode, () => this.#ui.shownPanels());
    const viewport = { w: window.innerWidth, h: window.innerHeight };
    if (this.#regions.moving) this.#schedule();
    const key = JSON.stringify([this.mode, regions, viewport]);
    if (key === this.#layoutKey) return;
    this.#layoutKey = key;
    this.patches =
      this.#regions.hostGlass && this.mode === "collapsed"
        ? glassPatches(regions)
        : [];
    this.#send({ type: "layout", mode: this.mode, regions, viewport });
  }

  reportScore(): void {
    if (!this.enabled) return;
    const source = this.#actions.source();
    const message: PlayerMessage = {
      type: "score",
      source: source
        ? {
            scoreId: source.scoreId || null,
            link: source.link || null,
            playlistId: source.playlistId || null,
          }
        : null,
      info: this.#actions.summary(),
    };
    const key = JSON.stringify(message);
    if (key === this.#scoreKey) return;
    this.#scoreKey = key;
    this.#send(message);
  }

  // true: the host routes it
  navigate(url: string): boolean {
    if (!this.enabled || !this.hostOrigin) return false;
    this.#send({ type: "navigate", url });
    return true;
  }
}
