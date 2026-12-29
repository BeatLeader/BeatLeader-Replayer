import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  $$,
  dom,
  fire,
  firstPaint,
  host,
  input,
  main,
  rowOf,
  select,
  setMain,
  settle,
  startup,
} from "./harness.ts";

test("the rows shown for some settings: note jump, upright, trails, time dependence colours", async () => {
  const on = (id: string) => rowOf(id).classList.contains("on");
  const jd = $(".jdRow");
  assert.deepEqual(
    [
      on("noteJumpStartBeatOffset"),
      on("noteJumpFixedDuration"),
      jd.classList.contains("on"),
    ],
    [false, false, true],
  );
  main.settings.set("noteJumpType", "static");
  await settle();
  assert.deepEqual(
    [
      on("noteJumpStartBeatOffset"),
      on("noteJumpFixedDuration"),
      jd.classList.contains("on"),
    ],
    [false, true, false],
  );
  assert.deepEqual(
    [rowOf("cameraXRotation").hidden, rowOf("cameraUprightTilt").hidden],
    [false, true],
  );
  main.settings.set("forceForwardLookDirection", true);
  await settle();
  assert.deepEqual(
    [rowOf("cameraXRotation").hidden, rowOf("cameraUprightTilt").hidden],
    [true, false],
  );
  const trails = () =>
    [
      "saberTrailIntensity",
      "gameTrailLength",
      "trailLength",
      "trailWidth",
      "goodTdColor",
      "badTdColor",
    ].map((id) => !rowOf(id).hidden);
  assert.deepEqual(trails(), [true, true, false, true, false, false]);
  main.settings.set("trailType", "timeDependence");
  await settle();
  assert.deepEqual(trails(), [false, false, true, true, true, true]);
  main.settings.set("trailType", "none");
  await settle();
  assert.deepEqual(trails(), [false, false, false, false, false, false]);
});

test("custom sabers: the Trail type row stands for the hands' trails, their rows show", async () => {
  const settings = main.settings;
  const trailType = select("trailType");
  const options = () => [...trailType.options].map((o) => o.value);
  const shown = (...ids: string[]) => ids.map((id) => !rowOf(id).hidden);
  const hands = () =>
    ["customTrailLeft", "customTrailRight", "trailType"].map((key) =>
      settings.get(key),
    );
  const pick = async (value: string) => {
    trailType.value = value;
    fire(trailType, "change");
    await settle();
  };
  const custom = [
    "customSaberTrailColor",
    "customTrailFlip",
    "customTrailClamp",
  ] as const;
  settings.set("trailType", "bright");
  await settle();
  assert.deepEqual(options(), [
    "bright",
    "dim",
    "timeDependence",
    "slim",
    "none",
  ]);
  assert.deepEqual(shown(...custom), [false, false, false]);
  settings.set("customSaberEnabled", true);
  await settle();
  assert.deepEqual(options(), [
    "custom",
    "bright",
    "dim",
    "timeDependence",
    "slim",
    "none",
  ]);
  assert.equal(trailType.value, "custom");
  assert.deepEqual(
    shown(...custom, "saberTrailIntensity", "gameTrailLength", "trailLength"),
    [true, true, true, true, true, false],
  );
  assert.ok(!rowOf("trailType").classList.contains("changed"));
  await pick("timeDependence");
  assert.deepEqual(hands(), [
    "timeDependence",
    "timeDependence",
    "timeDependence",
  ]);
  assert.equal(trailType.value, "timeDependence");
  assert.deepEqual(shown("gameTrailLength", "trailLength", "goodTdColor"), [
    false,
    true,
    true,
  ]);
  settings.set("customTrailLeft", "slim");
  await settle();
  assert.equal(trailType.value, "custom");
  settings.set("customTrailRight", "");
  await settle();
  assert.deepEqual(shown("gameTrailLength", "trailLength", "goodTdColor"), [
    true,
    true,
    false,
  ]);
  const reset = $(".rowReset", rowOf("trailType"));
  assert.equal(reset.title, "Reset to default (Custom selection)");
  reset.click();
  await settle();
  assert.deepEqual(hands(), ["", "", "timeDependence"]);
  assert.ok(!rowOf("trailType").classList.contains("changed"));
  await pick("none");
  assert.deepEqual(hands(), ["none", "none", "none"]);
  assert.deepEqual(shown("trailWidth", ...custom), [false, true, true, true]);
  await pick("custom");
  assert.deepEqual(hands(), ["", "", "none"]);
  settings.set("customSaberEnabled", false);
  await settle();
  assert.equal(trailType.value, "none");
  assert.deepEqual(shown("trailWidth", ...custom), [
    false,
    false,
    false,
    false,
  ]);
  await pick("bright");
  assert.deepEqual(hands(), ["", "", "bright"]);
});

