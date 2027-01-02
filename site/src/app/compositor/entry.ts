// One player of the compositor: its own simulation, settings and load, drawn into the views that show it.
import DATA from "../../../../shared/data.json" with { type: "json" };
import { SceneIndex } from "../boot-pkg.ts";
import {
  customModels,
  type RecordedModel,
} from "../custom-models/custom-models.svelte.ts";
import type { Source } from "../embed/embed.ts";
import { topScoreId } from "../embed/top-replay.ts";
import { HitScoreConfigs } from "../hud/hit-score-configs.svelte.ts";
import { HitScores } from "../hud/hit-scores.ts";
import { Hud } from "../hud/hud.ts";
import type {
  LiveFeed,
  LiveSocket,
  RecordingSummary,
} from "../live/shell/index.ts";
import type { TaLiveView } from "../live/ta-live.ts";
import { Loader } from "../load/loader.ts";
import { packUrl } from "../load/pack.ts";
import { ZEN_WALLS } from "../load/query.ts";
import { yieldTask } from "../load/yield-task.ts";
import { dataUrl, net } from "../net/net.ts";
import type { Player } from "../pkg/bsr_web.js";
import { MapSettings } from "../settings/map-settings.ts";
import { Settings } from "../settings/settings.ts";
import { ViewerSettings } from "../settings/viewer.ts";
import type { Vivify } from "../vivify/vivify.ts";
import { clock, syncAudio } from "./audio.ts";
import { errorText } from "./errors.ts";
import { quality } from "./layout.ts";
import type { LiveState, PlayerSpec, ScoreBase } from "./protocol.ts";
import { compositor } from "./state.ts";

const params = new URLSearchParams(location.search);
const scenes = new SceneIndex(JSON.stringify(DATA.scenes));

interface SongDescriptor {
  url?: string;
  duration?: number;
  bytes?: Uint8Array;
  silent?: boolean;
}

interface Session {
  duration?: number;
  songDuration?: number;
  replayEnd?: number;
  songName?: string;
  songSubName?: string;
  songAuthor?: string;
  mapper?: string;
}

interface Info {
  replay?: {
    hash?: string;
    playerId?: string;
    playerID?: string;
    speed?: number;
    modifiers?: string;
    gameVersion?: string;
  };
}

interface Timeline {
  at: number;
  notes: number[];
  miss: number[];
  badCut: number[];
  bomb: number[];
  wall: number[];
}

interface EntryLoad {
  loader: Loader;
  started: boolean;
  session: Session | null;
  live?: unknown;
}

export type EntryLive = LiveState & { stop(): void };

type LoadRun = (loader: Loader) => unknown;

const liveModules = {
  ta: () => import("../live/ta-live.ts"),
  beatLeader: () => import("../live/shell/index.ts"),
};

export class Entry {
  readonly id: string;
  time = 0;
  duration = 0;
  ready = false;
  // when it last finished loading (performance.now())
  readyAt = 0;
  drawn = false;
  gone = false;
  error: string | null = null;
  status = "";
  offset = 0;
  spec!: PlayerSpec;
  bases: { value: ScoreBase; at: number }[] = [];
  base: ScoreBase | null = null;
  firstTime: number | undefined;
  timeline: Timeline | null = null;
  scene: string | undefined;
  selectedEnvironment: unknown;
  pack: string | undefined;
  envDone = false;
  envTask: Promise<void> | undefined;
  contentDone = false;
  session: Session | null = null;
  descriptor: SongDescriptor | null = null;
  info: Info | undefined;
  loader: Loader | undefined;
  load!: EntryLoad;
  loadToken = 0;
  live: EntryLive | TaLiveView | null = null;
  socket: LiveSocket | undefined;
  feed: LiveFeed | undefined;
  recordingId: unknown;
  replayAvailable: boolean | undefined;
  hud: Hud | undefined;
  vivify: Vivify | undefined;
  videoTick: (() => void) | null = null;
  readonly player: Player;
  readonly source: Source | null;
  readonly sourceKey: string;
  readonly settings: Settings;
  // its calls stop once the entry is disposed: async replies would reach the freed wasm Player
  readonly guardedPlayer: Player;
  readonly hitScores: HitScores;
  readonly hitScoresUi: HitScoreConfigs;
  readonly mapSettings: MapSettings;
  readonly switches: ViewerSettings;
  readonly colors: ViewerSettings["colors"];
  readonly customModels: ReturnType<typeof customModels>;
  readonly tasks = new Set<Promise<unknown>>();
  readonly objectTask: Promise<void>;

