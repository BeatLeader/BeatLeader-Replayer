// A clip's file off the main thread, a WebP (../pkg-webp) or a GIF (../pkg-gif): the frames arrive as they are drawn,
// each answered once it is in.
import type { ClipFormat } from "./spec.ts";

export type ClipRequest =
  | {
      kind: "start";
      format: ClipFormat;
      width: number;
      height: number;
      fps: number;
    }
  | { kind: "frame"; rgba: ArrayBuffer; index: number }
  | { kind: "finish" };

export type ClipAnswer =
  | { kind: "frame"; size: number }
  | { kind: "done"; file: ArrayBuffer }
  | { kind: "error"; error: string };

interface Writer {
  frame(rgba: Uint8Array, delay: number): void;
  size(): number;
  finish(): Uint8Array;
  free(): void;
}

// the writer, and the delay after each frame in its format's units
interface Encoder {
  writer: Writer;
  delay(index: number, fps: number): number;
}

async function load(
  format: ClipFormat,
  width: number,
  height: number,
): Promise<Encoder> {
  if (format === "webp") {
    const webp = await import("../pkg-webp/bsr_webp_web.js");
    await webp.default();
    return { writer: new webp.WebpWriter(width, height), delay: webp.delay };
  }
  const gif = await import("../pkg-gif/bsr_gif_web.js");
  await gif.default();
  return { writer: new gif.GifWriter(width, height), delay: gif.delay };
}

const post = (message: ClipAnswer, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

// set by the first request: the ones after it wait for it in order
let encoder: Promise<Encoder> | null = null;
let fps = 0;
let failed = false;

self.onmessage = async (e: MessageEvent<ClipRequest>) => {
  if (failed) return;
  const request = e.data;
  try {
    if (request.kind === "start") {
      encoder = load(request.format, request.width, request.height);
      fps = request.fps;
      await encoder;
      return;
    }
    const { writer, delay } = await encoder!;
    if (request.kind === "frame") {
      writer.frame(new Uint8Array(request.rgba), delay(request.index, fps));
      post({ kind: "frame", size: writer.size() });
    } else {
      const file = writer.finish();
      writer.free();
      post({ kind: "done", file: file.buffer as ArrayBuffer }, [file.buffer]);
    }
  } catch (err) {
    if (failed) return;
    failed = true;
    post({ kind: "error", error: String((err as Error)?.message || err) });
  }
};
