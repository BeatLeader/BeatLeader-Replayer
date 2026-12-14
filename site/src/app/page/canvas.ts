// The canvas's size and the GPU's limits on it, the platform's canvas choices.
import { bsr, page, settings, type Frame } from "./state.ts";

export const canvas = document.getElementById("view") as HTMLCanvasElement;

// A new size reallocates the frame's targets (~70 bytes per pixel): it applies once it held for CANVAS_SETTLE_MS.
const CANVAS_SETTLE_MS = 200;
const CANVAS_BUDGET_PX = 5120 * 2880;
let canvasBudget = CANVAS_BUDGET_PX;
let canvasPending: { w: number; h: number; since: number } | null = null;
export function fitCanvas(now = performance.now()): [number, number] {
  const player = page.player;
  const ratio =
    (settings.num("pixelRatio") || 1) * (window.devicePixelRatio || 1);
  let w = Math.max(1, Math.round(canvas.clientWidth * ratio));
  let h = Math.max(1, Math.round(canvas.clientHeight * ratio));
  const max = player ? player.max_texture_size() : 8192;
  const k = Math.min(1, max / w, max / h, Math.sqrt(canvasBudget / (w * h)));
  if (k < 1) {
    w = Math.max(1, Math.floor(w * k));
    h = Math.max(1, Math.floor(h * k));
  }
  if (canvas.width === w && canvas.height === h) {
    canvasPending = null;
    return [w, h];
  }
  if (player) {
    if (!canvasPending || canvasPending.w !== w || canvasPending.h !== h)
      canvasPending = { w, h, since: now };
    if (now - canvasPending.since < CANVAS_SETTLE_MS)
      return [canvas.width, canvas.height];
  }
  canvasPending = null;
  canvas.width = w;
  canvas.height = h;
  return [w, h];
}

// The budget's floor: 1920 x 1080, or one pixel per CSS pixel below that (a phone's)
const budgetFloor = () =>
  Math.min(
    1920 * 1080,
    Math.max(1, canvas.clientWidth) * Math.max(1, canvas.clientHeight),
  );

export function halveCanvasBudget() {
  const px = canvas.width * canvas.height;
  const floor = budgetFloor();
  if (px > floor) canvasBudget = Math.max(floor, Math.floor(px / 2));
}

// A GPU that can't keep up halves the canvas budget (4x MSAA at 4K exhausted an 8 GB laptop GPU; a Mali-G52 phone drew
// its 2 MP canvas at 10 fps).
const SLOW_FRAME_MS = 40;
const SLOW_FOR_MS = 3000;
// a smaller canvas takes a few seconds to bring the frames back
const SLOW_SETTLE_MS = 8000;
const slowFrames = { at: 0, since: 0, hold: 0 };
export function gpuBoundCheck(now: number, frames: Frame[]) {
  if (now - slowFrames.at < 1000 || now < slowFrames.hold) return;
  slowFrames.at = now;
  const px = canvas.width * canvas.height;
  const floor = budgetFloor();
  const dts: number[] = [];
  const own: number[] = [];
  for (let i = frames.length - 1, sum = 0; i >= 0 && sum < 1000; i--) {
    sum += frames[i].dt;
    dts.push(frames[i].dt);
    own.push(frames[i].cpu + frames[i].ui);
  }
  const median = (a: number[]) => a.sort((x, y) => x - y)[a.length >> 1];
  if (!(
    px > floor &&
    dts.length >= 5 &&
    median(dts) >= SLOW_FRAME_MS &&
    median(own) * 4 <= median(dts)
  )) {
    slowFrames.since = 0;
    return;
  }
  if (!slowFrames.since) slowFrames.since = now;
  if (now - slowFrames.since < SLOW_FOR_MS) return;
  slowFrames.since = 0;
  slowFrames.hold = now + SLOW_SETTLE_MS;
  canvasBudget = Math.max(floor, Math.floor(px / 2));
  ((bsr.gpuBound as object[] | undefined) || (bsr.gpuBound = [])).push({
    at: Math.round(now),
    canvas: [canvas.width, canvas.height],
    budget: canvasBudget,
  });
  console.warn(
    `[gpu] frames over ${SLOW_FRAME_MS} ms at ${canvas.width}x${canvas.height}: the canvas pixel budget is now ${canvasBudget}`,
  );
}

// Firefox on Windows leaks every presented frame of its preferred canvas format on NVIDIA (bug 2094407): 'safe' pumps rgba8unorm.
export function firefoxFastCanvas(): boolean {
  const userAgent = navigator.userAgent || "";
  if (!/Firefox\//.test(userAgent) || !/Windows/.test(userAgent)) return false;
  const mode = settings.get("firefoxCanvas");
  if (mode === "fast") return true;
  if (mode === "safe") return false;
  let renderer = "";
  try {
    const gl =
      document.createElement("canvas").getContext("webgl2") ||
      document.createElement("canvas").getContext("webgl");
    if (gl) {
      const info = gl.getExtension("WEBGL_debug_renderer_info");
      renderer = String(
        gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER) ||
          "",
      );
      const lose = gl.getExtension("WEBGL_lose_context");
      if (lose) lose.loseContext();
    }
  } catch {}
  const amd = /\b(AMD|ATI|Radeon)\b/i.test(renderer);
  console.log(
    `[canvas] Firefox on Windows, ${mode || "auto"}: ${amd ? "AMD: the fast canvas" : "the leak-free canvas"} (${renderer.slice(0, 80)})`,
  );
  return amd;
}

// WebKit's WebGPU (every iOS browser too). No \b before the engines' names: headless Chrome says "HeadlessChrome/".
export function webKit(): boolean {
  const userAgent = navigator.userAgent || "";
  return (
    /AppleWebKit\//.test(userAgent) &&
    !/(Chrome|Chromium|Edg|OPR|Firefox)\//.test(userAgent)
  );
}
