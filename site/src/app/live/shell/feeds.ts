import { wasm } from "./package.ts";
import { feedReady, menuReady } from "./view.ts";
import type { Json, ReplayInfo } from "./types.ts";
import { callsOf, END_TYPES } from "./protocol.ts";

export interface FeedLoad {
  loader: {
    player: Json;
    liveInfo?(): void;
    liveReady(): void;
    liveEnd?(): void;
  };
  replayInfo?: { failTime: number } | null;
}

export class LiveFeed {
  load: FeedLoad;
  recordingId: Json;
  ready: number;
  buffer = new wasm.LiveFeedBuffer();
  firstTime: number | null = null;
  lastTime: number | null = null;
  info: ReplayInfo | null = null;
  end: {
    endType: string;
    failTime: number;
    shouldUpload: boolean;
    info: ReplayInfo;
  } | null = null;
  ended = false;
  calls = 0;
  events = 0;
  frames = 0;
  constructor(load: FeedLoad, recordingId: Json, ready: number) {
    this.load = load;
    this.recordingId = recordingId;
    this.ready = ready;
  }
  get player(): Json {
    return this.load.loader.player;
  }
  get received(): number {
    return this.buffer.received;
  }
  push(bytes: Uint8Array, from: number) {
    const pushed = this.buffer.push(bytes, from);
    if (!pushed) return;
    const loader = this.load.loader;
    for (const call of callsOf(pushed as [string, Uint8Array])) {
      this.calls++;
      if (call.kind === "info") {
        this.info = call.info;
        this.player.live_info(call.bytes);
        loader.liveInfo!();
      } else if (call.kind === "frames") {
        const last = this.player.replay_frames(call.bytes);
        this.frames += call.count;
        if (this.firstTime === null)
          this.firstTime =
            call.bytes.byteLength >= 4
              ? new DataView(
                  call.bytes.buffer,
                  call.bytes.byteOffset,
                ).getFloat32(0, true)
              : last;
        if (last >= 0) this.lastTime = last;
      } else if (call.kind === "events") {
        this.events += this.player.live_events(call.bytes);
      } else {
        this.end = {
          endType: END_TYPES[call.endType] || "Unknown",
          failTime: call.failTime,
          shouldUpload: call.shouldUpload,
          info: call.info,
        };
        this.player.live_end_info(call.bytes, call.endType, call.failTime);
        if (this.load.replayInfo && call.failTime > 0)
          this.load.replayInfo.failTime = call.failTime;
      }
    }
    if (
      feedReady(
        this.info !== null,
        this.firstTime,
        this.lastTime,
        this.ready,
        this.ended,
      )
    )
      loader.liveReady();
  }
  finish() {
    if (this.ended) return;
    this.ended = true;
    this.load.loader.liveEnd!();
  }
}

export class MenuFeed {
  load: FeedLoad;
  buffer = new wasm.LiveMenuBuffer();
  lastTime: number | null = null;
  messages = 0;
  constructor(load: FeedLoad) {
    this.load = load;
  }
  get firstTime(): number | null {
    return this.buffer.firstTime ?? null;
  }
  /** false: the streamer's clock went back (the game restarted): a new menu load. */
  push(bytes: Uint8Array): boolean {
    const [restart, frames] = this.buffer.push(bytes);
    for (const f of frames) {
      const last = this.load.loader.player.replay_frames(f);
      this.messages++;
      if (last >= 0) this.lastTime = last;
    }
    if (restart) return false;
    if (menuReady(this.firstTime, this.lastTime)) this.load.loader.liveReady();
    return true;
  }
}
