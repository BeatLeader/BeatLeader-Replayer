// The collapsed overlay's 16:9 mini view above the bar: its box (the root's --mini-*), kept per viewer with the mode.
import type { OverlayMode } from "../view.svelte.ts";

type StoredMode = Exclude<OverlayMode, "closed">;

// {rx, ry}: position as fractions of the free space; rw: width as a fraction of the page's (absent: the default)
const MINI_KEY = "bsrOverlayMini";
const MODE_KEY = "bsrOverlayMode";
const GUTTER = 16;
const ASPECT = 16 / 9;
const BAR_GAP = 8;
// the bar's height before it is laid out (ui.css --bar-h)
export const BAR_HEIGHT = 70;
export const RESIZE_DIRECTIONS = [
  "n",
  "s",
  "e",
  "w",
  "ne",
  "nw",
  "se",
  "sw",
] as const;
export type ResizeDirection = (typeof RESIZE_DIRECTIONS)[number];

export interface MiniBox {
  // the width as a fraction of the page's; 0: the default
  relativeWidth: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ResizeDrag {
  direction: ResizeDirection;
  pointerId: number;
  // the opposite edge or corner; an edge's other axis keeps the view's centre
  anchorX: number;
  anchorY: number;
}

function readStore(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStore(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // storage refused
  }
}

function isStoredMode(mode: string | null): mode is StoredMode {
  return mode === "collapsed" || mode === "expanded";
}

export function rememberedMode(): StoredMode | null {
  const mode = readStore(MODE_KEY);
  return isStoredMode(mode) ? mode : null;
}

export function rememberMode(mode: OverlayMode): void {
  if (isStoredMode(mode)) writeStore(MODE_KEY, mode);
}

// ?overlayMode= (?mode= is a map's characteristic), else the viewer's last
export function startMode(): StoredMode {
  const mode = new URLSearchParams(location.search).get("overlayMode");
  return isStoredMode(mode) ? mode : rememberedMode() || "expanded";
}

function readMini(): { rx?: number; ry?: number; rw?: number } | null {
  try {
    const saved = JSON.parse(readStore(MINI_KEY)!);
    return saved && typeof saved === "object" ? saved : null;
  } catch {
    return null;
  }
}

// [min, max] width in CSS px: at most the page's width and the height above the bar
function widthLimits(
  viewWidth: number,
  viewHeight: number,
  bar: number,
): [number, number] {
  const max = Math.max(
    1,
    Math.min(
      viewWidth - GUTTER,
      (viewHeight - bar - BAR_GAP - GUTTER / 2) * ASPECT,
    ),
  );
  return [Math.min(max, viewWidth < 640 ? 160 : 240), max];
}

function defaultWidth(viewWidth: number): number {
  return Math.max(
    Math.min(240, viewWidth - 2 * GUTTER),
    Math.min(480, viewWidth * (viewWidth < 640 ? 0.6 : 0.3)),
  );
}

// Clamps the box inside the page above the bar and writes it to the root's --mini-*.
export function fitMini(box: MiniBox, bar: number): void {
  const viewWidth = window.innerWidth;
  const viewHeight = window.innerHeight;
  const [min, max] = widthLimits(viewWidth, viewHeight, bar);
  box.w = Math.round(
    Math.max(
      min,
      Math.min(
        max,
        box.relativeWidth > 0
          ? box.relativeWidth * viewWidth
          : defaultWidth(viewWidth),
      ),
    ),
  );
  box.h = Math.round(box.w / ASPECT);
  const bottom = viewHeight - bar - BAR_GAP;
  box.x = Math.round(
    Math.max(GUTTER / 2, Math.min(viewWidth - box.w - GUTTER / 2, box.x)),
  );
  box.y = Math.round(Math.max(GUTTER / 2, Math.min(bottom - box.h, box.y)));
  const style = document.documentElement.style;
  style.setProperty("--mini-w", box.w + "px");
  style.setProperty("--mini-h", box.h + "px");
  style.setProperty("--mini-x", box.x + "px");
  style.setProperty("--mini-y", box.y + "px");
}

// The viewer's box, else bottom right above the bar.
export function loadMini(bar: number): MiniBox {
  const saved = readMini();
  const viewWidth = window.innerWidth;
  const viewHeight = window.innerHeight;
  const box: MiniBox = {
    relativeWidth:
      saved && saved.rw! > 0 && isFinite(saved.rw!) ? saved.rw! : 0,
    x: 0,
    y: 0,
    w: 0,
    h: 0,
  };
  fitMini(box, bar);
  if (saved && isFinite(saved.rx!) && isFinite(saved.ry!)) {
    box.x = saved.rx! * (viewWidth - box.w);
    box.y = saved.ry! * (viewHeight - box.h);
  } else {
    box.x = viewWidth - box.w - GUTTER;
    box.y = viewHeight - bar - box.h - GUTTER;
  }
  fitMini(box, bar);
  return box;
}

export function saveMini(box: MiniBox): void {
  const kept: { rx: number; ry: number; rw?: number } = {
    rx: box.x / Math.max(1, window.innerWidth - box.w),
    ry: box.y / Math.max(1, window.innerHeight - box.h),
  };
  if (box.relativeWidth > 0) kept.rw = box.relativeWidth;
  writeStore(MINI_KEY, JSON.stringify(kept));
}

export function resizeDrag(
  box: MiniBox,
  direction: ResizeDirection,
  pointerId: number,
): ResizeDrag {
  return {
    direction,
    pointerId,
    anchorX: direction.includes("w")
      ? box.x + box.w
      : direction.includes("e")
        ? box.x
        : box.x + box.w / 2,
    anchorY: direction.includes("n")
      ? box.y + box.h
      : direction.includes("s")
        ? box.y
        : box.y + box.h / 2,
  };
}

// 16:9 is kept: the camera frames the play area for a wide view (a tall view would cut the outer lanes off). A corner
// follows the larger of the pointer's two moves with the opposite corner still; an edge keeps the opposite edge, the
// other axis about the view's centre. The caller clamps the box after.
export function resizeTo(
  box: MiniBox,
  { direction, anchorX, anchorY }: ResizeDrag,
  pointerX: number,
  pointerY: number,
  bar: number,
): void {
  const viewWidth = window.innerWidth;
  const viewHeight = window.innerHeight;
  const bottom = viewHeight - bar - BAR_GAP;
  const edge = GUTTER / 2;
  const [minWidth, maxWidth] = widthLimits(viewWidth, viewHeight, bar);
  const east = direction.includes("e");
  const west = direction.includes("w");
  const south = direction.includes("s");
  const north = direction.includes("n");
  // the width the pointer asks for, and the room on the side the view grows to
  const fromX = east ? pointerX - anchorX : west ? anchorX - pointerX : null;
  const fromY = south
    ? (pointerY - anchorY) * ASPECT
    : north
      ? (anchorY - pointerY) * ASPECT
      : null;
  const wanted =
    fromX !== null && fromY !== null
      ? Math.max(fromX, fromY)
      : fromX !== null
        ? fromX
        : fromY!;
  const roomX = east
    ? viewWidth - edge - anchorX
    : west
      ? anchorX - edge
      : 2 * Math.min(anchorX - edge, viewWidth - edge - anchorX);
  const roomY =
    (south
      ? bottom - anchorY
      : north
        ? anchorY - edge
        : 2 * Math.min(anchorY - edge, bottom - anchorY)) * ASPECT;
  const width = Math.round(
    Math.max(minWidth, Math.min(maxWidth, roomX, roomY, wanted)),
  );
  const height = Math.round(width / ASPECT);
  box.x = east ? anchorX : west ? anchorX - width : anchorX - width / 2;
  box.y = south ? anchorY : north ? anchorY - height : anchorY - height / 2;
  box.relativeWidth = width / viewWidth;
}
