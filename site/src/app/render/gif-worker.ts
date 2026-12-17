// A clip's GIF (./pkg-gif), off the main thread: the frames arrive as they are drawn, each answered once it is in.
import init, { delay, GifWriter } from "../pkg-gif/bsr_gif_web.js";

export type GifRequest =
  | { kind: "start"; width: number; height: number; fps: number }
  | { kind: "frame"; rgba: ArrayBuffer; index: number }
  | { kind: "finish" };

export type GifAnswer =
  | { kind: "frame"; size: number }
  | { kind: "done"; gif: ArrayBuffer }
  | { kind: "error"; error: string };

const post = (message: GifAnswer, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

const ready = init();
let writer: GifWriter | null = null;
let fps = 0;
let failed = false;

self.onmessage = async (e: MessageEvent<GifRequest>) => {
  if (failed) return;
  try {
    await ready;
    const request = e.data;
    if (request.kind === "start") {
      writer = new GifWriter(request.width, request.height);
      fps = request.fps;
    } else if (request.kind === "frame") {
      writer!.frame(new Uint8Array(request.rgba), delay(request.index, fps));
      post({ kind: "frame", size: writer!.size() });
    } else {
      const done = writer!;
      writer = null;
      const gif = done.finish();
      done.free();
      post({ kind: "done", gif: gif.buffer as ArrayBuffer }, [gif.buffer]);
    }
  } catch (err) {
    failed = true;
    post({ kind: "error", error: String((err as Error)?.message || err) });
  }
};
