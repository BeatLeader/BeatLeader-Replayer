// Cinema / BeatSaberTheater videos (github.com/BeatSaberTheater/BeatSaberTheater, GPL-3.0): a video synced to the song on a screen.
import type { CinemaScreen } from "./cinema-types.ts";
import type {
  CinemaView,
  CinemaLayer,
  CinemaPlayer,
  CinemaSettings,
  CinemaHooks,
  Diagnostics,
  State,
  CinemaLoad,
  Capability,
  RenderState,
  Source,
} from "./cinema-types.ts";
import { FrameBlit } from "./frame-blit.ts";
import {
  CONFIG_NAMES,
  findConfig,
  thumbnailImage,
  coverCrop,
  proxyReason,
} from "./cinema-files.ts";
import { VideoSource } from "./video-source.ts";
import { asIs, readMapFile, type Reactive } from "../library/custom-levels.ts";
import {
  CinemaStill,
  CinemaSync,
  cinema_color_correction,
  cinema_config,
  cinema_scene,
  cinema_screen,
  cinema_sources,
  cinema_user_offset,
} from "../pkg/bsr_web.js";

const SETTING_KEYS = [
  "cinemaVideos",
  "cinemaQuality",
  "cinemaOverrideEnvironment",
  "cinemaEnvironmentOverrides",
  "cinemaCurvedScreen",
  "cinemaTransparency",
  "cinemaCornerRoundness",
  "cinemaOffsets",
];
const RETRY_MS = 1500;
// a render waits this long for its load's Cinema to open
const OPEN_WAIT_MS = 15000;
const retried = new Set<string>();

const num = (value: unknown, fallback: number) =>
  typeof value === "number" && isFinite(value) ? value : fallback;

const offsetText = (ms: number) => `${ms > 0 ? "+" : ""}${Math.round(ms)} ms`;

