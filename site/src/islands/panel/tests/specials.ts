import assert from "node:assert/strict";
import { test } from "node:test";
import { LazySettingsPanel } from "../lazy.ts";
import {
  $,
  $$,
  dom,
  fire,
  firstPaint,
  freshHost,
  host,
  icons,
  input,
  islands,
  modules,
  rowOfProfile,
  select,
  settle,
} from "./harness.ts";

const RADIANS_PER_DEGREE = Math.PI / 180;

test("the specials draw the page’s states: hints, Cinema, CustomLevels, the jump, the camera, the parts, the colors", async () => {
  freshHost(firstPaint);
  localStorage.setItem("settings", JSON.stringify({}));
  const settings = new modules.Settings();
  const calls: unknown[][] = [];
  const call =
    (name: string) =>
    (...args: unknown[]) =>
      void calls.push([name, ...args]);
  const lazy = new LazySettingsPanel(
    host(),
    settings,
    icons,
    async () => islands,
  );
  lazy.setHint("cinemaStatus", { text: "Off." });
  lazy.setHint("cinemaStatus", {
    text: "YouTube video abc (config: map: cinema-video.json).",
  });
  lazy.setHint("cameraPreviewHint", { hidden: false });
  lazy.setOptionText("environment", "map", "Billie");
  assert.equal(
    lazy.optionText("environment", "map", "Map’s environment"),
    "Billie",
  );
  Object.assign(lazy.views, {
    cinema: {
      view: { offsetMs: 20, offsetNote: "yours" },
      adjustOffset: call("offset"),
      setTotalOffset: call("totalOffset"),
    },
    customLevels: {
      view: {
        status: "Using: CustomLevels",
        title: "D:/CustomLevels",
        selectDisabled: false,
        clearDisabled: true,
      },
      select: call("select"),
      clear: call("clear"),
    },
    jump: {
      view: {
        value: 18.5,
        label: "18.50",
        defaultAt: 30,
        defaultText: "17.00",
        speedAt: null,
        speedText: "0",
      },
      slide: call("slide"),
      enter: call("enter"),
      pickDefault: call("pickDefault"),
    },
    camera: {
      view: {
        active: true,
        preview: true,
        saved: false,
        freePose: {
          px: 1.5,
          py: 2,
          pz: -3.25,
          rx: 10 * RADIANS_PER_DEGREE,
          ry: 45.5 * RADIANS_PER_DEGREE,
        },
      },
      togglePov: call("togglePov"),
      mode: call("mode"),
      setPose: call("setPose"),
      preset: call("preset"),
      save: call("save"),
      restore: call("restore"),
    },
    viewer: {
      parts: {
        list: [
          { key: "l:a", name: "Ring lights", group: "lights" },
          { key: "o:b", name: "Floor", group: "objects" },
        ],
        hidden: ["o:b"],
      },
      showParts: call("show"),
      hideAllParts: call("hideAll"),
    },
    colors: {
      view: {
        keys: [
          "leftSaberColor",
          "rightSaberColor",
          "environmentColor0",
          "environmentColor1",
          "environmentColorW",
          "environmentColor0Boost",
          "environmentColor1Boost",
          "environmentColorWBoost",
          "obstaclesColor",
        ],
        profile: [
          "#123456",
          null,
          null,
          null,
          null,
          null,
          null,
          null,
          "#abcdef",
        ],
        unset: [
          "#bf2121",
          "#335aff",
          "#d91616",
          "#30acff",
          "#ffffff",
          "#d91616",
          "#30acff",
          "#ffffff",
          "#ff3030",
        ],
        presets: [
          ["custom", "Custom", ""],
          ["thefirst", "The First", "Also: Default"],
        ],
        preset: "thefirst",
        resetShown: false,
      },
      input: call("input"),
      setProfile: call("profile"),
      loadPresets: call("loadPresets"),
      usePreset: call("usePreset"),
      reset: call("reset"),
    },
    playlists: {
      open: (text: string) => (
        calls.push(["playlist", text]),
        /^\d+$/.test(text) ? null : "Not a playlist id or link."
      ),
      openFile: async () => {
        throw new Error("bad file");
      },
    },
  });
  await lazy.load();
  await settle();
  const text = (id: string) =>
    dom.window.document.getElementById(id)!.textContent;
  assert.equal(
    text("cinemaStatus"),
    "YouTube video abc (config: map: cinema-video.json).",
  );
  assert.deepEqual(
    [text("cinemaOffsetNote"), input("cinemaOffsetTyped").value],
    ["yours", "20"],
  );
  ($('.cinemaOffset [data-offset="-100"]') as HTMLButtonElement).click();
  input("cinemaOffsetTyped").value = "-35";
  fire(input("cinemaOffsetTyped"), "change");
  assert.equal(text("customLevelsFolderStatus"), "Using: CustomLevels");
  assert.equal(
    (
      dom.window.document.getElementById(
        "clearCustomLevelsFolder",
      ) as HTMLButtonElement
    ).disabled,
    true,
  );
  assert.deepEqual(
    [
      input("jd").value,
      input("jdTyped").value,
      text("jdPoint"),
      $("#jdTick").style.left,
      $("#vnjsjdTick").style.display,
    ],
    ["18.5", "18.50", "17.00", "30%", "none"],
  );
  $("#jdPoint").click();
  input("jdTyped").value = "99";
  fire(input("jdTyped"), "change");
  assert.deepEqual(
    $$("#cameraMode button").map((b) => [b.className, b.textContent]),
    [
      ["", "Free camera"],
      ["active", "Player"],
    ],
  );
  assert.deepEqual(
    [
      (dom.window.document.getElementById("cameraSave") as HTMLButtonElement)
        .disabled,
      (dom.window.document.getElementById("cameraRestore") as HTMLButtonElement)
        .disabled,
    ],
    [true, true],
  );
  const places = ["X", "Y", "Z", "Pitch", "Yaw"].map((part) => [
    input("freeCamera" + part),
    input(`freeCamera${part}Typed`),
  ]);
  assert.deepEqual(
    places.map(([, typed]) => typed.value),
    ["1.5", "2", "-3.25", "10", "-45.5"],
  );
  assert.ok(places.flat().every((el) => el.disabled));
  places.flat().forEach((el) => (el.disabled = false));
  places[2][0].value = "2.5";
  fire(places[2][0], "input");
  places[0][1].value = "12.345";
  fire(places[0][1], "change");
  places[3][1].value = "-100";
  fire(places[3][1], "change");
  await settle();
  assert.deepEqual(calls.splice(4), [
    ["setPose", { pz: 2.5 }],
    ["setPose", { px: 12.345 }],
    ["setPose", { rx: -Math.PI / 2 }],
  ]);
  // in first person nothing to reset
  assert.ok(
    places.every(
      ([range]) => !range.closest(".row")!.classList.contains("changed"),
    ),
  );
  ($('#cameraMode [data-mode="free"]') as HTMLButtonElement).click();
  (
    dom.window.document.getElementById("cameraToLeft") as HTMLButtonElement
  ).click();
  assert.ok($("#envPartsHead").classList.contains("partsHidden"));
  assert.deepEqual(
    $$("#envParts input[type=checkbox]").map((el) => [
      el.dataset.group ?? el.dataset.part,
      (el as HTMLInputElement).checked,
    ]),
    [
      ["lights", true],
      ["l:a", true],
      ["objects", false],
      ["o:b", false],
    ],
  );
  (
    dom.window.document.getElementById("envPartsHideAll") as HTMLButtonElement
  ).click();
  const floor = $('#envParts [data-part="o:b"]') as HTMLInputElement;
  floor.checked = true;
  fire(floor, "change");
  assert.deepEqual(
    [
      input("leftSaberColor").value,
      input("rightSaberColor").value,
      input("obstaclesColor").value,
    ],
    ["#123456", "#335aff", "#abcdef"],
  );
  assert.deepEqual(
    [rowOfProfile("leftSaberColor"), rowOfProfile("rightSaberColor")],
    [false, true],
  );
  ($('[data-clear="obstaclesColor"]') as HTMLButtonElement).click();
  assert.deepEqual(
    [
      [...select("colorPreset").options].map((o) => o.value),
      select("colorPreset").value,
    ],
    [["custom", "thefirst"], "thefirst"],
  );
  assert.equal(
    dom.window.document.getElementById("resetColors")!.style.display,
    "none",
  );
  // "Open playlist": an id by its button or Enter, a text that names none, a file that does not read
  input("playlistOpenInput").value = "12";
  (
    dom.window.document.getElementById(
      "playlistOpenButton",
    ) as HTMLButtonElement
  ).click();
  input("playlistOpenInput").value = "nothing";
  fire(input("playlistOpenInput"), "keydown", { key: "Enter" });
  await settle();
  assert.equal(text("playlistOpenStatus"), "Not a playlist id or link.");
  const picker = input("playlistFilePicker");
  Object.defineProperty(picker, "files", {
    value: [new dom.window.File(["x"], "mine.bplist")],
    configurable: true,
  });
  fire(picker, "change");
  await settle();
  assert.equal(
    text("playlistOpenStatus"),
    "Could not read mine.bplist: bad file",
  );
  assert.deepEqual(calls, [
    ["offset", -100],
    ["totalOffset", -35],
    ["pickDefault"],
    ["enter", 50],
    ["mode", false],
    ["preset", "left"],
    ["hideAll", true],
    ["show", ["o:b"], true],
    ["profile", 8, null],
    ["playlist", "12"],
    ["playlist", "nothing"],
  ]);
});

