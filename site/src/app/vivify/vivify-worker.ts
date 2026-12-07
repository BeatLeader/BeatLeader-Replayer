// Converts a map's Vivify bundles into a pack off the main thread; the Android bundle only when a pass's Windows program failed.
import init, { Converter } from "../pkg-vivify/bsr_vivify_web.js";

export type VivifyRequest =
  | { id: number; windows: ArrayBuffer; request: string; android?: undefined }
  | {
      id: number;
      android: ArrayBuffer | null;
      windows?: undefined;
      request?: undefined;
    };

export type VivifyAnswer =
  | { id: number; androidWanted: number }
  | {
      id: number;
      pack: ArrayBuffer;
      hasText: boolean;
      initMs: number;
      convertMs: number;
      finishMs: number;
    }
  | { id: number; error: string };

const post = (message: VivifyAnswer, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

const started = performance.now();
const ready = init();
let initMs: number | null = null;
let pending: { converter: Converter; convertMs: number } | null = null;

const finish = (id: number, android: ArrayBuffer | null | undefined) => {
  const time = performance.now();
  const pack = pending!.converter.finish(
    android ? new Uint8Array(android) : undefined,
  );
  const finishMs = performance.now() - time;
  const convertMs = pending!.convertMs + finishMs;
  const hasText = pending!.converter.hasText;
  pending = null;
  post(
    {
      id,
      pack: pack.buffer as ArrayBuffer,
      hasText,
      initMs: initMs!,
      convertMs,
      finishMs,
    },
    [pack.buffer],
  );
};

self.onmessage = async (event: MessageEvent<VivifyRequest>) => {
  const { id, windows, android, request } = event.data;
  try {
    await ready;
    if (initMs === null) initMs = performance.now() - started;
    if (windows) {
      const time = performance.now();
      const converter = new Converter(new Uint8Array(windows), request!);
      pending = { converter, convertMs: performance.now() - time };
      const wanted = converter.androidWanted();
      if (wanted > 0) post({ id, androidWanted: wanted });
      else finish(id, null);
    } else if (pending) {
      finish(id, android);
    }
  } catch (err) {
    pending = null;
    post({ id, error: String((err as Error)?.message || err) });
  }
};
