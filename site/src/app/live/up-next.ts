// The live view's Up next (PROTOCOL 1.7): the announced next map, prefetched as the announcement arrives.
import type { LiveUi } from "../../islands/live/live-ui.svelte.ts";
import { prefetchMap } from "../load/prefetch.ts";
import { dropPack } from "../load/pack.ts";
import {
  prefetchMatches,
  upNextCard,
  upNextChange,
  type Prefetch,
  type RecordingSummary,
  type UpNextAnnouncement,
  type UpNextMoment,
} from "./shell/index.ts";
import type { LiveView } from "./live.ts";

export interface Next extends Prefetch {
  folder: string | undefined;
  scene: string | null;
  pack: string | null;
  at: number;
}

export class UpNext {
  live: LiveView;
  ui: LiveUi;
  value: UpNextAnnouncement | null = null;
  lastValue: UpNextAnnouncement | null = null;
  next: Next | null = null;
  on: UpNextMoment | null = null;
  stats: {
    announced: number;
    cleared: number;
    prefetches: number;
    envKnownMs: number[];
    dropped?: number;
    lastDrop?: string;
  } = { announced: 0, cleared: 0, prefetches: 0, envKnownMs: [] };
  unmount: () => void;

  constructor(live: LiveView, ui: LiveUi, unmount: () => void) {
    this.live = live;
    this.ui = ui;
    this.unmount = unmount;
  }

  set(announcement: UpNextAnnouncement | null | undefined) {
    if (this.value) this.lastValue = this.value;
    this.value = announcement || null;
    if (announcement) this.stats.announced++;
    else this.stats.cleared++;
    const channel = this.live.channel;
    const change = upNextChange(
      announcement || null,
      this.next && {
        key: this.next.key,
        hash: this.next.hash,
        mode: this.next.mode,
        difficulty: this.next.difficulty,
      },
      channel ? channel.recording : null,
    );
    if (change.kind === "prefetch") {
      this.drop("changed");
      this.prefetch(change.next);
    } else if (change.kind === "drop") this.drop("cleared");
    this.draw();
    this.live.plan();
  }

  drop(why: string) {
    const next = this.next;
    if (!next) return;
    this.next = null;
    this.stats.dropped = (this.stats.dropped || 0) + 1;
    this.stats.lastDrop = why;
    if (
      next.pack &&
      next.pack !== this.live.page.loadedEnv() &&
      !this.live.envInUse(next.pack)
    )
      dropPack(next.pack);
  }

  destroy() {
    this.drop("left");
    this.unmount();
  }

  prefetch(request: Prefetch) {
    const next: Next = (this.next = {
      ...request,
      folder: undefined,
      scene: null,
      pack: null,
      at: performance.now(),
    });
    this.stats.prefetches++;
    const options = {
      hash: next.hash,
      mode: next.mode,
      difficulty: next.difficulty,
      song: true,
      onInfo: (bytes: Uint8Array, mode: string, difficulty: string) => {
        if (this.next !== next) return;
        try {
          const e = this.live.page.envOfInfo(bytes, mode, difficulty);
          if (e) {
            next.scene = e.scene;
            next.pack = e.pack;
            this.stats.envKnownMs.push(Math.round(performance.now() - next.at));
          }
        } catch (x) {
          console.warn("[live] the next map names no environment", x);
        }
        this.live.plan();
      },
    };
    // the loader's default reads as null
    prefetchMap(options as never).then(
      (folder: string) => {
        if (this.next === next) next.folder = folder;
      },
      () => {
        if (this.next === next) next.folder = "";
      },
    );
  }

  forRecording(summary: RecordingSummary): Next | null {
    return this.next && prefetchMatches(this.next, summary) ? this.next : null;
  }

  draw(on = this.on) {
    this.on = on;
    const socket = this.live.socket;
    this.ui.upNext = upNextCard(
      this.value,
      this.lastValue,
      on,
      socket ? socket.serverNow() : Date.now(),
    );
  }

  info() {
    const next = this.next;
    const value = this.value;
    return {
      value: value && {
        hash: value.hash,
        difficulty: value.difficulty,
        startsAt: value.startsAt,
        requestedBy: value.requestedBy && value.requestedBy.name,
      },
      next: next && {
        key: next.key,
        folder: next.folder === undefined ? null : !!next.folder,
        scene: next.scene,
        pack: next.pack,
      },
      shown: !!this.ui.upNext,
      stats: this.stats,
    };
  }
}