  constructor(spec: PlayerSpec) {
    this.id = spec.id;
    this.player = compositor.gpu!.create_player();
    this.source = spec.source || null;
    this.sourceKey = JSON.stringify(this.source);
    this.settings = new Settings({
      ...quality(),
      ...compositor.config.settings,
      ...spec.settings,
    });
    this.settings.resetUser();
    this.guardedPlayer = new Proxy(this.player, {
      get: (player, key) => {
        const value = (player as unknown as Record<string | symbol, unknown>)[
          key
        ];
        if (typeof value !== "function") return value;
        return (...args: unknown[]) => {
          if (!this.gone) return value.apply(player, args);
        };
      },
    });
    this.hitScores = new HitScores(this.guardedPlayer, this.settings);
    this.hitScoresUi = new HitScoreConfigs(this.hitScores, this.settings, {
      headless: true,
    });
    this.mapSettings = new MapSettings(this.guardedPlayer, this.settings, {
      headless: true,
    });
    this.switches = new ViewerSettings(this.guardedPlayer, this.settings, {
      headless: true,
    });
    this.colors = this.switches.colors;
    this.customModels = customModels(this.guardedPlayer, this.settings, {
      headless: true,
    });
    this.settings.onChange(() => this.apply());
    this.update(spec);
    this.objectTask = this.track(
      compositor.assets.pack(dataUrl(DATA.objects)).then((bytes) => {
        if (!this.gone) this.player.load_objects(bytes);
      }),
    );
    this.apply();
  }

