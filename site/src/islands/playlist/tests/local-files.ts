import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  dom,
  json,
  playlistRoutes,
  routes,
  settle,
  startPage,
} from "./harness.ts";

test("a local .bplist file opens through the panel, a synced one by its id", async () => {
  playlistRoutes();
  routes.set("GET /leaderboards/hash/aa", json(undefined, 404));
  const { playlist, calls } = await startPage();
  const file = (text: string, name: string) =>
    new dom.window.File([text], name) as unknown as File;
  await playlist.openFile(
    file(
      JSON.stringify({
        playlistTitle: "Local",
        songs: [{ hash: "AA", songName: "Song AA" }],
      }),
      "mine.bplist",
    ),
  );
  await settle(6);
  assert.deepEqual(
    [
      $("#playlistTitle").textContent,
      $("#playlistTitle").hasAttribute("href"),
      $("#playlistVisibility").textContent,
    ],
    ["Local", false, " Local file"],
  );
  assert.equal(
    $("#playlistStatus").textContent,
    "There are no replays to watch in this playlist.",
  );
  await playlist.openFile(
    file(
      JSON.stringify({
        customData: {
          syncURL:
            "https://api.beatleader.com/playlist/guid/0123456789abcdef0123456789abcdef",
        },
      }),
      "synced.bplist",
    ),
  );
  assert.deepEqual(calls.splice(0), [
    ["openPlaylist", "0123456789abcdef0123456789abcdef"],
  ]);
  await assert.rejects(
    playlist.openFile(file("not json", "bad.bplist")),
    SyntaxError,
  );
});
