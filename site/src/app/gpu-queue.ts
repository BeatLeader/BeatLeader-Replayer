// Animation frames don't wait for WebGPU work: on a GPU that can't keep up, frames queue behind it without end, each
// shown that much later than the song, and the browser's own drawing of the page waits behind them too. So a frame
// waits (at most MAX_WAIT_MS) until at most `ahead` earlier ones are still on the GPU.
const MAX_WAIT_MS = 250;

// `asked`: the URL's `gpuQueue`; 0 is no limit.
export function framesAhead(
  asked: string | null,
  { safari, firefox }: { safari: boolean; firefox: boolean },
): number {
  if (asked && /^\d+$/.test(asked)) return Number(asked);
  if (safari) return 1;
  // Firefox reports finished work at its next submit or a 100 ms poll: a page waiting for that would stand still
  if (firefox) return 0;
  // three frames in flight, as a swapchain allows: fewer would starve a fast GPU, whose reports take a few ms
  return 2;
}

export class GpuQueue {
  readonly ahead: number;
  // the animation frames skipped so far
  held = 0;
  #since: number | null = null;

  constructor(ahead: number) {
    this.ahead = ahead;
  }

  // Whether this animation frame is skipped, `pending` earlier ones being on the GPU.
  full(pending: number, now: number): boolean {
    if (this.ahead && pending > this.ahead) {
      this.#since ??= now;
      if (now - this.#since < MAX_WAIT_MS) {
        this.held++;
        return true;
      }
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
