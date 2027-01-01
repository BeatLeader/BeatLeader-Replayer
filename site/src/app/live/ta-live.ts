// TA live: ReplayStreamPacket messages on /live/u/<player id>, adapted to BSOR records by ./pkg-tarf.
import type { Loader } from "../load/loader.ts";
import { decodeTaPacket, type TaPacket, type TaStart } from "./tarf-shell.ts";
import { LiveBuffer } from "./live-buffer.ts";
import { liveStep, backoffMs, type ReplayInfo } from "./shell/index.ts";

export const TA_SOCKET = "wss://server.tournamentassistant.net:8676";

export interface TaLoad {
  loader: Loader;
  started: boolean;
  session: unknown;
  gesture?: boolean;
}

export interface TaLiveOfLoad {
  kind: "ta";
  startAt(): number;
}

export interface TaLivePage {
  newLoad(
    run: (loader: Loader) => void,
    options: { live: () => TaLiveOfLoad },
  ): TaLoad;
  load(): TaLoad | null;
  song: { playing?: boolean; pause(): void; resume?(): void };
  seek?(t: number): void;
  hitSoundsRefresh(): void;
  // Song seconds per real second
  rate?(): number;
}

export function taSocketUrl(playerId: string, base = TA_SOCKET): string {
  const url = new URL(base);
  if (!["ws:", "wss:"].includes(url.protocol))
    throw new Error("TA socket must use ws: or wss:");
  url.pathname =
    url.pathname.replace(/\/$/, "") + "/live/u/" + encodeURIComponent(playerId);
  return url.href;
}

export class TaLiveView {
  page: TaLivePage;
  base: string;
  // A delay the embedder chose; without one it follows how the stream's chunks arrive
  fixedDelay: number | null;
  buffer = new LiveBuffer();
  active = false;
  status = "waiting";
  error?: string;
  attempt = 0;
  following = true;
  holding = false;
  userPaused = false;
  currentLoad: TaLoad | null = null;
  queue: Promise<void> = Promise.resolve();
  playerId = "";
  socket?: WebSocket;
  retry?: ReturnType<typeof setTimeout>;
  streamId?: string;
  // a number while exact, else a BigInt
  sequence: number | bigint = -1;
  first: number | null = null;
  edge: number | null = null;
  ended = false;
  pauseEvents: { timeSeconds: number; paused: boolean }[] = [];
  info: Partial<ReplayInfo> = {};
  stream: TaStart | null = null;

  constructor(
    page: TaLivePage,
    { socket = TA_SOCKET, delay }: { socket?: string; delay?: number } = {},
  ) {
    this.page = page;
    this.base = socket;
    this.fixedDelay = Number.isFinite(delay) ? Math.max(0, delay!) : null;
  }

  // Song seconds behind the newest frame that playback follows.
  get delay(): number {
    return this.fixedDelay ?? this.buffer.delay(this.page.rate?.() || 1);
  }

  // The song time to play now, when it has been measured; else follow the edge less the delay.
  target(now?: number): number | null {
    if (this.fixedDelay !== null) return null;
    return this.buffer.target(this.page.rate?.() || 1, now);
  }

  start(playerId: string) {
    this.playerId = playerId;
    this.active = true;
    this.connect();
  }

  connect() {
    if (!this.active) return;
    this.status = "connecting";
    let socket: WebSocket;
    try {
      socket = new WebSocket(taSocketUrl(this.playerId, this.base));
    } catch (error) {
      this.reconnect(error);
      return;
    }
    this.socket = socket;
    socket.binaryType = "arraybuffer";
    socket.onopen = () => {
      this.status = "waiting";
      this.attempt = 0;
    };
    socket.onmessage = (event) => {
      this.queue = this.queue
        .then(() => {
          if (!this.active || socket !== this.socket) return;
          if (!(event.data instanceof ArrayBuffer))
            throw new Error("TA live expected a binary packet");
          const packet = decodeTaPacket(new Uint8Array(event.data));
          try {
            this.packet(packet);
          } finally {
            packet.free();
          }
        })
        .catch((e) => {
          this.status = "error";
          this.error = String(e.message || e);
        });
    };
    socket.onclose = () => {
      if (this.active && socket === this.socket) this.reconnect();
    };
    socket.onerror = () => socket.close();
  }

  reconnect(error?: unknown) {
    this.status = "reconnecting";
    if (error) this.error = String((error as Error).message || error);
    clearTimeout(this.retry);
    this.retry = setTimeout(() => this.connect(), backoffMs(this.attempt++));
  }