  track<T>(promise: Promise<T>): Promise<T> {
    this.tasks.add(promise);
    promise.finally(() => this.tasks.delete(promise)).catch(() => {});
    return promise;
  }
  update(spec: PlayerSpec) {
    this.spec = spec;
    this.offset = spec.offsetSeconds || 0;
    if (
      spec.scoreBase &&
      JSON.stringify(spec.scoreBase) !==
        JSON.stringify(this.bases.at(-1)?.value)
    ) {
      this.bases = [
        ...this.bases,
        { value: spec.scoreBase, at: performance.now() },
      ].slice(-30);
    }
    this.settings.replacePage({
      ...quality(),
      ...compositor.config.settings,
      ...spec.settings,
    });
    const selected = this.settings.get("environment");
    if (this.scene !== undefined && selected !== this.selectedEnvironment)
      this.environment(this.scene);
  }
  apply() {
    const player = this.player,
      settings = this.settings;
    player.set_view(
      !!settings.get("disableJumps"),
      settings.get("showNoteModifierVisuals") !== false,
      settings.num("movementSmoothing") || 0,
      settings.num("saberOffset") || 0,
      !!settings.get("showTreecks"),
      !!settings.get("highlightErrors"),
      !!settings.get("highlight115s"),
    );
    player.set_fpv(
      settings.num("cameraXPosition") || 0,
      settings.num("cameraYPosition") || 0,
      settings.num("cameraZPosition"),
      settings.num("cameraXRotation"),
      settings.num("cameraYRotation") || 0,
      settings.num("cameraZRotation") || 0,
      settings.num("cameraPositionSmoothing"),
      settings.num("cameraRotationSmoothing"),
      !!settings.get("forceForwardLookDirection"),
      settings.num("fov"),
      settings.num("cameraUprightTilt") || 0,
    );
    player.set_camera_mode(1);
    const jump =
      ({ dynamic: 1, static: 2, distance: 3 } as Record<string, number>)[
        settings.get("noteJumpType") as string
      ] || 0;
    const value =
      jump === 1
        ? settings.num("noteJumpStartBeatOffset")
        : jump === 2
          ? settings.num("noteJumpFixedDuration")
          : 0;
    player.set_start_jump(jump, value || 0);
    if (this.ready) player.set_jump(jump, value || 0);
  }
  // TA's counts before the stream was joined: the latest base sent up to the first frame drawn, kept once found.
  scoreBase(): ScoreBase | null {
    if (!this.live) return null;
    this.firstTime ??= this.time;
    const first = this.firstTime;
    this.base ||=
      this.bases
        .filter((b) => (b.value.songPosition ?? 0) <= first + 0.05)
        .at(-1)?.value || null;
    return this.base;
  }
  marks(): Timeline | null {
    const now = performance.now();
    if (!this.timeline || now - this.timeline.at > (this.live ? 500 : 2000)) {
      let data: {
        markers?: { type: string; time: number }[];
        accuracy?: number[][];
      };
      try {
        data = JSON.parse(this.player.timeline() || "{}");
      } catch {
        return null;
      }
      const times = (type: string) =>
        (data.markers || [])
          .filter((m) => m.type === type)
          .map((m) => m.time)
          .sort((a, b) => a - b);
      const notes = (data.accuracy || [])
        .map((a) => a[0])
        .sort((a, b) => a - b);
      this.timeline = {
        at: now,
        notes,
        miss: times("miss"),
        badCut: times("badCut"),
        bomb: times("bomb"),
        wall: times("wall"),
      };
    }
    return this.timeline;
  }
  environment(scene: string): Promise<void> {
    this.scene = scene;
    this.selectedEnvironment = this.settings.get("environment");
    const pack =
      scenes.env_override(
        JSON.stringify(this.selectedEnvironment ?? null),
        false,
        undefined,
      ) ?? scenes.pack_of(scene);
    if (this.pack === pack && this.envTask) return this.envTask;
    this.pack = pack;
    this.envDone = false;
    const previous = this.envTask;
    this.envTask = this.track(
      (async () => {
        if (previous) await previous.catch(() => {});
        const url = await packUrl(pack);
        const bytes = await compositor.assets.pack(url);
        if (this.gone || pack !== this.pack) return;
        this.player.env_stream_begin();
        for (let at = 0; at < bytes.length; at += 65536) {
          if (this.gone || pack !== this.pack) return;
          const state = compositor.gpu!.environment_chunk(
            this.player,
            url,
            bytes.subarray(at, at + 65536),
          );
          if (state >= 1) this.player.step_env(3);
          await yieldTask();
        }
        this.player.env_stream_end();
        while (!this.player.step_env(3)) {
          await yieldTask();
          if (this.gone) return;
        }
        if (this.gone) return;
        this.switches.environment(pack, scene);
        this.envDone = true;
        this.checkReady();
      })(),
    );
    this.envTask.catch((error) => this.fail(error));
    return this.envTask;
  }
  newLoad(
    run: LoadRun,
    options: { live?: (l: EntryLoad) => unknown } = {},
  ): EntryLoad {
    this.loader?.abort();
    if (compositor.owner === this) {
      compositor.preroll = null;
      if (this.live) compositor.following = true;
      compositor.audioSerial++;
      compositor.audioKey = null;
      compositor.started = false;
      compositor.liveAnchored = false;
      compositor.song.release();
    }
    this.ready = false;
    this.error = null;
    this.session = null;
    this.descriptor = null;
    this.time = 0;
    this.duration = 0;
    this.drawn = false;
    this.timeline = null;
    // bases sent just before a recording's start packet are for it; older ones were for the last song
    this.bases = this.bases.filter((b) => performance.now() - b.at < 3000);
    this.base = null;
    this.firstTime = undefined;
    this.switches.reset();
    this.colors.recordedColors(null);
    this.hitScoresUi.recordedProfile(null);
    this.switches.recordedEffects();
    this.customModels.recordedSaber(null);
    this.mapSettings.newLoad();
    const token = (this.loadToken = this.loadToken + 1);
    const valid = () => !this.gone && token === this.loadToken;
    const descriptor = (value: SongDescriptor) => {
      if (valid()) {
        this.descriptor = value;
        syncAudio();
      }
    };
    let chunks: Uint8Array[] = [];
    const hooks = {
      status: (text: string) => {
        if (valid()) this.status = text;
      },
      timing: () => {},
      info: (info: Info) => {
        if (valid()) this.info = info;
      },
      recorded: (header: {
        colors?: unknown;
        hsv?: { json: unknown } | null;
        effects?: number | null;
        saber?: RecordedModel | null;
      }) => {
        if (valid()) {
          this.colors.recordedColors(header.colors);
          this.hitScoresUi.recordedProfile(header.hsv);
          this.switches.recordedEffects(header.effects);
          this.customModels.recordedSaber(header.saber || null);
        }
      },
      zenWalls: () =>
        (ZEN_WALLS as Record<string, number>)[
          this.settings.get("zenWalls") as string
        ] || 0,
      environment: (scene: string) => {
        if (valid()) {
          this.mapSettings.load();
          this.environment(scene);
        }
      },
      song: {
        url: (url: string, duration: number) =>
          descriptor({ url: net(url), duration }),
        whole: (bytes: Uint8Array) => descriptor({ bytes }),
        pushed: () => {
          chunks = [];
        },
        push: (bytes: Uint8Array) => chunks.push(bytes.slice()),
        end: () => {
          const bytes = new Uint8Array(
            chunks.reduce((n, c) => n + c.length, 0),
          );
          let at = 0;
          for (const c of chunks) {
            bytes.set(c, at);
            at += c.length;
          }
          descriptor({ bytes });
          chunks = [];
        },
        restart: () => {
          chunks = [];
        },
      },
      ready: (session: Session) => {
        if (!valid()) return;
        this.session = session;
        this.duration =
          session.duration || session.songDuration || session.replayEnd || 0;
        this.switches.session();
        this.colors.apply();
        this.mapSettings.load();
        this.contentDone = false;
        const content =
          this.player.vivify_request() !== "null" &&
          params.get("vivify") !== "0";
        this.track(
          (content
            ? import("../vivify/vivify.ts").then(({ Vivify }) => {
                if (!valid()) return;
                this.vivify = new Vivify(this.guardedPlayer, {
                  mark: () => {},
                  scheduleFrame: (callback: () => void) => {
                    this.videoTick = callback;
                  },
                });
                return this.vivify.open(
                  { loader: this.loader!, replayInfo: this.info?.replay },
                  valid,
                );
              })
            : Promise.resolve()
          ).then(() => {
            if (valid()) {
              this.contentDone = true;
              this.mapSettings.vivify();
              this.checkReady();
            }
          }),
        ).catch((error) => {
          if (valid()) this.fail(error);
        });
      },
      failed: (message: string) => {
        if (valid()) this.fail(message);
      },
    };
    const guarded = new Proxy(this.player, {
      get: (player, key) => {
        const value = (player as unknown as Record<string | symbol, unknown>)[
          key
        ];
        if (typeof value !== "function") return value;
        return (...args: unknown[]) => {
          if (!valid())
            throw new DOMException("Replay load replaced", "AbortError");
          return value.apply(player, args);
        };
      },
    });
    const loader = (this.loader = new Loader(guarded, hooks, {
      whole: true,
      startTime: Math.max(0, clock() + this.offset),
      resources: compositor.assets,
    }));
    const load: EntryLoad = (this.load = {
      loader,
      started: false,
      session: null,
    });
    if (options.live) load.live = options.live(load);
    const result = run(loader);
    if (result instanceof Promise)
      this.track(result).catch((error) => {
        if (valid()) this.fail(error);
      });
    return load;
  }
  checkReady() {
    if (this.gone || !this.session || !this.envDone || !this.contentDone)
      return;
    this.track(
      this.objectTask.then(() => {
        if (this.gone || !this.session || !this.envDone || !this.contentDone)
          return;
        this.ready = true;
        this.readyAt = performance.now();
        this.load.started = true;
        this.load.session = this.session;
        this.apply();
        if (this.settings.get("showHud") && !this.hud)
          this.hud = new Hud(this.guardedPlayer, this.settings, {
            headless: true,
          });
        if (!this.descriptor) {
          const bytes = this.player.take_song();
          if (bytes?.length) this.descriptor = { bytes };
        }
        if (this.descriptor?.duration) this.duration = this.descriptor.duration;
        const token = this.loadToken;
        this.loader!.mapComplete.then(() => {
          if (!this.gone && token === this.loadToken && !this.descriptor) {
            this.descriptor = { silent: true };
            syncAudio();
          }
        });
        syncAudio();
      }),
    ).catch((error) => this.fail(error));
  }
  fail(error: unknown) {
    if (this.gone) return;
    this.error = errorText(error);
    this.ready = false;
    console.warn(`compositor player ${this.id}:`, error);
  }
  open() {
    const source = this.source;
    if (!source) return;
    if (source.kind === "taLive") this.openTaLive(source);
    else if (source.kind === "live") this.openBeatLeader(source);
    else
      this.newLoad((loader) => {
        switch (source.kind) {
          case "tarf":
            return loader.loadTarfUrl(source.path, source.map);
          case "link":
            return loader.loadLink(source.link);
          case "files":
            return loader.loadUrls(source.map, source.bsor);
          case "score":
            return loader.loadScore(source.scoreId, { countWatch: false });
          case "preview":
            return source.replay === "beatleader"
              ? this.openTopReplay(loader, source)
              : this.openPreview(loader, source);
        }
      });
  }
  openTaLive(source: Extract<Source, { kind: "taLive" }>) {
    this.track(liveModules.ta()).then(({ TaLiveView }) => {
      if (this.gone) return;
      const live = new TaLiveView(
        {
          newLoad: (
            run: LoadRun,
            options: { live?: (l: EntryLoad) => unknown },
          ) => this.newLoad(run, options),
          load: () => this.load,
          // Stream shutdown must not pause the other players' shared transport.
          song: { pause: () => {} },
          hitSoundsRefresh: () => {},
          rate: () => compositor.baseRate,
        },
        { socket: source.socket, delay: source.delay },
      );
      this.live = live;
      live.start(source.playerId);
    });
  }
  openPreview(loader: Loader, source: Extract<Source, { kind: "preview" }>) {
    return loader.loadPreview(source.source, {
      mode: source.mode,
      difficulty: source.difficulty,
      zen: this.settings.get("lightshowMode") === "full-lightshow",
    });
  }
  async openTopReplay(
    loader: Loader,
    source: Extract<Source, { kind: "preview" }>,
  ) {
    const scoreId = await topScoreId(
      source.source,
      source.difficulty,
      source.mode,
    ).catch(() => null);
    this.replayAvailable = !!scoreId;
    return scoreId
      ? loader.loadScore(scoreId, { countWatch: false })
      : this.openPreview(loader, source);
  }
  openBeatLeader(source: Extract<Source, { kind: "live" }>) {
    const live: EntryLive = {
      first: null,
      edge: null,
      delay: source.delay || 2,
      status: "connecting",
      ended: false,
      stop: () => this.socket?.stop(),
    };
    this.live = live;
    this.track(liveModules.beatLeader()).then(
      ({ LiveSocket, LiveFeed, liveSocketUrl }) => {
        if (this.gone) return;
        const socket = (this.socket = new LiveSocket({
          url: liveSocketUrl(new URLSearchParams()).url,
          playerId: source.playerId,
        }));
        const open = (summary: RecordingSummary | undefined) => {
          if (!summary?.info || summary.id === this.recordingId) return;
          this.recordingId = summary.id;
          const load = this.newLoad((loader) =>
            loader.loadLive(summary, socket.state?.channel?.map),
          );
          this.feed = new LiveFeed(load, summary.id, live.delay);
          socket.mirror.rewind();
          pull();
        };
        const pull = () => {
          const bytes = socket.mirror.take();
          if (!bytes || !this.feed || bytes.id !== this.recordingId) return;
          try {
            this.feed.push(bytes.bytes, bytes.from);
            live.first = this.feed.firstTime;
            live.edge = this.feed.lastTime;
            live.status = this.ready ? "watching" : "buffering";
            if (socket.mirror.rec?.finished) {
              this.feed.finish();
              live.ended = true;
            }
          } catch (error) {
            this.fail(error);
          }
        };
        socket.on("state", (message) => {
          if (message.channel?.recording) open(message.channel.recording);
        });
        socket.on("recording", (message) => {
          if (message.event === "started") {
            live.ended = false;
            open(message.recording);
          } else if (
            message.event === "ended" &&
            message.recording.id === this.recordingId
          ) {
            this.feed?.finish();
            live.ended = true;
          }
        });
        socket.on("recordingBytes", pull);
        socket.on("refused", (error) => this.fail(error.error || error.code));
        socket.on("open", () => (live.status = "waiting"));
        socket.on("close", () => (live.status = "reconnecting"));
        socket.start();
      },
    );
  }
  dispose() {
    this.gone = true;
    this.customModels.dispose();
    this.live?.stop();
    this.videoTick?.();
    this.videoTick = null;
    this.loader?.abort();
    this.loadToken++;
    // A setup slice already running finishes before its wasm owner is freed.
    Promise.allSettled([...this.tasks]).then(() => {
      this.settings.clearListeners();
      this.player.free();
    });
  }
}
