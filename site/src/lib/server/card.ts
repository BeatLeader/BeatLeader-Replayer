// The link preview cards (/preview.png?<a link's query>; link-preview.ts points the crawlers' previews at them):
// crates/bsr-card draws them from BeatLeader's and BeatSaver's answers and the pictures they ask for, with the fonts of
// web/assets/fonts/card/. A link whose map, playlist or stream isn't found gets the home card.
import { env } from "cloudflare:workers";
import cardModule from "./pkg-card/bsr_card_web_bg.wasm";
import {
  addFont,
  cardNeeds,
  initSync,
  renderCard,
} from "./pkg-card/bsr_card_web.js";
import {
  cardQuery,
  cardSearch,
  homeCard,
  liveCard,
  mapCard,
  mapFromBeatLeader,
  mapFromBeatSaver,
  type BeatSaverMap,
  type CardQuery,
  type EnvShots,
  type LeaderboardsByHash,
  type LiveSnapshot,
  type PlayerAnswer,
} from "./card-data.ts";
import { CARD_PATH, CARD_WIDTH } from "./link-preview.ts";

const API = "https://api.beatleader.com/";
const BEATSAVER = "https://api.beatsaver.com/maps/";
const STREAM = "https://sockets.api.beatleader.com/stream/player/";
const FONTS = "/assets/fonts/card/";
const ENV_SHOTS = "/assets/env-shots/manifest.json";
const TIMEOUT_MS = 8000;
const MAX_IMAGE_BYTES = 16 << 20;

const MAX_AGE: Record<CardQuery["kind"], number> = {
  replay: 86400,
  map: 86400,
  playlist: 3600,
  live: 60,
  home: 86400,
};
// a link that got the home card instead: its map, playlist or stream may show up soon
const FALLBACK_MAX_AGE = 600;

// bsr-card's kinds: replay (a score's API answer); map, playlist, live and home (their cards' fields)
type Kind = CardQuery["kind"];

interface Needs {
  images: string[];
  fonts: string[];
}

let initialized = false;

// Our own files through the binding: SvelteKit's fetch would ask the Worker's own address over the network, and a
// Worker can't wait on another request's promise, so concurrent first cards would both load.
function asset(path: string, origin: string): Promise<Response> {
  return env.ASSETS.fetch(new URL(path, origin));
}

// Kept by the module for the isolate's lifetime.
async function loadFont(name: string, origin: string): Promise<void> {
  const response = await asset(FONTS + name, origin);
  if (!response.ok) throw new Error(`${FONTS}${name}: ${response.status}`);
  addFont(name, new Uint8Array(await response.arrayBuffer()));
}

// The fallbacks are asked for in turn: Noto Sans JP, then Noto Sans Symbols 2, Noto Emoji or CJK for what it lacks
async function loadFonts(
  kind: Kind,
  json: string,
  origin: string,
): Promise<void> {
  for (let round = 0; round < 4; round++) {
    const { fonts } = JSON.parse(cardNeeds(kind, json)) as Needs;
    if (!fonts.length) return;
    await Promise.all(fonts.map((name) => loadFont(name, origin)));
  }
}

// a missing image is drawn without (the card's default background, a grey avatar)
async function image(
  url: string,
  origin: string,
): Promise<Uint8Array | undefined> {
  try {
    const response = url.startsWith(origin + "/")
      ? await asset(url.slice(origin.length), origin)
      : await fetch(url, { signal: AbortSignal.timeout(TIMEOUT_MS) });
    if (!response.ok) return undefined;
    const bytes = new Uint8Array(await response.arrayBuffer());
    return bytes.length <= MAX_IMAGE_BYTES ? bytes : undefined;
  } catch {
    return undefined;
  }
}

// The card as a PNG, CARD_WIDTH px wide
async function render(
  kind: Kind,
  json: string,
  origin: string,
): Promise<Uint8Array<ArrayBuffer>> {
  if (!initialized) {
    initSync({ module: cardModule });
    initialized = true;
  }
  const { images } = JSON.parse(cardNeeds(kind, json)) as Needs;
  const [pictures] = await Promise.all([
    Promise.all(images.map((url) => image(url, origin))),
    loadFonts(kind, json, origin),
  ]);
  // a copy out of the module's memory
  return renderCard(
    kind,
    json,
    pictures,
    CARD_WIDTH,
  ) as Uint8Array<ArrayBuffer>;
}

