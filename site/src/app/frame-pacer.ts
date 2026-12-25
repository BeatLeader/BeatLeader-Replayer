// When the frame loops draw: a frame rate limit and the GPU (./gpu-queue.ts) can hold a frame back.
import type { GpuQueue } from "./gpu-queue.ts";

// How early an animation frame may be drawn.
const SLACK_MS = 0.5;

// With vsync a skipped animation frame costs one refresh. Chromium without vsync takes a frame that drew nothing for an
// idle page and sends the next one some 12 to 18 ms later: a limit of 240 gives 70 to 140 fps, and every wait for the
// GPU is a stutter. Nothing done after the skip helps, so there the wait comes first and the animation frame after it.
// Known by the gaps after skipped frames: this many in a row this much longer than after a drawn one.
const SLOW_SKIPS = 8;
const SLOW_SKIP_MS = 8;
const SLOW_SKIP_RATIO = 1.5;

// A timer can be this late: it ends the wait early and the rest is waited out.
const TIMER_LATE_MS = 2;

export interface GpuState {
  pending: number;
  oldest: number;
}

export interface PacerClock {
  now(): number;
  animationFrame(callback: FrameRequestCallback): void;
  timer(callback: () => void, ms: number): void;
  // as soon as the page's other tasks had their turn
  soon(callback: () => void): void;
}

function browserClock(): PacerClock {
  let waiting: (() => void) | null = null;
  let channel: MessageChannel | null = null;
  return {
    now: () => performance.now(),
    animationFrame: (callback) => requestAnimationFrame(callback),
    timer: (callback, ms) => setTimeout(callback, ms),
    soon(callback) {
      waiting = callback;
      if (!channel) {
        channel = new MessageChannel();
        channel.port1.onmessage = () => {
          const next = waiting;
          waiting = null;
          next?.();
        };
      }
      channel.port2.postMessage(0);
    },
  };
}

export class FramePacer {
  // skipped animation frames are slow here
  unsynced = false;
  readonly #queue: GpuQueue;
  readonly #gpu: () => GpuState | null;
  readonly #clock: PacerClock;
  #last: number | null = null;
  #skipped = false;
  #drawnGap = 0;
  #slowSkips = 0;

  // `gpu` null: nothing to wait for
  constructor(
    queue: GpuQueue,
    gpu: () => GpuState | null,
    clock: PacerClock = browserClock(),
  ) {
    this.#queue = queue;
    this.#gpu = gpu;
    this.#clock = clock;
  }

  // Whether this animation frame is drawn; `due` is the limit's next frame (0: no limit).
  draws(now: number, due: number): boolean {
    this.#learn(now);
    // next() waited for both
    if (this.unsynced) return true;
    const gpu = this.#gpu();
    this.#skipped =
      (gpu !== null && this.#queue.full(gpu.pending, gpu.oldest, now)) ||
      (due > 0 && now < due - SLACK_MS);
    return !this.#skipped;
  }

  // The next animation frame.
  next(loop: FrameRequestCallback, due: number) {
    if (!this.unsynced) {
      this.#clock.animationFrame(loop);
      return;
    }
    let waited = false;
    const wait = () => {
      const left = due - this.#clock.now();
      if (left > TIMER_LATE_MS + 1) {
        this.#clock.timer(wait, left - TIMER_LATE_MS);
        return;
      }
      while (this.#clock.now() < due);
      const gpu = this.#gpu();
      if (
        gpu &&
        this.#queue.behind(gpu.pending, gpu.oldest, this.#clock.now())
      ) {
        if (!waited) this.#queue.held++;
        waited = true;
        this.#clock.soon(wait);
        return;
      }
      // the time the browser gives it is from before the wait
      this.#clock.animationFrame(() => loop(this.#clock.now()));
    };
    wait();
  }

  #learn(now: number) {
    const gap = this.#last === null ? 0 : now - this.#last;
    this.#last = now;
    if (this.unsynced) return;
    if (!this.#skipped) {
      this.#drawnGap = gap;
      return;
    }
    const slow = gap > SLOW_SKIP_MS && gap > this.#drawnGap * SLOW_SKIP_RATIO;
    this.#slowSkips = slow ? this.#slowSkips + 1 : 0;
    this.unsynced = this.#slowSkips >= SLOW_SKIPS;
  }
}
