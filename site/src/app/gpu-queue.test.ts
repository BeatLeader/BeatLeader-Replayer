// When the frame loops wait for the GPU (./gpu-queue.ts).
import assert from "node:assert/strict";
import { test } from "node:test";
import { gpuBound, GpuQueue, queueLimit } from "./gpu-queue.ts";

const CHROMIUM = { safari: false, firefox: false };
const LIMIT = queueLimit(null, CHROMIUM);

// `ticks` animation frames `tickMs` apart, on a GPU taking `gpuMs` a frame and reporting it `reportMs` later: the
// longest queue, how far behind the GPU it was at most once settled, and the frames drawn
function run(
  limit: { ahead: number; most: number },
  { ticks = 5000, tickMs = 1, gpuMs = 1, reportMs = 0 },
) {
  const queue = new GpuQueue(limit);
  let sent: { at: number; done: number }[] = [];
  let free = 0;
  let most = 0;
  let behindMs = 0;
  let drawn = 0;
  for (let i = 1; i <= ticks; i++) {
    const now = i * tickMs;
    sent = sent.filter((f) => f.done + reportMs > now);
    if (queue.full(sent.length, sent.length ? now - sent[0].at : 0, now))
      continue;
    free = Math.max(now, free) + gpuMs;
    sent.push({ at: now, done: free });
    drawn++;
    most = Math.max(most, sent.length);
    if (i > ticks / 2) behindMs = Math.max(behindMs, free - now);
  }
  return { most, behindMs, drawn, held: queue.held };
}

test("each browser's limit, and the URL's over it", () => {
  const count = (n: number) => ({ ahead: n, most: n });
  assert.deepEqual(LIMIT, { ahead: 2, most: 8 });
  assert.deepEqual(
    queueLimit(null, { safari: true, firefox: false }),
    count(1),
  );
  assert.deepEqual(
    queueLimit(null, { safari: false, firefox: true }),
    count(0),
  );
  assert.deepEqual(queueLimit("0", CHROMIUM), count(0));
  assert.deepEqual(queueLimit("4", CHROMIUM), count(4));
  assert.deepEqual(queueLimit("", CHROMIUM), LIMIT);
  assert.deepEqual(queueLimit("fast", CHROMIUM), LIMIT);
});

test("a slow GPU keeps a short queue and stays busy", () => {
  // 100 fps at 240 Hz, 40 fps at 60 Hz, and 100 fps without vsync
  for (const [tickMs, gpuMs] of [
    [1000 / 240, 10],
    [1000 / 60, 25],
    [1, 10],
  ]) {
    const limited = run(LIMIT, { tickMs, gpuMs });
    const could = (5000 * tickMs) / gpuMs;
    assert.ok(limited.most <= 9, `${limited.most} queued`);
    assert.ok(limited.behindMs <= 4 * gpuMs, `${limited.behindMs} ms behind`);
    assert.ok(limited.drawn >= could * 0.99, `${limited.drawn} of ${could}`);
    assert.ok(run(queueLimit("0", CHROMIUM), { tickMs, gpuMs }).most > 1000);
  }
});

test("a fast GPU whose reports take a few ms is not waited for", () => {
  const fast = { tickMs: 1.6, gpuMs: 1.5, reportMs: 6 };
  assert.equal(run(LIMIT, fast).held, 0);
  assert.ok(run(queueLimit("2", CHROMIUM), fast).held > 0);
  assert.equal(
    run(LIMIT, { tickMs: 1000 / 240, gpuMs: 2, reportMs: 12 }).held,
    0,
  );
});

test("a frame waits 250 ms at most, then the next wait starts over", () => {
  const queue = new GpuQueue(LIMIT);
  assert.equal(queue.full(3, 19, 1000), false);
  assert.equal(queue.full(3, 20, 1000), true);
  assert.equal(queue.full(9, 0, 1249), true);
  assert.equal(queue.full(3, 300, 1250), false);
  assert.equal(queue.full(3, 300, 1251), true);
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
