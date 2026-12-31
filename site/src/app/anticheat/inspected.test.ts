// What the Inspect panel says about an anticheat file (./inspected.ts).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { AnticheatFile } from "./container.ts";
import { findingsOf, inspectedOf } from "./inspected.ts";

const tarf = (n: number) => new Uint8Array([n]);

const comparison = (json: Record<string, unknown>): AnticheatFile => ({
  kind: "comparison",
  json,
  recordings: [tarf(0), tarf(1)],
});

test("a report: its play, its summary and its findings", () => {
  const inspected = inspectedOf({
    kind: "report",
    json: {
      replay: {
        source: "beatleader",
        playerName: "Player",
        song: "Song",
        difficulty: "ExpertPlus",
        accuracy: 0.9512,
        hmd: "Quest 3",
      },
      summary: "1 finding.",
      findings: [
        {
          id: "outside",
          severity: "critical",
          title: "Cuts outside the hitbox",
          markTotal: 40,
          marks: [
            { kind: "note", time: 3, hand: 1, label: "the blade missed" },
            { kind: "note" },
          ],
        },
      ],
    },
    recordings: [tarf(0)],
  });
  assert.equal(inspected.title, "Song · Expert+");
  assert.equal(inspected.summary, "1 finding.");
  const [recording] = inspected.recordings;
  assert.equal(recording.name, "Player");
  assert.equal(recording.detail, "BeatLeader · 95.12% · Quest 3");
  const [finding] = recording.findings;
  assert.equal(finding.total, 40);
  assert.equal(finding.marks.length, 1, "a mark without a time is left out");
  assert.equal(finding.marks[0].label, "The blade missed");
  assert.equal(finding.marks[0].end, 3);
});

test("two recordings of one play: the sabers play, the hands stand beside them", () => {
  const inspected = inspectedOf(
    comparison({
      map: { song: "Song", difficulty: "Easy" },
      players: [
        { source: "scoresaber", recorded: "hands" },
        { source: "beatleader", recorded: "sabers" },
      ],
      recordings: {
        hands: 0,
        sabers: 1,
        verdict: "movedAtCuts",
        cuts: { checked: 534, moved: 38, maxMm: 122, offPlane: 12 },
        perHand: [{ maxMm: 77.7 }, { maxMm: 173 }],
      },
    }),
  );
  assert.equal(inspected.samePlay, true);
  assert.equal(inspected.main, 1);
  assert.deepEqual(
    inspected.recordings.map(({ name, detail }) => [name, detail]),
    [
      ["ScoreSaber", "Hand positions"],
      ["BeatLeader", "Saber positions"],
    ],
  );
  assert.deepEqual(inspected.facts, [
    ["Cuts away from the hand", "38 of 534"],
    ["Furthest at a cut", "12.2 cm"],
    ["Cuts off the hand's plane", "12"],
    ["Left tip, furthest", "77.7 mm"],
    ["Right tip, furthest", "17.3 cm"],
  ]);
});

test("several players: who they are and how close their pairs come", () => {
  const inspected = inspectedOf(
    comparison({
      title: "Two accounts",
      players: [{ playerName: "One" }, { playerName: "Two" }],
      pairs: [{ a: 0, b: 1, closerThan: 0.997 }],
    }),
  );
  assert.equal(inspected.samePlay, false);
  assert.equal(inspected.main, 0);
  assert.equal(inspected.title, "Two accounts");
  assert.deepEqual(inspected.facts, [
    ["One and Two", "closer than 99.7% of pairs"],
  ]);
});

test("reads files with fields missing or of another type", () => {
  assert.equal(inspectedOf(comparison({})).title, "Comparison");
  assert.equal(
    inspectedOf(comparison({ recordings: { sabers: 9 } })).main,
    1,
    "a recording the file doesn't hold can't play",
  );
  const cut = inspectedOf({ kind: "cut", json: null, recordings: [tarf(0)] });
  assert.equal(cut.recordings.length, 1);
  assert.deepEqual(findingsOf("none"), []);
  const [finding] = findingsOf([{ severity: "odd", marks: [null, 4] }]);
  assert.equal(finding.severity, "info");
  assert.equal(finding.title, "Finding");
  assert.deepEqual(finding.marks, []);
});

test("leaves out the cuts that only came close to a limit", () => {
  const findings = findingsOf([
    { title: "Slowest cuts", aid: true, marks: [] },
    { title: "Cuts outside the hitbox", marks: [] },
  ]);
  assert.deepEqual(
    findings.map(({ title }) => title),
    ["Cuts outside the hitbox"],
  );
});
