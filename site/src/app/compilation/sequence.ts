// Plays a compilation's clips one after another: one load per clip, from its start to its end.
import type { Clip, Compilation } from "./bkmc.ts";

export interface ClipLoad {
  started: boolean;
  finished: boolean;
}

export interface SequenceActions {
  open(clip: Clip, index: number, time: number): ClipLoad | null;
  // the page's load now; another one means something else was opened
  current(): ClipLoad | null;
  time(): number;
  pause(): void;
  changed(index: number, clip: Clip): void;
  ended(): void;
}

export interface SequenceState {
  index: number;
  count: number;
  id: string;
  kind: string;
  // seconds into the clip, and its length
  time: number;
  duration: number;
  progress: number;
  loop: boolean;
  ended: boolean;
}

export class Sequence {
  readonly actions: SequenceActions;
  compilation: Compilation | null = null;
  index = -1;
  load: ClipLoad | null = null;
  loop = true;
  ended = false;

  constructor(actions: SequenceActions) {
    this.actions = actions;
  }

  get active(): boolean {
    return !!this.compilation;
  }

  play(compilation: Compilation, { clip = 0, loop = true } = {}) {
    this.compilation = compilation;
    this.loop = loop;
    this.go(Math.min(Math.max(0, clip), compilation.clips.length - 1));
  }

  // `time`: seconds into the clip
  go(index: number, time = 0) {
    const compilation = this.compilation;
    if (!compilation) throw new Error("no compilation is playing");
    if (
      !Number.isInteger(index) ||
      index < 0 ||
      index >= compilation.clips.length
    )
      throw new Error(`clip must be 0..${compilation.clips.length - 1}`);
    const clip = compilation.clips[index];
    this.index = index;
    this.ended = false;
    this.actions.changed(index, clip);
    const start = clip.info.start + Math.max(0, time);
    this.load = this.actions.open(clip, index, Math.min(start, clip.info.end));
  }

  next() {
    const compilation = this.compilation;
    if (!compilation) return;
    if (this.index + 1 < compilation.clips.length) this.go(this.index + 1);
    else if (this.loop) this.go(0);
    else {
      this.ended = true;
      this.actions.pause();
      this.actions.ended();
    }
  }

  tick() {
    const compilation = this.compilation;
    const load = this.load;
    if (!compilation || !load || this.ended) return;
    if (this.actions.current() !== load) {
      this.stop();
      return;
    }
    if (!load.started) return;
    const clip = compilation.clips[this.index];
    if (load.finished || this.actions.time() >= clip.info.end - 0.01)
      this.next();
  }

  stop() {
    this.compilation = null;
    this.load = null;
    this.index = -1;
    this.ended = false;
  }

  state(): SequenceState | null {
    const compilation = this.compilation;
    if (!compilation || this.index < 0) return null;
    const { info } = compilation.clips[this.index];
    const duration = info.end - info.start;
    const time = this.ended
      ? duration
      : Math.min(duration, Math.max(0, this.actions.time() - info.start));
    return {
      index: this.index,
      count: compilation.clips.length,
      id: info.id,
      kind: info.kind,
      time,
      duration,
      progress: duration > 0 ? time / duration : 0,
      loop: this.loop,
      ended: this.ended,
    };
  }
}
