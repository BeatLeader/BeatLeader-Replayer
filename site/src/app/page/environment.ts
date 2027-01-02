// The environment pack the scene plays in, streamed into the player; the video screen's map cover.
import { coverBytes } from "../load/map-files.ts";
import { yieldTask } from "../load/yield-task.ts";
import { takePack } from "../load/pack.ts";
import { noFrames } from "./no-frames.ts";
import { bsr, page, type Load } from "./state.ts";

const ENV_PUSH_SLICE_MS = 8;

// Without animation frames (a hidden tab, the render's frame) the next task, so a replay opened there still loads.
export function nextFrame(): Promise<void> {
  return new Promise((resolve) => {
    if (noFrames()) return setTimeout(resolve, 0);
    const done = new AbortController();
    const go = () => (done.abort(), resolve());
    requestAnimationFrame(go);
    document.addEventListener("visibilitychange", go, { signal: done.signal });
  });
}

export function mapScene(): string | null {
  const load = page.load;
  return (load && (load.cinemaScene || load.scene)) || null;
}

export async function loadEnvironment(env: string): Promise<void> {
  if (page.loadedEnv === env) return;
  if (page.envLoading && page.envLoading.env === env)
    return page.envLoading.promise;
  const player = page.player;
  const previous = page.envLoading
    ? page.envLoading.promise.catch(() => {})
    : null;
  const loading: NonNullable<typeof page.envLoading> = {
    env,
    promise: Promise.resolve(),
    stream: null,
  };
  const promise = (async () => {
    if (previous) await previous;
    if (page.loadedEnv === env) return;
    const time = performance.now();
    // the first step_env starts every pipeline's compile while the texture levels keep arriving
    const stream = takePack(env);
    loading.stream = stream;
    player.env_stream_begin();
    let begun: number | null = null;
    let pushMs = 0;
    let slice = performance.now();
    for (let chunk; (chunk = await stream.next());) {
      const a = performance.now();
      const state = player.env_push(chunk);
      if (state >= 1 && begun === null) begun = performance.now();
      pushMs += performance.now() - a;
      if (state >= 1) player.step_env(3);
      if (performance.now() - slice > ENV_PUSH_SLICE_MS) {
        await yieldTask();
        slice = performance.now();
      }
    }
    player.env_stream_end();
    const fetched = performance.now();
    let stats;
    while (!(stats = player.step_env(3))) await nextFrame();
    bsr.envStats = stats;
    page.loadedEnv = env;
    bsr.env = env;
    if (page.switches) page.switches.environment(env, mapScene());
    bsr.envLoad = {
      at: Math.round(time),
      requestMs: Math.round(stream.startedAt - time),
      tablesMs: Math.round((begun as number) - time),
      fetchMs: Math.round(fetched - time),
      loadMs: Math.round(performance.now() - time),
      pushMs: Math.round(pushMs),
      bytes: stream.bytes,
    };
  })();
  loading.promise = promise;
  page.envLoading = loading;
  try {
    await promise;
  } finally {
    if (page.envLoading && page.envLoading.promise === promise)
      page.envLoading = null;
  }
}

// The video screen (pyro) shows the map's cover when the map has no event of the screen's type.
export async function videoCover(load: Load) {
  const player = page.player;
  const screen = player.video_screen();
  if (screen === 0) return;
  let image: { data: Uint8Array; width: number; height: number } | null = null;
  if (screen === 1) {
    const bytes = await coverBytes(load.loader);
    if (bytes && load === page.load)
      image = await decodeImage(bytes).catch(
        (e) => (console.warn("cover", e), null),
      );
  }
  if (load !== page.load) return;
  if (image) player.set_video_cover(image.data, image.width, image.height);
  else player.set_video_cover(new Uint8Array(0), 0, 0);
  bsr.videoCover = image ? { width: image.width, height: image.height } : null;
}

// RGBA8 as stored, as the game's MediaAsyncLoader reads it (no colour conversion, no premultiply).
async function decodeImage(
  bytes: Uint8Array,
): Promise<{ data: Uint8Array; width: number; height: number }> {
  const bitmap = await createImageBitmap(new Blob([bytes as BlobPart]), {
    colorSpaceConversion: "none",
    premultiplyAlpha: "none",
  });
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(bitmap, 0, 0);
  const data = new Uint8Array(
    ctx.getImageData(0, 0, bitmap.width, bitmap.height).data.buffer,
  );
  const out = { data, width: bitmap.width, height: bitmap.height };
  bitmap.close();
  return out;
}
