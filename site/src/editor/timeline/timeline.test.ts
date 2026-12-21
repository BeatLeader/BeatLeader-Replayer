import assert from "node:assert/strict";
import test from "node:test";
import type { Kind, Obj } from "../state/model.ts";
import {
  attach,
  earliestShift,
  moveLabel,
  shifted,
  type Moving,
} from "./drag.ts";
import { hitAt, keyHitAt } from "./hit-test.ts";
import { visible, type Hit, type KeyHit } from "./layout.ts";

const obj = (fields: Partial<Obj>): Obj => ({ id: 0, b: 0, ...fields }) as Obj;

test("the objects in view, sorted by beat", () => {
  const list = [0, 1, 2, 3, 4, 5].map((b) => obj({ id: b, b }));
  const beats = (l: Obj[]) => l.map((o) => o.b);
  assert.deepEqual(beats(visible(list, 2, 4)), [2, 3, 4]);
  assert.deepEqual(beats(visible(list, 2, 4, 1)), [1, 2, 3, 4]);
  assert.deepEqual(beats(visible(list, 6, 9)), []);
});

test("hits: the last drawn on top; keys: the nearest mark", () => {
  const box = (kind: Kind, id: number, x0: number, x1: number): Hit => ({
    kind,
    id,
    x0,
    y0: 0,
    x1,
    y1: 10,
  });
  const hits = [box("wall", 1, 0, 100), box("note", 2, 40, 60)];
  assert.equal(hitAt(hits, 50, 5)?.id, 2);
  assert.equal(hitAt(hits, 10, 5)?.id, 1);
  assert.equal(hitAt(hits, 10, 20), null);
  const mark = (x0: number, x1: number) =>
    ({ x0, y0: 0, x1, y1: 10 }) as KeyHit;
  const marks = [mark(0, 10), mark(6, 16)];
  assert.equal(keyHitAt(marks, 7, 5), marks[0]);
  assert.equal(keyHitAt(marks, 9, 5), marks[1]);
  assert.equal(keyHitAt(marks, 30, 5), null);
});

test("a move drag: what goes along and how early it may go", () => {
  const note = obj({ id: 1, b: 1, x: 0, y: 2 });
  const moving = new Map<string, Moving>([
    ["note:1", { kind: "note", obj: note, head: true, tail: true }],
  ]);
  const lists = {
    arc: [
      obj({ id: 5, b: 1, x: 0, y: 2, tb: 3, tx: 1, ty: 0 }),
      obj({ id: 6, b: 0, x: 3, y: 0, tb: 1, tx: 0, ty: 2 }),
    ],
    chain: [obj({ id: 7, b: 1, x: 0, y: 2, tb: 2, tx: 1, ty: 1 })],
  } as Record<Kind, Obj[]>;
  attach(lists, moving);
  const ends = (key: string) => {
    const m = moving.get(key)!;
    return [m.head, m.tail];
  };
  assert.deepEqual(ends("arc:5"), [true, false]);
  assert.deepEqual(ends("arc:6"), [false, true]);
  assert.deepEqual(ends("chain:7"), [true, true]);
  assert.equal(earliestShift(moving.values()), -1);
  assert.deepEqual(
    shifted(moving.get("arc:5")!, 0.5),
    obj({ id: 5, b: 1.5, x: 0, y: 2, tb: 3, tx: 1, ty: 0 }),
  );
  assert.deepEqual(
    shifted(moving.get("chain:7")!, -0.5),
    obj({ id: 7, b: 0.5, x: 0, y: 2, tb: 1.5, tx: 1, ty: 1 }),
  );
});

test("a move drag's label", () => {
  assert.equal(moveLabel({ db: 1, selected: 3 }), "Move 3 objects: +1 beat");
  assert.equal(
    moveLabel({ db: -0.25, selected: 1 }),
    "Move 1 object: -0.25 beats",
  );
  assert.equal(moveLabel({ db: 0, selected: 2 }), "Move 2 objects: no change");
});
