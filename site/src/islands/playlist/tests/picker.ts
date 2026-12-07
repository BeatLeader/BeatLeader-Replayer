import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  dom,
  json,
  playlistRoutes,
  requests,
  routes,
  settle,
  startPage,
} from "./harness.ts";

test('"Add to playlist": the menu item, the dialog\'s list, an add, a note saved, a new playlist', async () => {
  playlistRoutes({ logged: true });
  routes.set(
    "GET /v2/user/playlists",
    json([
      {
        id: 5,
        type: "replays",
        role: "owner",
        title: "Mine",
        cover: "m.png",
        items: [
          { id: 50, replayType: "score", replayId: 42, description: "old" },
        ],
      },
      { id: 6, type: "replays", role: "editor", title: "Shared", items: [] },
      { id: 7, type: "maps", role: "owner", title: "Maps", items: [] },
    ]),
  );
  routes.set(
    "POST /v2/playlist/6/items",
    json({ items: [{ id: 60, replayType: "score", replayId: 42 }] }),
  );
  routes.set("PATCH /v2/playlist/5/items/50", json({ revision: 2 }));
  routes.set("PATCH /v2/playlist/6/items/60", json({ revision: 2 }));
  routes.set(
    "POST /v2/playlist?type=replays",
    json({
      id: 8,
      title: "Favorite replays",
      items: [{ id: 80, replayType: "score", replayId: 42 }],
    }),
  );
  const { playlist, loads, setSource } = await startPage();
  // a replay without a playlist playing
  playlist.onReplayUnload({ scoreId: "42" });
  setSource({ scoreId: "42" });
  await settle();
  // the chrome's context menu offers the item and opens the dialog (ui.playlistMenu)
  assert.equal(playlist.canAddReplay(), true);
  playlist.openPicker();
  await settle(6);
  assert.deepEqual(loads, { islands: 1, library: 1 });
  assert.ok($("#playlistPicker").classList.contains("open"));
  const note = $("#playlistPickerNote") as HTMLTextAreaElement;
  assert.deepEqual(
    [note.value, note.placeholder, $("#playlistPickerNoteHint").textContent],
    [
      "old",
      "Note for this replay, e.g. what to watch for (optional)",
      "Note changes save to the playlist that have it, and go with new adds.",
    ],
  );
  const rows = () =>
    [
      ...$("#playlistPickerList").querySelectorAll(".playlistPickerRow"),
    ] as HTMLButtonElement[];
  assert.deepEqual(
    rows().map((row) => [
      row.className,
      row.title,
      row.textContent,
      row.querySelector("img")!.getAttribute("src"),
    ]),
    [
      [
        "playlistPickerRow in",
        "Remove the replay from this playlist",
        "Mine1 replay",
        "m.png",
      ],
      [
        "playlistPickerRow",
        "Add the replay to this playlist",
        "Shared0 replays · shared with you",
        "https://beatleader.xyz/assets/defaultplaylisticon.png",
      ],
    ],
  );
  rows()[1].click();
  await settle(4);
  assert.deepEqual(
    rows().map((row) => row.className),
    ["playlistPickerRow in", "playlistPickerRow in"],
  );
  assert.equal(
    $("#playlistPickerNoteHint").textContent,
    "Note changes save to the 2 playlists that have it, and go with new adds.",
  );
  note.value = "new note";
  note.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  note.dispatchEvent(new dom.window.Event("blur"));
  await settle(4);
  assert.equal(
    $("#playlistPickerNoteHint").textContent,
    "Saved to the 2 playlists that have it.",
  );
  $("#playlistPickerNew").click();
  await settle(1);
  assert.ok($("#playlistPickerCreate").classList.contains("open"));
  $("#playlistPickerCreate").dispatchEvent(
    new dom.window.Event("submit", { bubbles: true, cancelable: true }),
  );
  await settle(4);
  assert.deepEqual(
    rows().map((row) => row.textContent),
    [
      "Favorite replays1 replay",
      "Mine1 replay",
      "Shared1 replay · shared with you",
    ],
  );
  const sent = requests
    .filter((r) => r.method !== "GET")
    .map((r) => [r.method, r.path, r.body]);
  assert.deepEqual(sent, [
    [
      "POST",
      "/v2/playlist/6/items",
      [{ replayType: "score", id: 42, description: "old" }],
    ],
    ["PATCH", "/v2/playlist/5/items/50", { description: "new note" }],
    ["PATCH", "/v2/playlist/6/items/60", { description: "new note" }],
    [
      "POST",
      "/v2/playlist?type=replays",
      {
        playlistTitle: "Favorite replays",
        replays: [{ replayType: "score", id: 42, description: "new note" }],
      },
    ],
  ]);
  // Escape closes it; the page's keys stay off while it is open
  dom.window.document.dispatchEvent(
    new dom.window.KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
  );
  await settle(1);
  assert.equal($("#playlistPicker").classList.contains("open"), false);
});
