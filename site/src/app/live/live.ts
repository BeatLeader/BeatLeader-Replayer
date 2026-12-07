// Watching a player live (?live=<playerId>): BeatLeader's live stream played with the replay player.
import * as liveEvents from "./live-events.ts";
import * as livePhases from "./live-phases.ts";
import { UpNext } from "./up-next.ts";
import * as shell from "./shell/index.ts";
import {
  LiveFeed,
  LiveSocket,
  MenuFeed,
  type Channel,
  type Json,
  type Phase,
  type RecordingSummary,
  type You,
} from "./shell/index.ts";

const { ChatPanel, LiveUi, mountLiveView, mountUpNext } =
  await import("../../islands/live/mount.ts");

export interface Intermission {
  rec: Json;
  gen: number;
  messages: Uint8Array[];
  over: boolean;
  joined?: boolean;
}

interface LiveCommon {
  from: "first" | "live";
  dueSince?: number;
  startAt(): number;
  due(): boolean;
  restage(): void;
}

export interface MapLive extends LiveCommon {
  kind: "map";
  recordingId: Json;
  generation: number;
  summary: RecordingSummary;
  feed: LiveFeed;
  endType?: string;
  menu?: undefined;
  inter?: undefined;
  scene?: undefined;
}

export interface MenuLive extends LiveCommon {
  kind: "menu";
  menu: MenuFeed;
  inter: Intermission;
  scene: string;
  feed?: undefined;
  recordingId?: undefined;
  generation?: undefined;
  summary?: undefined;
  endType?: undefined;
}

type LiveDescriptor = MapLive | MenuLive;

interface Loader {
  player: Json;
  replayReady?: boolean;
  mapReady?: boolean;
  swapped?: boolean;
  liveInfo(): void;
  liveReady(): void;
  liveEnd(): void;
  loadLive(
    summary: RecordingSummary,
    map: Json,
    folder: string | undefined,
  ): unknown;
  loadMenu(files: {
    info: Uint8Array;
    difficulty: Uint8Array;
    difficultyName: string;
    infoBytes: Uint8Array;
  }): unknown;
}

export interface Load {
  live?: LiveDescriptor;
  loader: Loader;
  stage?: string | null;
  started?: boolean;
  finished?: boolean;
  session?: unknown;
  keepCanvas?: boolean;
  scene?: string | null;
  env?: string | null;
  replayInfo?: { failTime: number } | null;
}

export interface LivePage {
  params: URLSearchParams;
  song: { playing: boolean; pause(): void; resume(): void };
  player(): Json;
  load(): Load | null;
  pending(): Load | null;
  dropPending(): void;
  newLoad(
    open: (loader: Loader) => unknown,
    options: {
      swap?: boolean;
      stage?: boolean;
      liveStage?: boolean;
      keepCanvas?: boolean;
      live: (l: Load) => LiveDescriptor;
    },
  ): Load;
  seek(t: number): void;
  currentTime(): number;
  duration(): number;
  hitSoundsRefresh(): void;
  loadedEnv(): string | null;
  envOfInfo(
    bytes: Uint8Array,
    mode: string,
    difficulty: string,
  ): { scene: string; pack: string } | null;
  packOf(scene: string): string | null;
}

export interface Profile {
  missing?: boolean;
  id?: string;
  name?: string;
  avatar?: string;
}

type Connection = "connecting" | "open" | "joined" | "reconnecting" | "closed";

const feedOf = (live: LiveDescriptor) => live.feed || live.menu;

export function phaseOf(load: Load | null | undefined): Phase | null {
  if (!load || !load.live) return null;
  const feed = feedOf(load.live);
  return {
    menu: load.live.kind === "menu",
    started: !!load.started,
    finished: !!load.finished,
    session: !!load.session,
    feedEnded: !!(load.live.feed && load.live.feed.ended),
    first: feed.firstTime,
    last: feed.lastTime,
  };
}

