// The free camera's place as the settings panel shows and sets it, over a stand-in for the engine package's pose.
import assert from "node:assert/strict";
import { test } from "node:test";
import { Camera } from "./camera.ts";

const listening = { addEventListener() {}, closest: () => null };
Object.assign(globalThis, {
  document: { ...listening, getElementById: () => listening },
  window: listening,
});

const DEGREE = Math.PI / 180;

function open(pose: number[]) {
  const drawn: number[][] = [];
  const shell = {
    camera_active: () => false,
    camera_preview: () => false,
    camera_pose: () => Float64Array.from(pose),
    camera_set_pose: (next: Float64Array) =>
      void pose.splice(0, pose.length, ...next),
    camera_update: () => [pose[0], pose[1], -pose[2], 0, 0, 80],
  };
  const camera = new Camera(
    {
      shell: shell as never,
      run: () => null,
      player: {
        set_free_camera: (...args) => void drawn.push(args),
        snap_camera() {},
      },
      savedCamera: () => false,
    },
    () => {},
  );
  return { camera, pose, drawn };
}

test("the place: metres and degrees, up and to the right", () => {
  const { camera } = open([0.123, 1.75, -2.5, 30 * DEGREE, 45 * DEGREE]);
  assert.deepEqual(camera.view.place, {
    x: 0.12,
    y: 1.75,
    z: -2.5,
    pitch: 30,
    yaw: -45,
  });
});

test("one part moves alone, the others as they were", () => {
  const { camera, pose } = open([0.123, 1.75, 2, 0.1, 0]);
  camera.move("z", 3.456);
  camera.move("yaw", 90);
  assert.deepEqual(pose, [0.123, 1.75, 3.456, 0.1, -Math.PI / 2]);
  camera.move("pitch", -20);
  assert.ok(Math.abs(pose[3] + 20 * DEGREE) < 1e-12);
  assert.deepEqual(
    [camera.view.place.z, camera.view.place.yaw, camera.view.place.pitch],
    [3.46, 90, -20],
  );
});

test("the place follows the keys and the mouse; a yaw past the back goes on from the other side", () => {
  const { camera, pose, drawn } = open([0, 1.75, 2, 0, 0]);
  pose[0] = 1;
  pose[4] = -190 * DEGREE;
  camera.update(0.01);
  assert.deepEqual(
    [camera.view.place.x, camera.view.place.yaw, drawn.length],
    [1, -170, 1],
  );
  camera.move("yaw", 180);
  assert.equal(camera.view.place.yaw, 180);
  camera.move("yaw", -180);
  assert.equal(camera.view.place.yaw, -180);
});
