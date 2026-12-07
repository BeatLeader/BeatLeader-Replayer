// A map pool: the ordinary preview loader and one Song at a time, only the active map loaded.
import type { Showcase as ShowcaseConfig, ShowcaseMap } from "./embed.ts";

export interface ShowcaseLoad {
  started: boolean;
  finished: boolean;
}

export interface ShowcaseActions {
  open(
    map: ShowcaseMap,
    lightshow: boolean,
  ): Promise<{ load: ShowcaseLoad; replayAvailable?: boolean | null } | null>;
  pause(): void;
  time(): number;
  duration(): number;
  changed(current: {
    index: number;
    map: ShowcaseMap;
    count: number;
    replayAvailable?: boolean | null;
  }): void;
}

export class Showcase {
  actions: ShowcaseActions;
  config: ShowcaseConfig | null = null;
  index = -1;
  load: ShowcaseLoad | null = null;

  constructor(actions: ShowcaseActions) {
    this.actions = actions;
  }

  configure(config: ShowcaseConfig) {
    this.config = config;
    this.index = -1;
    this.next();
  }

  next() {
    const config = this.config;
    if (!config) return;
    let next = this.index + 1;
    if (next >= config.maps.length) {
      if (config.loop === false) {
        this.stop();
        this.actions.pause();
        return;
      }
      next = 0;
    }
    this.index = next;
    const map = config.maps[next];
    this.load = null;
    this.actions.changed({ index: next, map, count: config.maps.length });
    Promise.resolve(this.actions.open(map, config.mode === "lightshow")).then(
      (opened) => {
        if (this.config !== config || this.index !== next || !opened) return;
        this.load = opened.load;
        if (opened.replayAvailable !== undefined)
          this.actions.changed({
            index: next,
            map,
            count: config.maps.length,
            replayAvailable: opened.replayAvailable,
          });
      },
    );
  }

  tick() {
    if (!this.config || !this.load || !this.load.started) return;
    const map = this.config.maps[this.index];
    const end =
      map.duration === undefined
        ? this.actions.duration()
        : (map.start || 0) + map.duration;
    if (this.load.finished || (end > 0 && this.actions.time() >= end - 0.02))
      this.next();
  }

  stop() {
    this.config = null;
    this.load = null;
  }
  state(): { index: number; count: number; mode: string } | null {
    return this.config
      ? {
          index: this.index,
          count: this.config.maps.length,
          mode: this.config.mode || "preview",
        }
      : null;
  }
}