export class LiveView {
  page: LivePage;
  delay: number;
  ui = new LiveUi();
  socket: LiveSocket | null = null;
  upNext: UpNext | null = null;
  chat: InstanceType<typeof ChatPanel> | null = null;
  unmountUi: (() => void) | null = null;
  url = "";
  dev = false;
  playerId = "";
  opened = "";
  channel: Channel | null = null;
  you: You | null = null;
  card: { kind: string; detail: string } | null = null;
  following = true;
  holding = false;
  userPaused = false;
  endedAt: number | null = null;
  endType: string | null = null;
  lastScene: string | null = null;
  connection: Connection = "connecting";
  profile: Profile | null = null;
  inter: Intermission | null = null;
  unstaged: Json = null;
  stopped = false;
  joinWait: ReturnType<typeof setTimeout> | null = null;
  renderedLoad: Load | null = null;
  renderedSession = false;
  renderedAt = 0;
  stats: {
    loads: number;
    menus: number;
    maps: number;
    swaps: number;
    staged: number;
    commits: number;
    unstagedLoads: number;
    restaged: number;
    holds: number;
    catchUps: number;
    applies: number;
    applyMs: number[];
    refused: string | null;
    switches: Json[];
    resolved?: { from: string; to: string };
    menuMoved?: number;
    gaveUp?: number;
  } = {
    loads: 0,
    menus: 0,
    maps: 0,
    swaps: 0,
    staged: 0,
    commits: 0,
    unstagedLoads: 0,
    restaged: 0,
    holds: 0,
    catchUps: 0,
    applies: 0,
    applyMs: [],
    refused: null,
    switches: [],
  };

  constructor(page: LivePage) {
    this.page = page;
    this.delay = shell.liveDelay(page.params.get("liveDelay"));
  }

  start(playerId: string) {
    this.playerId = playerId;
    this.opened = playerId;
    const { url, dev, ignored } = shell.liveSocketUrl(this.page.params);
    if (ignored)
      console.warn(
        "[live] ?liveSocket= names a host other than localhost / 127.0.0.1 / [::1]: the BeatLeader server is used",
      );
    this.dev = dev;
    this.url = url;
    this.unmountUi = mountLiveView(this.ui, () => this.goLive());
    this.showCard("connecting");
    liveEvents.fetchProfile(this);
    const socket = (this.socket = new LiveSocket({
      url,
      playerId,
      stream: true,
    }));
    this.upNext = new UpNext(this, this.ui, mountUpNext(this.ui));
    socket.on("state", (m, how) => liveEvents.onState(this, m, how));
    socket.on("status", (m) => liveEvents.onStatus(this, m));
    socket.on("recording", (m) => liveEvents.onRecording(this, m));
    socket.on("map", (m) => {
      if (this.channel) this.channel.map = m.map;
    });
    socket.on("viewers", (m) => {
      if (this.channel) this.channel.viewers = m.count;
      this.render();
    });
    socket.on("you", (m) => {
      this.you = m.you;
      this.render();
    });
    socket.on("upNext", (m) => {
      if (this.channel) this.channel.upNext = m.upNext;
      this.upNext!.set(m.upNext);
      this.render();
    });
    socket.on("recordingBytes", () => liveEvents.pull(this));
    socket.on("menu", (bytes) => liveEvents.onMenu(this, bytes));
    socket.on("refused", (e) => liveEvents.onRefused(this, e));
    socket.on("resolved", (r) => liveEvents.onResolved(this, r));
    this.chat = new ChatPanel(this, {
      stream: this.page.params.get("stream") === "1",
      phone: window.matchMedia
        ? window.matchMedia("(max-width: 640px)").matches
        : false,
    });
    socket.on("open", () => {
      this.connection = "open";
      this.render();
    });
    socket.on("close", (e) => {
      this.connection = e.retry ? "reconnecting" : "closed";
      this.render();
    });
    socket.start();
  }

  stop() {
    this.stopped = true;
    if (this.joinWait) clearTimeout(this.joinWait);
    this.joinWait = null;
    if (this.socket) this.socket.stop();
    if (this.chat) this.chat.destroy();
    if (this.upNext) this.upNext.destroy();
    if (this.unmountUi) this.unmountUi();
    this.unmountUi = null;
  }