// null: not found, or not public; throws when there's no answer
async function answer(url: string): Promise<string | null> {
  const response = await fetch(url, {
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  if (response.status === 404 || response.status === 403) return null;
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return response.text();
}

async function parsed<T>(url: string): Promise<T | null> {
  const text = await answer(url);
  return text === null ? null : (JSON.parse(text) as T);
}

async function mapJson(
  query: Extract<CardQuery, { kind: "map" }>,
): Promise<string | null> {
  let beatSaver: BeatSaverMap | null = null;
  let hash = query.hash;
  if (!hash) {
    beatSaver = await parsed<BeatSaverMap>(`${BEATSAVER}id/${query.key}`);
    hash = beatSaver?.versions[0]?.hash.toLowerCase();
    if (!hash) return null;
  }
  const beatLeader = await parsed<LeaderboardsByHash>(
    `${API}leaderboards/hash/${hash}`,
  );
  const known =
    beatLeader &&
    mapCard(mapFromBeatLeader(beatLeader), query.difficulty, query.mode);
  if (known) return JSON.stringify(known);
  beatSaver ??= await parsed<BeatSaverMap>(`${BEATSAVER}hash/${hash}`);
  const facts = beatSaver && mapFromBeatSaver(beatSaver);
  const card = facts && mapCard(facts, query.difficulty, query.mode);
  return card ? JSON.stringify(card) : null;
}

async function liveJson(
  query: Extract<CardQuery, { kind: "live" }>,
): Promise<string | null> {
  const snapshot = await parsed<LiveSnapshot>(
    `${STREAM}${encodeURIComponent(query.player)}/snapshot`,
  );
  if (!snapshot) return null;
  const player = await parsed<PlayerAnswer>(
    `${API}player/${encodeURIComponent(snapshot.playerId)}?stats=false`,
  );
  return player && JSON.stringify(liveCard(snapshot, player));
}

async function homeJson(origin: string): Promise<string> {
  const response = await asset(ENV_SHOTS, origin);
  const shots: EnvShots = response.ok ? await response.json() : { shots: {} };
  return JSON.stringify(homeCard(shots, origin, Math.random()));
}

// null when the link's score, map, playlist or stream isn't there
async function cardJson(
  query: CardQuery,
  origin: string,
): Promise<string | null> {
  switch (query.kind) {
    case "replay":
      return answer(`${API}score/${query.scoreId}`);
    case "playlist":
      return answer(`${API}preview/playlist.json${cardSearch(query)}`);
    case "live":
      return liveJson(query);
    case "map":
      return mapJson(query);
    case "home":
      return homeJson(origin);
  }
}

export async function previewCard(url: URL): Promise<Response> {
  const query = cardQuery(url.searchParams);
  if (!query)
    return new Response(
      "a score, playlist, live channel or map, as the player's links name them\n",
      { status: 400 },
    );

  const search = cardSearch(query);
  const key = new Request(`${url.origin}${CARD_PATH}${search}`);
  const cache =
    typeof caches === "undefined" ? undefined : await caches.open("cards");
  const cached = await cache?.match(key);
  if (cached) return cached;

  let png: Uint8Array<ArrayBuffer>;
  let maxAge = MAX_AGE[query.kind];
  try {
    let kind: Kind = query.kind;
    let json = await cardJson(query, url.origin);
    if (json === null && kind === "replay")
      return new Response(null, { status: 404 });
    if (json === null) {
      kind = "home";
      json = await homeJson(url.origin);
      maxAge = FALLBACK_MAX_AGE;
    }
    png = await render(kind, json, url.origin);
  } catch (error) {
    console.error(`${CARD_PATH}${search}:`, error);
    return new Response(null, { status: 502 });
  }

  const response = new Response(png, {
    headers: {
      "content-type": "image/png",
      "cache-control": `public, max-age=${maxAge}`,
    },
  });
  await cache?.put(key, response.clone());
  return response;
}
