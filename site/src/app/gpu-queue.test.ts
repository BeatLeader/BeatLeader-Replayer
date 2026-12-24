// When the frame loops wait for the GPU (./gpu-queue.ts).
import assert from "node:assert/strict";
import { test } from "node:test";
import { framesAhead, gpuBound, GpuQueue } from "./gpu-queue.ts";

const CHROMIUM = { safari: false, firefox: false };

// The deepest queue over `ticks` animation frames `tickMs` apart, on a GPU taking `gpuMs` a frame
function deepest(ahead: number, ticks: number, tickMs: number, gpuMs: number) {
  const queue = new GpuQueue(ahead);
  let done: number[] = [];
  let most = 0;
  let drawn = 0;
  for (let i = 1; i <= ticks; i++) {
    const now = i * tickMs;
    done = done.filter((at) => at > now);
    if (queue.full(done.length, now)) continue;
    done.push(Math.max(now, done.at(-1) ?? 0) + gpuMs);
    drawn++;
    most = Math.max(most, done.length);
  }
  return { most, drawn, held: queue.held };
}

test("each browser's limit, and the URL's over it", () => {
  assert.equal(framesAhead(null, CHROMIUM), 2);
  assert.equal(framesAhead(null, { safari: true, firefox: false }), 1);
  assert.equal(framesAhead(null, { safari: false, firefox: true }), 0);
  assert.equal(framesAhead("0", CHROMIUM), 0);
  assert.equal(framesAhead("4", CHROMIUM), 4);
  assert.equal(framesAhead("", CHROMIUM), 2);
  assert.equal(framesAhead("fast", CHROMIUM), 2);
});

test("a GPU slower than the animation frames keeps a short queue and stays busy", () => {
  const limited = deepest(2, 5000, 1, 2);
  assert.equal(limited.most, 3);
  assert.ok(limited.drawn >= 2499, `${limited.drawn} drawn`);

  assert.ok(deepest(0, 5000, 1, 2).most > 2000);
});

test("a GPU that keeps up is never waited for", () => {
  assert.equal(deepest(2, 1000, 2, 1).held, 0);
});

test("a frame waits 250 ms at most, then the next wait starts over", () => {
  const queue = new GpuQueue(2);
  assert.equal(queue.full(3, 1000), true);
  assert.equal(queue.full(3, 1249), true);
  assert.equal(queue.full(3, 1250), false);
  assert.equal(queue.full(3, 1251), true);
  assert.equal(queue.held, 3);
});

// Frames `dt` ms apart, one in `every` of which waited for the GPU (0: none)
const frames = (dt: number, every: number, own = 1) =>
  Array.from({ length: 200 }, (_, i) => ({
    dt,
    cpu: own,
    ui: 0,
    held: every && i % every === 0 ? 1 : 0,
  }));

test("frames that wait for the GPU are its fault under 45 fps", () => {
  assert.equal(gpuBound(frames(30, 1)), true);
  assert.equal(gpuBound(frames(23, 3)), true);
  assert.equal(gpuBound(frames(20, 1)), false);
});

test("a frame rate limit, a slow display and the page's own work are not", () => {
  assert.equal(gpuBound(frames(1000 / 30, 0)), false);
  assert.equal(gpuBound(frames(30, 1, 20)), false);
  assert.equal(gpuBound(frames(60, 0, 40)), false);
});

test("without a word from the GPU, under 25 fps is", () => {
  assert.equal(gpuBound(frames(50, 0)), true);
  assert.equal(gpuBound(frames(50, 0).slice(0, 4)), false);
});
