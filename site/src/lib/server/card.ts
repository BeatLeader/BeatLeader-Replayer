// The link preview card of a score (/preview.png?scoreId=<id>; link-preview.ts points the crawlers' previews at it):
// crates/bsr-card draws it from the score's BeatLeader API answer, its cover, avatar and avatar effect, with the fonts
// of web/assets/fonts/card/. The Worker's cache keeps a card for a day.
import { env } from "cloudflare:workers";
import cardModule from "./pkg-card/bsr_card_web_bg.wasm";
import {
  addFont,
  cardNeeds,
  initSync,
  renderCard,
} from "./pkg-card/bsr_card_web.js";
import { CARD_PATH, CARD_WIDTH } from "./link-preview.ts";

const SCORE_API = "https://api.beatleader.com/score/";
const FONTS = "/assets/fonts/card/";
const TIMEOUT_MS = 8000;
const MAX_IMAGE_BYTES = 16 << 20;
const CACHE_CONTROL = "public, max-age=86400";

interface Needs {
  images: {
    cover: string | null;
    avatar: string | null;
    effect: string | null;
  };
  fonts: string[];
}

let initialized = false;

// Kept by the module for the isolate's lifetime. Through the binding: SvelteKit's fetch would ask the Worker's own
// address over the network, and a Worker can't wait on another request's promise, so concurrent first cards both load.
async function loadFont(name: string, origin: string): Promise<void> {
  const response = await env.ASSETS.fetch(new URL(FONTS + name, origin));
  if (!response.ok) throw new Error(`${FONTS}${name}: ${response.status}`);
  addFont(name, new Uint8Array(await response.arrayBuffer()));
}

// The fallbacks are asked for in turn: Noto Sans JP, then Noto Sans Symbols 2, Noto Emoji or CJK for what it lacks
async function loadFonts(score: string, origin: string): Promise<void> {
  for (let round = 0; round < 4; round++) {
    const { fonts } = JSON.parse(cardNeeds(score)) as Needs;
    if (!fonts.length) return;
    await Promise.all(fonts.map((name) => loadFont(name, origin)));
  }
}

// a missing image is drawn without (the card's default background, a grey avatar)
async function image(url: string | null): Promise<Uint8Array | undefined> {
  if (!url) return undefined;
  try {
    const response = await fetch(url, {
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (!response.ok) return undefined;
    const bytes = new Uint8Array(await response.arrayBuffer());
    return bytes.length <= MAX_IMAGE_BYTES ? bytes : undefined;
  } catch {
    return undefined;
  }
}

export async function previewCard(url: URL): Promise<Response> {
  const scoreId = url.searchParams.get("scoreId") ?? "";
  if (!/^\d{1,10}$/.test(scoreId))
    return new Response("scoreId: a BeatLeader score's id\n", { status: 400 });

  const key = new Request(`${url.origin}${CARD_PATH}?scoreId=${scoreId}`);
  const cache =
    typeof caches === "undefined" ? undefined : await caches.open("cards");
  const cached = await cache?.match(key);
  if (cached) return cached;

  const answer = await fetch(SCORE_API + scoreId, {
    signal: AbortSignal.timeout(TIMEOUT_MS),
  }).catch(() => undefined);
  if (!answer?.ok)
    return new Response(null, { status: answer?.status === 404 ? 404 : 502 });
  const score = await answer.text();

  // a copy out of the module's memory
  let png: Uint8Array<ArrayBuffer>;
  try {
    if (!initialized) {
      initSync({ module: cardModule });
      initialized = true;
    }
    const { images } = JSON.parse(cardNeeds(score)) as Needs;
    const [cover, avatar, effect] = await Promise.all([
      image(images.cover),
      image(images.avatar),
      image(images.effect),
      loadFonts(score, url.origin),
    ]);
    png = renderCard(
      score,
      cover,
      avatar,
      effect,
      CARD_WIDTH,
    ) as Uint8Array<ArrayBuffer>;
  } catch (error) {
    console.error(`${CARD_PATH}?scoreId=${scoreId}:`, error);
    return new Response(null, { status: 502 });
  }

  const response = new Response(png, {
    headers: { "content-type": "image/png", "cache-control": CACHE_CONTROL },
  });
  await cache?.put(key, response.clone());
  return response;
}
