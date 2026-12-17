// The page as a render's frame (./job-frame.ts): it opens the job's replay without playing it, renders it once it is
// ready and tells the page that made the frame how it goes. The user's settings are read as they are now, never saved.
import { openFiles } from "../page/navigation.ts";
import { bsr, page, settings } from "../page/state.ts";
import {
  FRAME_TAG,
  type FrameJob,
  type FromFrame,
  type ToFrame,
} from "./job-frame.ts";

const READY_POLL_MS = 100;
const LOAD_LIMIT_MS = 180000;
const ALIVE_MS = 1000;
// as the app's render process (crates/bsr-app render::page_layer)
const LAYER = { loopReplays: false, autoplayRandomScore: false };

function post(message: FromFrame) {
  parent.postMessage({ [FRAME_TAG]: message }, location.origin);
}

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

async function loaded(signal: AbortSignal) {
  const started = performance.now();
  for (;;) {
    const load = page.load;
    if (load && load.ready && load.session) return;
    if (signal.aborted) throw signal.reason;
    if (bsr.error) throw new Error(String(bsr.error));
    if (performance.now() - started > LOAD_LIMIT_MS)
      throw new Error("The replay took too long to load.");
    await new Promise((resolve) => setTimeout(resolve, READY_POLL_MS));
  }
}

async function run(job: FrameJob, signal: AbortSignal, open: () => void) {
  const alive = setInterval(() => post({ kind: "alive" }), ALIVE_MS);
  try {
    if (job.files) openFiles(job.files);
    else open();
    await loaded(signal);
    const { renderVideo } = await import("./render.ts");
    const result = await renderVideo({
      height: job.height,
      fps: job.fps,
      codec: job.codec,
      bitrate: job.bitrate,
      to: job.to,
      name: job.name,
      signal,
      onProgress: (progress) => post({ kind: "progress", progress }),
    });
    post({ kind: "done", result });
  } catch (e) {
    post(
      signal.aborted
        ? { kind: "stopped" }
        : { kind: "failed", error: errorText(e) },
    );
  } finally {
    clearInterval(alive);
  }
}

// `open` opens the page query's replay (main.ts openFirst); a job of files brings them.
export function serveFrame(open: () => void) {
  settings.setPage(LAYER);
  page.embeddedTransport.playing = false;
  const abort = new AbortController();
  let running = false;
  addEventListener("message", (event) => {
    if (event.source !== parent || event.origin !== location.origin) return;
    const message = (event.data as Record<string, ToFrame> | null)?.[FRAME_TAG];
    if (!message) return;
    if (message.kind === "job" && !running) {
      running = true;
      void run(message.job, abort.signal, open);
    } else if (message.kind === "stop") {
      abort.abort();
      if (!running) post({ kind: "stopped" });
    }
  });
  post({ kind: "ready" });
}
