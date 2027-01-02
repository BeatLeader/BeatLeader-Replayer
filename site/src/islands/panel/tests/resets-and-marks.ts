import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  $$,
  fire,
  host,
  input,
  main,
  rowOf,
  select,
  settle,
} from "./harness.ts";

test("resets: a changed row’s ↺ and its section’s Reset, through the controls’ own events", async () => {
  main.settings.set("fov", "75");
  await settle();
  const row = rowOf("fov");
  const reset = $(".rowReset", row);
  assert.ok(row.classList.contains("changed"));
  assert.equal(reset.title, "Reset to default (60)");
  const events: string[] = [];
  input("fov").addEventListener("change", () => events.push("fov"));
  reset.click();
  await settle();
  assert.deepEqual(
    [
      main.settings.get("fov"),
      input("fov").value,
      events,
      row.classList.contains("changed"),
    ],
    ["60", "60", ["fov"], false],
  );
  // a section: its changed controls, selects last, then a toast with Undo
  main.settings.set("arcVisibility", "low");
  main.settings.set("reducedDebris", false);
  await settle();
  const head = [...$$('.settings-tab-pane[data-tab="player"] h3')].find(
    (h) => h.firstChild!.textContent === "Visuals",
  )!;
  assert.ok(head.classList.contains("changed"));
  $(".sectionReset", head).click();
  await settle();
  assert.deepEqual(
    [main.settings.get("arcVisibility"), main.settings.get("reducedDebris")],
    ["standard", true],
  );
  const toast = $(".panelToast");
  assert.ok(toast.classList.contains("shown"));
  assert.deepEqual(
    [$("span", toast).textContent, $("button", toast).textContent],
    ['"Visuals" back to its defaults (2 settings).', "Undo"],
  );
  $("button", toast).click();
  await settle();
  assert.deepEqual(
    [
      main.settings.get("arcVisibility"),
      main.settings.get("reducedDebris"),
      toast.classList.contains("shown"),
    ],
    ["low", false, false],
  );
  // a slider's double-click
  main.settings.set("headsetOpacity", "30");
  await settle();
  fire(input("headsetOpacity"), "dblclick");
  assert.equal(main.settings.get("headsetOpacity"), "100");
  // the volume rows: the Simple | Mixer switch's own buttons
  let mixed: string[] = [];
  $$(".volumeMode button", host()).forEach((b) =>
    b.addEventListener("click", () => mixed.push(b.dataset.mixed!)),
  );
  main.settings.set("volumeMixed", true);
  await settle();
  assert.equal(
    $(".rowReset", $(".volumeMode", host()).closest(".row")!).title,
    "Reset to default (Simple)",
  );
  $(".rowReset", $(".volumeMode", host()).closest(".row")!).click();
  assert.deepEqual(mixed, ["false"]);
  mixed = [];
});

test("the rows and sections the resets cover", () => {
  const rows = $$(".row", host()).filter((row) => $(".rowReset", row));
  const sections = $$("h3", host()).filter((h) => $(".sectionReset", h));
  assert.deepEqual([rows.length, sections.length], [188, 47]);
  const keys = (head: string) =>
    main.panel.resets
      .sectionControls(
        [...main.panel.model.sections.keys()].find(
          (h) => h.header === head && main.panel.model.sections.get(h),
        )!,
      )
      .map((c) => c.key);
  assert.deepEqual(keys("Override colors"), [
    "colorOverride",
    "colorOverrideType",
    "colorPreset",
    "saberAColor",
    "saberBColor",
    "wallColor",
    "redEventColor",
    "blueEventColor",
    "environment0BoostColor",
    "environment1BoostColor",
  ]);
  assert.deepEqual(keys("Volume"), [
    "volumeMixed",
    "volume",
    "musicMix",
    "hitSoundMix",
    "soundDelay",
  ]);
  assert.deepEqual(keys("Outline").length, 11);
  assert.deepEqual(keys("Trails"), [
    "trailType",
    "saberTrailIntensity",
    "gameTrailLength",
    "trailLength",
    "trailWidth",
    "customSaberTrailColor",
    "customTrailFlip",
    "customTrailClamp",
    "tipTrail",
    "goodTdColor",
    "badTdColor",
  ]);
});

test("a map’s marks: tags before the ↺, its rows held and their controls locked, back as they were", async () => {
  main.settings.set("saberWidth", "50");
  await settle();
  main.lazy.setMarks([
    { key: "saberWidth", tag: "map", title: "Set by this map", lock: true },
    { key: "volume", tag: "map", title: "Set by this map", lock: true },
    { id: "trailType", tag: "Vivify", title: "Vivify", lock: false },
    {
      tab: "notes",
      sub: "settings",
      tag: "Vivify",
      title: "Vivify notes",
      lock: true,
    },
    {
      key: "randomScoreSource",
      tag: "map",
      title: "Set by this map",
      lock: true,
    },
  ]);
  await settle();
  const label = $(".rowLabel", rowOf("saberWidth"));
  assert.deepEqual(
    [...label.children].map((el) => el.className),
    ["mapTag", "rowReset"],
  );
  assert.ok(rowOf("saberWidth").classList.contains("mapHeld"));
  assert.ok(input("saberWidth").disabled);
  assert.ok(rowOf("masterSettingsSlider").classList.contains("mapHeld"));
  assert.ok(input("masterSettingsSlider").disabled);
  assert.deepEqual(
    [...$(".rowLabel", rowOf("trailType")).children].map((el) => el.className),
    ["mapTag vivify", "rowReset"],
  );
  assert.ok(!input("trailType").disabled);
  assert.ok(rowOf("hlOutlineMiss").classList.contains("mapHeld"));
  assert.ok(input("hlOutlineMissColor").disabled);
  assert.ok(!$(".rowReset", rowOf("hlOutlineMiss")).hasAttribute("disabled"));
  // a held row does not count for its section
  const sabers = [...$$('.settings-tab-pane[data-tab="sabers"] h3')].find(
    (h) => h.firstChild!.textContent === "Sabers",
  )!;
  assert.ok(!sabers.classList.contains("changed"));
  main.lazy.setMarks([]);
  await settle();
  assert.deepEqual(
    [...label.children].map((el) => el.className),
    ["rowReset"],
  );
  assert.deepEqual(
    [
      input("saberWidth").disabled,
      input("masterSettingsSlider").disabled,
      input("hlOutlineMissColor").disabled,
    ],
    [false, false, false],
  );
  // one disabled by its own script stays so
  assert.ok(select("randomScoreSource").disabled);
  assert.ok(sabers.classList.contains("changed"));
});
