import assert from "node:assert/strict";
import { test } from "node:test";
import {
  cardQuery,
  cardSearch,
  homeCard,
  liveCard,
  mapCard,
  mapFromBeatLeader,
  mapFromBeatSaver,
  type BeatSaverMap,
  type LeaderboardsByHash,
  type LiveSnapshot,
} from "./card-data.ts";

const query = (search: string) => cardQuery(new URLSearchParams(search));
const HASH = "7ace8eee8e217a00a895aa7d12977cbc9ac0cdc5";

test("the link kinds in the preview page's order", () => {
  assert.deepEqual(query("playlist=52&scoreId=7&link=https://x/a.bsor"), {
    kind: "playlist",
    playlist: "52",
    scoreId: "7",
  });
  assert.deepEqual(query("playlist=44f015da68f8&link=https://cdn/a.bsor"), {
    kind: "playlist",
    playlist: "44f015da68f8",
    link: "https://cdn/a.bsor",
  });
  assert.deepEqual(query("scoreId=123&id=1949e"), {
    kind: "replay",
    scoreId: "123",
  });
  assert.deepEqual(query("live=nsgolova&hash=" + HASH), {
    kind: "live",
    player: "nsgolova",
  });
  assert.deepEqual(
    query(`hash=${HASH.toUpperCase()}&difficulty=expert%2B&mode=Standard`),
    { kind: "map", hash: HASH, difficulty: "ExpertPlus", mode: "Standard" },
  );
  assert.deepEqual(query("id=1949E&difficulty=nope"), {
    kind: "map",
    key: "1949e",
  });
  assert.deepEqual(query(`mapLink=https://r2cdn.beatsaver.com/${HASH}.zip`), {
    kind: "map",
    hash: HASH,
  });
  assert.deepEqual(query("mapLink=https://example.com/map.zip"), {
    kind: "home",
  });
  assert.deepEqual(query(""), { kind: "home" });
  assert.deepEqual(query("t=5&speed=150"), { kind: "home" });
});

test("values a kind can't take", () => {
  for (const search of [
    "scoreId=12a",
    "playlist=a/b",
    "playlist=52&link=javascript:alert(1)",
    "live=a%20b",
    "hash=7ace",
    "id=zzz",
  ])
    assert.equal(query(search), null, search);
});

test("the cache keys on the query's own form", () => {
  assert.equal(
    cardSearch(query("mode=Standard&t=5&difficulty=Expert&hash=" + HASH)!),
    `?hash=${HASH}&difficulty=Expert&mode=Standard`,
  );
  assert.equal(
    cardSearch(query("scoreId=7&playlist=52")!),
    "?playlist=52&scoreId=7",
  );
  assert.equal(cardSearch(query("utm_source=x")!), "");
});

const difficulty = (
  difficultyName: string,
  modeName: string,
  value: number,
  njs: number,
  stars: number | null,
  status: number,
) => ({ difficulty: { difficultyName, modeName, value, njs, stars, status } });

// api.beatleader.com/leaderboards/hash/7ace8eee… (Dec 10 2026), trimmed
const VIYELLA: LeaderboardsByHash = {
  song: {
    id: "1949e",
    name: "Viyella's Scream",
    subName: "",
    author: "Laur",
    mapper: "Timbo",
    bpm: 228,
    duration: 158,
    coverImage: `https://eu.cdn.beatsaver.com/${HASH}.jpg`,
  },
  leaderboards: [
    difficulty("Easy", "Standard", 1, 14, 4.63, 3),
    difficulty("Easy", "Standard-PinkPlay_Controllable", 1, 14, null, 0),
    difficulty("Easy", "Lightshow", 1, 16, null, 0),
    difficulty("Expert", "Standard", 7, 19, 8.98, 3),
    difficulty("ExpertPlus", "Standard", 9, 20.5, 10.54, 3),
    difficulty("Expert", "Standard-PinkPlay_Controllable", 7, 19, 3.1, 0),
  ],
};

