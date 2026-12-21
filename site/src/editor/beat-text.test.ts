import assert from "node:assert/strict";
import test from "node:test";
import { beatFraction, parseBeat } from "./beat-text.ts";

test("the fraction past the whole beat", () => {
  assert.equal(beatFraction(12), "1/1");
  assert.equal(beatFraction(12.5), "1/2");
  assert.equal(beatFraction(12.75), "3/4");
  assert.equal(beatFraction(3 + 2 / 3), "2/3");
  assert.equal(beatFraction(1 + 5 / 48), "5/48");
  assert.equal(beatFraction(1.0001), "1/1");
  assert.equal(beatFraction(1.1), "—");
  assert.equal(beatFraction(0), "1/1");
});

test("typed beats: numbers, fractions and mixed numbers", () => {
  assert.equal(parseBeat("85.5"), 85.5);
  assert.equal(parseBeat(" 85 "), 85);
  assert.equal(parseBeat("85 2/5"), 85.4);
  assert.equal(parseBeat("85 + 1/2"), 85.5);
  assert.equal(parseBeat("85 (3/4)"), 85.75);
  assert.equal(parseBeat("85.5 (1/2)"), 85.5);
  assert.equal(parseBeat("3/4"), 0.75);
  assert.equal(parseBeat("85 1/0"), null);
  assert.equal(parseBeat(""), null);
  assert.equal(parseBeat("beat"), null);
});
