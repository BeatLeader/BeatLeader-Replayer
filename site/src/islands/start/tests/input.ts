import assert from "node:assert/strict";
import { test } from "node:test";
import { $, dom, main, requests, settle, type } from "./harness.ts";

test("← / → switch the tabs and move the focus", async () => {
  $("#startTabReplays").focus();
  $("#startTabReplays").dispatchEvent(
    new dom.window.KeyboardEvent("keydown", {
      key: "ArrowRight",
      bubbles: true,
      cancelable: true,
    }),
  );
  assert.equal(dom.window.document.activeElement, $("#startTabMaps"));
  await settle();
  assert.equal($("#startTabMaps").getAttribute("aria-selected"), "true");
  assert.equal(localStorage.getItem("bsr.startTab"), "maps");
  // the lists are kept for the page's life
  assert.equal(requests.length, 2);
  assert.equal($("#startItems a.startItem").dataset.kind, "map");
});

test("the hint as the text changes; Enter opens; an error shows until the text changes", async () => {
  const hint = $("#startHint");
  type(main.host, "3f2a1");
  await settle();
  assert.equal(hint.textContent, "BeatSaver map 3f2a1 — Enter to preview");
  $("#startForm").dispatchEvent(
    new dom.window.Event("submit", { bubbles: true, cancelable: true }),
  );
  assert.deepEqual(main.calls.splice(0), [
    ["openPreview", { key: "3f2a1" }, {}],
  ]);
  type(main.host, "not a map");
  await settle();
  assert.equal(hint.className, "startHint");
  $("#startForm").dispatchEvent(
    new dom.window.Event("submit", { bubbles: true, cancelable: true }),
  );
  await settle();
  assert.deepEqual(
    [hint.className, hint.textContent, main.calls.length],
    ["startHint error", "Not a bsr code, a map hash or a link.", 0],
  );
  type(main.host, "not a map!");
  await settle();
  assert.deepEqual(
    [hint.className, hint.textContent],
    [
      "startHint",
      "A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash or a zip link",
    ],
  );
  type(main.host, "");
  $("#startForm").dispatchEvent(
    new dom.window.Event("submit", { bubbles: true, cancelable: true }),
  );
  assert.equal(dom.window.document.activeElement, $("#startInput"));
});

test("a pasted text that names something opens at once", async () => {
  type(main.host, "abc");
  $("#startInput").dispatchEvent(
    new dom.window.Event("paste", { bubbles: true }),
  );
  await settle();
  assert.deepEqual(main.calls.splice(0), [["openPreview", { key: "abc" }, {}]]);
  type(main.host, "");
});

test("the Editor tab: ← / → reach it and wrap; its field and files open the map editor", async () => {
  const key = (el: HTMLElement, name: string) =>
    el.dispatchEvent(
      new dom.window.KeyboardEvent("keydown", {
        key: name,
        bubbles: true,
        cancelable: true,
      }),
    );
  $("#startTabMaps").focus();
  key($("#startTabMaps"), "ArrowRight");
  await settle();
  assert.equal(dom.window.document.activeElement, $("#startTabEditor"));
  assert.equal($("#startTabEditor").getAttribute("aria-selected"), "true");
  assert.equal(localStorage.getItem("bsr.startTab"), "editor");
  assert.equal($("#startEdit").hidden, false);
  assert.equal($(".startList").hidden, true);
  assert.deepEqual(main.calls.splice(0), [["mapsFolder.show"]]);
  assert.equal($("#startEdit .startEditMaps").hidden, false);
  assert.ok($("#startEdit .startEditMaps .localBar"));
  assert.equal(
    $("#startInput").getAttribute("placeholder"),
    "bsr code, map page or zip link to edit",
  );
  type(main.host, "3f2a1");
  await settle();
  assert.equal(
    $("#startHint").textContent,
    "BeatSaver map 3f2a1 — Enter to edit",
  );
  $("#startForm").dispatchEvent(
    new dom.window.Event("submit", { bubbles: true, cancelable: true }),
  );
  assert.deepEqual(main.calls.splice(0), [["editMap", { key: "3f2a1" }, {}]]);
  type(main.host, "");
  const zip = new dom.window.File(["PK"], "map.zip");
  main.page.openFiles([zip]);
  assert.deepEqual(main.calls.splice(0), [["editFiles", [zip]]]);
  // a YouTube link: its audio asked for at once on a paste, then the form's choices handed over
  const link = $("#startNewLink") as HTMLInputElement;
  link.dispatchEvent(new dom.window.Event("paste", { bubbles: true }));
  link.value = "https://youtu.be/dQw4w9WgXcQ";
  link.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  await settle();
  await settle();
  assert.deepEqual(main.calls.splice(0), [["videoSong", "dQw4w9WgXcQ"]]);
  assert.equal(
    $(".newMapVideo strong").textContent,
    "Artist - Song (Official Video)",
  );
  assert.equal(
    $(".newMapVideo .newMapNote").textContent!.trim(),
    "Downloading the audio: 1.0 of 4.0 MB",
  );
  assert.ok($("#startNewCinema"));
  $("#startEdit form.newMapForm").dispatchEvent(
    new dom.window.Event("submit", { bubbles: true, cancelable: true }),
  );
  const [[name, request]] = main.calls.splice(0) as [
    string,
    Record<string, unknown>,
  ][];
  assert.equal(name, "newMap");
  assert.deepEqual(
    { ...request, song: (request.song as { id: string }).id },
    { song: "dQw4w9WgXcQ", bpm: null, cinema: false, analyze: true },
  );
  // the video a new map took is not cancelled when the field is cleared
  link.value = "";
  link.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  await settle();
  assert.deepEqual(main.calls.splice(0), []);
  assert.equal($(".newMapVideo"), null);
  key($("#startTabEditor"), "ArrowRight");
  await settle();
  assert.equal(dom.window.document.activeElement, $("#startTabReplays"));
  key($("#startTabReplays"), "ArrowLeft");
  await settle();
  assert.equal(dom.window.document.activeElement, $("#startTabEditor"));
  assert.deepEqual(main.calls.splice(0), [["mapsFolder.show"]]);
  $("#startTabMaps").click();
  await settle();
  assert.equal($("#startEdit").hidden, true);
});