export class Cinema {
  readonly view: CinemaView;
  readonly layer: CinemaLayer;
  readonly #player: CinemaPlayer;
  readonly #settings: CinemaSettings;
  readonly #hooks: CinemaHooks;
  readonly #params = new URLSearchParams(location.search);
  readonly #diag: Diagnostics;
  #state: State | null = null;
  #load: CinemaLoad | null = null;
  #opening: Promise<unknown> | null = null;
  #render: RenderState | null = null;
  #blit: FrameBlit | null = null;
  #cinemaMap = false;
  #idleTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    player: CinemaPlayer,
    settings: CinemaSettings,
    { hooks, reactive = asIs }: { hooks: CinemaHooks; reactive?: Reactive },
  ) {
    this.#player = player;
    this.#settings = settings;
    this.#hooks = hooks;
    this.view = reactive({ offsetMs: 0, offsetNote: "" });
    this.layer = reactive({ holder: null, notice: null });
    const bsr = ((
      window as unknown as { __bsr?: Record<string, unknown> }
    ).__bsr ??= {});
    this.#diag = bsr.cinema = { state: "off", samples: [] };
    settings.onChange((_, key) => {
      if (key !== null && !SETTING_KEYS.includes(key)) return;
      this.#showOffset();
      if (!this.#load) return;
      if (
        key === null ||
        key === "cinemaVideos" ||
        key === "cinemaQuality" ||
        key === "cinemaOverrideEnvironment" ||
        key === "cinemaEnvironmentOverrides"
      ) {
        if (key !== "cinemaVideos" && key !== null)
          this.#close("environment setting");
        if (settings.get("cinemaVideos")) this.open(this.#load);
        else this.#close("setting off");
      } else if (
        this.#state &&
        this.#state.phase === "playing" &&
        this.#state.config
      ) {
        this.#placeScreen(this.#state);
      }
    });
    this.#status("Off.");
  }

  get video(): HTMLVideoElement | null {
    return this.#state?.source?.video ?? null;
  }

  reset() {
    this.#close("new load");
    this.#load = null;
    this.#setCinemaMap(false);
    this.#showOffset();
  }

  open(load: CinemaLoad): Promise<unknown> {
    this.#load = load;
    return (this.#opening = this.#open(load));
  }

  async #open(load: CinemaLoad) {
    const capability: Capability | null = JSON.parse(
      this.#player.map_cinema_capability() || "null",
    );
    this.#setCinemaMap(
      !!(capability && capability.any) ||
        CONFIG_NAMES.some((n) => this.#player.map_extra_file(n)),
    );
    this.#showOffset();
    if (!this.#settings.get("cinemaVideos")) return this.#status("Off.");
    if (this.#state) return;
    const abort = new AbortController();
    const state: State = (this.#state = {
      l: load,
      abort,
      phase: "config",
      copied: -1,
      still: null,
      stillAspect: null,
      stillShown: false,
    });
    this.#diag.state = "looking";
    this.#status("Looking for the video config…");
    try {
      const found = await findConfig(
        this.#player,
        load.loader,
        capability,
        abort.signal,
      );
      if (this.#state !== state) return;
      if (!found)
        return this.#idle(state, "no config", "No video config for this map.");
      const configText = cinema_config(found.bytes);
      if (!configText)
        return this.#idle(
          state,
          "unreadable config",
          "The video config cannot be read.",
        );
      this.#setCinemaMap(true);
      state.configText = configText;
      state.config = JSON.parse(configText);
      state.configFrom = `${found.from}: ${found.name}`;
      // DifficultySelected
      if (capability && capability.any && capability.played === false)
        return this.#idle(
          state,
          "the played difficulty does not suggest Cinema",
          "This difficulty has no video (another one of the map has).",
        );
      const source = await this.#sourceOf(state, load);
      if (this.#state !== state) return source && source.destroy();
      if (!source && !state.config!.forceEnvironmentModifications)
        return this.#idle(
          state,
          "no playable video",
          "The config names no video the viewer can play.",
        );
      state.source = source;
      this.#start(state);
      this.#status(
        source
          ? (source.kind === "youtube"
              ? `YouTube video ${source.id}`
              : "Video file") + ` (config: ${found.from}).`
          : "Environment changes only (no video).",
      );
    } catch (error) {
      console.warn("Cinema", error);
      if (this.#state === state)
        this.#idle(state, String(error), "The video could not be set up.");
    }
  }

  #idle(state: State, why: string, text: string) {
    state.phase = "idle";
    this.#diag.state = "idle: " + why;
    this.#status(text);
  }

  #status(text: string) {
    this.#hooks.status(text);
  }

  #setCinemaMap(on: boolean) {
    if (this.#cinemaMap === on) return;
    this.#cinemaMap = on;
    this.#hooks.cinemaMap(on);
  }

  #offsetKey(): string | null {
    const hash = this.#load?.replayInfo?.hash;
    return hash ? String(hash).toUpperCase() : null;
  }

  // ms, per map: the mod's Customize offset (+ starts the video earlier)
  #userOffset(): number {
    return cinema_user_offset(
      JSON.stringify(this.#settings.get("cinemaOffsets") ?? null),
      this.#offsetKey() ?? undefined,
    );
  }

  adjustOffset(delta: number) {
    this.#setUserOffset((stored) => (delta === 0 ? 0 : stored + delta));
  }

  setTotalOffset(ms: number) {
    const config = this.#configOffset() ?? 0;
    this.#setUserOffset(() => Math.round(ms) - config);
  }

  #setUserOffset(next: (stored: number) => number) {
    const key = this.#offsetKey();
    if (!key) return;
    const all: Record<string, unknown> = {
      ...((this.#settings.get("cinemaOffsets") as Record<string, unknown>) ||
        {}),
    };
    const offset = next(num(all[key], 0));
    if (offset === 0) delete all[key];
    else all[key] = offset;
    this.#settings.set("cinemaOffsets", all);
  }

  #configOffset(): number | null {
    return this.#state?.config ? num(this.#state.config.offset, 0) : null;
  }

  #showOffset() {
    const user = this.#userOffset();
    const config = this.#configOffset();
    this.view.offsetMs = Math.round((config ?? 0) + user);
    this.view.offsetNote =
      user === 0 ? "" : config === null ? "yours" : `map ${offsetText(config)}`;
  }

  async #sourceOf(state: State, load: CinemaLoad): Promise<VideoSource | null> {
    const test = this.#params.get("cinemaVideo");
    const sources: Source[] = JSON.parse(
      cinema_sources(
        state.configText!,
        !!load.loader.localFiles,
        JSON.stringify(this.#settings.get("cinemaQuality") ?? null),
        test ? new URL(test, location.href).href : undefined,
        this.#params.get("cinemaYt") ?? undefined,
        this.#params.get("cinemaProxy") ?? undefined,
      ),
    );
    for (const source of sources) {
      if (source.kind === "local") {
        for (const name of source.names) {
          const bytes = await readMapFile(load.loader.localFiles!, name).catch(
            () => null,
          );
          if (bytes)
            return new VideoSource(
              URL.createObjectURL(new Blob([bytes as BlobPart])),
              { revoke: true },
            );
        }
      } else if (source.kind === "youtube")
        return new VideoSource(source.url, { youtube: source.id });
      else return new VideoSource(source.url);
    }
    return null;
  }

  #start(state: State) {
    const config = state.config!;
    const configText = state.configText!;
    state.phase = "playing";
    const mapScene = state.l.scene || "";
    state.scene = cinema_scene(
      configText,
      mapScene,
      this.#settings.get("cinemaEnvironmentOverrides") !== false,
      this.#settings.get("cinemaOverrideEnvironment") !== false,
    );
    if (state.scene !== mapScene && this.#hooks.environment(state.scene)) {
      state.movedEnvironment = true;
      state.placeScene = state.scene;
    } else {
      state.placeScene = this.#hooks.loadedScene() || mapScene;
    }
    const mods: {
      defaults: boolean;
      environment: unknown[];
      screen?: CinemaScreen;
    } = {
      defaults: config.disableDefaultModifications !== true,
      environment: Array.isArray(config.environment) ? config.environment : [],
    };
    if (state.source) {
      // the screen as Chroma's environment enhancement finds it: its GameSceneLoaded placement, before Chroma's DelayedStart
      const placed: CinemaScreen = JSON.parse(
        cinema_screen(
          configText,
          state.placeScene,
          16 / 9,
          "null",
          true,
          true,
          0,
        ),
      );
      mods.screen = { position: placed.position, rotation: placed.rotation };
    }
    this.#player.set_cinema_env(JSON.stringify(mods));
    if (!state.source) {
      this.#diag.state = "environment only (forceEnvironmentModifications)";
      return;
    }
    state.cc = cinema_color_correction(configText);
    state.sync = new CinemaSync(
      configText,
      state.source.kind === "youtube",
      performance.now(),
    );
    this.#attach(state, state.source);
    if (state.source.kind === "youtube") this.#loadStill(state);
    this.#showOffset();
    this.#diag.state = "on";
    this.#diag.config = config;
    this.#diag.from = state.configFrom;
    this.#diag.scene = state.scene;
  }

  #attach(state: State, source: VideoSource) {
    this.layer.holder?.appendChild(source.video);
    state.copied = -1;
    try {
      this.#player.set_cinema_video_ready(false);
    } catch {}
    this.#diag.source =
      source.kind === "youtube"
        ? `youtube ${source.id}`
        : `file ${source.url.slice(0, 80)}`;
    this.#diag.frames = source.frames;
    this.#diag.src = source;
  }

  #placeScreen(state: State, aspect = state.sync?.aspect()) {
    if (!aspect) return;
    const settings = this.#settings;
    const screen = cinema_screen(
      state.configText!,
      state.placeScene!,
      aspect,
      state.cc ?? "null",
      settings.get("cinemaCurvedScreen") !== false,
      settings.get("cinemaTransparency") !== false,
      Math.min(100, Math.max(0, settings.num("cinemaCornerRoundness") || 0)) /
        100,
    );
    state.screen = JSON.parse(screen);
    this.#player.set_cinema_screen(screen);
  }

  #close(why: string) {
    const state = this.#state;
    this.#state = null;
    if (state) {
      state.abort.abort();
      clearTimeout(state.retryTimer);
      if (state.source) state.source.destroy();
      if (state.phase === "playing") {
        this.#player.set_cinema_screen("");
        this.#player.set_cinema_env("");
        if (state.movedEnvironment) this.#hooks.environment(null);
      }
      if (state.still && typeof state.still === "object")
        state.still.image.close?.();
      state.still = null;
    }
    this.#dropEngine();
    this.layer.notice = null;
    this.#diag.state = "off: " + why;
    this.#status("Off.");
    this.#showOffset();
  }

  #dropEngine() {
    try {
      this.#player.set_cinema_video_ready(false);
      this.#player.set_cinema_still(null, 0, 0);
      this.#player.set_cinema_still_shown(false);
    } catch {}
  }

  #loadStill(state: State) {
    state.still = "loading";
    const id = state.source!.id!;
    thumbnailImage(id).then((t) => {
      if (this.#state !== state) return t?.image.close?.();
      state.still = t || "none";
      if (!t) console.info("Cinema: no thumbnail for", id);
    });
  }

  #cropStill(state: State) {
    const still = state.still;
    const aspect = state.sync?.aspect();
    if (!still || typeof still !== "object" || !aspect || state.stillCropping)
      return;
    state.stillCropping = true;
    coverCrop(still.image, aspect).then(
      (bitmap) => {
        state.stillCropping = false;
        if (this.#state !== state || state.still !== still) return;
        const err = this.#player.set_cinema_still(
          bitmap,
          bitmap.width,
          bitmap.height,
        );
        if (bitmap !== still.image) bitmap.close();
        if (err === undefined) state.stillAspect = aspect;
        else if (err !== "not ready" && !still.warned) {
          still.warned = true;
          console.warn("Cinema: the thumbnail copy failed", err);
        }
      },
      () => (state.stillCropping = false),
    );
  }

  // The blit is submitted before the frame's own submit on the same GPUQueue, so the frame samples it.
  beforeFrame() {
    const state = this.#state;
    if (
      !state ||
      state.phase !== "playing" ||
      !state.source ||
      !state.wantFrames ||
      state.waiting ||
      state.dead
    )
      return;
    const source = state.source;
    const video = source.video;
    if (
      source.failed ||
      video.readyState < 2 ||
      !video.videoWidth ||
      source.presented === state.copied
    )
      return;
    if (this.#copyFrame(state, video, video.videoWidth, video.videoHeight))
      state.copied = source.presented;
  }

  #copyFrame(
    state: State,
    frame: HTMLVideoElement | VideoFrame,
    width: number,
    height: number,
  ): boolean {
    try {
      const texture = this.#player.cinema_video_texture(width, height);
      if (!texture) return false;
      const device = this.#player.cinema_gpu_device();
      if (!this.#blit || this.#blit.device !== device)
        this.#blit = new FrameBlit(device);
      this.#blit.draw(frame, texture);
      this.#player.set_cinema_video_ready(true);
      this.#diag.copies = (this.#diag.copies || 0) + 1;
      return true;
    } catch (error) {
      if (!state.copyWarned) {
        state.copyWarned = true;
        console.warn("Cinema: the video frame copy failed", error);
      }
      return false;
    }
  }

  // A media error carries no status: the proxy is asked why; a refusal ends the video, else it is tried again once per page load.
  async #sourceFailed(state: State, why: string) {
    const source = state.source!;
    state.waiting = true;
    this.#diag.failures = (this.#diag.failures || 0) + 1;
    source.destroy(true);
    state.copied = -1;
    try {
      this.#player.set_cinema_video_ready(false);
    } catch {}
    const reason =
      source.kind === "youtube" ? await proxyReason(source.url) : null;
    if (this.#state !== state) return;
    const key = source.id || source.url;
    const again = !reason && !retried.has(key);
    const name = source.id
      ? `YouTube video ${source.id}`
      : `video ${source.url.slice(0, 120)}`;
    console.warn(
      `Cinema: the ${name} did not load (${reason || why})${again ? "; trying once more" : ""}`,
    );
    if (again) {
      retried.add(key);
      this.#status(`The ${name} stopped (${why}): trying once more.`);
      state.retryTimer = setTimeout(() => {
        if (this.#state !== state) return;
        state.source = source.reopen();
        state.waiting = false;
        this.#attach(state, state.source);
        state.sync!.reopened();
      }, RETRY_MS);
      return;
    }
    if (source.revoke) URL.revokeObjectURL(source.url);
    state.dead = true;
    state.waiting = false;
    this.#diag.state = `video failed: ${reason || why}`;
    this.#player.set_cinema_screen("");
    this.#player.set_cinema_brightness(0);
    this.#player.set_cinema_still_shown(false);
    if (!state.config!.forceEnvironmentModifications) {
      this.#player.set_cinema_env("");
      if (state.movedEnvironment) this.#hooks.environment(null);
      state.movedEnvironment = false;
    }
    this.#status(`The ${name} cannot play: ${reason || why}.`);
    this.layer.notice = `Cinema video unavailable: ${reason || "the video could not be played"}`;
  }

  #stillKind(state: State): CinemaStill {
    const still = state.still;
    return still === null
      ? CinemaStill.Off
      : still === "loading"
        ? CinemaStill.Loading
        : still === "none"
          ? CinemaStill.Missing
          : CinemaStill.Image;
  }

  // A render's frames (../render/frames.ts): from here the video is stepped to each one's time by ./exact-video.ts,
  // its rules on the render's clock (`now`, ms), and the page's <video> rests.
  async beginRender(load: CinemaLoad, now: number) {
    const until = performance.now() + OPEN_WAIT_MS;
    while (this.#load !== load && performance.now() < until)
      await new Promise((resolve) => setTimeout(resolve, 50));
    await this.#opening;
    const state = this.#state;
    if (!state || state.phase !== "playing" || !state.source || state.dead)
      return;
    state.source.pause();
    const render: RenderState = (this.#render = {
      sync: new CinemaSync(
        state.configText!,
        state.source.kind === "youtube",
        now,
      ),
      video: null,
      framed: false,
      target: 0,
    });
    try {
      const { ExactVideo } = await import("./exact-video.ts");
      const video = await ExactVideo.open(state.source.url);
      if (this.#render === render) render.video = video;
      else video.close();
    } catch (error) {
      this.#renderFailed(state, error);
    }
  }

  // The video stays off for the rest of the render.
  #renderFailed(state: State, error: unknown) {
    console.warn("Cinema: the video cannot be rendered", error);
    if (this.#render) this.#render.video = null;
    this.#player.set_cinema_screen("");
    this.#player.set_cinema_brightness(0);
    this.#player.set_cinema_still_shown(false);
    state.stillShown = false;
  }

  // Before the render's frame at song `time`: the video's frame for it in the engine. The frame before the render's
  // first is drawn paused.
  async renderFrame(
    time: number,
    now: number,
    speed: number,
    playing: boolean,
  ) {
    const state = this.#state;
    const render = this.#render;
    const video = render?.video;
    if (!state || !render || !video || !state.source || state.dead) return;
    const source = state.source;
    const still = state.still;
    const rules = (): {
      placed: number | null;
      wantFrames: boolean;
      wantStill: boolean;
      stillShown: boolean;
      brightness: number;
      target: number;
    } =>
      JSON.parse(
        render.sync.frame(
          time,
          playing,
          speed,
          now,
          false,
          video.aspect,
          this.#stillKind(state),
          typeof still === "object" && still ? still.aspect : 0,
          state.stillAspect ?? undefined,
          this.#player.cinema_still_ready(),
          render.framed,
          render.sync.duration(video.duration || source.duration(), false),
          this.#userOffset(),
          true,
          true,
          false,
          false,
          true,
          true,
          render.target,
        ),
      );
    let out = rules();
    if (out.placed !== null) this.#placeScreen(state, out.placed);
    render.target = out.target;
    if (out.wantFrames) {
      try {
        const frame = await video.frameAt(out.target);
        if (
          frame &&
          this.#copyFrame(state, frame, frame.displayWidth, frame.displayHeight)
        )
          render.framed = true;
      } catch (error) {
        video.close();
        this.#renderFailed(state, error);
        return;
      }
    }
    // a screen showing at the start shows its frame at once, as when a paused playback starts
    if (!playing && render.framed && out.brightness === 0) out = rules();
    if (out.wantStill && !out.stillShown) this.#cropStill(state);
    if (out.stillShown !== state.stillShown) {
      state.stillShown = out.stillShown;
      this.#player.set_cinema_still_shown(out.stillShown);
    }
    this.#player.set_cinema_brightness(out.brightness);
  }

  endRender() {
    const render = this.#render;
    this.#render = null;
    if (!render) return;
    render.video?.close();
    const state = this.#state;
    if (!state || state.phase !== "playing" || state.dead) return;
    // the page's own frame and screen again
    state.copied = -1;
    this.#placeScreen(state);
    state.sync?.reopened();
  }

  frame(time: number, playing: boolean, speed: number) {
    const state = this.#state;
    if (!state || state.phase !== "playing" || !state.source) return;
    if (state.source.failed && !state.dead && !state.waiting)
      this.#sourceFailed(state, state.source.failed);
    if (state.dead) return;
    const source = state.source;
    const sync = state.sync!;
    const broken = !!state.waiting;
    const now = performance.now();
    // no frame for 500 ms (a hidden tab, the overlay closed by its host): the video pauses; the next sync resumes it
    clearTimeout(this.#idleTimer);
    this.#idleTimer = setTimeout(() => {
      if (this.#state === state && state.source) state.source.pause();
    }, 500);
    const still = state.still;
    const stillKind = this.#stillKind(state);
    const video = source.video;
    const duration = sync.duration(source.duration(), broken);
    const out: {
      placed: number | null;
      wantFrames: boolean;
      wantStill: boolean;
      stillShown: boolean;
      brightness: number;
      target: number;
      acts: [string, number | null][];
    } = JSON.parse(
      sync.frame(
        time,
        playing,
        speed,
        now,
        broken,
        !broken && source.ready ? source.aspect : undefined,
        stillKind,
        typeof still === "object" && still ? still.aspect : 0,
        state.stillAspect ?? undefined,
        this.#player.cinema_still_ready(),
        state.copied >= 0,
        duration,
        this.#userOffset(),
        source.ready,
        source.playing,
        video.seeking,
        video.ended,
        video.readyState >= 3,
        video.preload === "auto",
        source.time(),
      ),
    );
    if (out.placed !== null) this.#placeScreen(state);
    state.wantFrames = out.wantFrames;
    if (out.wantStill && !out.stillShown) this.#cropStill(state);
    if (out.stillShown !== state.stillShown) {
      state.stillShown = out.stillShown;
      this.#player.set_cinema_still_shown(out.stillShown);
    }
    this.#player.set_cinema_brightness(out.brightness);
    if (!broken)
      for (const [act, value] of out.acts) {
        if (act === "preloadAuto") video.preload = "auto";
        else if (act === "play") source.play();
        else if (act === "pause") source.pause();
        else if (act === "seek") source.seek(value!);
        else if (act === "rate") source.rate(value!);
      }
    if (!broken && source.ready && out.wantFrames) {
      const error = source.time() - out.target;
      this.#diag.last = {
        t: time,
        target: out.target,
        video: source.time(),
        error,
        playing,
        rate: video.playbackRate,
        still: out.stillShown,
        copied: state.copied,
      };
      if (this.#diag.record)
        this.#diag.samples.push([
          now,
          time,
          out.target,
          source.time(),
          playing ? 1 : 0,
        ]);
    }
    this.#diag.still = out.stillShown;
  }
}
