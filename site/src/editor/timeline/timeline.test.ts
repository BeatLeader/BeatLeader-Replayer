import assert from "node:assert/strict";
import test from "node:test";
import type { Kind, Obj } from "../state/model.ts";
import { attach, moveLabel, moveLimits, shifted, type Moving } from "./drag.ts";
import { cellAt, hitAt, keyHitAt } from "./hit-test.ts";
import { cellY, visible, type Grid, type Hit, type KeyHit } from "./layout.ts";

const GRID: Grid = { header: 114, row: 18, lane: 57 };

const obj = (fields: Partial<Obj>): Obj => ({ id: 0, b: 0, ...fields }) as Obj;

test("a Notes cell's row and back", () => {
  for (let x = 0; x < 4; x++)
    for (let y = 0; y < 3; y++)
      assert.deepEqual(cellAt(GRID, cellY(GRID, x, y) + GRID.row / 2), [x, y]);
  assert.equal(cellAt(GRID, GRID.header - 1), null);
  assert.equal(cellAt(GRID, GRID.header + 4 * GRID.lane), null);
  assert.equal(cellY(GRID, 5, -1), cellY(GRID, 3, 0));
});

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

test("a move drag: what goes along and how far it may go", () => {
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
  assert.deepEqual(moveLimits(moving, true), {
    dbMin: -1,
    dc0: -0,
    dc1: 2,
    dl0: -1,
    dl1: 0,
  });
  const wall = obj({ id: 2, b: 4, x: 1, y: 0, w: 2 });
  const walls = new Map<string, Moving>([
    ["wall:2", { kind: "wall", obj: wall, head: true, tail: true }],
  ]);
  assert.deepEqual(moveLimits(walls, true), {
    dbMin: -4,
    dc0: -1,
    dc1: 1,
    dl0: -0,
    dl1: 2,
  });
  assert.deepEqual(
    shifted(moving.get("arc:5")!, 0.5, 1, -1),
    obj({ id: 5, b: 1.5, x: 1, y: 1, tb: 3, tx: 1, ty: 0 }),
  );
});

test("a move drag's label", () => {
  const drag = (db: number, dc: number, dl: number, selected: number) =>
    moveLabel({
      type: "move",
      x0: 0,
      y0: 0,
      cell0: null,
      moving: new Map(),
      selected,
      db,
      dc,
      dl,
      dbMin: 0,
      dc0: 0,
      dc1: 0,
      dl0: 0,
      dl1: 0,
      started: true,
      click: null,
    });
  assert.equal(
    drag(1, -2, 1, 3),
    "Move 3 objects: +1 beat, 2 columns left, 1 row up",
  );
  assert.equal(drag(-0.25, 0, 0, 1), "Move 1 object: -0.25 beats");
  assert.equal(drag(0, 0, 0, 2), "Move 2 objects: no change");
});
