// The score's and the map folder's requests and their answers as a load reads them.

import * as boot from "../boot-pkg.ts";
import { preloadSong } from "../audio/song-elements.ts";
import { AAC_SONG, MIRROR_SONG } from "../audio/aac-song.ts";
import { net, getApiUrl, fetchWithLogin } from "../net/net.ts";
import { watched_url } from "../pkg/bsr_web.js";
import type { ScoreJson, ScoreLoad, Failed } from "./loader-types.ts";

const PREFERS_AAC =
  document
    .createElement("audio")
    .canPlayType('audio/mp4; codecs="mp4a.40.2"') !== "" &&
  !navigator.userAgent.toLowerCase().includes("firefox");

export function readScore(data: ScoreJson | null): ScoreLoad | Failed {
  return JSON.parse(boot.read_score(JSON.stringify(data), location.host));
}

export const okText = (r: Response | null): Promise<string> =>
  r && r.ok ? r.text().catch(() => "null") : Promise.resolve("null");

export function mapFolderDifficultyPath(
  mode: string | null | undefined,
  difficulty: string | null | undefined,
): string {
  return boot.map_folder_difficulty_path(String(mode), String(difficulty));
}

const earlyLookups = new Map<string, Promise<string>>();

export function lookupMapFolderUrl(
  key: string,
  early = false,
): Promise<string> {
  const known = earlyLookups.get(key);
  if (known) {
    earlyLookups.delete(key);
    return known;
  }
  const lookup = fetch(net(boot.map_by_hash_url(getApiUrl(), key)), {
    signal: AbortSignal.timeout ? AbortSignal.timeout(3000) : null,
  })
    .then(okText)
    .then((answer) => boot.lookup_folder(answer) ?? "")
    .catch(() => "");
  if (early) earlyLookups.set(key, lookup);
  return lookup;
}

const MAX_SONG_PROBES = 50;
const songProbes = new Map<string, Promise<string>>();

export function mirrorSongPath(folderUrl: string): Promise<string> {
  if (!PREFERS_AAC) return Promise.resolve(MIRROR_SONG);
  let probe = songProbes.get(folderUrl);
  if (!probe) {
    // The folder's load waits on this one-byte answer; "song" is always there
    probe = fetch(net(folderUrl + AAC_SONG), {
      headers: { Range: "bytes=0-0" },
      signal: AbortSignal.timeout ? AbortSignal.timeout(3000) : null,
    }).then(
      (res) => (res.ok ? AAC_SONG : MIRROR_SONG),
      () => MIRROR_SONG,
    );
    songProbes.set(folderUrl, probe);
    if (songProbes.size > MAX_SONG_PROBES)
      songProbes.delete(songProbes.keys().next().value!);
  }
  return probe;
}

export function preloadMirrorSong(
  folderUrl: string,
  songPath: Promise<string>,
) {
  const likely = PREFERS_AAC ? AAC_SONG : MIRROR_SONG;
  preloadSong(net(folderUrl + likely));
  songPath.then(
    (path) => path !== likely && preloadSong(net(folderUrl + path)),
  );
}

export function normalizeHash(hash: string | null | undefined): string {
  return boot.normalize_hash(hash || "");
}

export function levelHash(hash: string): string {
  return boot.level_hash(hash);
}

export function requestScore(
  scoreId: string,
  signal?: AbortSignal,
): Promise<ScoreJson | null> {
  return fetch(net(boot.score_url(getApiUrl(), scoreId)), { signal }).then(
    (r) => (r.status == 200 ? r.json() : null),
  );
}

// never from an automated page: test runs would inflate BeatLeader's view counts
export function reportWatch(scoreId: number | string | undefined) {
  if (navigator.webdriver) return;
  fetchWithLogin(watched_url(getApiUrl(), String(scoreId))).catch(() => {});
}
