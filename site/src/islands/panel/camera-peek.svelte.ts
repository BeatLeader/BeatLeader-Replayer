import type { RowModel } from "./model.ts";
import type { Rect } from "./panel-types.ts";

const NAVIGATION_KEYS = new Set([
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Home",
  "End",
  "PageUp",
  "PageDown",
]);
const KEY_PEEK_MS = 900;
const POINTER_PEEK_END_MS = 250;
// bsr_engine::side_views: a quarter of the canvas wide, this wide per high
const SIDE_VIEW_ASPECT = 1.333;
const SIDE_VIEWS = new Set(["top", "right", "back"]);

interface PeekTarget {
  row: RowModel;
  camera: string;
}

const capitalized = (text: string) => text[0].toUpperCase() + text.slice(1);

// The side view's place on the canvas, in its corner (the whole canvas while fullscreen); null for the first person
// and the free camera.
function viewRect(camera: string): Rect | null {
  const canvas = document.getElementById("view") as HTMLCanvasElement | null;
  if (!canvas || !SIDE_VIEWS.has(camera)) return null;
  const bounds = canvas.getBoundingClientRect();
  const fullscreen = document.getElementById(
    "orthographic" + capitalized(camera) + "Fullscreen",
  );
  if (fullscreen && fullscreen.classList.contains("inFullscreen"))
    return {
      left: bounds.left,
      top: bounds.top,
      width: bounds.width,
      height: bounds.height,
    };
  const pixelsPerCss = canvas.width / (bounds.width || 1);
  const width = Math.round(canvas.width / 4) / pixelsPerCss;
  const height =
    Math.round(Math.round(canvas.width / 4) / SIDE_VIEW_ASPECT) / pixelsPerCss;
  const right = camera === "back" || camera === "right";
  const bottom = camera === "back" || camera === "top";
  return {
    left: right ? bounds.right - width : bounds.left,
    top: bottom ? bounds.bottom - height : bounds.top,
    width,
    height,
  };
}

// While a camera setting is adjusted only its row stays and the side view's frame is outlined; hovering a side view's
// section outlines its view (no peek).
export class CameraPeek {
  peek = $state.raw<PeekTarget | null>(null);
  frame = $state.raw<Rect | null>(null);
  readonly #rowOf: (el: Element) => RowModel | undefined;
  readonly #setting: (key: string) => unknown;
  #endTimer = 0;

  constructor(
    rowOf: (el: Element) => RowModel | undefined,
    setting: (key: string) => unknown,
  ) {
    this.#rowOf = rowOf;
    this.#setting = setting;
  }

  #targetOf(target: EventTarget | null): PeekTarget | null {
    const el = (target as Element | null)?.closest?.(".row");
    const row = el ? this.#rowOf(el) : undefined;
    return row?.camera ? { row, camera: row.camera } : null;
  }

  pointerDown(event: PointerEvent) {
    const hit =
      (event.target as Element).closest("input[type=range]") &&
      this.#targetOf(event.target);
    if (hit) this.#start(hit);
  }

  keyDown(event: KeyboardEvent) {
    if (
      !NAVIGATION_KEYS.has(event.key) ||
      !(event.target as Element).matches("input[type=range]")
    )
      return;
    const hit = this.#targetOf(event.target);
    if (!hit) return;
    this.#start(hit);
    this.end(KEY_PEEK_MS);
  }

  hover(event: PointerEvent) {
    if (this.peek) return;
    const hit = this.#targetOf(event.target);
    if (hit) this.#showFrame(hit.camera);
    else this.frame = null;
  }

  leave() {
    if (!this.peek) this.frame = null;
  }

  end(delay = POINTER_PEEK_END_MS) {
    clearTimeout(this.#endTimer);
    this.#endTimer = window.setTimeout(() => {
      if (!this.peek) return;
      this.peek = null;
      this.frame = null;
    }, delay);
  }

  #start(hit: PeekTarget) {
    clearTimeout(this.#endTimer);
    this.peek = hit;
    this.#showFrame(hit.camera);
  }

  #showFrame(camera: string) {
    const key = SIDE_VIEWS.has(camera)
      ? "orthographic" + capitalized(camera) + "Enabled"
      : null;
    this.frame = key && this.#setting(key) ? viewRect(camera) : null;
  }
}
