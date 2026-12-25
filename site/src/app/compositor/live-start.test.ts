// When a live map's song starts in the compositor (./live-start.ts): a short gather for players already
// loading the map, or with liveStart.waitForAll every live player that doesn't stream another map.
import assert from "node:assert/strict";
import { test } from "node:test";
import { waitsForPlayers, type StartingPlayer } from "./live-start.ts";

const owner = (waitedMs: number, first = 0) => ({ map: "a", first, waitedMs });

function player(
  state: "loading" | "ready" | "waiting" | "streaming",
  map = "a",
): StartingPlayer {
  return {
    ready: state === "ready" || state === "streaming",
    offset: 0,
    map,
    live: {
      first: 0,
      edge: 1,
      delay: 0.5,
      status: state === "waiting" ? "waiting" : "watching",
    },
  };
}

test("by default the song waits a few seconds for players already loading its map", () => {
  const start = { waitForAll: false };
  assert.equal(waitsForPlayers(owner(1000), [player("loading")], start), true);
  assert.equal(waitsForPlayers(owner(3500), [player("loading")], start), false);
  assert.equal(waitsForPlayers(owner(1000), [player("ready")], start), false);
  // a player whose stream hasn't started yet is not waited for
  assert.equal(
    waitsForPlayers(owner(1000), [player("waiting", "")], start),
    false,
  );
});

test("waiting for all holds the song until every live player is ready on the map", () => {
  const start = { waitForAll: true, waitSeconds: 20 };
  assert.equal(
    waitsForPlayers(owner(10_000), [player("waiting", "")], start),
    true,
  );
  assert.equal(
    waitsForPlayers(owner(10_000), [player("loading")], start),
    true,
  );
  // still on the last map, its stream over: it may start this one soon
  const previous = {
    ...player("ready", "b"),
    live: { ...player("ready", "b").live!, ended: true },
  };
  assert.equal(waitsForPlayers(owner(10_000), [previous], start), true);
  assert.equal(
    waitsForPlayers(
      owner(10_000),
      [player("ready"), player("streaming")],
      start,
    ),
    false,
  );
  // a player streaming another map will not join this one
  assert.equal(
    waitsForPlayers(owner(10_000), [player("streaming", "b")], start),
    false,
  );
  assert.equal(
    waitsForPlayers(owner(20_500), [player("waiting", "")], start),
    false,
  );
});

test("waiting for all lasts 30 seconds by default, and three when the stream was joined partway", () => {
  const start = { waitForAll: true };
  assert.equal(
    waitsForPlayers(owner(29_000), [player("loading")], start),
    true,
  );
  assert.equal(
    waitsForPlayers(owner(31_000), [player("loading")], start),
    false,
  );
  assert.equal(
    waitsForPlayers(owner(2_000, 146.9), [player("waiting", "")], start),
    true,
  );
  assert.equal(
    waitsForPlayers(owner(3_500, 146.9), [player("waiting", "")], start),
    false,
  );
});
