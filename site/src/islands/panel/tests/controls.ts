import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  $$,
  container,
  dom,
  fire,
  input,
  main,
  rowOf,
  select,
  settle,
} from "./harness.ts";

test("the steppers: the page’s stepping, ‹ / › and the wheel while focused", async () => {
  const preset = select("colorPreset");
  preset.innerHTML =
    '<option value="custom">Custom</option><option value="a">A</option><option value="b">B</option><option value="c">C</option>';
  preset.value = "a";
  const stepper = preset.closest(".selectStepper")!;
  ($('[data-step="1"]', stepper as ParentNode) as HTMLButtonElement).click();
  await settle();
  assert.equal(preset.value, "b");
  fire(stepper, "wheel", { deltaY: 100 });
  assert.equal(preset.value, "b");
  preset.focus();
  fire(preset, "wheel", { deltaY: -100 });
  await settle();
  assert.equal(preset.value, "a");
});

test("the camera peek: a camera slider shows its row alone and its view outlined", async () => {
  const canvas = dom.window.document.getElementById(
    "view",
  ) as HTMLCanvasElement;
  canvas.width = 1600;
  canvas.getBoundingClientRect = () =>
    ({
      left: 0,
      top: 0,
      right: 800,
      bottom: 450,
      width: 800,
      height: 450,
      x: 0,
      y: 0,
      toJSON() {},
    }) as DOMRect;
  main.settings.set("orthographicTopEnabled", true);
  const range = input("orthographicTopFar");
  fire(range, "pointerdown");
  await settle();
  assert.ok(rowOf("orthographicTopFar").classList.contains("peekRow"));
  assert.ok(container().classList.contains("peek"));
  assert.ok(dom.window.document.body.classList.contains("peeking"));
  const frame = $$("#peekFrame").at(-1)!;
  assert.ok(frame.classList.contains("shown"));
  assert.deepEqual(
    [frame.style.left, frame.style.top, frame.style.width, frame.style.height],
    ["0px", "300px", "200px", "150px"],
  );
  fire(dom.window, "pointerup");
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.deepEqual(
    [
      rowOf("orthographicTopFar").classList.contains("peekRow"),
      container().classList.contains("peek"),
      frame.classList.contains("shown"),
    ],
    [false, false, false],
  );
  // the first person rows peek without a frame; hovering a side view's section outlines it
  fire(input("fov"), "pointerdown");
  await settle();
  assert.deepEqual(
    [
      rowOf("fov").classList.contains("peekRow"),
      frame.classList.contains("shown"),
    ],
    [true, false],
  );
  fire(dom.window, "pointerup");
  await new Promise((resolve) => setTimeout(resolve, 300));
  // the free camera's too, a slider at a time
  for (const id of [
    "freeCameraFov",
    "freeCameraX",
    "freeCameraY",
    "freeCameraZ",
    "freeCameraPitch",
    "freeCameraYaw",
  ]) {
    fire(input(id), "pointerdown");
    await settle();
    assert.deepEqual(
      [
        $$(".peekRow"),
        container().classList.contains("peek"),
        frame.classList.contains("shown"),
      ],
      [[rowOf(id)], true, false],
      id,
    );
    fire(dom.window, "pointerup");
    await new Promise((resolve) => setTimeout(resolve, 300));
    assert.ok(!container().classList.contains("peek"), id);
  }
  fire(rowOf("orthographicTopFar"), "pointerover");
  await settle();
  assert.ok(frame.classList.contains("shown"));
  fire(rowOf("showHud"), "pointerover");
  await settle();
  assert.ok(!frame.classList.contains("shown"));
});
