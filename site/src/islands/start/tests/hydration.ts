import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  bundle,
  islandChunks,
  main,
  mount,
  requests,
  setMain,
  withoutAnchors,
} from "./harness.ts";

test("the islands’ chunks hold no page module or shared/icons.json", () => {
  assert.ok(islandChunks.length > 1);
  for (const chunk of islandChunks)
    assert.deepEqual(
      chunk.modules.filter(
        (id) => id.startsWith("src/app/") || id === "../shared/icons.json",
      ),
      [],
      chunk.fileName,
    );
  // query.ts, net.ts, env-shots.ts, icons.json texts
  for (const text of [
    "Paste a score id or a link.",
    "cdn.envs.beatleader.com",
    "assets/env-shots/",
    "Expert+",
    "M7 4l13 8-13 8z",
  ])
    assert.ok(!bundle.includes(text), text);
});

test("hydration keeps the server-rendered elements, My maps’ too", () => {
  const host = $("#startPage");
  const elements = [...host.querySelectorAll("*")];
  const local = [...$("#startLocal").querySelectorAll("*")].map(
    (el) => el.outerHTML,
  );
  localStorage.setItem("bsr.startTab", "maps");
  const warnings: unknown[] = [];
  const { warn, error } = console;
  console.warn = console.error = (...args: unknown[]) =>
    void warnings.push(args);
  try {
    setMain(mount(host));
  } finally {
    Object.assign(console, { warn, error });
  }
  assert.deepEqual(warnings, []);
  const now = [...host.querySelectorAll("*")];
  assert.equal(now.length, elements.length);
  now.forEach((el, i) =>
    assert.ok(el === elements[i], `element ${i} <${el.tagName}> replaced`),
  );
  // what My maps draws once the island is in: its anchors apart, nothing until it lists a folder
  assert.deepEqual(
    [...$("#startLocal").querySelectorAll("*")].map((el) =>
      withoutAnchors(el.outerHTML),
    ),
    local.map(withoutAnchors),
  );
});

test("the stored tab and the browser’s attributes over the first paint", () => {
  const tabs = [
    $("#startTabReplays"),
    $("#startTabMaps"),
    $("#startTabEditor"),
  ];
  assert.deepEqual(
    tabs.map((b) => [
      b.getAttribute("aria-selected"),
      b.getAttribute("tabindex"),
    ]),
    [
      ["false", "-1"],
      ["true", "0"],
      ["false", "-1"],
    ],
  );
  assert.equal($("#startEdit").hidden, true);
  assert.equal($("#startPage").dataset.tab, "maps");
  const input = $("#startInput");
  assert.deepEqual(
    [input.getAttribute("placeholder"), input.getAttribute("aria-label")],
    ["bsr code, map page or zip link", "A map: bsr code, map page or zip link"],
  );
  assert.equal(
    $("#startHint").textContent,
    "A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash or a zip link",
  );
  assert.equal($("#startListTitle").textContent, "Trending maps · past week");
  assert.equal($(".startSource").hidden, false);
  assert.equal($("#startFileInput").getAttribute("accept"), ".zip");
  assert.equal(main.page.visible, false);
  assert.deepEqual(requests, []);
});
