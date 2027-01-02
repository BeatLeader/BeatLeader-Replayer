// How far behind a TA live stream playback stays (./live-buffer.ts): learned from chunk arrivals, ignoring the page's
// own hitches, and started over after a silence.
import assert from "node:assert/strict";
import { test } from "node:test";
import { LiveBuffer } from "./live-buffer.ts";

const CHUNK = 0.25;

// Chunks every quarter second, each moving the edge a quarter second; `late` delays some of them
function stream(
  buffer: LiveBuffer,
  count: number,
  {
    from = 0,
    rate = 1,
    late = new Map<number, number>(),
    hitched = new Set<number>(),
  } = {},
) {
  for (let i = 0; i < count; i++) {
    const at = from + i * CHUNK + (late.get(i) ?? 0);
    buffer.arrive((i + 1) * CHUNK * rate, null, at, hitched.has(i));
  }
}

test("guesses until enough chunks have arrived", () => {
  const buffer = new LiveBuffer();
  stream(buffer, 3);

  assert.equal(buffer.measured, false);
  assert.equal(buffer.delay(), 0.8);
  assert.equal(buffer.target(1, 1), null);
});

test("chunks on time keep the delay near the chunk interval", () => {
  const buffer = new LiveBuffer();
  stream(buffer, 40);

  assert.ok(Math.abs(buffer.delay() - (CHUNK + 0.3)) < 1e-9);

  // The target follows the edge's best latency less the delay
  const now = 39 * CHUNK;
  assert.ok(
    Math.abs(buffer.target(1, now)! - (40 * CHUNK - buffer.delay())) < 1e-9,
  );
});

test("a late chunk raises the delay, a hitch of the page does not", () => {
  const late = new LiveBuffer();
  stream(late, 40, { late: new Map([[20, 0.8]]) });
  assert.ok(late.delay() > 1);

  const hitch = new LiveBuffer();
  stream(hitch, 40, { late: new Map([[20, 0.8]]), hitched: new Set([20]) });
  assert.ok(Math.abs(hitch.delay() - (CHUNK + 0.3)) < 1e-9);
});

test("late cuts raise the delay", () => {
  const buffer = new LiveBuffer();
  stream(buffer, 40);
  buffer.arrive(10.25, 9.4, 40 * CHUNK, false);

  assert.ok(Math.abs(buffer.delay() - (0.85 + 0.3)) < 1e-9);
});

test("a silence starts the measurement again", () => {
  const buffer = new LiveBuffer();
  stream(buffer, 40, { late: new Map([[20, 0.8]]) });
  stream(buffer, 3, { from: 40 * CHUNK + 5 });

  assert.equal(buffer.measured, false);
  assert.equal(buffer.delay(), 0.8);
});

test("song seconds at a faster song speed", () => {
  const buffer = new LiveBuffer();
  stream(buffer, 40, { rate: 1.5 });

  assert.ok(Math.abs(buffer.delay(1.5) - (CHUNK * 1.5 + 0.3)) < 1e-9);
});

test("the delay stays within its bounds", () => {
  const steady = new LiveBuffer();
  for (let i = 0; i < 40; i++)
    steady.arrive((i + 1) * 0.01, null, i * 0.01, false);
  assert.equal(steady.delay(), 0.35);

  const starved = new LiveBuffer();
  stream(starved, 40, { late: new Map([[20, 2.9]]) });
  assert.ok(starved.delay() <= 4);
});
