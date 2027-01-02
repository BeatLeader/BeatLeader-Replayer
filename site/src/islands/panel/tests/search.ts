import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  $$,
  fire,
  input,
  main,
  setMain,
  settle,
  startup,
} from "./harness.ts";

const field = () => input("settingsSearch");

async function search(text: string) {
  field().value = text;
  fire(field(), "input");
  await settle();
}

const shownTabs = () =>
  $$(".settings-tab-button:not([hidden])").map((b) => b.dataset.tab);
const activeTab = () => $(".settings-tab-button.active").dataset.tab;
const pane = (tab: string) => $(`.settings-tab-pane[data-tab="${tab}"]`);
const ownText = (el: Element) =>
  [...el.childNodes]
    .filter((node) => node.nodeType === 3)
    .map((node) => node.textContent)
    .join("")
    .trim();
const shownRows = (tab: string) =>
  $$(".row", pane(tab))
    .filter((row) => !row.closest("[hidden]"))
    .map((row) => ownText(row.querySelector(".rowLabel")!));
const shownHeadings = (tab: string) =>
  $$("h3", pane(tab))
    .filter((h) => !h.closest("[hidden]"))
    .map(ownText);

test("the search: the tabs with a match, their matching rows under their headings; Escape clears it", async () => {
  setMain(await startup());
  main.lazy.showTab("audio");
  await settle();
  await search("trail length");
  assert.deepEqual(shownTabs(), ["sabers"]);
  assert.equal(activeTab(), "sabers");
  assert.deepEqual(shownRows("sabers"), ["Trail length", "Saber length"]);
  assert.deepEqual(shownHeadings("sabers"), ["Trails", "Sabers"]);
  assert.ok(
    $(".settings-tab-pane[data-tab=sabers] .subTabs").closest("[hidden]"),
  );
  assert.equal($(".sectionReset", pane("sabers")), null);
  assert.ok($("h3.searchFirst", pane("sabers")));
  const escape = fire(field(), "keydown", { key: "Escape" });
  await settle();
  assert.ok(escape.defaultPrevented);
  assert.equal(field().value, "");
  assert.equal(activeTab(), "audio");
  assert.ok(shownTabs().includes("graphics"));
  assert.equal(
    $(".settings-tab-pane[data-tab=sabers] .subTabs").closest("[hidden]"),
    null,
  );
});

test("the search: a tab's label shows the tab whole; a heading its section", async () => {
  await search("");
  const before = shownRows("audio");
  await search("audio");
  assert.ok(shownTabs().includes("audio"));
  assert.deepEqual(shownRows("audio"), before);
  await search("back camera");
  assert.deepEqual(shownTabs(), ["camera"]);
  assert.deepEqual(shownHeadings("camera"), [
    "Top camera",
    "Right camera",
    "Back camera",
  ]);
  assert.deepEqual(shownRows("camera"), [
    "Back / forward",
    "Back / forward",
    "Show (bottom right)",
    "Zoom",
    "Render distance",
    "Left / right",
    "Down / up",
  ]);
  await search("");
});

test("the search: the volume and free camera rows one by one, the specials by their words", async () => {
  await search("");
  await search("music");
  assert.equal(activeTab(), "audio");
  assert.deepEqual(
    [
      "masterSettingsSlider",
      "musicSettingsSlider",
      "hitSoundSettingsSlider",
      "delaySettingsSlider",
    ].map((id) => !!input(id).closest("[hidden]")),
    [false, false, true, true],
  );
  await search("y rotation");
  assert.equal(activeTab(), "camera");
  assert.deepEqual(
    ["freeCameraPitch", "freeCameraYaw"].map(
      (id) => !!input(id).closest("[hidden]"),
    ),
    [true, false],
  );
  assert.deepEqual(shownHeadings("camera"), ["Free camera", "First person"]);
  await search("export");
  assert.ok(shownTabs().includes("files"));
  main.lazy.showTab("files");
  await settle();
  assert.deepEqual(shownHeadings("files"), ["Settings"]);
  await search("");
});

test("the search: no match says so; a tab picked meanwhile stays; a query of no words is none", async () => {
  main.lazy.showTab("graphics");
  await settle();
  await search("qqqzzz");
  assert.deepEqual(shownTabs(), []);
  assert.equal($(".searchEmpty")?.textContent, "No settings match “qqqzzz”.");
  await search("bombs");
  assert.equal($(".searchEmpty"), null);
  const tabs = shownTabs();
  assert.ok(tabs.length > 1);
  $(`.settings-tab-button[data-tab="${tabs[1]}"]`).click();
  await settle();
  await search("");
  assert.equal(activeTab(), tabs[1]);
  await search("?!");
  assert.ok(shownTabs().includes("graphics"));
  assert.equal($(".searchEmpty"), null);
  await search("");
  main.lazy.showTab("audio");
  await settle();
});
