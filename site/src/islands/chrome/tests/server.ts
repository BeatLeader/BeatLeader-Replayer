import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import { $, type Page, dom, modules, pages, startup } from "./harness.ts";

test("the server renders the chrome where the page had it, the chips in the corner", () => {
  const document = new JSDOM(pages.production).window.document;
  const ids = [...document.body.children].map((el) => el.id);
  assert.deepEqual(ids.slice(0, 6), [
    "stage",
    "hud",
    "loading",
    "chromeBar",
    "settingsContainer",
    "playlistPanel",
  ]);
  assert.deepEqual(
    [...document.getElementById("chromeBar")!.children].map((el) => el.id),
    ["skipIntro", "corner", "controls"],
  );
  assert.deepEqual(
    [...document.getElementById("chromeMenus")!.children].map((el) => el.id),
    ["randomReplay", "ctxMenu"],
  );
  assert.deepEqual(
    [...document.getElementById("details")!.children].map((el) => el.id),
    ["songChip", "playerChip"],
  );
  assert.deepEqual(
    [...document.getElementById("barRight")!.children].map(
      (el) => el.id || el.className,
    ),
    [
      "hiddenObjects",
      "speedControl",
      "volumeControl",
      "effectsToggle",
      "settingsButton",
      "follow360Button",
      "povswitch barButton",
      "controlsFullscreen barButton",
      "overlayCollapse",
      "overlayClose",
    ],
  );
  // as the page painted them: empty chips not yet hidden, no Font Awesome placeholders left
  assert.equal(document.getElementById("songChip")!.className, "chip");
  assert.equal(document.querySelector("#chromeBar i, #chromeMenus i"), null);
  assert.equal(document.getElementById("songTime")!.textContent, "0:00 / -:--");
  assert.equal(document.getElementById("miniChrome"), null);
  assert.equal(
    document.getElementById("volumeSlider")!.getAttribute("value"),
    "0.3",
  );
  assert.equal(
    document.querySelector(".volumeMasterLabel")!.textContent,
    "30%",
  );
});

for (const mode of ["production", "development"] as const) {
  test(`hydration keeps the ${mode} markup's elements`, () => {
    dom.window.document.body.innerHTML = pages[mode];
    const before = [
      ...$("#chromeBar").querySelectorAll("*"),
      ...$("#chromeMenus").querySelectorAll("*"),
    ];
    const warnings: unknown[] = [];
    const { warn, error } = console;
    console.warn = console.error = (...args: unknown[]) =>
      void warnings.push(args);
    let page: Page;
    try {
      page = startup(mode, false);
    } finally {
      Object.assign(console, { warn, error });
    }
    assert.deepEqual(warnings, []);
    // the chips moved to the bar (a wide screen); everything else is the server's
    const kept = before.filter((el) => !el.closest("#songChip, #playerChip"));
    assert.ok(
      kept.every((el) => el.isConnected),
      kept
        .filter((el) => !el.isConnected)
        .map((el) => el.outerHTML.slice(0, 80))
        .join("\n"),
    );
    assert.deepEqual(
      [...$("#infoChips").children].map((el) => el.id),
      ["backToPreview", "songChip", "playerChip"],
    );
    assert.equal($("#songChip").className, "chip empty");
    assert.equal(page!.ui.els.barMid.parentElement!.id, "barLeft");
  });
}

test("the server's speed view is the engine's at 1x", () => {
  const { speedView, serverSpeed } = modules.production;
  assert.deepEqual(JSON.parse(speedView()), serverSpeed);
});

test("the server's volume view is the boot package's at the defaults", () => {
  const { volumeView, serverVolume } = modules.production;
  assert.deepEqual(volumeView(), serverVolume);
});