test("a map's card: the asked difficulty, else Standard's hardest", () => {
  const facts = mapFromBeatLeader(VIYELLA);
  assert.deepEqual(mapCard(facts, "Expert", "standard"), {
    cover: `https://eu.cdn.beatsaver.com/${HASH}.jpg`,
    songName: "Viyella's Scream",
    subName: "",
    author: "Laur",
    mapper: "Timbo",
    bpm: 228,
    duration: 158,
    njs: 19,
    difficulty: "Expert",
    difficulties: ["Easy", "Expert", "ExpertPlus"],
    stars: 8.98,
    otherModes: 2,
  });
  // the page picks the asked difficulty only with its mode
  assert.equal(mapCard(facts, "Expert")!.difficulty, "ExpertPlus");
  const pink = mapCard(facts, "Expert", "Standard-PinkPlay_Controllable")!;
  assert.deepEqual(
    [pink.difficulty, pink.difficulties, pink.stars],
    ["Expert", ["Easy", "Expert"], null],
  );
  assert.equal(
    mapCard({ ...facts, difficulties: [] }, "Expert", "Standard"),
    null,
  );
});

test("a map BeatLeader doesn't have: BeatSaver's answer", () => {
  const beatSaver: BeatSaverMap = {
    metadata: {
      bpm: 160,
      duration: 179,
      songName: "Song",
      songSubName: "Sub",
      songAuthorName: "Artist",
      levelAuthorName: "Mapper",
    },
    versions: [
      {
        hash: HASH,
        coverURL: "https://cdn.beatsaver.com/x.jpg",
        diffs: [
          { characteristic: "OneSaber", difficulty: "Expert", njs: 18 },
          { characteristic: "OneSaber", difficulty: "Hard", njs: 16 },
        ],
      },
    ],
  };
  const card = mapCard(mapFromBeatSaver(beatSaver)!)!;
  assert.deepEqual(
    [card.difficulty, card.njs, card.difficulties, card.otherModes],
    ["Expert", 18, ["Expert", "Hard"], 0],
  );
  assert.equal(card.stars, null);
  assert.equal(mapFromBeatSaver({ ...beatSaver, versions: [] }), null);
});

const PLAYER = {
  name: "NSGolova",
  avatar: "https://cdn.assets.beatleader.com/a.png",
  profileSettings: {
    effectName: "TheMoon_Tier1",
    hue: 253,
    saturation: 0.54,
    leftSaberColor: "#0084ff",
    rightSaberColor: null,
  },
};

const SNAPSHOT: LiveSnapshot = {
  playerId: "76561198059961776",
  online: true,
  activity: "map",
  status: "playing",
  viewers: 128,
  map: {
    song: VIYELLA.song,
    difficulty: VIYELLA.leaderboards[3]!.difficulty,
  },
  about: "requests open",
};

test("a live channel's card", () => {
  assert.deepEqual(liveCard(SNAPSHOT, PLAYER), {
    state: "playing",
    viewers: 128,
    playerName: "NSGolova",
    avatar: "https://cdn.assets.beatleader.com/a.png",
    effect: "https://cdn.assets.beatleader.com/TheMoon_Tier1_Effect.png",
    hue: 253,
    saturation: 0.54,
    left: "#0084ff",
    right: null,
    cover: `https://eu.cdn.beatsaver.com/${HASH}.jpg`,
    song: {
      name: "Viyella's Scream",
      author: "Laur",
      mapper: "Timbo",
      key: "1949e",
      difficulty: "Expert",
      stars: 8.98,
    },
    status: "Playing a map",
    lastSong: "Viyella's Scream",
    about: "requests open",
  });
  const menu = liveCard(
    { ...SNAPSHOT, activity: "menu", status: "SoloSongSelection" },
    { name: "x" },
  );
  assert.deepEqual(
    [menu.state, menu.status, menu.lastSong, menu.song, menu.effect],
    ["menu", "Picking a song", "Viyella's Scream", null, null],
  );
  const unknownMap = liveCard({ ...SNAPSHOT, map: null }, PLAYER);
  assert.deepEqual(
    [unknownMap.state, unknownMap.status, unknownMap.lastSong],
    ["menu", "Playing a map", ""],
  );
  const offline = liveCard(
    { ...SNAPSHOT, online: false, activity: "offline", about: null },
    PLAYER,
  );
  assert.deepEqual([offline.state, offline.about], ["offline", ""]);
});

test("the home card: one of the start page's shots", () => {
  const shots = {
    shots: {
      weave: [{ small: "weave-1-960.webp" }, { small: "weave-2-960.webp" }],
      bts: [{ small: "bts-1-960.webp" }],
    },
  };
  assert.deepEqual(homeCard(shots, "https://replayx.beatleader.com", 0.99), {
    cover: "https://replayx.beatleader.com/assets/env-shots/bts-1-960.webp",
  });
  assert.deepEqual(homeCard({ shots: {} }, "https://x", 0.5), { cover: null });
});
