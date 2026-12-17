// A clip: part of the replay as a looping WebP or GIF. The frames are drawn on a clock of their own (./frames.ts) at
// twice the clip's scale, the chosen rectangle cut out and scaled down by a 2D canvas, then encoded in
// ./clip-worker.ts while the next frames draw.
import { canvas } from "../page/canvas.ts";
import { seek } from "../page/loads.ts";
import { bsr, page } from "../page/state.ts";
import { HeldPage, renderable, viewAspect } from "./frames.ts";
import { ClipEncoder } from "./clip-encoder.ts";
import {
  CLIP_FILES,
  clipSize,
  type ClipFormat,
  type ClipRect,
} from "./spec.ts";
import { nextTask } from "./tasks.ts";

// the frames are drawn this many times the clip's scale, then scaled down
const SUPERSAMPLE = 2;
const MAX_VIEW_PX = 4096;
// frames on their way to the worker
const IN_FLIGHT = 4;

export interface ClipSpec {
  // song times
  from: number;
  until: number;
  rect: ClipRect;
  format: ClipFormat;
  // the clip's longer side
  size: number;
  fps: number;
  signal?: AbortSignal;
  // the frames in the file so far, of `total`
  onProgress?: (done: number, total: number) => void;
}

export interface ClipResult {
  file: Blob;
  width: number;
  height: number;
  frames: number;
  ms: number;
}

export async function renderClip(spec: ClipSpec): Promise<ClipResult> {
  const load = renderable();
  if (!load) throw new Error("No replay to clip.");
  const { rect, fps } = spec;
  const aspect = viewAspect();
  const [width, height] = clipSize(rect, aspect, spec.size);
  const limit = Math.min(MAX_VIEW_PX, page.player.max_texture_size());
  const wide = (width * SUPERSAMPLE) / (rect.x1 - rect.x0);
  const k = Math.min(1, limit / wide, limit / (wide / aspect));
  const viewWidth = Math.max(1, Math.round(wide * k));
  const viewHeight = Math.max(1, Math.round((wide / aspect) * k));
  const speed = page.song.speed || 1;
  const total = Math.max(
    1,
    Math.ceil(((spec.until - spec.from) / speed) * fps - 1e-6),
  );

  const scaled =
    typeof OffscreenCanvas === "function"
      ? new OffscreenCanvas(width, height)
      : Object.assign(document.createElement("canvas"), { width, height });
  const context = scaled.getContext("2d", {
    alpha: false,
    willReadFrequently: true,
  }) as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null;
  if (!context) throw new Error("This browser has no 2D canvas.");
  context.imageSmoothingEnabled = true;
  context.imageSmoothingQuality = "high";

  const held = new HeldPage(load, { showFps: false });
  const started = performance.now();
  let clip: ClipEncoder | null = null;
  try {
    const encoder = new ClipEncoder(spec.format, width, height, fps);
    clip = encoder;
    const report = () => spec.onProgress?.(encoder.encoded, total);
    seek(spec.from);
    await held.draw(viewWidth, viewHeight, spec.from);
    for (let frame = 0; frame < total; frame++) {
      if (encoder.failure) throw encoder.failure;
      if (spec.signal && spec.signal.aborted)
        throw new DOMException("The clip was cancelled.", "AbortError");
      if (page.load !== load) throw new Error("Another replay was opened.");
      const video = frame / fps;
      await held.frame(spec.from + video * speed, video, frame ? 1 / fps : 0);
      const [w, h] = [canvas.width, canvas.height];
      context.drawImage(
        canvas,
        rect.x0 * w,
        rect.y0 * h,
        (rect.x1 - rect.x0) * w,
        (rect.y1 - rect.y0) * h,
        0,
        0,
        width,
        height,
      );
      encoder.frame(
        context.getImageData(0, 0, width, height).data.buffer,
        frame,
      );
      const sent = frame + 1;
      if (sent - encoder.encoded > IN_FLIGHT)
        await encoder.inFlight(sent, IN_FLIGHT);
      else await nextTask();
      report();
    }
    const bytes = await encoder.finish();
    report();
    const result: ClipResult = {
      file: new Blob([bytes], { type: CLIP_FILES[spec.format].type }),
      width,
      height,
      frames: total,
      ms: Math.round(performance.now() - started),
    };
    bsr.clipResult = result;
    return result;
  } finally {
    clip?.terminate();
    held.restore();
  }
}
