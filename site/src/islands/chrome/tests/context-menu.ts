import assert from "node:assert/strict";
import { test } from "node:test";
import { $, click, dom, settle, startup } from "./harness.ts";

test("the context menu opens on the scene and copies links; a click elsewhere closes it", async () => {
  const { calls } = startup("production");
  $("#view").dispatchEvent(
    new dom.window.MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: 200,
      clientY: 100,
    }),
  );
  await settle();
  assert.ok($("#ctxMenu").classList.contains("open"));
  assert.equal($("#ctxMenu").style.top, "90px");
  click($("#copyURLtime"));
  await settle();
  assert.deepEqual(
    calls.filter((c) => c[0] === "copyUrl"),
    [["copyUrl", true, false]],
  );
  assert.ok($("#ctxMenu").classList.contains("open"));
  assert.equal(
    $(".hotkey-notification .hotkey-text").textContent,
    "Link copied",
  );
  click($("#hud"));
  await settle();
  assert.ok(!$("#ctxMenu").classList.contains("open"));
});

test('the context menu offers "Add to playlist" as the playlists answer, and gives way to their dialog', async () => {
  const { ui } = startup("production");
  const opened: string[] = [];
  let available = false;
  ui.playlistMenu = {
    available: () => available,
    open: () => opened.push("picker"),
  };
  const open = async () => {
    $("#view").dispatchEvent(
      new dom.window.MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        clientX: 200,
        clientY: 100,
      }),
    );
    await settle();
  };
  await open();
  assert.equal($("#addToPlaylist").style.display, "none");
  available = true;
  await open();
  assert.equal($("#addToPlaylist").style.display, "");
  click($("#addToPlaylist"));
  await settle();
  assert.deepEqual(
    [$("#ctxMenu").classList.contains("open"), opened],
    [false, ["picker"]],
  );
});
