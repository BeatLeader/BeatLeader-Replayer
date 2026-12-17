// Frames drawn on a clock of their own, for a video (./render.ts) or a clip (./clip.ts): the page's own loop stands by
// meanwhile, the song paused.
import { canvas } from "../page/canvas.ts";
import { seek } from "../page/loads.ts";
import {
  currentTime,
  duration,
  page,
  settings,
  type Load,
} from "../page/state.ts";

// an environment loading or a Vivify pipeline compiling holds the frame
const HOLD_MS = 10;
const HOLD_LIMIT_MS = 60000;

async function drawFrame(
  time: number,
  now: number,
  dt: number,
  playing = true,
) {
  const { player, cameras, hitScores, huds } = page;
  player.set_frame_clock(now);
  cameras.update(dt);
  await page.cinema.renderFrame(time, now, page.song.speed, playing);
  const scene = settings.get("interpolateFrames")
    ? time
    : player.frame_time(time);
  hitScores.frame(scene, settings.get("lightshowMode") !== "full-lightshow");
  const held = performance.now();
  while (player.frame(scene) === false) {
    if (performance.now() - held > HOLD_LIMIT_MS)
      throw new Error("The player held its frame for a minute.");
    await new Promise((resolve) => setTimeout(resolve, HOLD_MS));
  }
  huds.update({
    session: true,
    preview: false,
    paused: false,
    finished: false,
    gesture: false,
    loadingText: "",
    fps: 0,
    replayFps: 0,
    now,
  });
  page.gameView.update(time, now);
}

// The replay a render can draw; null when there is none.
export function renderable(): Load | null {
  const load = page.load;
  return load && load.session && !load.preview && !load.live ? load : null;
}

export function replayEnd(load: Load | null): number {
  const failTime = load?.replayInfo?.failTime;
  return Math.min(duration(), failTime && failTime > 0 ? failTime : Infinity);
}

export function viewAspect(): number {
  return canvas.clientWidth / Math.max(1, canvas.clientHeight);
}

// from before a render's sound is mixed
let holder: HeldPage | null = null;

// The page held for a render: the song paused and `layer` over the settings until restore(), which puts the time, the
// playback and the canvas back.
export class HeldPage {
  readonly load: Load;
  readonly #position: number;
  readonly #playing: boolean;
  readonly #layer: Record<string, unknown>;
  readonly #fit: string;
  // the page's clock at the render's start: the HUD's fades and fills run on it
  #start = 0;

  constructor(load: Load, layer: Record<string, unknown>) {
    if (holder) throw new Error("A render is running.");
    this.load = load;
    this.#position = currentTime();
    this.#playing = page.song.playing;
    this.#layer = settings.page;
    this.#fit = canvas.style.objectFit;
    if (this.#playing) page.song.pause();
    settings.setPage(layer);
    holder = this;
  }

  // From here the frames are the render's, `width` x `height`, from `time`: one drawn there first, as the HUD shows
  // what the frame before it left (the page's last frame: paused).
  async draw(width: number, height: number, time: number) {
    page.rendering = true;
    canvas.style.objectFit = "contain";
    page.player.resize(width, height);
    page.cameras.snap();
    this.#start = performance.now();
    await page.cinema.beginRender(this.load, this.#start);
    await drawFrame(time, this.#start, 0, false);
  }

  // The song at `time`, `video` seconds into the render.
  frame(time: number, video: number, dt: number): Promise<void> {
    return drawFrame(time, this.#start + video * 1000, dt);
  }

  restore() {
    try {
      page.player.set_frame_clock(undefined);
      page.rendering = false;
      page.cinema.endRender();
      canvas.style.objectFit = this.#fit;
      settings.replacePage(this.#layer);
      seek(this.#position);
      if (this.#playing && page.load === this.load) page.song.resume();
      page.hitSounds.resync();
    } finally {
      holder = null;
    }
  }
}
