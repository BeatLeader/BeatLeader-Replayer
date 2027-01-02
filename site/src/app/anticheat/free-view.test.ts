// The flat view's camera (./free-view.ts).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  defaultView,
  MAX_HALF_HEIGHT,
  MIN_HALF_HEIGHT,
  panned,
  screenAxes,
  SIDES,
  turned,
  zoomed,
  type FreeView,
  type Vector,
} from "./free-view.ts";

const HEIGHT = 500;
const dot = (a: Vector, b: Vector) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

function near(actual: number[], expected: number[]) {
  actual.forEach((value, i) =>
    assert.ok(
      Math.abs(value - expected[i]) < 1e-6,
      `${actual} is not ${expected}`,
    ),
  );
}

// a point of the room on the canvas, in pixels from its middle (y down)
function onCanvas(view: FreeView, point: Vector): [number, number] {
  const { right, up } = screenAxes(view);
  const from = point.map((v, i) => v - view.offset[i]) as Vector;
  const pixels = HEIGHT / (2 * view.halfHeight);
  return [dot(from, right) * pixels, -dot(from, up) * pixels];
}

const from = (side: keyof typeof SIDES): FreeView => ({
  ...defaultView(),
  yaw: SIDES[side][0],
  pitch: SIDES[side][1],
});

test("each side shows the room the way it is seen from there", () => {
  near(screenAxes(from("back")).right, [1, 0, 0]);
  near(screenAxes(from("front")).right, [-1, 0, 0]);
  near(screenAxes(from("left")).right, [0, 0, -1]);
  near(screenAxes(from("right")).right, [0, 0, 1]);
  near(screenAxes(from("top")).up, [0, 0, 1]);
  near(screenAxes(from("bottom")).up, [0, 0, -1]);
});

test("a drag keeps what is under the pointer under it", () => {
  const view = { ...from("back"), yaw: 30, pitch: 20 };
  const point: Vector = [0.4, 1.3, 0.9];
  const [x, y] = onCanvas(view, point);
  near(onCanvas(panned(view, 40, -25, HEIGHT), point), [x + 40, y - 25]);
});

test("zooming keeps the point under the pointer in place", () => {
  const view = { ...from("left"), pitch: 10 };
  const point: Vector = [0.2, 1.6, 0.3];
  const [x, y] = onCanvas(view, point);
  const zoomedIn = zoomed(view, 0.5, x / HEIGHT, y / HEIGHT);
  near(onCanvas(zoomedIn, point), [x, y]);
  assert.equal(zoomedIn.halfHeight, view.halfHeight / 2);
});

test("stays within its limits", () => {
  const view = defaultView();
  assert.equal(zoomed(view, 1e-9).halfHeight, MIN_HALF_HEIGHT);
  assert.equal(zoomed(view, 1e9).halfHeight, MAX_HALF_HEIGHT);
  assert.equal(turned(view, 0, 1e4).pitch, 90);
  assert.ok(Math.abs(turned(view, 1200, 0).yaw) <= 180);
});
