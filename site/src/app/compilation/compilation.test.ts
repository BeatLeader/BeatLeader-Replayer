// Moment compilations (./bkmc.ts) and their playback order (./sequence.ts).
import assert from "node:assert/strict";
import { test } from "node:test";
import { buildCompilation, parseCompilation } from "./bkmc.ts";
import { Sequence, type ClipLoad } from "./sequence.ts";

const recording = (n: number) => new Uint8Array([0x54, 0x41, 0x52, 0x46, n]);

function sample(count = 3) {
  return buildCompilation(
    {
      title: "Match 12",
      beatkhana: { matchId: "m" },
      clips: Array.from({ length: count }, (_, i) => ({
        id: `c${i}`,
        kind: i === 1 ? "badCut" : "miss",
        time: 10 + i * 20,
        start: 6 + i * 20,
        end: 12 + i * 20,
        player: { id: "7656", name: "Player" },
        ...(i === 2 ? { settings: { hidePlatform: true } } : {}),
      })),
    },
    Array.from({ length: count }, (_, i) => recording(i)),
  );
}

test("reads the manifest and each clip's recording", () => {
  const compilation = parseCompilation(sample());
  assert.equal(compilation.title, "Match 12");
  assert.deepEqual(compilation.meta, { beatkhana: { matchId: "m" } });
  assert.equal(compilation.clips.length, 3);
  assert.deepEqual(
    compilation.clips.map((clip) => [
      clip.info.id,
      clip.info.kind,
      clip.tarf[4],
    ]),
    [
      ["c0", "miss", 0],
      ["c1", "badCut", 1],
      ["c2", "miss", 2],
    ],
  );
  assert.equal("replay" in compilation.clips[0].info, false);
  assert.deepEqual(compilation.clips[2].settings, { hidePlatform: true });
  assert.deepEqual(compilation.clips[0].info.player, {
    id: "7656",
    name: "Player",
  });
});

test("refuses broken files", () => {
  const bytes = sample();
  assert.throws(() => parseCompilation(bytes.subarray(0, 8)), /cut off/);
  assert.throws(
    () => parseCompilation(new Uint8Array([1, 2, 3, 4, 5])),
    /not a moment compilation/,
  );
  const newer = bytes.slice();
  newer[4] = 2;
  assert.throws(() => parseCompilation(newer), /version 2/);
  assert.throws(
    () => parseCompilation(bytes.subarray(0, bytes.length - 1)),
    /outside the file/,
  );
  const backwards = buildCompilation(
    { clips: [{ id: "a", time: 5, start: 8, end: 4 }] },
    [recording(0)],
  );
  assert.throws(() => parseCompilation(backwards), /ends before it starts/);
  const twice = buildCompilation(
    {
      clips: [
        { id: "a", time: 1, start: 0, end: 2 },
        { id: "a", time: 1, start: 0, end: 2 },
      ],
    },
    [recording(0), recording(1)],
  );
  assert.throws(() => parseCompilation(twice), /repeats the id a/);
});

function sequence(loop: boolean) {
  const opened: Array<{ index: number; time: number }> = [];
  const changes: number[] = [];
  let load: ClipLoad | null = null;
  let time = 0;
  let ended = 0;
  let paused = 0;
  const seq = new Sequence({
    open: (_clip, index, at) => {
      opened.push({ index, time: at });
      time = at;
      load = { started: true, finished: false };
      return load;
    },
    current: () => load,
    time: () => time,
    pause: () => paused++,
    changed: (index) => changes.push(index),
    ended: () => ended++,
  });
  seq.play(parseCompilation(sample()), { loop });
  return {
    seq,
    opened,
    changes,
    setTime: (t: number) => (time = t),
    replace: () => (load = { started: true, finished: false }),
    ended: () => ended,
    paused: () => paused,
  };
}

test("plays every clip from its start to its end, then stops", () => {
  const s = sequence(false);
  assert.deepEqual(s.opened, [{ index: 0, time: 6 }]);
  s.setTime(9);
  s.seq.tick();
  assert.deepEqual(s.seq.state(), {
    index: 0,
    count: 3,
    id: "c0",
    kind: "miss",
    time: 3,
    duration: 6,
    progress: 0.5,
    loop: false,
    ended: false,
  });
  s.setTime(12);
  s.seq.tick();
  s.setTime(32);
  s.seq.tick();
  s.setTime(52);
  s.seq.tick();
  assert.deepEqual(
    s.opened.map((o) => o.index),
    [0, 1, 2],
  );
  assert.deepEqual(s.changes, [0, 1, 2]);
  assert.equal(s.ended(), 1);
  assert.equal(s.paused(), 1);
  assert.equal(s.seq.state()!.ended, true);
  assert.equal(s.seq.state()!.progress, 1);
});

test("loops back to the first clip and jumps on request", () => {
  const s = sequence(true);
  s.seq.go(2, 1.5);
  assert.deepEqual(s.opened.at(-1), { index: 2, time: 47.5 });
  s.setTime(52);
  s.seq.tick();
  assert.deepEqual(s.opened.at(-1), { index: 0, time: 6 });
  assert.equal(s.ended(), 0);
  assert.throws(() => s.seq.go(3), /clip must be 0..2/);
});

test("stops when something else is opened", () => {
  const s = sequence(true);
  s.replace();
  s.seq.tick();
  assert.equal(s.seq.active, false);
  assert.equal(s.seq.state(), null);
});
