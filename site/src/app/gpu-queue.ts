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
