// Animation frames don't wait for WebGPU work: on a GPU that can't keep up, frames queue behind it without end, each
// shown that much later than the song, and the browser's own drawing of the page waits behind them too. So a frame
// waits (at most MAX_WAIT_MS) while the GPU is behind.
const MAX_WAIT_MS = 250;

// A skipped animation frame can cost far more than the GPU needs to catch up (an estimated 12 ms in Chrome without
// vsync), and a fast GPU is through a few frames long before that. So a short queue only counts as behind once its
// oldest frame is this old: five frames at 240 Hz, while at 60 Hz the third one already is.
const LATE_MS = 20;

export interface QueueLimit {
  // unfinished frames that are always fine
  ahead: number;
  // and that are too many however new they are; 0 is no limit
  most: number;
}

export function queueLimit({
  safari,
  firefox,
}: {
  safari: boolean;
  firefox: boolean;
}): QueueLimit {
  if (safari) return { ahead: 1, most: 1 };
  // Firefox reports finished work at its next submit or a 100 ms poll: a page waiting for that would stand still
  if (firefox) return { ahead: 0, most: 0 };
  return { ahead: 2, most: 8 };
}

export class GpuQueue {
  readonly limit: QueueLimit;
  // the animation frames skipped so far (without vsync, the frames that waited)
  held = 0;
  #since: number | null = null;

  constructor(limit: QueueLimit) {
    this.limit = limit;
  }

  // Whether this animation frame is skipped, `pending` earlier ones being on the GPU, the oldest for `oldest` ms.
  full(pending: number, oldest: number, now: number): boolean {
    const behind = this.behind(pending, oldest, now);
    if (behind) this.held++;
    return behind;
  }

  // The same for a frame that waits without skipping any.
  behind(pending: number, oldest: number, now: number): boolean {
    const { ahead, most } = this.limit;
    if (most && (pending > most || (pending > ahead && oldest >= LATE_MS))) {
      this.#since ??= now;
      if (now - this.#since < MAX_WAIT_MS) return true;
    }
    this.#since = null;
    return false;
  }
}

// Slow whatever the reason given, for a browser that doesn't tell when the GPU is behind (Firefox); and where the frames
// waited for it, so that a frame rate limit or a slow display never counts.
const SLOW_FRAME_MS = 40;
const SLOW_HELD_FRAME_MS = 1000 / 45;

export interface FrameCost {
  dt: number;
  cpu: number;
  ui: number;
  held: number;
}

// Whether the last second's frames (the newest last) are slow for the GPU's sake, not the page's own work.
export function gpuBound(frames: readonly FrameCost[]): boolean {
  const recent: FrameCost[] = [];
  let total = 0;
  for (let i = frames.length - 1; i >= 0 && total < 1000; i--) {
    total += frames[i].dt;
    recent.push(frames[i]);
  }
  if (recent.length < 5) return false;
  const median = (a: number[]) => a.sort((x, y) => x - y)[a.length >> 1];
  const dt = median(recent.map((f) => f.dt));
  if (median(recent.map((f) => f.cpu + f.ui)) * 4 > dt) return false;
  // on a 60 Hz display a GPU just under 45 fps makes every third frame or so wait
  const waited = recent.filter((f) => f.held > 0).length;
  return (
    dt >= SLOW_FRAME_MS ||
    (total / recent.length >= SLOW_HELD_FRAME_MS && waited * 4 >= recent.length)
  );
}
