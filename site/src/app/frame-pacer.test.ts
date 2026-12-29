// When the frame loops draw, with vsync and without (./frame-pacer.ts).
import assert from "node:assert/strict";
import { test } from "node:test";
import { FramePacer } from "./frame-pacer.ts";
import { GpuQueue, queueLimit } from "./gpu-queue.ts";

interface Browser {
  // a display's refresh; null is Chromium without vsync
  refreshMs: number | null;
  // the page's own work per drawn frame
  cpuMs: number;
  gpuMs: number;
  // a limit's frame interval, 0 for none
  intervalMs: number;
  // how late timers are
  timerLateMs?: number;
}

const SKIP_MS = 12.5;

// The frame loop for `ms` in such a browser: when it drew, the pacer and its queue.
function run(browser: Browser, ms = 4000) {
  const { refreshMs, cpuMs, gpuMs, intervalMs, timerLateMs = 1 } = browser;
  let now = 0;
  let drew = true;
  let frameEnd = 0;
  let gpuFree = 0;
  let sent: { at: number; done: number }[] = [];
  let task: { at: number; run: () => void } | null = null;
  const at = (time: number, run: () => void) => {
    assert.equal(task, null, "one thing at a time");
    task = { at: time, run };
  };
  const queue = new GpuQueue(queueLimit({ safari: false, firefox: false }));
  const pacer = new FramePacer(
    queue,
    () => {
      sent = sent.filter((f) => f.done > now);
      return {
        pending: sent.length,
        oldest: sent.length ? now - sent[0].at : 0,
      };
    },
    {
      // a look at the clock takes a moment, so waiting it out ends
      now: () => (now += 0.001),
      animationFrame(callback) {
        const next = refreshMs
          ? (Math.floor(now / refreshMs + 1e-6) + 1) * refreshMs
          : now + (drew ? 0.1 : SKIP_MS);
        // without vsync the time given is from before the page's wait
        const given = refreshMs ? next : frameEnd;
        at(next, () => callback(drew ? given : next));
      },
      timer: (callback, wait) => at(now + wait + timerLateMs, callback),
      soon: (callback) => at(now + 0.05, callback),
    },
  );
  const drawn: number[] = [];
  let due = 0;
  const loop = (time: number) => {
    if (intervalMs && !due) due = time;
    drew = pacer.draws(time, intervalMs ? due : 0);
    if (drew) {
      drawn.push(time);
      if (intervalMs)
        due +=
          Math.max(1, Math.floor((time - due) / intervalMs) + 1) * intervalMs;
      now += cpuMs;
      gpuFree = Math.max(now, gpuFree) + gpuMs;
      sent.push({ at: now, done: gpuFree });
    }
    frameEnd = now;
    pacer.next(loop, intervalMs ? due : 0);
  };
  pacer.next(loop, 0);
  while (now < ms) {
    const { at: time, run } = task!;
    task = null;
    now = Math.max(now, time);
    run();
  }
  const settled = drawn.filter((time) => time > ms / 2);
  const gaps = settled.slice(1).map((time, i) => time - settled[i]);
  return {
    pacer,
    queue,
    fps: settled.length / (ms / 2000),
    longest: Math.max(...gaps),
    shortest: Math.min(...gaps),
  };
}

test("without vsync, a limit of 240 gives an even 240", () => {
  for (const timerLateMs of [0.2, 1, 1.9]) {
    const { pacer, fps, longest, shortest } = run({
      refreshMs: null,
      cpuMs: 1.5,
      gpuMs: 1,
      intervalMs: 1000 / 240,
      timerLateMs,
    });
    assert.equal(pacer.unsynced, true);
    assert.ok(Math.abs(fps - 240) <= 1, `${fps} fps`);
    assert.ok(longest < 4.6 && shortest > 3.7, `${shortest} to ${longest} ms`);
  }
});

test("without vsync, waiting for the GPU is no longer than the GPU takes", () => {
  const { pacer, queue, fps, longest } = run({
    refreshMs: null,
    cpuMs: 1,
    gpuMs: 2,
    intervalMs: 0,
  });
  assert.equal(pacer.unsynced, true);
  assert.ok(queue.held > 0);
  assert.ok(fps > 480, `${fps} fps`);
  assert.ok(longest < 4, `${longest} ms`);
});

test("without vsync, nothing changes while no frame is held back", () => {
  const { pacer, queue } = run({
    refreshMs: null,
    cpuMs: 1.5,
    gpuMs: 1,
    intervalMs: 0,
  });
  assert.equal(pacer.unsynced, false);
  assert.equal(queue.held, 0);
});

test("with vsync, frames are skipped as before", () => {
  for (const [hz, limit, gpuMs, expected] of [
    [240, 60, 1, 60],
    [240, 240, 1, 240],
    [60, 30, 1, 30],
    [144, 100, 1, 100],
    [240, 0, 1, 240],
    [240, 0, 10, 100],
    [60, 0, 25, 40],
  ]) {
    const { pacer, fps } = run({
      refreshMs: 1000 / hz,
      cpuMs: 1,
      gpuMs,
      intervalMs: limit && 1000 / limit,
    });
    const name = `${hz} Hz, limit ${limit}, ${gpuMs} ms: ${fps} fps`;
    assert.equal(pacer.unsynced, false, name);
    assert.ok(Math.abs(fps - expected) <= expected * 0.02 + 1, name);
  }
});

test("a few late animation frames are not taken for a browser without vsync", () => {
  const queue = new GpuQueue(queueLimit({ safari: false, firefox: false }));
  const pacer = new FramePacer(queue, () => null);
  let now = 0;
  for (let i = 0; i < 40; i++) {
    pacer.draws((now += 4), 0);
    // seven of eight skips are slow
    pacer.draws((now += 4), now + 100);
    pacer.draws((now += i % 8 ? 30 : 4), 0);
  }
  assert.equal(pacer.unsynced, false);
});
