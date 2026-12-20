export type MapSource =
  | { key: string }
  | { hash: string }
  | { zip: string }
  | { leaderboard: string };

export interface Opening {
  source: MapSource;
  difficulty: string | null;
  mode: string | null;
  // ms
  time: number | null;
}

interface PreviewTarget {
  kind: string;
  source?: { key?: string; hash?: string; zip?: string };
  difficulty?: string | null;
  mode?: string | null;
}

const text = (params: URLSearchParams, key: string) =>
  params.get(key)?.trim() || null;

export function timeOf(params: URLSearchParams): number | null {
  const ms = parseFloat(params.get("time") ?? "");
  return Number.isFinite(ms) && ms > 0 ? ms : null;
}

export function openingOf(
  params: URLSearchParams,
  loadOf: (params: URLSearchParams) => PreviewTarget | null,
): Opening | null {
  const time = timeOf(params);
  const leaderboard = text(params, "leaderboard");
  if (leaderboard)
    return {
      source: { leaderboard },
      difficulty: text(params, "difficulty"),
      mode: text(params, "mode") ?? text(params, "characteristic"),
      time,
    };
  const target = loadOf(params);
  if (target?.kind !== "preview" || !target.source) return null;
  const { key, hash, zip } = target.source;
  const source: MapSource | null = hash
    ? { hash }
    : key
      ? { key }
      : zip
        ? { zip }
        : null;
  return (
    source && {
      source,
      difficulty: target.difficulty ?? null,
      mode: target.mode ?? null,
      time,
    }
  );
}

type MapQuery = Exclude<
  ReturnType<typeof import("../app/load/query.ts").parseMapQuery>,
  { error: string }
>;

export function openingOfQuery(q: MapQuery): Opening {
  const source: MapSource =
    q.kind === "page"
      ? (q.load.source as MapSource)
      : q.kind === "key"
        ? { key: q.key }
        : q.kind === "hash"
          ? { hash: q.hash }
          : q.kind === "zip"
            ? { zip: q.url }
            : { leaderboard: q.id };
  return {
    source,
    difficulty: q.kind === "page" ? q.load.difficulty : null,
    mode: q.kind === "page" ? q.load.mode : null,
    time: null,
  };
}

export function editorQuery(opening: Opening): string {
  const params = new URLSearchParams();
  const s = opening.source;
  if ("key" in s) params.set("id", s.key);
  else if ("hash" in s) params.set("hash", s.hash);
  else if ("zip" in s) params.set("mapLink", s.zip);
  else params.set("leaderboard", s.leaderboard);
  if (opening.difficulty) params.set("difficulty", opening.difficulty);
  if (opening.mode) params.set("mode", opening.mode);
  if (opening.time) params.set("time", String(Math.round(opening.time)));
  return params.toString();
}

const BEATSAVER = "https://api.beatsaver.com";

export const beatsaverKeyUrl = (key: string) =>
  `${BEATSAVER}/maps/id/${encodeURIComponent(key)}`;
export const beatsaverHashUrl = (hash: string) =>
  `${BEATSAVER}/maps/hash/${hash}`;
export const leaderboardUrl = (api: string, id: string) =>
  `${api}/leaderboard/${encodeURIComponent(id)}?page=1&count=1`;

interface Version {
  hash?: string;
  downloadURL?: string;
}

const newest = (answer: unknown): Version | null =>
  ((answer as { versions?: Version[] } | null)?.versions ?? [])[0] ?? null;

const isHash = (hash: string) => /^[0-9a-f]{40}$/i.test(hash);

export function zipsOfHash(hash: string, answer: unknown): string[] {
  const h = hash.toLowerCase();
  if (!isHash(h)) return [`https://cdn.songs.beatleader.xyz/${h}.zip`];
  const list = ["r2cdn", "cdn"].map(
    (host) => `https://${host}.beatsaver.com/${h}.zip`,
  );
  const version = newest(answer);
  if (version?.downloadURL)
    if (version.hash?.toLowerCase() === h) list.unshift(version.downloadURL);
    else list.push(version.downloadURL);
  return list;
}

export function hashOfKey(answer: unknown): string | null {
  return newest(answer)?.hash?.toLowerCase() ?? null;
}

export function readLeaderboard(answer: unknown): {
  hash: string;
  difficulty: string | null;
  mode: string | null;
} | null {
  const a = answer as {
    song?: { hash?: string };
    difficulty?: { difficultyName?: string; modeName?: string };
  } | null;
  const hash = a?.song?.hash?.toLowerCase();
  if (!hash) return null;
  return {
    hash,
    difficulty: a?.difficulty?.difficultyName ?? null,
    mode: a?.difficulty?.modeName ?? null,
  };
}
