import assert from "node:assert/strict";
import { test } from "node:test";
import {
  fire,
  firstPaint,
  input,
  main,
  select,
  setMain,
  settle,
  startup,
} from "./harness.ts";

test("the store’s values in the inputs", async () => {
  setMain(
    await startup(firstPaint, {
      stored: {
        headsetOpacity: 40,
        reducedDebris: false,
        arcVisibility: "high",
        settingsTab: "audio",
      },
    }),
  );
  assert.equal(input("headsetOpacity").value, "40");
  assert.equal(input("headsetOpacityTyped").value, "40");
  assert.equal(input("headsetOpacityTyped").parentElement!.textContent, "%");
  assert.equal(input("reducedDebris").checked, false);
  assert.equal(input("showHud").checked, true);
  assert.equal(select("arcVisibility").value, "high");
  main.settings.set("showHud", false);
  await settle();
  assert.equal(input("showHud").checked, false);
  main.settings.set("showHud", true);
});

test("a change by the user is in the store before the page’s own listeners run", async () => {
  const seen: unknown[] = [];
  for (const id of ["showFps", "fov", "uiAnimations"])
    input(id).addEventListener(id === "uiAnimations" ? "change" : "input", () =>
      seen.push([id, main.settings.get(id)]),
    );
  input("showFps").click();
  input("fov").value = "75";
  fire(input("fov"), "input");
  select("uiAnimations").value = "never";
  fire(select("uiAnimations"), "change");
  assert.deepEqual(seen, [
    ["showFps", true],
    ["fov", "75"],
    ["uiAnimations", "never"],
  ]);
  await settle();
  assert.equal(input("fovTyped").value, "75");
  // a typed value: kept within the range, no number changes nothing
  const typed = input("freeCameraFovTyped");
  const enter = async (value: string) => {
    typed.value = value;
    fire(typed, "change");
    await settle();
    return [
      main.settings.get("freeCameraFov"),
      input("freeCameraFov").value,
      typed.value,
    ];
  };
  assert.equal(typed.parentElement!.textContent!.trim(), "°");
  assert.deepEqual(await enter("65"), ["65", "65", "65"]);
  assert.deepEqual(await enter("999"), ["150", "150", "150"]);
  assert.deepEqual(await enter("999"), ["150", "150", "150"]);
  assert.deepEqual(await enter(""), ["150", "150", "150"]);
  input("freeCameraFov").value = "80";
  fire(input("freeCameraFov"), "input");
  await settle();
  assert.equal(typed.value, "80");
  assert.equal(JSON.parse(localStorage.getItem("settings")!).fov, "75");
  // the colour preset's value and options are colors.ts's (not in this page): its change still stored
  const preset = select("colorPreset");
  preset.innerHTML =
    '<option value="custom">Custom</option><option value="thefirst">The First</option>';
  preset.value = "custom";
  fire(preset, "change");
  assert.equal(main.settings.get("colorPreset"), "custom");
  main.settings.set("colorPreset", "thefirst");
  await settle();
  assert.equal(preset.value, "custom");
});
