import assert from "node:assert/strict";
import { test } from "node:test";
import type { PlaylistPanel } from "../panel/playlist-panel.svelte.ts";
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

test("an owner edits: the info, visibility, a note, a row removed and moved; a changed revision reloads", async () => {
  playlistRoutes({ logged: true, role: "owner" });
  let revision = 4;
  const answer = () => () =>
    new Response(JSON.stringify({ revision: ++revision }), { status: 200 });
  routes.set("PATCH /v2/playlist/123", answer());
  routes.set("PATCH /v2/playlist/123/items/1", answer());
  routes.set("DELETE /v2/playlist/123/items/2", answer());
  routes.set(
    "POST /v2/playlist/123/items/3/move?afterItemId=0",
    () => new Response(JSON.stringify({ revision: 99 }), { status: 200 }),
  );
  const { playlist } = await startPage();
  playlist.open("123");
  await playlist.loadPanel();
  await settle(6);
  const panel = $("#playlistPanel");
  assert.deepEqual(
    [
      panel.classList.contains("editable"),
      ($("#playlistVisibility") as HTMLButtonElement).disabled,
      $("#playlistVisibility").title,
      $("#playlistCopy").style.display,
    ],
    [true, false, "Make private", ""],
  );
  assert.equal($(".playlistItem").getAttribute("draggable"), "true");
  assert.ok($(".playlistItem .playlistItemPosition.draggable svg"));
  $("#playlistEditInfo").click();
  await settle(1);
  assert.ok(panel.classList.contains("editingInfo"));
  ($("#playlistTitleInput") as HTMLInputElement).value = "  New title ";
  $("#playlistInfoForm").dispatchEvent(
    new dom.window.Event("submit", { bubbles: true, cancelable: true }),
  );
  $("#playlistVisibility").click();
  await settle(4);
  assert.deepEqual(
    [
      $("#playlistTitle").textContent,
      $("#playlistVisibility").textContent,
      panel.classList.contains("editingInfo"),
    ],
    ["New title", " Private", false],
  );
  // the note editor: Ctrl+Enter saves
  (
    $(
      '.playlistItem[data-id="1"] .playlistItemActions button[title="Edit note"]',
    ) as HTMLElement
  ).click();
  await settle(1);
  const field = $(".playlistNoteForm textarea") as HTMLTextAreaElement;
  assert.deepEqual(
    [
      field.value,
      dom.window.document.activeElement === field,
      $('.playlistItem[data-id="1"]').getAttribute("draggable"),
    ],
    ["Watch the walls", true, "false"],
  );
  field.value = "Watch the arcs ";
  field.dispatchEvent(
    new dom.window.KeyboardEvent("keydown", {
      key: "Enter",
      ctrlKey: true,
      bubbles: true,
    }),
  );
  await settle(4);
  assert.equal(
    $('.playlistItem[data-id="1"] .playlistItemNote').textContent,
    "Watch the arcs",
  );
  (
    $(
      '.playlistItem[data-id="2"] button[title="Remove from playlist"]',
    ) as HTMLElement
  ).click();
  await settle(4);
  assert.deepEqual(
    [...$("#playlistItems").querySelectorAll(".playlistItem")].map((row) =>
      row.getAttribute("data-id"),
    ),
    ["1", "3"],
  );
  (playlist.panel as PlaylistPanel).editing.moveItem(
    (playlist.panel as PlaylistPanel).items[1],
    (playlist.panel as PlaylistPanel).items[0],
    false,
  );
  await settle(8);
  const edits = requests
    .filter((r) => r.method !== "GET")
    .map((r) => [r.method, r.path, r.body]);
  assert.deepEqual(edits, [
    ["PATCH", "/v2/playlist/123", { title: "New title", description: "Desc" }],
    ["PATCH", "/v2/playlist/123", { isPublic: false }],
    ["PATCH", "/v2/playlist/123/items/1", { description: "Watch the arcs" }],
    ["DELETE", "/v2/playlist/123/items/2", undefined],
    ["POST", "/v2/playlist/123/items/3/move?afterItemId=0", undefined],
  ]);
  // the move's answer skipped a revision: the playlist was reloaded (as the server has it)
  assert.deepEqual(
    requests.slice(-2).map((r) => r.path),
    ["/v2/playlist/123", "/v2/playlist/123/replays"],
  );
  assert.deepEqual(
    [...$("#playlistItems").querySelectorAll(".playlistItem")].map((row) =>
      row.getAttribute("data-id"),
    ),
    ["1", "2", "3"],
  );
});

test("a running vote: its box, picks and ballot", async () => {
  const vote = {
    id: 9,
    active: true,
    endsAt: Math.floor(Date.now() / 1000) + 3 * 3600 + 150,
    maxChoices: 2,
    allowChange: true,
    voterCount: 4,
    resultsVisible: true,
    myChoices: [],
    options: [
      { id: 91, itemId: 1, votes: 3 },
      { id: 93, itemId: 3, votes: 1 },
    ],
  };
  playlistRoutes({ logged: true, vote });
  routes.set("GET /v2/playlist/123/votes/9", json(vote));
  routes.set(
    "PUT /v2/playlist/123/votes/9/ballot",
    json({ ...vote, myChoices: [93, 91], voterCount: 5 }),
  );
  const { playlist } = await startPage();
  playlist.open("123");
  await playlist.loadPanel();
  await settle(8);
  const box = $("#playlistVote");
  assert.equal(
    box.querySelector(".playlistVoteHead")!.textContent,
    "Vote for your favorite replays",
  );
  assert.deepEqual(
    [...box.querySelectorAll(".playlistVoteMeta span")].map(
      (s) => s.textContent,
    ),
    ["Ends in 3h 2m", "Up to 2 picks", "4 voters"],
  );
  assert.equal(
    box.querySelector(".playlistVoteActions")!.textContent,
    "Submit vote (0/2)Pick up to 2 below.",
  );
  const tally = $('.playlistItem[data-id="1"] .playlistVoteTally');
  assert.deepEqual(
    [
      tally.title,
      tally.textContent,
      (tally.querySelector(".playlistVoteBar span") as HTMLElement).style.width,
    ],
    ["3 votes, 75% of voters", "375%", "75%"],
  );
  ($('.playlistItem[data-id="3"] .playlistVotePick') as HTMLElement).click();
  ($('.playlistItem[data-id="1"] .playlistVotePick') as HTMLElement).click();
  await settle(1);
  assert.deepEqual(
    [...$("#playlistItems").querySelectorAll(".playlistVotePick")].map(
      (p) => p.className,
    ),
    ["playlistVotePick on", "playlistVotePick on"],
  );
  (box.querySelector(".playlistButton") as HTMLElement).click();
  await settle(4);
  assert.deepEqual(requests.find((r) => r.method === "PUT")?.body, {
    optionIds: [93, 91],
  });
  assert.deepEqual(
    [
      $("#playlistStatus").textContent,
      box.querySelector(".playlistVoteActions")!.textContent,
    ],
    ["Vote counted.", "Change voteTake back my vote"],
  );
  (playlist.panel as PlaylistPanel).vote.close();
});
