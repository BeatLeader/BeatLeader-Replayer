// The free camera's pose as the panel shows and sets it.
import assert from "node:assert/strict";
import { test } from "node:test";
import { displayedPoseValue, poseFromDisplayed } from "./free-camera-pose.ts";

const RADIANS_PER_DEGREE = Math.PI / 180;

test("positions in metres to the centimetre", () => {
  assert.equal(displayedPoseValue("px", 0.12345), 0.12);
  assert.equal(displayedPoseValue("pz", -2.5), -2.5);
  assert.deepEqual(poseFromDisplayed("py", 1.234), { py: 1.234 });
});

test("rotations in degrees to the tenth, up and to the right", () => {
  assert.equal(displayedPoseValue("rx", 30.04 * RADIANS_PER_DEGREE), 30);
  assert.equal(displayedPoseValue("ry", 45.26 * RADIANS_PER_DEGREE), -45.3);
  assert.deepEqual(poseFromDisplayed("rx", 180), { rx: Math.PI });
  assert.deepEqual(poseFromDisplayed("ry", 90), { ry: -Math.PI / 2 });
  assert.deepEqual(poseFromDisplayed("ry", 0), { ry: 0 });
});

test("a yaw past the back goes on from the other side", () => {
  const yaw = (degrees: number) =>
    displayedPoseValue("ry", -degrees * RADIANS_PER_DEGREE);
  assert.deepEqual(
    [180, -180, 190, -190, 725].map(yaw),
    [180, -180, -170, 170, 5],
  );
});