  shows(id: string): boolean {
    return shell.showsChannel(id, this.playerId, this.opened);
  }

  get name(): string {
    return shell.channelName(this.channel, this.profile, this.playerId);
  }

  get generation(): number {
    return this.socket!.mirror.generation;
  }

  envInUse(pack: string): boolean {
    return [this.page.load(), this.page.pending()].some(
      (l) => l && l.env === pack,
    );
  }

  plan() {
    if (!this.socket) return;
    const load = this.page.load();
    const pending = this.page.pending();
    const newer = livePhases.newer(this, load);
    const decision = shell.plan({
      following: this.following,
      channel: !!this.channel,
      noSwap: this.page.params.get("swap") === "0",
      playing: phaseOf(load),
      staged:
        pending && pending.live
          ? pending.live.kind === "menu"
            ? { kind: "menu", pack: this.page.packOf(pending.live.scene) }
            : {
                kind: "map",
                newer: !!newer && livePhases.isCurrent(this, pending, newer),
              }
          : null,
      newer: !!newer,
      newerUnstaged: !!newer && this.unstaged === newer.id,
      newerPack: newer ? livePhases.packOfRecording(this, newer) : null,
      menuAfter: !!(load && load.live) && livePhases.menuAfter(this, load),
      menuPack: this.page.packOf(livePhases.menuScene(this)),
      loadedPack: this.page.loadedEnv(),
    });
    if (decision === "stageMap")
      livePhases.mapLoad(this, newer!, { stage: true });
    else if (decision === "stageMenu")
      livePhases.menuLoad(this, { stage: true });
    else if (decision === "dropStaged") {
      // the stream's hold of the last pose covers the load
      this.stats.menuMoved = (this.stats.menuMoved || 0) + 1;
      this.page.dropPending();
    }
  }

  startAt(load: Load): number {
    const feed = feedOf(load.live!);
    return shell.startAt(
      feed.firstTime,
      feed.lastTime,
      load.live!.from === "first",
      !!(load.live!.feed && load.live!.feed.ended),
      this.delay,
    );
  }

  frame(time: number, now: number) {
    const load = this.page.load();
    if (!load || !load.live) return;
    if (load !== this.renderedLoad || !!load.session !== this.renderedSession) {
      this.renderedLoad = load;
      this.renderedSession = !!load.session;
      this.render();
    }
    const menu = load.live.kind === "menu";
    const feed = feedOf(load.live);
    if (!menu && load.session) {
      const a = performance.now();
      if (this.page.player().live_apply(time, shell.APPLY_LEAD)) {
        const ms = performance.now() - a;
        this.stats.applies++;
        if (this.stats.applyMs.length < 2000)
          this.stats.applyMs.push(+ms.toFixed(2));
        this.page.hitSoundsRefresh();
      }
    }
    if (load.session && load.scene) this.lastScene = load.scene;
    if (!load.started || !feed) return;
    const song = this.page.song;
    const edge = feed.lastTime;
    const ended = !menu && !!load.live.feed && load.live.feed.ended;
    const step = shell.liveStep({
      t: time,
      edge,
      finished: ended,
      following: this.following,
      holding: this.holding,
      delay: this.delay,
    });
    if (step.action === "hold" && !this.holding) {
      this.holding = true;
      this.stats.holds++;
      if (song.playing) song.pause();
    } else if (step.action === "resume" && this.holding) {
      this.holding = false;
      if (!this.userPaused && !load.finished) song.resume();
    } else if (step.action === "seek") {
      this.stats.catchUps++;
      this.page.seek(step.to!);
    }
    if (shell.endReached(time, edge, ended, !!load.finished)) {
      load.finished = true;
      song.pause();
      this.endedAt = now;
      this.endType =
        load.live.endType ||
        (load.live.feed && load.live.feed.end && load.live.feed.end.endType) ||
        "Unknown";
      this.stats.switches.push({
        at: Math.round(performance.now()),
        event: "mapEnd",
        rec: load.live.recordingId,
      });
      this.plan();
      this.render();
    }
    // A staged switch still not made a while after its turn (refused, failed) is dropped and loaded unstaged.
    const pending = this.page.pending();
    if (this.following && livePhases.phaseEnded(this, load)) {
      if (!pending) livePhases.nextPhase(this, load);
      else if (pending.live) {
        pending.live.dueSince = pending.live.dueSince || now;
        if (shell.gaveUp(now, pending.live.dueSince)) {
          this.stats.gaveUp = (this.stats.gaveUp || 0) + 1;
          this.stats.switches.push({
            at: Math.round(performance.now()),
            event: "gaveUp",
            kind: pending.live.kind,
            rec: pending.live.recordingId,
          });
          if (pending.live.kind === "map")
            this.unstaged = pending.live.recordingId;
          this.page.dropPending();
          livePhases.nextPhase(this, load);
        }
      }
    }
    if (now - (this.renderedAt || 0) > 250) this.render();
  }

