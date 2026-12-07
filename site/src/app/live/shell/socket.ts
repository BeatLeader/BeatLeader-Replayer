import { json, parse, wasm } from "./package.ts";
import type { Json, CommandError, Taken } from "./types.ts";
import { type MirrorState, type MirrorRec, taken } from "./protocol.ts";

interface Timers {
  setTimeout(f: () => void, ms: number): unknown;
  clearTimeout(id: unknown): void;
}

interface SocketLike {
  binaryType: string;
  onopen: (() => void) | null;
  onmessage: ((e: { data: string | ArrayBuffer }) => void) | null;
  onclose: ((e: { code?: number; reason?: string }) => void) | null;
  onerror: (() => void) | null;
  send(text: string): void;
  close(code?: number, reason?: string): void;
}

type Handler = (...args: Json[]) => void;

export interface SocketInfo {
  open: boolean;
  joined: boolean;
  playerId: string;
  epoch: Json;
  state: Json;
  lastSeq: number;
  lastChatSeq: number;
  refusal: CommandError | null;
  mirror: MirrorState;
  offset: number;
  best: { rtt: number; offset: number } | null;
  stats: Record<string, number>;
  queue: number;
  pending: number;
}

export class LiveSocket {
  url: string;
  stream: boolean;
  WS: new (url: string) => SocketLike;
  now: () => number;
  timers: Timers;
  handlers = new Map<string, Set<Handler>>();
  core: InstanceType<typeof wasm.LiveSocketCore>;
  sockets = new Map<number, SocketLike>();
  replies = new Map<
    string,
    { resolve: (v: Json) => void; reject: (e: Json) => void }
  >();
  timer: unknown = null;
  lastBytes: Uint8Array | null = null;
  mirror: {
    take(): Taken | null;
    rewind(): void;
    all(): Uint8Array;
    readonly generation: number;
    readonly rec: MirrorRec | null;
  };
  clock: {
    readonly offset: number;
    readonly best: { rtt: number; offset: number } | null;
  };

  constructor({
    url,
    playerId,
    stream = true,
    WebSocketImpl = globalThis.WebSocket as unknown as new (
      url: string,
    ) => SocketLike,
    now = () => Date.now(),
    timers = globalThis as unknown as Timers,
    random = Math.random,
  }: {
    url: string;
    playerId: unknown;
    stream?: boolean;
    WebSocketImpl?: new (url: string) => SocketLike;
    now?: () => number;
    timers?: Timers;
    random?: () => number;
  }) {
    this.url = url;
    this.stream = stream;
    this.WS = WebSocketImpl;
    this.now = now;
    this.timers = timers;
    this.core = new wasm.LiveSocketCore(
      url,
      String(playerId),
      stream,
      now(),
      random,
    );
    const self = this;
    this.mirror = {
      take: () =>
        taken(
          this.core.mirror_take() as
            [number, string, number, Uint8Array] | undefined,
        ),
      rewind: () => this.core.mirror_rewind(),
      all: () => this.core.mirror_all(),
      get generation() {
        return self.info.mirror.generation;
      },
      get rec() {
        return self.info.mirror.rec;
      },
    };
    this.clock = {
      get offset() {
        return self.core.offset();
      },
      get best() {
        return self.info.best;
      },
    };
  }

  get info(): SocketInfo {
    return parse(this.core.state());
  }
  get playerId(): string {
    return this.info.playerId;
  }
  get open(): boolean {
    return this.info.open;
  }
  get joined(): boolean {
    return this.info.joined;
  }
  get epoch(): Json {
    return this.info.epoch;
  }
  get state(): Json {
    return this.info.state;
  }
  get lastSeq(): number {
    return this.info.lastSeq;
  }
  get lastChatSeq(): number {
    return this.info.lastChatSeq;
  }
  get final(): CommandError | null {
    return this.info.refusal;
  }
  get stats(): Record<string, number> {
    return this.info.stats;
  }

  on(type: string, fn: Handler) {
    if (!this.handlers.has(type)) this.handlers.set(type, new Set());
    this.handlers.get(type)!.add(fn);
    return () => this.handlers.get(type)!.delete(fn);
  }

  emit(type: string, ...args: Json[]) {
    for (const fn of this.handlers.get(type) || []) {
      try {
        fn(...args);
      } catch (e) {
        console.warn(`[live] ${type} handler`, e);
      }
    }
  }

  start() {
    this.core.start(this.now());
    this.drain();
  }

  stop() {
    this.core.stop(this.now());
    this.drain();
  }

  fetchRecording() {
    this.core.fetch_recording(this.now());
    this.drain();
  }

  ping() {
    this.core.ping(this.now());
    this.drain();
  }

  serverNow(): number {
    return this.now() + this.core.offset();
  }

  command(action: string, fields: Record<string, Json> = {}): Promise<Json> {
    const r = parse(this.core.command(action, json(fields), this.now()));
    if (r.error) {
      this.drain();
      return Promise.reject(r.error);
    }
    const reply = new Promise((resolve, reject) =>
      this.replies.set(r.id, { resolve, reject }),
    );
    this.drain();
    return reply;
  }

  connect(socket: number, url: string) {
    let ws: SocketLike;
    try {
      ws = new this.WS(url);
    } catch (error) {
      this.core.closed(socket, 0, String(error), this.now());
      this.drain();
      return;
    }
    this.sockets.set(socket, ws);
    ws.binaryType = "arraybuffer";
    ws.onopen = () => {
      this.core.opened(socket, this.now());
      this.drain();
    };
    ws.onmessage = (e) => {
      if (typeof e.data === "string")
        this.core.text(socket, e.data, this.now());
      else {
        this.lastBytes = new Uint8Array(e.data);
        this.core.binary(socket, this.lastBytes, this.now());
      }
      this.drain();
    };
    ws.onclose = (e) => {
      this.sockets.delete(socket);
      this.core.closed(
        socket,
        e && e.code,
        e && e.reason !== undefined ? String(e.reason) : "",
        this.now(),
      );
      this.drain();
    };
    ws.onerror = () => {};
  }

  drain() {
    for (const output of parse(this.core.take_outputs())) {
      if (output[0] === "connect") this.connect(output[1], output[2]);
      else if (output[0] === "send") {
        try {
          this.sockets.get(output[1])!.send(output[2]);
        } catch {}
      } else if (output[0] === "close") {
        try {
          this.sockets.get(output[1])!.close(output[2], output[3]);
        } catch {}
      } else if (output[0] === "reply") {
        const w = this.replies.get(output[1]);
        if (!w) continue;
        this.replies.delete(output[1]);
        if (output[2]) w.resolve(output[3]);
        else w.reject(output[3]);
      } else if (output[1] === "menu") this.emit("menu", this.lastBytes);
      else if (output[1] === "state") {
        this.emit("state", output[2], output[3]);
        // the join's getReplay goes after the page's state handlers
        this.core.state_handled();
        this.drain();
      } else this.emit(output[1], ...output.slice(2));
    }
    this.schedule();
  }

  schedule() {
    this.timers.clearTimeout(this.timer);
    this.timer = null;
    const due = this.core.next_due();
    if (due === undefined) return;
    this.timer = this.timers.setTimeout(
      () => {
        this.timer = null;
        this.core.advance(this.now());
        this.drain();
      },
      Math.max(0, due - this.now()),
    );
  }
}