test("the timeline preview’s lane rows follow the lane", async () => {
  const lane = () =>
    ["Accurate", "Speed", "Unit", "Resolution"].map(
      (name) => !rowOf("timelinePreview" + name).hidden,
    );
  assert.deepEqual(lane(), [true, false, false, true]);
  main.settings.set("timelinePreviewAccurate", false);
  await settle();
  assert.deepEqual(lane(), [true, true, true, true]);
  main.settings.set("timelinePreviewLane", "animated");
  await settle();
  assert.deepEqual(lane(), [false, false, false, true]);
});

test("the page’s states: Zen Mode, the replay’s data, the environment’s name, group classes", async () => {
  const zen = $$(".mapViewZenOnly");
  assert.deepEqual(
    zen.map((el) => el.hidden),
    [true],
  );
  main.lazy.setZen(true);
  await settle();
  assert.deepEqual(
    zen.map((el) => el.hidden),
    [false],
  );
  const style = (id: string) =>
    (dom.window.document.getElementById(id) as HTMLElement).style.display;
  assert.deepEqual(
    [
      "replayExtras",
      "EyeTracking",
      "reesabers:tricks-replay",
      "HeartBeatQuest",
    ].map(style),
    ["none", "none", "none", "none"],
  );
  main.lazy.setShown("EyeTracking", true);
  main.lazy.setShown("reesabers:tricks-replay", false);
  main.lazy.setShown("replayExtras", true);
  main.lazy.setShown("appRow", false);
  await settle();
  assert.deepEqual(
    [
      "replayExtras",
      "EyeTracking",
      "reesabers:tricks-replay",
      "HeartBeatQuest",
      "appRow",
    ].map(style),
    ["", "", "none", "none", "none"],
  );
  main.lazy.setOptionText("environment", "map", "Weave");
  main.lazy.setRowTitle(
    "environment",
    "The map’s environment (Weave), the player’s own, or Classic: a light stage that loads fast.",
  );
  await settle();
  assert.equal($('#environment option[value="map"]').textContent, "Weave");
  assert.equal(
    rowOf("environment").title,
    "The map’s environment (Weave), the player’s own, or Classic: a light stage that loads fast.",
  );
  main.lazy.setClass("colorOverrideDetails", "off", true);
  main.lazy.setClass("colorOverrideDetails", "notesOnly", false);
  await settle();
  assert.equal($("#colorOverrideDetails").className, "off");
});

test("Safari hides pitch compensation; an unsupported setting is disabled and says why", async () => {
  assert.ok(input("showHeartrate").disabled);
  assert.ok(rowOf("showHeartrate").classList.contains("unsupported"));
  assert.equal(
    rowOf("showHeartrate").title,
    "Show the heart rate recorded by the HeartBeat mod.\nNot available yet (needs replay custom data: HeartBeatQuest heart rate)",
  );
  assert.equal(rowOf("pitchCompensation").style.display, "");
  const agent = Object.getOwnPropertyDescriptor(
    dom.window.navigator,
    "userAgent",
  );
  Object.defineProperty(dom.window.navigator, "userAgent", {
    value:
      "Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 Version/18.0 Safari/605.1.15",
    configurable: true,
  });
  try {
    await startup(firstPaint, { writes: false });
    assert.equal(rowOf("pitchCompensation").style.display, "none");
    assert.equal(rowOf("pitchCompensationTreshold").style.display, "none");
  } finally {
    if (agent) Object.defineProperty(dom.window.navigator, "userAgent", agent);
    else
      delete (dom.window.navigator as unknown as Record<string, unknown>)
        .userAgent;
  }
  setMain(await startup());
});

test("the highlight rows: their mode and dimming", async () => {
  const row = rowOf("hlOutlineMiss");
  assert.deepEqual(
    [row.dataset.mode, row.classList.contains("hlInactive")],
    ["color", true],
  );
  main.settings.set("highlightErrors", true);
  main.settings.set("hlOutlineMiss", "gradient");
  await settle();
  assert.deepEqual(
    [
      row.dataset.mode,
      row.classList.contains("hlInactive"),
      select("hlOutlineMiss").value,
    ],
    ["gradient", false, "gradient"],
  );
  assert.ok(rowOf("hlOutline115").classList.contains("hlInactive"));
});

test("a switch row toggles from anywhere on it, not from its controls", async () => {
  const row = rowOf("showFps");
  const before = main.settings.get("showFps");
  $(".rowLabel", row).click();
  assert.equal(main.settings.get("showFps"), !before);
  $(".slider", row).click();
  assert.equal(main.settings.get("showFps"), before);
  // a range row has no switch; a disabled switch stays
  $(".rowLabel", rowOf("fov")).click();
  $(".rowLabel", rowOf("showHeartrate")).click();
  assert.equal(main.settings.get("showHeartrate"), true);
  // the switch row names its switch
  const label = dom.window.document.getElementById(
    input("showFps").getAttribute("aria-labelledby")!,
  )!;
  assert.equal(label, $(".rowLabel", row));
  assert.equal($$("[aria-labelledby]", host()).length, 81);
});
