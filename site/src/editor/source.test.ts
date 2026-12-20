import assert from "node:assert/strict";
import test from "node:test";
import {
  editorQuery,
  hashOfKey,
  openingOf,
  readLeaderboard,
  zipsOfHash,
} from "./source.ts";
import { clampSide, clampTimeline, SIDE_MIN } from "./panes.svelte.ts";

const HASH = "0123456789abcdef0123456789abcdef01234567";

function loadOf(params: URLSearchParams) {
  const hash = params.get("hash");
  const id = params.get("id");
  const zip = params.get("mapLink");
  const source = hash ? { hash } : id ? { key: id } : zip ? { zip } : null;
  return source
    ? {
        kind: "preview",
        source,
        difficulty: params.get("difficulty"),
        mode: params.get("mode") || params.get("characteristic"),
      }
    : null;
}

test("a preview's query opens as it is, with its time", () => {
  const opening = openingOf(
    new URLSearchParams("id=4930d&difficulty=Expert&mode=Standard&time=61500"),
    loadOf,
  );
  assert.deepEqual(opening, {
    source: { key: "4930d" },
    difficulty: "Expert",
    mode: "Standard",
    time: 61500,
  });
  assert.equal(
    editorQuery(opening!),
    "id=4930d&difficulty=Expert&mode=Standard&time=61500",
  );
});

test("each source's query", () => {
  const at = (source: Parameters<typeof editorQuery>[0]["source"]) =>
    editorQuery({ source, difficulty: null, mode: null, time: null });
  assert.equal(at({ hash: HASH }), `hash=${HASH}`);
  assert.equal(
    at({ zip: "https://x.test/m.zip" }),
    "mapLink=https%3A%2F%2Fx.test%2Fm.zip",
  );
  assert.equal(at({ leaderboard: "1a2b3c91" }), "leaderboard=1a2b3c91");
  for (const q of [`hash=${HASH}`, "mapLink=https%3A%2F%2Fx.test%2Fm.zip"])
    assert.equal(editorQuery(openingOf(new URLSearchParams(q), loadOf)!), q);
  assert.deepEqual(
    openingOf(
      new URLSearchParams("leaderboard=1a2b3c91&characteristic=Lawless"),
      loadOf,
    ),
    {
      source: { leaderboard: "1a2b3c91" },
      difficulty: null,
      mode: "Lawless",
      time: null,
    },
  );
});

test("no map, no opening; a bad time is none", () => {
  assert.equal(openingOf(new URLSearchParams(""), loadOf), null);
  assert.equal(openingOf(new URLSearchParams("scoreId=5"), loadOf), null);
  assert.equal(
    openingOf(new URLSearchParams("id=1&time=soon"), loadOf)!.time,
    null,
  );
});

test("a hash's zips: BeatSaver's newest version first when it is this one", () => {
  const newest = {
    versions: [
      { hash: HASH.toUpperCase(), downloadURL: "https://d.test/a.zip" },
    ],
  };
  assert.deepEqual(zipsOfHash(HASH, newest), [
    "https://d.test/a.zip",
    `https://r2cdn.beatsaver.com/${HASH}.zip`,
    `https://cdn.beatsaver.com/${HASH}.zip`,
  ]);
  const older = {
    versions: [{ hash: "f".repeat(40), downloadURL: "https://d.test/b.zip" }],
  };
  assert.equal(zipsOfHash(HASH, older).at(-1), "https://d.test/b.zip");
  assert.deepEqual(zipsOfHash(HASH, null).length, 2);
  assert.deepEqual(zipsOfHash("abc", null), [
    "https://cdn.songs.beatleader.xyz/abc.zip",
  ]);
});

test("BeatSaver's and BeatLeader's answers", () => {
  assert.equal(hashOfKey({ versions: [{ hash: "ABC" }] }), "abc");
  assert.equal(hashOfKey({}), null);
  assert.deepEqual(
    readLeaderboard({
      song: { hash: "ABC" },
      difficulty: { difficultyName: "Hard", modeName: "OneSaber" },
    }),
    { hash: "abc", difficulty: "Hard", mode: "OneSaber" },
  );
  assert.equal(readLeaderboard({ song: {} }), null);
  assert.equal(readLeaderboard(null), null);
});

test("pane sizes", () => {
  assert.equal(clampSide(100, 1600), SIDE_MIN);
  assert.equal(clampSide(2000, 1600), 960);
  assert.equal(clampSide(500, 400), SIDE_MIN);
  assert.equal(clampTimeline(100, 230, 1000), 230);
  assert.equal(clampTimeline(900, 230, 1000), 700);
  assert.equal(clampTimeline(400.4, 230, 1000), 400);
  assert.equal(clampTimeline(400, 230, 200), 230);
});