  packet(packet: TaPacket) {
    const target = packet.target;
    if (target && target !== this.playerId) return;
    if (packet.kind === "start") {
      // A reconnect can repeat the start and all chunks: the cursor stays when it names the same stream.
      if (packet.streamId === this.streamId && this.currentLoad) return;
      this.streamId = packet.streamId;
      this.sequence = -1;
      this.first = null;
      this.edge = null;
      this.ended = false;
      this.holding = false;
      this.following = true;
      this.pauseEvents = [];
      this.buffer.reset();
      const stream = packet.start(this.playerId);
      this.stream?.free();
      this.stream = stream;
      this.info = JSON.parse(stream.json);
      this.status = "loading";
      this.currentLoad = this.page.newLoad(
        (loader) => {
          loader.loadLive({ id: this.streamId, info: this.info });
          loader.player.live_info(stream.bytes(0, 0));
          loader.liveInfo();
        },
        {
          live: () => ({
            kind: "ta",
            startAt: () =>
              Math.max(this.first || 0, (this.edge || 0) - this.delay),
          }),
        },
      );
      this.currentLoad.gesture = true;
      this.currentLoad.loader.hooks.recorded?.({
        colors:
          stream.colors === undefined ? undefined : JSON.parse(stream.colors),
        hsv: stream.hsv === undefined ? null : { json: stream.hsv },
        effects: stream.effects ?? null,
        saber: stream.saber === undefined ? null : JSON.parse(stream.saber),
      });
      return;
    }
    const load = this.currentLoad;
    if (!load || packet.streamId !== this.streamId || load !== this.page.load())
      return;
    if (!packet.kind) return;
    const sequence = packet.sequence;
    if (sequence !== undefined && sequence > 0n && sequence <= this.sequence)
      return;
    if (sequence !== undefined && sequence > 0n)
      this.sequence = Number.isSafeInteger(Number(sequence))
        ? Number(sequence)
        : sequence;
    const chunk = packet.chunk();
    if (chunk) {
      let moved: number | null = null;
      if (chunk.frameCount) {
        if (this.first === null) this.first = chunk.firstTime!;
        const edge = load.loader.player.replay_frames(chunk.frames);
        if (edge >= 0) this.edge = moved = edge;
      }
      // a pause stops the stream: what arrives after it says nothing about the link
      if (chunk.pauses.length) this.buffer.reset();
      else this.buffer.arrive(moved ?? this.edge, chunk.earliestNote ?? null);
      for (const section of chunk.sections)
        load.loader.player.live_events(section);
      for (const pause of chunk.pauses) {
        this.pauseEvents.push({
          timeSeconds: pause.time,
          paused: pause.paused,
        });
        pause.free();
      }
      chunk.free();
      this.pauseEvents.sort((a, b) => a.timeSeconds - b.timeSeconds);
      if (this.first !== null && this.edge! - this.first >= this.delay)
        load.loader.liveReady();
      this.status = load.started ? "watching" : "buffering";
    } else {
      const end = packet.end()!;
      this.ended = true;
      this.info.score = end.score;
      load.loader.player.live_end_info(
        this.stream!.bytes(end.score, end.failTime),
        end.completion,
        end.failTime,
      );
      end.free();
      load.loader.liveEnd();
    }
  }

  frame(time: number) {
    const load = this.currentLoad;
    if (!load || load !== this.page.load()) return;
    if (load.session && load.loader.player.live_apply(time, 0.1))
      this.page.hitSoundsRefresh();
    if (!load.started || this.userPaused) return;
    let paused = false;
    for (const event of this.pauseEvents) {
      if (event.timeSeconds > time + 0.02) break;
      paused = event.paused;
    }
    const step: { action: "hold" | "resume" | "seek" | null; to?: number } =
      paused && !this.ended
        ? { action: "hold" }
        : liveStep({
            t: time,
            edge: this.edge,
            finished: this.ended,
            following: this.following,
            holding: this.holding,
            delay: this.delay,
          });
    if (step.action === "hold") {
      this.holding = true;
      if (this.page.song.playing) this.page.song.pause();
    } else if (step.action === "resume") {
      this.holding = false;
      this.page.song.resume!();
    } else if (step.action === "seek") {
      this.page.seek!(step.to!);
      this.following = true;
    }
  }

  clampSeek(time: number): number {
    return Math.max(
      this.first || 0,
      Math.min(this.edge === null ? time : this.edge, time),
    );
  }
  seeked() {
    this.following = false;
  }
  shows(id: string): boolean {
    return id === this.playerId;
  }
  togglePlay(): boolean {
    this.userPaused = !this.userPaused;
    if (this.userPaused) this.page.song.pause();
    else if (!this.holding) this.page.song.resume!();
    return true;
  }
  goLive() {
    this.userPaused = false;
    if (this.edge !== null)
      this.page.seek!(Math.max(this.first || 0, this.edge - this.delay));
    this.following = true;
  }
  holdText(): string | null {
    return this.holding && !this.userPaused ? "Buffering TA live replay" : null;
  }
  loadingText(): string {
    return this.error || `${this.status} TA live replay`;
  }
  stop() {
    this.active = false;
    clearTimeout(this.retry);
    if (this.socket) {
      this.socket.onclose = null;
      this.socket.close();
    }
    this.page.song.pause();
  }
}
