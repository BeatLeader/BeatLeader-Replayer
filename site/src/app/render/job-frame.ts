// A job's render in a frame of its own: the page opened again unseen (?renderFrame, ./in-frame.ts) with the job's
// replay, as the app's render process does, so the page keeps showing whatever opens meanwhile. The frame goes once
// the render ends.
import type { VideoDestination } from "./output.ts";
import type { RenderProgress, RenderResult } from "./render.ts";
import type { VideoCodec } from "./spec.ts";

export const FRAME_TAG = "bsrRenderFrame";
// the frame's heartbeat comes every second (a minute apart in a long-hidden tab)
const SILENCE_MS = 150000;
const CHECK_MS = 1000;
// a stopped render aborts its file first
const STOP_MS = 3000;

export interface FrameJob {
  // the replay's page query (src/app/page/navigation.ts reopenQuery), else its files
  query: string | null;
  files: File[] | null;
  height: number;
  fps: number;
  codec: VideoCodec;
  // bits per second
  bitrate: number;
  to: VideoDestination;
  name: string;
}

export type FrameResult = RenderResult;

export type ToFrame = { kind: "job"; job: FrameJob } | { kind: "stop" };

export type FromFrame =
  | { kind: "ready" }
  | { kind: "alive" }
  | { kind: "progress"; progress: RenderProgress }
  | { kind: "done"; result: FrameResult }
  | { kind: "failed"; error: string }
  | { kind: "stopped" };

function cancelled(): DOMException {
  return new DOMException("The render was cancelled.", "AbortError");
}

// the frame's own page error, as its startup left it
function frameError(frame: HTMLIFrameElement): string | null {
  try {
    const bsr = (frame.contentWindow as { __bsr?: { error?: unknown } } | null)
      ?.__bsr;
    return bsr && bsr.error ? String(bsr.error) : null;
  } catch {
    return null;
  }
}

export function renderInFrame(
  job: FrameJob,
  signal: AbortSignal,
  onProgress: (progress: RenderProgress) => void,
): Promise<FrameResult> {
  if (signal.aborted) return Promise.reject(cancelled());
  return new Promise((resolve, reject) => {
    const frame = document.createElement("iframe");
    frame.className = "renderFrame";
    frame.setAttribute("aria-hidden", "true");
    frame.setAttribute("inert", "");
    frame.tabIndex = -1;
    frame.src = `${location.pathname}?${job.query ? job.query + "&" : ""}renderFrame`;
    let heard = performance.now();
    let ready = false;
    let settled = false;
    const send = (message: ToFrame) =>
      frame.contentWindow?.postMessage(
        { [FRAME_TAG]: message },
        location.origin,
      );
    const end = (error: unknown, result?: FrameResult) => {
      if (settled) return;
      settled = true;
      clearInterval(watch);
      removeEventListener("message", onMessage);
      signal.removeEventListener("abort", onAbort);
      frame.remove();
      if (error) reject(error);
      else resolve(result!);
    };
    const onMessage = (event: MessageEvent) => {
      if (
        event.source !== frame.contentWindow ||
        event.origin !== location.origin
      )
        return;
      const message = (event.data as Record<string, FromFrame> | null)?.[
        FRAME_TAG
      ];
      if (!message) return;
      heard = performance.now();
      if (message.kind === "ready") {
        ready = true;
        send({ kind: "job", job });
      } else if (message.kind === "progress") onProgress(message.progress);
      else if (message.kind === "done") end(null, message.result);
      else if (message.kind === "failed") end(new Error(message.error));
      else if (message.kind === "stopped") end(cancelled());
    };
    const onAbort = () => {
      send({ kind: "stop" });
      setTimeout(() => end(cancelled()), STOP_MS);
    };
    const watch = setInterval(() => {
      const error = ready ? null : frameError(frame);
      if (error) end(new Error(error));
      else if (performance.now() - heard > SILENCE_MS)
        end(new Error("The render stopped responding."));
    }, CHECK_MS);
    addEventListener("message", onMessage);
    signal.addEventListener("abort", onAbort, { once: true });
    document.body.appendChild(frame);
  });
}
