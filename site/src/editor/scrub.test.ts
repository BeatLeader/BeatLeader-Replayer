import assert from "node:assert/strict";
import test from "node:test";
import { begin, decimals, fieldOf, move, PX_PER_STEP } from "./scrub.ts";

const plain = { shift: false, ctrl: false };
const field = (value: string, step = "", min = "", max = "", scrub = "") => ({
  value,
  step,
  min,
  max,
  dataset: scrub ? { scrubStep: scrub } : {},
});

test("a field's step: data-scrub-step, else its step, else 1", () => {
  assert.equal(fieldOf(field("1", "0.25")).step, 0.25);
  assert.equal(fieldOf(field("1", "any")).step, 1);
  assert.equal(fieldOf(field("1", "")).step, 1);
  assert.equal(fieldOf(field("120", "0.01", "", "", "1")).step, 1);
  const f = fieldOf(field("", "1", "0", "5"));
  assert.deepEqual([f.start, f.min, f.max], [0, 0, 5]);
  assert.equal(fieldOf(field("2")).min, -Infinity);
});

test("each PX_PER_STEP pixels is one step; Shift ten, Ctrl a tenth", () => {
  const d = begin(fieldOf(field("1", "0.5")));
  assert.equal(move(d, PX_PER_STEP, plain), 1.5);
  assert.equal(move(d, PX_PER_STEP, { shift: true, ctrl: false }), 6.5);
  const c = begin(fieldOf(field("1", "0.5")));
  assert.equal(move(c, PX_PER_STEP, { shift: false, ctrl: true }), 1.05);
  assert.equal(move(c, -2 * PX_PER_STEP, plain), 0);
});

test("values sit on the step's grid, without float noise", () => {
  const d = begin(fieldOf(field("0.1", "0.1")));
  for (let i = 0; i < 7; i++) move(d, PX_PER_STEP, plain);
  assert.equal(d.value, 0.8);
  const e = begin(fieldOf(field("1.03", "0.25")));
  assert.equal(move(e, PX_PER_STEP, plain), 1.25);
  const f = begin(fieldOf(field("2", "1")));
  assert.equal(move(f, 1, plain), 2);
});

test("min and max hold", () => {
  const d = begin(fieldOf(field("1", "1", "0", "3")));
  assert.equal(move(d, -10 * PX_PER_STEP, plain), 0);
  assert.equal(move(d, 100 * PX_PER_STEP, plain), 3);
});

test("decimals", () => {
  assert.equal(decimals(1), 0);
  assert.equal(decimals(0.25), 2);
  assert.equal(decimals(1 / 16), 4);
  assert.equal(decimals(0.001), 3);
});
