// The free camera's pose as the settings panel reads and sets it, over a stand-in for the engine package's.
import assert from "node:assert/strict";
import { test } from "node:test";
import { Camera } from "./camera.ts";

const listening = { addEventListener() {}, closest: () => null };
Object.assign(globalThis, {
  document: { ...listening, getElementById: () => listening },
  window: listening,
});

function open(pose: number[]) {
  const drawn: number[][] = [];
  const reads = { count: 0 };
  const saved = [...pose];
  const shell = {
    camera_active: () => false,
    camera_preview: () => false,
    camera_pose: () => {
      reads.count++;
      return Float64Array.from(pose);
    },
    camera_set_pose: (next: Float64Array) =>
      void pose.splice(0, pose.length, ...next),
    camera_restore: () => void pose.splice(0, pose.length, ...saved),
    camera_update: () => [pose[0], pose[1], -pose[2], -pose[4], -pose[3], 80],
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
  return { camera, pose, drawn, reads };
}

test("the view has the pose as it is, not rounded", () => {
  const { camera } = open([0.12345, 1.75, -2.5, 0.54321, -4]);
  assert.deepEqual(camera.view.freePose, {
    px: 0.12345,
    py: 1.75,
    pz: -2.5,
    rx: 0.54321,
    ry: -4,
  });
});

test("one part set alone, the others as they were", () => {
  const { camera, pose } = open([0.12345, 1.75, 2, 0.1, 0]);
  camera.setPose({ pz: 3.45678 });
  camera.setPose({ ry: -1.5 });
  assert.deepEqual(pose, [0.12345, 1.75, 3.45678, 0.1, -1.5]);
  assert.deepEqual(camera.view.freePose, camera.getPose());
});

test("the view follows the keys and the mouse; a frame with the same pose does not read it", () => {
  const { camera, pose, drawn, reads } = open([0, 1.75, 2, 0, 0]);
  camera.update(0.01);
  const before = reads.count;
  for (let i = 0; i < 5; i++) camera.update(0.01);
  assert.equal(reads.count, before);
  for (const i of pose.keys()) {
    pose[i] += 0.001;
    camera.update(0.01);
    assert.deepEqual(Object.values(camera.view.freePose), pose);
  }
  assert.equal(reads.count, before + 5);
  assert.equal(drawn.length, 11);
});

test("a move and a restore between two frames: the view has the restored pose", () => {
  const { camera } = open([1, 2, 3, 0.1, 0.2]);
  camera.update(0.01);
  const saved = camera.getPose();
  camera.setPose({ px: -2 });
  camera.restore();
  camera.update(0.01);
  assert.deepEqual(camera.view.freePose, saved);
});