  clampSeek(time: number): number {
    const load = this.page.load();
    if (!load || !load.live) return time;
    const feed = feedOf(load.live);
    return shell.clampSeek(
      time,
      feed.firstTime,
      feed.lastTime,
      !!(load.live.feed && load.live.feed.ended),
      this.delay,
    );
  }

  seeked(time: number) {
    const load = this.page.load();
    if (!load || !load.live) return;
    const feed = feedOf(load.live);
    const after = shell.seeked(
      time,
      feed.firstTime,
      feed.lastTime,
      this.delay,
      !!load.finished,
    );
    if (!after) return;
    this.following = after.following;
    if (after.unfinish) load.finished = false;
    if (!this.following && this.page.pending()) this.page.dropPending();
    // the song's clock may not have taken the seek yet
    this.render(time);
  }

  togglePlay(): boolean {
    const song = this.page.song;
    const action = shell.togglePlay(
      phaseOf(this.page.load()),
      this.holding,
      song.playing,
    );
    if (action === "notLive") return false;
    if (action === "goLive") {
      this.goLive();
      return true;
    }
    if (action === "flipIntent") {
      this.userPaused = !this.userPaused;
      if (this.userPaused) this.following = false;
    } else if (action === "pause") {
      song.pause();
      this.userPaused = true;
      this.following = false;
      if (this.page.pending()) this.page.dropPending();
    } else {
      this.userPaused = false;
      song.resume();
    }
    this.render();
    return true;
  }

  goLive() {
    const load = this.page.load();
    const channel = this.channel;
    this.following = true;
    this.userPaused = false;
    const recording = channel && channel.recording;
    const action = shell.goLive(
      channel ? (channel.activity ?? null) : null,
      !!(
        recording &&
        !recording.finished &&
        !livePhases.isCurrent(this, load, recording)
      ),
      phaseOf(load),
    );
    if (action === "loadMap")
      livePhases.mapLoad(this, recording!, { from: "live" });
    else if (action === "loadMenu") livePhases.menuLoad(this, { from: "live" });
    else if (action === "seek") {
      load!.finished = false;
      this.page.seek(this.clampSeek(Infinity));
      if (!this.page.song.playing && !this.holding) this.page.song.resume();
      this.plan();
      this.render();
    }
  }

  holdText(): string | null {
    const load = this.page.load();
    if (!load || !load.live) return null;
    return shell.holdText({
      holding: this.holding,
      userPaused: this.userPaused,
      reconnecting: this.connection === "reconnecting",
      pausedByStreamer: !!this.channel && this.channel.status === "paused",
      nextMapComing:
        load.live.kind === "menu" && !!this.inter && this.inter.over,
      name: this.name,
    });
  }

  loadingText(load: Load): string {
    return shell.loadingText(
      !!load.live && load.live.kind === "menu",
      !!load.loader.replayReady,
      !!load.loader.mapReady,
      this.connection === "reconnecting",
    );
  }

