// BeatLeader's leaderboard of a difficulty: its id by the map's hash and its pages of scores, cached for CACHE_MS.
import { getApiUrl, net } from "../net/net.ts";
import { board_id_url, board_page, board_page_url } from "../pkg/bsr_web.js";

const CACHE_MS = 5 * 60 * 1000;
const cache = new Map<string, { at: number; promise: Promise<unknown> }>();

function cached<T>(key: string, make: () => Promise<T>): Promise<T> {
  const hit = cache.get(key);
  if (hit && Date.now() - hit.at < CACHE_MS) return hit.promise as Promise<T>;
  const promise = make();
  cache.set(key, { at: Date.now(), promise });
  promise.catch(() => cache.delete(key));
  return promise;
}

async function getText(url: string): Promise<string> {
  const response = await fetch(net(url));
  if (response.status === 404) return "null";
  if (!response.ok) throw new Error(`${response.status}`);
  const text = await response.text();
  // a reply that is no JSON fails as r.json() did
  JSON.parse(text);
  return text;
}

export function leaderboardId(
  hash: string,
  difficulty: string,
  mode: string,
): Promise<string | null> {
  return cached(`id|${hash}|${difficulty}|${mode}`, () =>
    getText(board_id_url(getApiUrl(), hash, difficulty, mode)).then((text) => {
      const d = JSON.parse(text);
      return (d && d.id) || null;
    }),
  );
}

export interface ScoreRow {
  id: string | number;
  rank: number;
  name: string;
  avatar: string;
  country: string;
  accuracy: number;
  pp: number;
  modifiers: string;
  fc: boolean;
  misses: number;
}

export interface LeaderboardPage {
  scores: ScoreRow[];
  pages: number;
}

export function leaderboardPage(
  id: string,
  page: number,
): Promise<LeaderboardPage> {
  return cached(`page|${id}|${page}`, () =>
    getText(board_page_url(getApiUrl(), id, page)).then((text) =>
      JSON.parse(board_page(text)),
    ),
  );
}
