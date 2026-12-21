import assert from "node:assert/strict";
import test from "node:test";
import { openingDifficulty, type DiffInfo, type Kind } from "./model.ts";
import { SaveTracker } from "./save-tracker.ts";
import {
  beatToTime,
  bpmAt,
  tapBpm,
  tempoEvents,
  timeToBeat,
  type TempoRegion,
} from "./timing.svelte.ts";

const TEMPO: TempoRegion[] = [
  { beat: 0, time: 0, bpm: 120 },
  { beat: 8, time: 4, bpm: 60 },
];

test("beats and seconds across tempo regions", () => {
  assert.equal(timeToBeat(TEMPO, 2), 4);
  assert.equal(timeToBeat(TEMPO, 6), 10);
  assert.equal(beatToTime(TEMPO, 4), 2);
  assert.equal(beatToTime(TEMPO, 10), 6);
  assert.equal(bpmAt(TEMPO, 7.5), 120);
  assert.equal(bpmAt(TEMPO, 8), 60);
  for (const t of [0, 1.25, 3.75, 4, 7.5])
    assert.equal(beatToTime(TEMPO, timeToBeat(TEMPO, t)), t);
});

test("tempo events: a lead-in beat puts beat 1 on the first beat", () => {
  assert.deepEqual(tempoEvents(120, 0, []), { events: [], lead: 0 });
  assert.deepEqual(tempoEvents(120, 0.25, []), {
    events: [
      { b: 0, m: 240 },
      { b: 1, m: 120 },
    ],
    lead: 0.25,
  });
  assert.deepEqual(tempoEvents(120, 0.499, []), { events: [], lead: 0 });
  assert.deepEqual(tempoEvents(100, 0, [{ beat: 0, time: 0, bpm: 120 }]), {
    events: [{ b: 0, m: 120 }],
    lead: 0,
  });
});

test("tempo events: later regions counted from the first beat", () => {
  const regions = [
    { beat: 0, time: 1.25, bpm: 120 },
    { beat: 16, time: 9.25, bpm: 140 },
  ];
  assert.deepEqual(tempoEvents(120, 1.25, regions), {
    events: [
      { b: 0, m: 240 },
      { b: 1, m: 120 },
      { b: 19, m: 140 },
    ],
    lead: 0.25,
  });
});

test("tap tempo needs four taps", () => {
  assert.equal(tapBpm([0, 0.5, 1]), null);
  assert.equal(tapBpm([0, 0.5, 1, 1.5]), 120);
});

const diff = (characteristic: string, difficulty: string): DiffInfo => ({
  characteristic,
  difficulty,
  version: "3.3.0",
  filename: `${characteristic}${difficulty}.dat`,
  current: false,
  counts: {} as Record<Kind, number>,
});

test("the difficulty a map opens at", () => {
  const diffs = [
    diff("Standard", "Easy"),
    diff("Standard", "Expert"),
    diff("OneSaber", "Hard"),
    diff("Lawless", "ExpertPlus"),
  ];
  const name = (d: DiffInfo | undefined) =>
    d && `${d.characteristic} ${d.difficulty}`;
  const want = (difficulty: string | null, mode: string | null) => ({
    difficulty,
    mode,
    ms: null,
  });
  assert.equal(name(openingDifficulty(diffs)), "Standard Expert");
  assert.equal(
    name(openingDifficulty(diffs, want("hard", "onesaber"))),
    "OneSaber Hard",
  );
  assert.equal(
    name(openingDifficulty(diffs, want(null, "Lawless"))),
    "Lawless ExpertPlus",
  );
  assert.equal(
    name(openingDifficulty(diffs, want("expert", null))),
    "Standard Expert",
  );
  assert.equal(
    name(openingDifficulty(diffs, want("Normal", null))),
    "Standard Expert",
  );
  assert.equal(
    name(
      openingDifficulty([diff("Lawless", "Hard"), diff("OneSaber", "Easy")]),
    ),
    "OneSaber Easy",
  );
  assert.equal(openingDifficulty([]), undefined);
});

test("unsaved changes: per difficulty history states and the map info", () => {
  const at = (current: number): DiffInfo[] =>
    [diff("Standard", "Expert"), diff("Standard", "Hard")].map((d, i) => ({
      ...d,
      current: i === current,
    }));
  const t = new SaveTracker();
  t.open(at(0), 0, "info");
  assert.equal(t.changed("info"), false);
  t.note(at(0), 1);
  t.note(at(1), 0);
  assert.equal(t.changed("info"), true);
  t.save(at(1), 0, "info");
  assert.equal(t.changed("info"), false);
  t.note(at(0), 1);
  assert.equal(t.changed("info"), false);
  assert.equal(t.changed("info edited"), true);
  t.note(at(0), 2);
  assert.equal(t.changed("info"), true);
  t.note(at(0), 1);
  assert.equal(t.changed("info"), false);
  t.open(at(0), 0, "other");
  assert.equal(t.changed("other"), false);
});

test("a save point: edits made while saving stay unsaved", () => {
  const t = new SaveTracker();
  const expert: DiffInfo[] = [{ ...diff("Standard", "Expert"), current: true }];
  t.open(expert, 0, "info");
  t.note(expert, 1);
  const point = t.point(expert, 1, "info");
  t.note(expert, 2);
  t.reach(point);
  assert.equal(t.changed("info"), true);
  t.note(expert, 1);
  assert.equal(t.changed("info"), false);
});
