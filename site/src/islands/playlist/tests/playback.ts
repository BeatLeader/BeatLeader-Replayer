import assert from "node:assert/strict";
import { test } from "node:test";
import type { ReplaySource } from "../panel/types.ts";
import {
  $,
  dom,
  json,
  playlistRoutes,
  routes,
  settle,
  startPage,
} from "./harness.ts";

test("a replay playlist: its head, rows and first replay; navigation", async () => {
  playlistRoutes();
  const { playlist, calls } = await startPage();
  playlist.open("123");
  await playlist.loadPanel();
  await settle(6);
  assert.deepEqual(calls.shift(), [
    "openReplay",
    {
      scoreId: "101",
      playlistId: "123",
      playlistItemId: 1,
      playlistEntry: undefined,
    },
    { replaceUrl: true, auto: false },
  ]);
  const panel = $("#playlistPanel");
  assert.deepEqual([...panel.classList].sort(), ["loaded"]);
  assert.deepEqual(
    [
      $("#playlistTitle").textContent,
      $("#playlistTitle").getAttribute("href"),
      $("#playlistTitle").title,
    ],
    ["Best", "https://beatleader.xyz/playlist/123", "Best"],
  );
  assert.deepEqual(
    [
      $("#playlistOwner").getAttribute("href"),
      $("#playlistOwnerAvatar").getAttribute("src"),
      $("#playlistOwnerName").textContent,
    ],
    ["https://beatleader.xyz/u/7", "o.png", "Owner"],
  );
  const visibility = $("#playlistVisibility");
  assert.deepEqual(
    [
      visibility.textContent,
      visibility.className,
      (visibility as HTMLButtonElement).disabled,
      visibility.querySelector("svg") !== null,
    ],
    [" Public", "playlistBadge public", true, true],
  );
  assert.deepEqual(
    [
      $("#playlistRole").style.display,
      $("#playlistCopy").style.display,
      $("#playlistDescription").textContent,
    ],
    ["none", "none", "Desc"],
  );
  assert.deepEqual(
    [
      $("#playlistPosition").textContent,
      ($("#playlistPrevious") as HTMLButtonElement).disabled,
      ($("#playlistNext") as HTMLButtonElement).disabled,
    ],
    ["1 / 3", true, false],
  );
  assert.deepEqual(
    [
      ($("#barPrevious") as HTMLButtonElement).disabled,
      ($("#barNext") as HTMLButtonElement).disabled,
    ],
    [true, false],
  );
  const rows = [...$("#playlistItems").querySelectorAll(".playlistItem")];
  assert.deepEqual(
    rows.map((row) => [
      row.className,
      row.getAttribute("data-id"),
      row.getAttribute("draggable"),
      row.getAttribute("title"),
    ]),
    [
      ["playlistItem current", "1", "false", "Song 1 by A1, mapped by M1"],
      ["playlistItem unavailable", "2", "false", null],
      ["playlistItem", "3", "false", "Song 3 by A3, mapped by M3"],
    ],
  );
  const shape = (el: Element): string =>
    el.tagName.toLowerCase() +
    (el.className && typeof el.className === "string"
      ? "." + el.className.split(" ").join(".")
      : "") +
    (el.children.length && el.tagName !== "svg"
      ? `[${[...el.children].map(shape).join(" ")}]`
      : "");
  assert.equal(
    shape(rows[0]),
    "div.playlistItem.current[span.playlistItemPosition[span.playlistItemNumber] img.playlistItemCover div.playlistItemInfo[span.playlistItemSong span.playlistItemMap[span.playlistItemDifficulty span.playlistItemStars span.playlistItemMapper] span.playlistItemPlayer[img.playlistItemAvatar span.playlistItemPlayerName span.playlistItemStats[span span.playlistItemPp]] span.playlistItemNote]]",
  );
  assert.equal(
    rows[0].querySelector(".playlistItemInfo")!.textContent,
    "Song 1Expert+★7.12M1P195.12%412.50ppWatch the walls",
  );
  assert.equal(
    (rows[0].querySelector(".playlistItemDifficulty") as HTMLElement).style
      .backgroundColor,
    "rgb(143, 72, 219)",
  );
  assert.equal(
    shape(rows[1]),
    "div.playlistItem.unavailable[span.playlistItemPosition[span.playlistItemNumber] span.playlistItemCover[svg] div.playlistItemInfo[span.playlistItemSong]]",
  );
  assert.equal(
    rows[2].querySelector(".playlistItemInfo")!.textContent,
    "Song 3Lawless Hard★7.12M3P3Fail",
  );
  assert.equal(
    rows[2].querySelector("span.playlistItemCover svg") !== null,
    true,
  );
  // Shift+N: the next playable replay, the hidden one skipped
  dom.window.document.dispatchEvent(
    new dom.window.KeyboardEvent("keydown", {
      code: "KeyN",
      shiftKey: true,
      bubbles: true,
    }),
  );
  await settle();
  assert.deepEqual(calls.splice(0), [
    [
      "openReplay",
      {
        link: "https://cdn.example/103.bsortemp",
        playlistId: "123",
        playlistItemId: 3,
        playlistEntry: undefined,
      },
      { replaceUrl: false, auto: false },
    ],
    ["notify", "Next replay", "forward-step"],
  ]);
  await settle();
  assert.deepEqual(
    [
      $("#playlistPosition").textContent,
      ($("#playlistNext") as HTMLButtonElement).disabled,
      $(".playlistItem.current").getAttribute("data-id"),
    ],
    ["3 / 3", true, "3"],
  );
  // a click on a row plays it
  (rows[0].querySelector(".playlistItemSong") as HTMLElement).click();
  await settle(1);
  assert.equal(calls.length, 1);
  assert.equal((calls[0][1] as ReplaySource).scoreId, "101");
  // another replay closes the panel
  playlist.onReplayUnload({ scoreId: "9" });
  assert.equal(
    dom.window.document.body.classList.contains("playlistOpen"),
    false,
  );
  assert.equal(playlist.active, false);
});

