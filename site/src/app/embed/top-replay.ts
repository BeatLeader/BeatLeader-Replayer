// The best BeatLeader score of a preview's map (`replay: 'beatleader'`).

import { getApiUrl, net, replaceCdnUrl } from "../net/net.ts";
import {
  beatsaver_map_url,
  score_info_url,
  top_board_id_url,
  top_candidates_url,
} from "../pkg/bsr_web.js";

const cache = new Map<string, Promise<string | null>>();

export interface TopReplaySource {
  key?: string;
  hash?: string;
  leaderboard?: string;
}

async function getJson<T>(url: string): Promise<T | null> {
  const response = await fetch(net(url));
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`${response.status}`);
  return response.json();
}

async function lookup(
  { key, hash, leaderboard }: TopReplaySource,
  difficulty: string | null | undefined,
  mode: string | null | undefined,
): Promise<string | null> {
  let id = leaderboard || null;
  if (!id) {
    if (!hash && key)
      hash = (
        await getJson<{ versions?: { hash?: string }[] }>(
          beatsaver_map_url(key),
        )
      )?.versions?.[0]?.hash;
    if (!hash) return null;
    id =
      (
        await getJson<{ id?: string }>(
          top_board_id_url(
            getApiUrl(),
            hash,
            difficulty ?? undefined,
            mode ?? undefined,
          ),
        )
      )?.id || null;
  }
  if (!id) return null;
  const scores =
    (
      await getJson<{ scores?: ({ id?: number | string } | null)[] }>(
        top_candidates_url(getApiUrl(), id),
      )
    )?.scores || [];
  for (const score of scores)
    if (score?.id && (await replayExists(score.id))) return String(score.id);
  return null;
}

async function replayExists(scoreId: number | string): Promise<boolean> {
  const replay = (
    await getJson<{ replay?: string }>(
      score_info_url(getApiUrl(), String(scoreId)),
    ).catch(() => null)
  )?.replay;
  if (!replay) return false;
  const response = await fetch(net(replaceCdnUrl(replay)), {
    headers: { Range: "bytes=0-0" },
  }).catch(() => null);
  return !!response?.ok;
}

// Lookups are kept for the page's life.
export function topScoreId(
  source: TopReplaySource,
  difficulty?: string | null,
  mode?: string | null,
): Promise<string | null> {
  const key = JSON.stringify([source, difficulty || null, mode || null]);
  let promise = cache.get(key);
  if (!promise) {
    promise = lookup(source, difficulty, mode);
    cache.set(key, promise);
    promise.catch(() => cache.delete(key));
  }
  return promise;
}
