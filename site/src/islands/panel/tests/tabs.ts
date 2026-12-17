import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  $$,
  container,
  dom,
  fire,
  firstPaint,
  main,
  scrolled,
  setMain,
  settle,
  startup,
} from "./harness.ts";

test("the saved tab; a tab, its button, its pane", async () => {
  const active = () => [
    $$(".settings-tab-button.active").map((b) => b.dataset.tab),
    $$(".settings-tab-pane.active").map((p) => p.dataset.tab),
  ];
  assert.deepEqual(active(), [["audio"], ["audio"]]);
  $('.settings-tab-button[data-tab="camera"]').click();
  await settle();
  assert.deepEqual(active(), [["camera"], ["camera"]]);
  assert.equal(main.settings.get("settingsTab"), "camera");
});

test("the load tabs: hidden until a load shows them, Graphics while gone, back when they return", async () => {
  const button = (tab: string) => $(`.settings-tab-button[data-tab="${tab}"]`);
  assert.deepEqual(
    ["mapview", "cinema", "chroma"].map((tab) => button(tab).hidden),
    [true, true, true],
  );
  main.lazy.showLoadTab("cinema", true);
  await settle();
  assert.equal(button("cinema").hidden, false);
  button("cinema").click();
  main.lazy.showLoadTab("cinema", false);
  await settle();
  assert.equal(button("cinema").hidden, true);
  assert.ok(button("graphics").classList.contains("active"));
  main.lazy.showLoadTab("cinema", true);
  await settle();
  assert.ok(button("cinema").classList.contains("active"));
  // another tab chosen: the next one does not take it over
  main.lazy.showLoadTab("cinema", false);
  button("player").click();
  main.lazy.showLoadTab("cinema", true);
  await settle();
  assert.ok(button("player").classList.contains("active"));
});

test("the Rendering tab: hidden, and not opened when saved, where the page has no render queue", async () => {
  await startup(firstPaint, {
    stored: { settingsTab: "rendering" },
    writes: false,
  });
  await settle();
  assert.equal($('.settings-tab-button[data-tab="rendering"]').hidden, true);
  assert.ok(
    !$('.settings-tab-pane[data-tab="rendering"]').classList.contains("active"),
  );
  setMain(await startup());
});

test("a saved load tab opens once a load shows it", async () => {
  const page = await startup(firstPaint, {
    stored: { settingsTab: "chroma" },
    writes: false,
  });
  await settle();
  assert.ok(
    $('.settings-tab-button[data-tab="player"]').classList.contains("active"),
  );
  page.lazy.showLoadTab("chroma", true);
  await settle();
  assert.ok(
    $('.settings-tab-button[data-tab="chroma"]').classList.contains("active"),
  );
  setMain(await startup());
});

test("the links: a hidden tab’s does nothing; the mod hints show with their tabs", async () => {
  const links = $(".modEnvLinks");
  const hint = (mod: string) => $(`[data-mod="${mod}"]`, links);
  assert.deepEqual(
    [links.hidden, hint("chroma").hidden, hint("cinema").hidden],
    [true, true, true],
  );
  main.lazy.showLoadTab("chroma", true);
  await settle();
  assert.deepEqual(
    [links.hidden, hint("chroma").hidden, hint("cinema").hidden],
    [false, false, true],
  );
  $('[data-goto="cinema"]').click();
  await settle();
  assert.ok(
    !$('.settings-tab-button[data-tab="cinema"]').classList.contains("active"),
  );
  $('[data-goto="chroma"]', links).click();
  await settle();
  assert.ok(
    $('.settings-tab-button[data-tab="chroma"]').classList.contains("active"),
  );
  assert.equal(main.settings.get("settingsTab"), "chroma");
  main.lazy.showLoadTab("chroma", false);
});

test("each tab keeps its scroll; the panel opening shows the active tab’s button", async () => {
  const content = $(".tab-content");
  container().classList.add("settingsActive");
  main.lazy.showTab("camera");
  content.scrollTop = 120;
  fire(content, "scroll");
  main.lazy.showTab("audio");
  assert.equal(content.scrollTop, 0);
  content.scrollTop = 40;
  fire(content, "scroll");
  main.lazy.showTab("camera");
  assert.equal(content.scrollTop, 120);
  scrolled.length = 0;
  main.lazy.opened();
  assert.deepEqual(scrolled, [$('.settings-tab-button[data-tab="camera"]')]);
  container().classList.remove("settingsActive");
  main.lazy.showTab("audio");
  assert.equal(content.scrollTop, 120);
});

test("the inner tabs: a pick, ← / →, and a script’s pick only while the tab does not show", async () => {
  const strip = $('.settings-tab-pane[data-tab="sabers"] .subTabs');
  const panes = () =>
    $$('.settings-tab-pane[data-tab="sabers"] > .subTabPane').map((p) => [
      p.dataset.sub,
      p.hidden,
    ]);
  const selected = () =>
    $$("[role=tab]", strip).map((b) => b.getAttribute("aria-selected"));
  assert.deepEqual(panes(), [
    ["settings", false],
    ["reesabers", true],
    ["custom", true],
  ]);
  main.lazy.autoSubTab("sabers", "reesabers");
  await settle();
  assert.deepEqual(selected(), ["false", "true", "false"]);
  assert.deepEqual(panes(), [
    ["settings", true],
    ["reesabers", false],
    ["custom", true],
  ]);
  $('[data-sub="custom"]', strip).click();
  await settle();
  assert.deepEqual(panes(), [
    ["settings", true],
    ["reesabers", true],
    ["custom", false],
  ]);
  main.lazy.autoSubTab("sabers", "settings");
  await settle();
  assert.deepEqual(selected(), ["false", "false", "true"]);
  fire($('[data-sub="custom"]', strip), "keydown", { key: "ArrowRight" });
  await settle();
  assert.deepEqual(selected(), ["true", "false", "false"]);
  assert.equal(
    dom.window.document.activeElement,
    $('[data-sub="settings"]', strip),
  );
  // the Notes tab, shown: no script's pick
  const notes = $('.settings-tab-pane[data-tab="notes"] .subTabs');
  container().classList.add("settingsActive");
  main.lazy.showTab("notes");
  main.lazy.autoSubTab("notes", "reesabers");
  await settle();
  assert.equal(
    $('[data-sub="reesabers"]', notes).getAttribute("aria-selected"),
    "false",
  );
  container().classList.remove("settingsActive");
  main.lazy.autoSubTab("notes", "reesabers");
  await settle();
  assert.equal(
    $('[data-sub="reesabers"]', notes).getAttribute("aria-selected"),
    "true",
  );
});