test("a map playlist: its entries per difficulty; a chip plays its entry", async () => {
  playlistRoutes();
  routes.set(
    "GET /v2/playlist/77",
    json({
      id: 77,
      type: "maps",
      title: "Maps",
      role: "viewer",
      items: [
        {
          id: 1,
          hash: "aa",
          songName: "Map A",
          levelAuthorName: "Mapper A",
          difficulties: [{ name: "hard", characteristic: "Standard" }],
        },
        { id: 2, hash: "bb", songName: "Map B", difficulties: [] },
      ],
    }),
  );
  routes.set("GET /v2/playlist/77/replays", json(undefined, 400));
  routes.set(
    "GET /v2/playlist/77/scores?itemIds=1%2C2&pick=nomods&allDifficulties=false",
    json([
      {
        itemId: 1,
        difficulty: "Hard",
        mode: "Standard",
        scoreId: 501,
        replayType: "score",
        replayId: 501,
        player: { name: "Q", avatar: "q.png" },
        accuracy: 0.9,
        leaderboard: { songName: "Map A", coverImage: "a.png", mapper: "MA" },
      },
      { itemId: 2, hidden: true },
    ]),
  );
  routes.set(
    "GET /leaderboards/hash/aa",
    json({
      song: { name: "Map A" },
      leaderboards: [
        {
          id: "aa-h",
          difficulty: {
            difficultyName: "Hard",
            modeName: "Standard",
            value: 5,
            mode: 1,
          },
        },
        {
          id: "aa-x",
          difficulty: {
            difficultyName: "Expert",
            modeName: "Standard",
            value: 7,
            mode: 1,
          },
        },
      ],
    }),
  );
  routes.set(
    "GET /leaderboard/aa-x?page=1&count=10",
    json({
      scores: [
        { id: 601, modifiers: "FS" },
        {
          id: 602,
          modifiers: "",
          accuracy: 0.8,
          player: { name: "R", avatar: "r.png" },
        },
      ],
    }),
  );
  const { playlist, calls } = await startPage();
  playlist.open("77");
  await playlist.loadPanel();
  await settle(10);
  // 'top' plays the map's hardest: Expert, scored by the page (its top score without modifiers)
  assert.deepEqual(calls.shift(), [
    "openReplay",
    {
      scoreId: "602",
      playlistId: "77",
      playlistItemId: 1,
      playlistEntry: "Expert/Standard",
    },
    { replaceUrl: true, auto: false },
  ]);
  await settle();
  assert.ok($("#playlistPanel").classList.contains("mapPlaylist"));
  const [a, b] = [...$("#playlistItems").querySelectorAll(".playlistItem")];
  assert.deepEqual(
    [...a.querySelectorAll(".playlistItemDifficulty")].map((chip) => [
      chip.textContent,
      chip.className,
      chip.getAttribute("data-entry"),
      chip.getAttribute("title"),
    ]),
    [
      [
        "Expert",
        "playlistItemDifficulty current",
        "Expert/Standard",
        "Watch this difficulty",
      ],
    ],
  );
  assert.equal(a.querySelector(".playlistItemPlayerName")!.textContent, "R");
  assert.deepEqual(
    [b.className, b.querySelector(".playlistItemPlayer")!.textContent],
    ["playlistItem unavailable", "This map is not on BeatLeader"],
  );
  assert.equal($("#playlistPosition").textContent, "1 / 2");
  // the difficulties setting: every item's entries again, 'playlist' as /scores served them
  routes.set(
    "GET /v2/playlist/77/scores?itemIds=1%2C2&pick=nomods&allDifficulties=false",
    json([
      {
        itemId: 1,
        difficulty: "Hard",
        mode: "Standard",
        scoreId: 501,
        replayType: "score",
        replayId: 501,
      },
      { itemId: 2, hidden: true },
    ]),
  );
  const select = $("#playlistDifficulties") as HTMLSelectElement;
  select.value = "playlist";
  select.dispatchEvent(new dom.window.Event("change", { bubbles: true }));
  await settle(6);
  const chip = $('#playlistItems .playlistItem [data-entry="Hard/Standard"]');
  assert.ok(chip);
  chip.click();
  assert.deepEqual(calls.splice(0), [
    [
      "openReplay",
      {
        scoreId: "501",
        playlistId: "77",
        playlistItemId: 1,
        playlistEntry: "Hard/Standard",
      },
      { replaceUrl: false, auto: false },
    ],
  ]);
});
