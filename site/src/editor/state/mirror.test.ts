import assert from "node:assert/strict";
import test from "node:test";
import {
  mirrored,
  mirroredCut,
  mirroredLane,
  mirroredWallLane,
} from "./mirror.ts";
import type { Kind, Obj } from "./model.ts";

const obj = (fields: Partial<Obj>): Obj => ({ id: 1, b: 4, ...fields }) as Obj;
const mirror = (kind: Kind, fields: Partial<Obj>, v2 = false) =>
  mirrored(kind, obj(fields), v2);

// the lane centre a Mapping Extensions value draws at
const laneOf = (x: number) =>
  x >= 1000 ? x / 1000 - 1 : x <= -1000 ? x / 1000 + 1 : x;
const widthOf = (w: number) =>
  w >= 1000 ? w / 1000 - 1 : w <= -1000 ? w / 1000 + 1 : w;

test("lanes mirror as Mapping Extensions does", () => {
  assert.deepEqual(
    [4000, 2000, 3250, 4500, -1500, 7000, 5, -1, 1].map(mirroredLane),
    [-1000, 3000, 1750, -1500, 4500, -4000, -2, 4, 2],
  );
  for (const x of [1000, 1750, 2000, 3250, 4000, 4500, 6500, -1000, -3500])
    assert.equal(laneOf(mirroredLane(x)), 3 - laneOf(x), `${x}`);
});

test("walls mirror their left edge over their width", () => {
  assert.equal(mirroredWallLane(3500, 1500), 2000);
  assert.equal(mirroredWallLane(-3500, 1500), 7000);
  assert.equal(mirroredWallLane(2, 1500), 2500);
  assert.equal(mirroredWallLane(1, 2), 1);
  assert.equal(mirroredWallLane(5, 1), -2);
  for (const [x, w] of [
    [3500, 1500],
    [7000, 1500],
    [1000, 3000],
    [2500, 2000],
  ]) {
    const m = mirroredWallLane(x, w);
    assert.equal(laneOf(m) + laneOf(x) + widthOf(w), 4, `${x} ${w}`);
  }
});

test("cut directions: the base eight and precise angles", () => {
  assert.deepEqual(
    [0, 1, 2, 3, 4, 5, 6, 7, 8].map(mirroredCut),
    [0, 1, 3, 2, 5, 4, 7, 6, 8],
  );
  assert.equal(mirroredCut(1045), 1315);
  assert.equal(mirroredCut(2090), 2270);
  assert.equal(mirroredCut(1000), 1360);
});

test("a note swaps color, side, direction and angle", () => {
  assert.deepEqual(
    mirror("note", { x: 0, y: 1, c: 0, d: 4, a: 15 }),
    obj({ x: 3, y: 1, c: 1, d: 5, a: -15 }),
  );
  const arc = mirror("arc", { x: 1500, tx: 0, c: 1, d: 2, tc: 1045, m: 1 });
  assert.deepEqual(
    [arc.x, arc.tx, arc.c, arc.d, arc.tc, arc.m],
    [3500, 3, 0, 3, 1315, 2],
  );
});

test("Noodle coordinates, flips and rotations mirror as left-handed play", () => {
  const note = mirror("note", {
    x: 1,
    y: 0,
    c: 0,
    d: 1,
    customData: {
      coordinates: [-0.5, 1.25],
      flip: [1, 1],
      worldRotation: [10, 20, 30],
      localRotation: 45,
      color: [1, 0, 0],
    },
  });
  assert.deepEqual(note.customData, {
    coordinates: [-0.5, 1.25],
    flip: [-2, 1],
    worldRotation: [10, -20, -30],
    localRotation: -45,
    color: [1, 0, 0],
  });
  const v2 = mirror(
    "note",
    {
      x: 0,
      y: 0,
      c: 1,
      d: 8,
      customData: { _position: [2, 0], _cutDirection: 30 },
    },
    true,
  );
  assert.deepEqual(v2.customData, { _position: [-3, 0], _cutDirection: -30 });
  const chain = mirror("chain", {
    x: 0,
    tx: 1,
    customData: { coordinates: [-2, 0], tailCoordinates: [0.5, 1] },
  });
  assert.deepEqual(chain.customData, {
    coordinates: [1, 0],
    tailCoordinates: [-1.5, 1],
  });
});

test("Noodle walls mirror over their size", () => {
  const placed = mirror("wall", {
    x: 0,
    y: 0,
    w: 1,
    customData: { coordinates: [-2, 0], size: [1.5, 2] },
  });
  assert.deepEqual(
    [placed.x, placed.customData],
    [3, { coordinates: [0.5, 0], size: [1.5, 2] }],
  );
  const whole = mirror("wall", { x: 0, y: 2, w: 1, customData: { size: [2] } });
  assert.deepEqual([whole.x, whole.customData], [2, { size: [2] }]);
  const half = mirror(
    "wall",
    { x: 1, y: 2, w: 1, customData: { _scale: [0.5] } },
    true,
  );
  assert.deepEqual(
    [half.x, half.customData],
    [2, { _scale: [0.5], _position: [0.5, 2] }],
  );
});
