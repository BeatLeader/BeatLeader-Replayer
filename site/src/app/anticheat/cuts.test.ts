// The cut list's filters, orders and steps (./cuts.ts).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  cutOfMark,
  cutTime,
  flagged,
  listed,
  neighbour,
  type Cut,
  type CutFlag,
} from "./cuts.ts";
import type { Mark } from "./inspected.ts";

interface Sample {
  gap?: number;
  flags?: CutFlag[];
  hand?: 0 | 1;
  kind?: Cut["kind"];
  frame?: number;
  line?: number;
}

function cut(event: number, time: number, sample: Sample = {}): Cut {
  const { gap, flags = [], hand = 0, kind = "good", line = 0 } = sample;
  return {
    event,
    time,
    hand,
    kind,
    flags,
    note: { time, line, layer: 0, color: hand, direction: 1, kind: "note" },
    cut: null,
    blade:
      gap === undefined
        ? null
        : {
            time: sample.frame ?? time,
            gap,
            limit: 20,
            scale: null,
            direction: null,
            placeError: null,
            turnError: null,
          },
  };
}

const cuts = [
  cut(0, 1, { gap: -40 }),
  cut(1, 2, { gap: 55, flags: ["outside"], hand: 1, frame: 2.01 }),
  cut(2, 3, { kind: "miss" }),
  cut(3, 4, { gap: 90, flags: ["outside", "slow"] }),
  cut(4, 5, { flags: ["unmatched"] }),
];
const events = (list: Cut[]) => list.map(({ event }) => event);

test("filters by flag, kind and saber", () => {
  assert.deepEqual(events(listed(cuts, "all", null, "time")), [0, 1, 2, 3, 4]);
  assert.deepEqual(events(listed(cuts, "outside", null, "time")), [1, 3]);
  assert.deepEqual(events(listed(cuts, "outside", 1, "time")), [1]);
  assert.deepEqual(events(listed(cuts, "miss", null, "time")), [2]);
});

test("orders by how far a cut is from normal, unmeasured ones last", () => {
  const order = events(listed(cuts, "all", null, "gap"));
  assert.deepEqual(order.slice(0, 3), [3, 1, 0]);
});

test("a cut without a matching frame is not a finding", () => {
  assert.deepEqual(
    cuts.filter(flagged).map(({ event }) => event),
    [1, 3],
  );
});

test("steps through the flagged cuts from the frame each was cut on", () => {
  const next = (time: number, steps: 1 | -1) =>
    neighbour(cuts, time, steps, flagged)?.event;
  assert.equal(next(0, 1), 1);
  assert.equal(next(cutTime(cuts[1]), 1), 3);
  assert.equal(next(cutTime(cuts[3]), -1), 1);
  assert.equal(next(4, 1), undefined);
});

test("finds the cut a report's mark means", () => {
  const pair = [
    cut(0, 10, { hand: 0, line: 1 }),
    cut(1, 10.01, { hand: 1, line: 2 }),
  ];
  const mark = (hand: 0 | 1, line: number | null): Mark => ({
    kind: "note",
    time: 10.005,
    end: 10.005,
    hand,
    note:
      line === null
        ? null
        : { time: 10, line, layer: 0, color: hand, direction: 1 },
    label: "",
  });
  assert.equal(cutOfMark(pair, mark(1, 2))?.event, 1);
  assert.equal(cutOfMark(pair, mark(0, null))?.event, 0);
  assert.equal(cutOfMark(pair, { ...mark(0, 1), kind: "swing" }), null);
  assert.equal(cutOfMark(pair, { ...mark(0, 1), time: 12 }), null);
});
