// Requests made ahead of a load, taken over by the load that asks for the same files.

import * as boot from "../boot-pkg.ts";
import { fetchRangeBytes, fetchRange, fetchOkActive, net } from "../net/net.ts";
import { map_sources } from "../pkg/bsr_web.js";
import type {
  ScoreJson,
  PrefetchedReplay,
  Layout,
  InfoHandler,
  MapSources,
  PreviewMap,
  Failed,
} from "./loader-types.ts";
import { pickDifficulty, type MapSource } from "./query.ts";
import {
  mapFolderDifficultyPath,
  preloadMirrorSong,
  mirrorSongPath,
  requestScore,
  readScore,
  lookupMapFolderUrl,
} from "./requests.ts";

const CHIRALITY_MODES = [
  "VerticalStandard",
  "HorizontalStandard",
  "InverseStandard",
  "InvertedStandard",
];

const PREFETCH_MAX_AGE = 10 * 60 * 1000;
const MAX_PREFETCHED = 3;
const prefetchedScores = new Map<
  string,
  { request: Promise<ScoreJson | null>; at: number }
>();

const MAX_PREFETCHED_FILES = 12;

const prefetchedReplays = new Map<string, Promise<PrefetchedReplay>>();
const prefetchedFiles = new Map<string, Promise<ArrayBuffer>>();

function prefetchBSOR(
  url: string,
  layout: Layout | null,
  {
    stream = false,
    frameBytes,
  }: { stream?: boolean; frameBytes?: number } = {},
) {
  if (!layout || prefetchedReplays.has(url) || boot.is_other_replay(url))
    return;
  const { framesFrom, framesEnd, lead } = layout;
  const head = fetchRangeBytes(url, 0, framesFrom);
  const tail = fetchRangeBytes(url, layout.tailFrom, layout.customDataAt);
  let parts: Promise<PrefetchedReplay>;
  if (stream) {
    const frames =
      framesFrom >= framesEnd
        ? Promise.resolve(null)
        : fetchRange(url, framesFrom, framesEnd);
    parts = Promise.all([head, tail, frames]).then(([head, tail, frames]) => ({
      head,
      tail,
      framesResponse: frames,
      frames: null,
      lead,
    }));
  } else {
    const frames =
      framesFrom >= framesEnd
        ? Promise.resolve(new ArrayBuffer(0))
        : fetchRangeBytes(
            url,
            framesFrom,
            boot.prefetch_frames_end(layout.framesAt, framesEnd, frameBytes),
          );
    parts = Promise.all([head, tail, frames]).then(([head, tail, frames]) => ({
      head,
      tail,
      frames,
      lead,
    }));
  }
  parts.catch(() => {});
  prefetchedReplays.set(url, parts);
  if (prefetchedReplays.size > MAX_PREFETCHED)
    prefetchedReplays.delete(prefetchedReplays.keys().next().value!);
}

export function takePrefetchedBSOR(
  url: string,
): Promise<PrefetchedReplay | null> {
  const parts = prefetchedReplays.get(url);
  prefetchedReplays.delete(url);
  return parts ? parts.catch(() => null) : Promise.resolve(null);
}

function prefetchFile(url: string): Promise<ArrayBuffer> {
  const known = prefetchedFiles.get(url);
  if (known) return known;
  const request = fetchOkActive(url).then((r) => r.arrayBuffer());
  request.catch(() => {});
  prefetchedFiles.set(url, request);
  if (prefetchedFiles.size > MAX_PREFETCHED_FILES)
    prefetchedFiles.delete(prefetchedFiles.keys().next().value!);
  return request;
}

export function takePrefetchedFile(
  url: string,
): Promise<ArrayBuffer | null> | null {
  const request = prefetchedFiles.get(url);
  prefetchedFiles.delete(url);
  // a mirror that stopped answering would only stall the second request too: the load goes on to the zip
  return request
    ? request.catch((error) => {
        if ((error as Error)?.name === "TimeoutError") throw error;
        return null;
      })
    : null;
}

