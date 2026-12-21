import assert from "node:assert/strict";
import test from "node:test";
import type { Kind, Obj } from "./model.ts";
import { gridLimits, nudged, type NudgeRules } from "./nudge.ts";

const V3: NudgeRules = { v2: false, maxWallY: 2 };
const obj = (fields: Partial<Obj>): Obj => ({ id: 1, b: 4, ...fields }) as Obj;
const at = (kind: Kind, o: Obj, dx: number, dy: number, rules = V3) => {
  const n = nudged(kind, o, dx, dy, rules);
  return [n.x, n.y];
};

test("vanilla notes step one lane or layer and stay on the grid", () => {
  const note = obj({ x: 1, y: 1 });
  assert.deepEqual(at("note", note, 1, 0), [2, 1]);
  assert.deepEqual(at("note", note, 0, -1), [1, 0]);
  assert.deepEqual(at("bomb", obj({ x: 3, y: 2 }), 1, 1), [3, 2]);
  assert.deepEqual(at("note", obj({ x: 0, y: 0 }), -1, -1), [0, 0]);
});

test("an axis without a delta keeps its value", () => {
  assert.deepEqual(at("note", obj({ x: 7, y: 1 }), 0, 1), [7, 2]);
  assert.deepEqual(at("note", obj({ x: 1500, y: 2 }), 0, -1), [1500, 1]);
  assert.deepEqual(at("note", obj({ x: 2, y: 4500 }), 1, 0), [3, 4500]);
});

test("values off the grid move freely", () => {
  assert.deepEqual(at("note", obj({ x: -1, y: 3 }), -1, 1), [-2, 4]);
  assert.deepEqual(at("note", obj({ x: 4, y: -1 }), -1, 1), [3, 0]);
});

test("Mapping Extensions' precise values move 1000 a lane or layer", () => {
  assert.deepEqual(at("note", obj({ x: 1500, y: 2250 }), 1, 1), [2500, 3250]);
  assert.deepEqual(at("note", obj({ x: 2000, y: 1000 }), -1, -1), [1000, 1000]);
  assert.deepEqual(at("note", obj({ x: 1500, y: 1 }), -1, 0), [-1500, 1]);
  assert.deepEqual(at("note", obj({ x: -1500, y: 1 }), 1, 0), [1500, 1]);
  assert.deepEqual(at("note", obj({ x: -1500, y: 1 }), -1, 0), [-2500, 1]);
  assert.deepEqual(at("note", obj({ x: 1000, y: 1 }), -1, 0), [-2000, 1]);
  assert.deepEqual(at("note", obj({ x: 1, y: -1500 }), 0, -1), [1, -2500]);
});

test("Noodle coordinates move instead of the lane they replace", () => {
  const note = obj({ x: 1, y: 0, customData: { coordinates: [-0.5, 1.25] } });
  const n = nudged("note", note, 1, -1, V3);
  assert.deepEqual([n.x, n.y], [1, 0]);
  assert.deepEqual(n.customData, { coordinates: [0.5, 0.25] });
  assert.deepEqual(note.customData, { coordinates: [-0.5, 1.25] });
  const half = nudged(
    "note",
    obj({ x: 1, y: 1, customData: { coordinates: [null, 3] } }),
    1,
    1,
    V3,
  );
  assert.deepEqual(
    [half.x, half.y, half.customData],
    [2, 1, { coordinates: [null, 4] }],
  );
  const v2 = nudged(
    "wall",
    obj({ x: 0, y: 0, w: 1, h: 5, customData: { _position: [2, 0] } }),
    -1,
    0,
    { v2: true, maxWallY: 2 },
  );
  assert.deepEqual([v2.x, v2.customData], [0, { _position: [1, 0] }]);
});

test("arc and chain tails move with their heads", () => {
  const arc = obj({
    x: 0,
    y: 0,
    tx: 3,
    ty: 2,
    customData: { tailCoordinates: [1, 1] },
  });
  const n = nudged("arc", arc, 1, 1, V3);
  assert.deepEqual(
    [n.x, n.y, n.tx, n.ty, n.customData],
    [1, 1, 3, 2, { tailCoordinates: [2, 2] }],
  );
  const chain = nudged("chain", obj({ x: 1, y: 1, tx: 2, ty: 2 }), -1, -1, V3);
  assert.deepEqual([chain.x, chain.y, chain.tx, chain.ty], [0, 0, 1, 1]);
});

test("walls: their own columns, rows under the top", () => {
  const wall = (x: number, y: number, h: number) => obj({ x, y, w: 1, h });
  assert.deepEqual(at("wall", wall(11, 0, 1), 1, 0), [11, 0]);
  assert.deepEqual(at("wall", wall(-7, 0, 1), -1, 0), [-8, 0]);
  assert.deepEqual(at("wall", wall(14, 0, 1), 1, 0), [15, 0]);
  assert.deepEqual(at("wall", wall(0, 0, 5), 0, 1), [0, 0]);
  assert.deepEqual(at("wall", wall(0, 0, 3), 0, 1), [0, 1]);
  assert.deepEqual(at("wall", wall(0, 2, 1), 0, 1), [0, 2]);
  assert.deepEqual(
    at("wall", wall(0, 2, 1), 0, 1, { v2: false, maxWallY: 4 }),
    [0, 3],
  );
  assert.deepEqual(at("wall", wall(0, 1500, 1520), 0, 1), [0, 2500]);
});

test("one end of an arc moves alone", () => {
  const arc = obj({ x: 0, y: 0, tx: 3, ty: 2 });
  const head = nudged("arc", arc, 1, 1, V3, { head: true, tail: false });
  assert.deepEqual([head.x, head.y, head.tx, head.ty], [1, 1, 3, 2]);
  const tail = nudged("arc", arc, -1, -1, V3, { head: false, tail: true });
  assert.deepEqual([tail.x, tail.y, tail.tx, tail.ty], [0, 0, 2, 1]);
});

test("a group drag keeps grid values on the grid, the rest unbound", () => {
  const both = { head: true, tail: true };
  const limits = (...moving: [Kind, Partial<Obj>][]) =>
    gridLimits(
      moving.map(([kind, fields]) => ({ kind, obj: obj(fields), ...both })),
      V3,
    );
  assert.deepEqual(limits(["note", { x: 0, y: 2 }]), {
    dc0: 0,
    dc1: 3,
    dl0: -2,
    dl1: 0,
  });
  assert.deepEqual(
    limits(["chain", { x: 0, y: 2, tx: 1, ty: 1 }], ["note", { x: 2, y: 1 }]),
    { dc0: 0, dc1: 1, dl0: -1, dl1: 0 },
  );
  assert.deepEqual(
    limits(
      ["note", { x: 1500, y: 2250 }],
      ["note", { x: 3, y: 0, customData: { coordinates: [3.5, -1] } }],
    ),
    { dc0: -3, dc1: 3, dl0: -2, dl1: 2 },
  );
  assert.deepEqual(limits(["wall", { x: 1, y: 0, w: 2, h: 5 }]), {
    dc0: -3,
    dc1: 3,
    dl0: 0,
    dl1: 0,
  });
});