  showCard(kind: string, detail = "") {
    this.card = { kind, detail };
    this.render();
  }

  hideCard() {
    if (!this.card) return;
    this.card = null;
    this.render();
  }

  render(at: number | null = null) {
    this.renderedAt = performance.now();
    if (!this.unmountUi) return;
    const playing = this.page.load();
    const channel = this.channel;
    const live = playing && playing.live;
    const feed = live && feedOf(live);
    const load = live
      ? {
          menu: live.kind === "menu",
          started: !!playing.started,
          keepCanvas: !!playing.keepCanvas,
          finished: !!playing.finished,
          edge: feed ? feed.lastTime : null,
        }
      : null;
    this.ui.pill = shell.pill({
      reconnecting: this.connection === "reconnecting",
      load,
      sinceEnd: this.endedAt === null ? null : performance.now() - this.endedAt,
      endType: this.endType,
      following: this.following,
      delay: this.delay,
      t: at !== null ? at : this.page.currentTime(),
      newer: !!livePhases.newer(this, playing),
      inMenu: !!channel && channel.activity === "menu",
      status:
        channel && typeof channel.status === "string" ? channel.status : null,
      viewers:
        channel && typeof channel.viewers === "number" ? channel.viewers : null,
    });
    if (this.chat) this.chat.draw();
    this.ui.menu = !!(live && live.kind === "menu");
    if (this.upNext)
      this.upNext.draw(
        shell.upNextMoment(
          !!this.card,
          load,
          !!(playing && playing.session),
          !!(this.inter && this.inter.over),
        ),
      );
    const card = this.card;
    this.ui.card =
      card &&
      shell.card(
        card.kind,
        card.detail,
        this.name,
        this.playerId,
        this.you,
        channel,
        this.profile,
      );
  }

  info() {
    const playing = this.page.load();
    const pending = this.page.pending();
    const feed = playing && playing.live && feedOf(playing.live);
    const loadInfo = (load: Load | null) =>
      load &&
      load.live && {
        kind: load.live.kind,
        recordingId: load.live.recordingId,
        generation: load.live.generation,
        stage: load.stage || null,
        keepCanvas: !!load.keepCanvas,
        started: load.started,
        finished: load.finished,
        session: !!load.session,
        swapped: !!(load.loader && load.loader.swapped),
        scene: load.scene || load.live.scene || null,
      };
    const socketInfo = this.socket && this.socket.info;
    return {
      connection: this.connection,
      playerId: this.playerId,
      profile:
        this.profile &&
        (this.profile.missing ? "missing" : this.profile.id || null),
      channel: this.channel && {
        activity: this.channel.activity,
        status: this.channel.status,
        recording: this.channel.recording && this.channel.recording.id,
        viewers: this.channel.viewers,
      },
      you: this.you && { role: this.you.role, canChat: this.you.canChat },
      load: loadInfo(playing),
      pending: loadInfo(pending),
      feed: feed && {
        firstTime: feed.firstTime,
        lastTime: feed.lastTime,
        ended: feed instanceof LiveFeed && feed.ended,
        received: feed instanceof LiveFeed ? feed.received : undefined,
        frames: feed instanceof LiveFeed ? feed.frames : undefined,
        events: feed instanceof LiveFeed ? feed.events : undefined,
        messages: feed instanceof MenuFeed ? feed.messages : undefined,
      },
      inter: this.inter && {
        rec: this.inter.rec,
        messages: this.inter.messages.length,
        over: this.inter.over,
      },
      upNext: this.upNext ? this.upNext.info() : null,
      following: this.following,
      holding: this.holding,
      userPaused: this.userPaused,
      card: this.card && this.card.kind,
      socket: socketInfo && {
        ...socketInfo.stats,
        playerId: socketInfo.playerId,
        epoch: socketInfo.epoch,
        offset: socketInfo.offset,
        rtt: socketInfo.best && socketInfo.best.rtt,
        lastSeq: socketInfo.lastSeq,
      },
      stats: this.stats,
      delay: this.delay,
      dev: this.dev,
    };
  }
}
