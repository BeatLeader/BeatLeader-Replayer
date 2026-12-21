import assert from "node:assert/strict";
import test from "node:test";
import { NOTCH_PX, QUIET_MS, WheelSteps, type WheelDelta } from "./wheel.ts";

let now = 0;
const event = (deltaY: number, deltaX = 0, deltaMode = 0): WheelDelta => ({
  deltaX,
  deltaY,
  deltaMode,
  timeStamp: (now += 16),
});
const px = (deltaY: number, deltaX = 0) => event(deltaY, deltaX);
const lines = (deltaY: number) => event(deltaY, 0, 1);
const macMouse = (deltaY: number, wheelDeltaY: number): WheelDelta => ({
  ...px(deltaY),
  wheelDeltaY,
});

test("a mouse notch is one step, a coalesced pair two", () => {
  const w = new WheelSteps();
  assert.deepEqual(
    [100, 100, -100, 120, 53, 200, -240].map((d) => w.steps(px(d))),
    [1, 1, -1, 1, 1, 2, -2],
  );
});

test("line and page events count as notches", () => {
  const w = new WheelSteps();
  assert.deepEqual(
    [3, 3, -3, 1].map((d) => w.steps(lines(d))),
    [1, 1, -1, 1],
  );
  assert.equal(w.steps(event(1, 0, 2)), 1);
});

test("small pixel deltas add up to a notch before a step", () => {
  const w = new WheelSteps();
  const out = Array.from({ length: 25 }, () => w.steps(px(10)));
  assert.equal(
    out.reduce((a, b) => a + b),
    Math.trunc((25 * 10) / NOTCH_PX),
  );
  assert.deepEqual(out.slice(0, 10), [0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
});

test("a reversal, another action or a pause starts the sum again", () => {
  const w = new WheelSteps();
  for (let i = 0; i < 9; i++) w.steps(px(10));
  assert.equal(w.steps(px(-10)), 0);
  assert.equal(w.steps(px(10)), 0);
  for (let i = 0; i < 8; i++) w.steps(px(10), "zoom");
  assert.equal(w.steps(px(10)), 0);
  for (let i = 0; i < 8; i++) w.steps(px(10));
  now += QUIET_MS;
  assert.equal(w.steps(px(10)), 0);
});

test("the larger axis counts; no movement, no step", () => {
  const w = new WheelSteps();
  assert.equal(w.steps(px(0, -100)), -1);
  assert.equal(w.steps(px(10, 100)), 1);
  assert.equal(w.steps(px(0)), 0);
});

test("a macOS mouse notch is one step however small its pixels", () => {
  const w = new WheelSteps();
  assert.deepEqual(
    [
      macMouse(4.000244140625, -120),
      macMouse(4.000244140625, -120),
      macMouse(-12.000732421875, 120),
      macMouse(36.00244140625, -240),
    ].map((e) => w.steps(e)),
    [1, 1, -1, 2],
  );
});

test("whole trackpad pixels still add up, even at a multiple of 120", () => {
  const w = new WheelSteps();
  assert.deepEqual(
    [
      { ...px(40), wheelDeltaY: -120 },
      { ...px(40), wheelDeltaY: -120 },
      { ...px(4), wheelDeltaY: -12 },
      { ...px(20), wheelDeltaY: -60 },
    ].map((e) => w.steps(e)),
    [0, 0, 0, 1],
  );
});
