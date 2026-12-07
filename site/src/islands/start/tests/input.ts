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
