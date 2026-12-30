import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  click,
  dom,
  icons,
  key,
  lastPath,
  settle,
  startup,
} from "./harness.ts";

test("speed: presets, hotkeys, the bar and the popover", async () => {
  const { ui, calls } = startup("production");
  const presets = [...$("#speedPresets").querySelectorAll("button")];
  assert.deepEqual(
    presets.map((b) => b.textContent),
    ["0.5x", "0.75x", "1x", "1.25x", "1.5x", "2x"],
  );
  click(presets[3]);
  assert.equal(ui.speed.base, 1.25);
  assert.deepEqual(calls.filter((c) => c[0] === "setSpeed").at(-1), [
    "setSpeed",
    1.25,
  ]);
  await settle();
  assert.equal($("#speedButton .songSpeedPercent").textContent, "1.25x");
  assert.equal($("#speedPopover output").textContent, "1.25x");
  assert.equal($("#speedPresets button.active")!.textContent, "1.25x");
  assert.equal(($("#speedSlider") as HTMLInputElement).value, "1.25");
  // the Player tab's speed row (phones)
  assert.equal(
    ($("#settingsContainer .speedSlider") as HTMLInputElement).value,
    "1.25",
  );
  key(189);
  await settle();
  assert.equal(ui.speed.base, 1.15);
  assert.equal(
    $(".hotkey-notification .hotkey-text").textContent,
    "Speed: 115%",
  );
  ui.setReplaySpeed({ modifiers: "SF" }, false);
  await settle();
  // at a modifier's speed the bar's button names it
  assert.equal($("#speedButton .songSpeedPercent").textContent, "SF");
  assert.equal($("#speedPopover output").textContent, "1.5x (SF)");
  assert.equal(
    $("#speedButton").title,
    "Replay speed: Super Fast Song, 1.5x (- / +)",
  );
  assert.deepEqual(
    [...$("#speedPresets").querySelectorAll("button.modifier")].map(
      (b) => b.textContent,
    ),
    ["SF"],
  );
});

test("volume: the stored levels show, the popover opens, its sliders and the Mixer switch set the settings", async () => {
  const { ui, settings, calls } = startup("production", true, {
    volume: "0.6",
    soundDelay: "0.25",
  });
  await settle();
  assert.deepEqual(
    [
      ($("#volumeSlider") as HTMLInputElement).value,
      $(".volumeMasterLabel").textContent,
      ($("#masterSettingsSlider") as HTMLInputElement).value,
    ],
    ["0.6", "60%", "0.6"],
  );
  assert.deepEqual(
    [
      ($("#delaySlider") as HTMLInputElement).value,
      $("#volumeSliderContainer .songDelayPercent").textContent,
    ],
    ["0.25", "0.25s"],
  );
  assert.deepEqual(
    calls.find((c) => c[0] === "setVolume"),
    ["setVolume", 0.6],
  );
  click($("#controlsVolume"));
  await settle();
  assert.ok($("#volumeControl").classList.contains("open"));
  const master = $("#volumeSlider") as HTMLInputElement;
  master.value = "0.02";
  master.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  await settle();
  assert.equal(settings.get("volume"), "0.02");
  assert.equal($(".volumeMasterLabel").textContent, "2%");
  assert.deepEqual(calls.filter((c) => c[0] === "setVolume").at(-1), [
    "setVolume",
    0.02,
  ]);
  assert.equal(
    lastPath($("#controlsVolume svg")!.innerHTML),
    lastPath(icons["volume-down"]),
  );
  click($('#volumeSliderContainer .volumeMode button[data-mixed="true"]'));
  await settle();
  assert.ok($("#volumeSliderContainer").classList.contains("mixed"));
  assert.equal(settings.get("volumeMixed"), true);
  // the Audio tab's rows show the same
  assert.equal(($("#masterSettingsSlider") as HTMLInputElement).value, "0.02");
  const typed = (key: string) =>
    $(`#settingsContainer input[data-typed="${key}"]`) as HTMLInputElement;
  assert.deepEqual(
    [typed("volume").value, typed("soundDelay").value],
    ["2", "0.25"],
  );
  const enter = async (key: string, value: string) => {
    typed(key).value = value;
    typed(key).dispatchEvent(new dom.window.Event("change", { bubbles: true }));
    await settle();
    return typed(key).value;
  };
  assert.equal(await enter("musicMix", "45"), "45");
  assert.equal(settings.get("musicMix"), "0.45");
  assert.equal(await enter("soundDelay", "-3"), "-1.00");
  assert.equal(settings.get("soundDelay"), -1);
  assert.equal(await enter("soundDelay", ""), "-1.00");
  assert.equal(
    $("#volumeSliderContainer .songDelayPercent").textContent,
    "-1.00s",
  );
  assert.equal(
    $('#settingsContainer .volumeMode button[data-mixed="true"]').getAttribute(
      "aria-pressed",
    ),
    "true",
  );
  key(77);
  await settle();
  assert.equal(ui.volume.master, 0);
  key(77);
  await settle();
  assert.equal(ui.volume.master, 0.02);
  // a click elsewhere closes the popover
  click($("#hud"));
  await settle();
  assert.ok(!$("#volumeControl").classList.contains("open"));
});

test("timeline: a click seeks while playing; a press holds the song where it seeks until the pointer lets go", async () => {
  const { calls } = startup("production");
  const timeline = $("#timeline");
  timeline.setPointerCapture = () => {};
  timeline.releasePointerCapture = () => {};
  const pointer = (type: string) =>
    timeline.dispatchEvent(
      new dom.window.PointerEvent(type, {
        bubbles: true,
        button: 0,
        pointerId: 1,
        pointerType: "mouse",
      }),
    );
  const playback = () =>
    calls.filter((c) => c[0] === "holdForScrub" || c[0] === "seek");
  pointer("pointerdown");
  pointer("pointermove");
  pointer("pointerup");
  assert.deepEqual(playback(), [
    ["seek", 0],
    ["seek", 0],
  ]);
  await new Promise((resolve) => setTimeout(resolve, 250));
  assert.equal(playback().length, 2);
  pointer("pointerdown");
  await new Promise((resolve) => setTimeout(resolve, 250));
  pointer("pointermove");
  pointer("pointerup");
  pointer("lostpointercapture");
  assert.deepEqual(playback().slice(2), [
    ["seek", 0],
    ["holdForScrub", true],
    ["seek", 0],
    ["seek", 0],
    ["holdForScrub", false],
  ]);
});
