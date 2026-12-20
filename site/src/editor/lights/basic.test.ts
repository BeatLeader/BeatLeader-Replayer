import assert from "node:assert/strict";
import test from "node:test";
import {
  angleOf,
  angleValue,
  EFFECTS,
  eventText,
  lightOf,
  lightValue,
  useOf,
} from "./basic.ts";

test("light values round-trip through color and effect", () => {
  for (let v = 0; v <= 12; v++) {
    const l = lightOf(v)!;
    assert.equal(lightValue(l.color, l.effect), v);
  }
  for (const color of [0, 1, 2])
    for (const [effect] of EFFECTS)
      assert.deepEqual(
        lightOf(lightValue(color, effect)),
        effect === "off" ? { color: 0, effect } : { color, effect },
      );
});

test("the game's value table: red 5–8, blue 1–4, white 9–12", () => {
  assert.equal(lightValue(0, "on"), 5);
  assert.equal(lightValue(1, "flash"), 2);
  assert.equal(lightValue(2, "transition"), 12);
  assert.equal(lightOf(13), null);
  assert.equal(lightOf(-1), null);
});

test("rotation lanes: 0–7 are -60° … 60°", () => {
  assert.equal(angleOf(0), -60);
  assert.equal(angleOf(4), 15);
  assert.equal(angleOf(8), null);
  for (let v = 0; v < 8; v++) assert.equal(angleValue(angleOf(v)!), v);
  assert.equal(angleValue(20), 4);
});

test("lane uses and one-line texts", () => {
  const env = { lightTypes: [0, 1], ringTypes: [8], laserSpeedTypes: [12] };
  assert.equal(useOf(env, 1), "light");
  assert.equal(useOf(env, 12), "speed");
  assert.equal(useOf(env, 8), "ring");
  assert.equal(useOf(env, 14), "rotation");
  assert.equal(useOf(env, 40), "other");
  assert.equal(eventText(env, 0, 6, 1), "red flash · brightness 1");
  assert.equal(eventText(env, 0, 0), "off");
  assert.equal(eventText(env, 12, 3), "speed 3");
  assert.equal(eventText(env, 14, 7), "60°");
  assert.equal(eventText(env, 40, 2), "value 2");
});