test("the free camera's pose: a moved part's ↺, a double-click, the section's Reset and its Undo", async () => {
  freshHost(firstPaint);
  const calls: unknown[] = [];
  const lazy = new LazySettingsPanel(
    host(),
    new modules.Settings(),
    icons,
    async () => islands,
  );
  // px shows as its default, 0
  const freePose = {
    px: 0.00123,
    py: 1.23456,
    pz: 7.54321,
    rx: 0.123456,
    ry: 4.123456,
  };
  Object.assign(lazy.views, {
    camera: {
      view: { active: false, preview: false, saved: false, freePose },
      setPose: (pose: unknown) => void calls.push(pose),
    },
  });
  await lazy.load();
  await settle();
  const row = (part: string) =>
    input("freeCamera" + part).closest(".row") as HTMLElement;
  assert.deepEqual(
    ["X", "Y", "Z", "Pitch", "Yaw"].map((part) =>
      row(part).classList.contains("changed"),
    ),
    [false, true, true, true, true],
  );
  assert.equal($(".rowReset", row("Z")).title, "Reset to default (2)");
  $(".rowReset", row("Z")).click();
  fire(input("freeCameraYaw"), "dblclick");
  assert.deepEqual(calls.splice(0), [{ pz: 2 }, { ry: 0 }]);
  const head = $$('.settings-tab-pane[data-tab="camera"] h3').find(
    (h) => h.firstChild!.textContent === "Free camera",
  )!;
  assert.ok(head.classList.contains("changed"));
  $(".sectionReset", head).click();
  await settle();
  assert.deepEqual(calls.splice(0), [
    { py: 1.75 },
    { pz: 2 },
    { rx: 0 },
    { ry: 0 },
  ]);
  // back to the exact pose, not the one shown
  $(".panelToast button").click();
  assert.deepEqual(calls, [
    { py: freePose.py },
    { pz: freePose.pz },
    { rx: freePose.rx },
    { ry: freePose.ry },
  ]);
});