function prefetchFolder(
  folderUrl: string | null | undefined,
  mode: string,
  difficulty: string,
  {
    song = false,
    onInfo = null,
  }: { song?: boolean; onInfo?: InfoHandler | null } = {},
) {
  if (!folderUrl) return;
  const base = mapFolderDifficultyPath(mode, difficulty).replace(/\.dat$/, "");
  if (difficulty) prefetchFile(folderUrl + base + ".dat");
  if (song) preloadMirrorSong(folderUrl, mirrorSongPath(folderUrl));
  prefetchFile(folderUrl + "info.dat")
    .then((bytes) => {
      if (onInfo) onInfo(bytes, mode, difficulty);
      // trim drops a byte order mark too
      const info: {
        version?: string;
        difficultyBeatmaps?: {
          characteristic?: string;
          difficulty?: string;
          lightshowDataFilename?: string;
        }[];
        audio?: { audioDataFilename?: string };
      } = JSON.parse(new TextDecoder().decode(bytes).trim());
      if (String(info.version || "").startsWith("4")) {
        const characteristic = CHIRALITY_MODES.includes(mode)
          ? "Standard"
          : mode;
        const diff = (info.difficultyBeatmaps || []).find(
          (d) =>
            (d.characteristic || "").toLowerCase() ===
              (characteristic || "").toLowerCase() &&
            (d.difficulty || "").toLowerCase() ===
              (difficulty || "").toLowerCase(),
        );
        if (diff && diff.lightshowDataFilename)
          prefetchFile(folderUrl + base + ".lightshow.dat");
        if (info.audio && info.audio.audioDataFilename)
          prefetchFile(folderUrl + "audiodata.dat");
      }
    })
    .catch(() => {});
}

export function prefetchScore(
  scoreId: string | number,
  {
    whole = false,
    first = false,
    song = false,
    mirror = true,
    onFolderInfo = null,
    until = null,
  }: {
    whole?: boolean;
    first?: boolean;
    song?: boolean;
    mirror?: boolean;
    onFolderInfo?: InfoHandler | null;
    until?: number | null;
  } = {},
) {
  const id = String(scoreId);
  if (prefetchedScores.has(id)) return;
  const request = requestScore(id);
  request.catch(() => {});
  prefetchedScores.set(id, { request, at: Date.now() });
  if (prefetchedScores.size > MAX_PREFETCHED)
    prefetchedScores.delete(prefetchedScores.keys().next().value!);
  request.then(
    (data) => {
      const score = readScore(data);
      if ("failure" in score || !score.replay) return;
      const { layout } = score;
      if (!whole)
        prefetchBSOR(score.replay, layout, {
          stream: first,
          frameBytes:
            until !== null && layout
              ? boot.frames_until(
                  layout.framesAt,
                  layout.framesEnd,
                  score.duration,
                  until,
                )
              : undefined,
        });
      if (mirror)
        prefetchFolder(score.mapFolderUrl, score.mode, score.difficulty, {
          song: song && !whole,
          onInfo: onFolderInfo,
        });
    },
    () => {},
  );
}

export async function prefetchMap({
  hash,
  mode,
  difficulty,
  song = true,
  onInfo = null,
}: {
  hash: string;
  mode?: string;
  difficulty?: string;
  song?: boolean;
  onInfo?: InfoHandler | null;
}): Promise<string> {
  const { key }: MapSources = JSON.parse(map_sources(hash || ""));
  if (!key) return "";
  const folder = await lookupMapFolderUrl(key);
  if (folder) prefetchFolder(folder, mode!, difficulty!, { song, onInfo });
  return folder;
}

const prefetchedAnswers = new Map<string, Promise<Response>>();

export function takePrefetchedAnswer(url: string): Promise<Response> | null {
  const answer = prefetchedAnswers.get(url);
  prefetchedAnswers.delete(url);
  return answer ?? null;
}

export function prefetchPreview(
  source: MapSource,
  mode: string | null,
  difficulty: string | null,
  options: { song: boolean; onInfo: InfoHandler | null },
) {
  const folder = (hash: string, sets: PreviewMap["sets"] | null) => {
    const key = boot.map_key(hash);
    if (!key) return;
    lookupMapFolderUrl(key, true).then((url) => {
      const pick = sets && pickDifficulty(sets, mode, difficulty);
      prefetchFolder(
        url,
        pick?.characteristic ?? mode ?? "",
        pick?.difficulty ?? difficulty ?? "",
        options,
      );
    });
  };
  if (source.key) {
    const key = source.key;
    const url = net(boot.beatsaver_key_url(key));
    const answer = fetch(url);
    answer.catch(() => {});
    prefetchedAnswers.set(url, answer);
    answer
      .then(async (response) => {
        const text = response.ok ? await response.clone().text() : "null";
        const map: PreviewMap | Failed = JSON.parse(
          boot.read_beatsaver_key(key, response.status, text),
        );
        if (!("failure" in map)) folder(map.hash, map.sets);
      })
      .catch(() => {});
  } else if (source.hash) folder(source.hash, null);
}

export function fetchScore(
  scoreId: string,
  signal: AbortSignal,
): Promise<ScoreJson | null> {
  const prefetched = prefetchedScores.get(String(scoreId));
  prefetchedScores.delete(String(scoreId));
  if (prefetched && Date.now() - prefetched.at < PREFETCH_MAX_AGE)
    return prefetched.request.catch(() => requestScore(scoreId, signal));
  return requestScore(scoreId, signal);
}
