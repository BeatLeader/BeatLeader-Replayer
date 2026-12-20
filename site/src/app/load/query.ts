// What the start page's fields and the page's URL name (crates/bsr-shell-core's query in the boot package).
import type {
  MapQuery,
  QueryError,
  ReplayQuery,
} from "../../islands/start/queries.ts";
import * as boot from "../boot-pkg.ts";

const TABLES: {
  objectKinds: [string, string, number][];
  zenWalls: Record<string, number>;
  difficulties: string[];
} = JSON.parse(boot.query_tables());

export const DIFFICULTIES: string[] = TABLES.difficulties;

export const OBJECT_KINDS: [string, string, number][] = TABLES.objectKinds;
export const ZEN_WALLS: Record<string, number> = TABLES.zenWalls;

export interface UrlView {
  zen: boolean;
  zenWalls: string | null;
  hide: string[];
  hud: boolean | null;
  stream: boolean;
}

export function viewOf(params: URLSearchParams): UrlView {
  return JSON.parse(boot.view_of(params.toString()));
}

export function viewPage(view: UrlView): Record<string, unknown> {
  return JSON.parse(boot.view_page(JSON.stringify(view)));
}

const switchValues = (get: (key: string) => unknown) =>
  JSON.stringify(
    Object.fromEntries(
      [...OBJECT_KINDS.map(([, key]) => key), "lightshowMode"].map((key) => [
        key,
        get(key),
      ]),
    ),
  );

export function hiddenMask(get: (key: string) => unknown): number {
  return boot.hidden_mask(switchValues(get));
}

export function hiddenNames(get: (key: string) => unknown): string[] {
  return JSON.parse(boot.hidden_names(switchValues(get)));
}

export function normalizeDifficulty(name: unknown): string | null {
  if (name === undefined || name === null) return null;
  return boot.normalize_difficulty(String(name)) ?? null;
}

export function parsePlaylistId(
  text: string | null | undefined,
): string | null {
  return boot.parse_playlist_id(text || "") ?? null;
}

export type MapSource =
  | { hash: string; key?: undefined; zip?: undefined }
  | { key: string; hash?: undefined; zip?: undefined }
  | { zip: string; hash?: undefined; key?: undefined };

export type Target =
  | { kind: "tarf"; path: string; map: string | null }
  | { kind: "taLive"; playerId: string; socket: string | null }
  | { kind: "live"; playerId: string }
  | {
      kind: "mapScore";
      scoreId: string;
      source: MapSource;
      difficulty: string | null;
      mode: string | null;
    }
  | { kind: "score"; scoreId: string; playlist: string | null }
  | { kind: "link"; link: string; playlist: string | null }
  | { kind: "files"; map: string; bsor: string }
  | {
      kind: "playerScore";
      id: string | null;
      hash: string | null;
      playerID: string;
      difficulty: string;
      mode: string;
      context: string;
    }
  | {
      kind: "preview";
      source: MapSource;
      difficulty: string | null;
      mode: string | null;
    }
  | { kind: "playlist"; playlist: string };

export function loadOf(params: URLSearchParams): Target | null {
  return JSON.parse(boot.load_of(params.toString()));
}

export function parseReplayQuery(
  text: string | null | undefined,
): ReplayQuery | QueryError {
  return JSON.parse(boot.parse_replay_query(text || ""));
}

export function parseMapQuery(
  text: string | null | undefined,
): MapQuery | QueryError {
  return JSON.parse(boot.parse_map_query(text || ""));
}

export function youtubeVideoId(text: string): string | null {
  return boot.youtube_video_id(text) ?? null;
}

export function integrationPage(
  params: URLSearchParams,
): Record<string, unknown> {
  return JSON.parse(boot.integration_page(params.toString()));
}

export interface QuerySource {
  key?: string;
  hash?: string;
  zip?: string;
}

export function previewQuery(
  source: QuerySource,
  difficulty?: string | null,
  mode?: string | null,
): string {
  return boot.preview_query(
    source.key,
    source.hash,
    source.zip,
    difficulty ?? undefined,
    mode ?? undefined,
  );
}

export function mapScoreQuery(
  source: { key?: string; hash?: string },
  difficulty: string | null | undefined,
  mode: string | null | undefined,
  scoreId: string | number,
): string {
  return boot.map_score_query(
    source.key,
    source.hash,
    difficulty ?? undefined,
    mode ?? undefined,
    String(scoreId),
  );
}

export interface MapViewKey {
  source?: { key?: string; hash?: string } | null;
  hash?: string | null;
  difficulty?: string | null;
  mode?: string | null;
}

const viewKey = (m: MapViewKey) =>
  JSON.stringify(
    [m.source?.key, m.source?.hash, m.hash, m.difficulty, m.mode].map((v) =>
      typeof v === "string" ? v : null,
    ),
  );

export function sameMapView(
  a: MapViewKey | null | undefined,
  b: MapViewKey | null | undefined,
): boolean {
  return !!a && !!b && boot.same_map_view(viewKey(a), viewKey(b));
}

export interface DifficultySet {
  characteristic: string;
  difficulties: { difficulty: string; rank: number; label?: string | null }[];
}

export function pickDifficulty(
  sets: DifficultySet[] | null | undefined,
  mode?: string | null,
  difficulty?: string | null,
): { characteristic: string; difficulty: string; requested: boolean } | null {
  return JSON.parse(
    boot.pick_difficulty(
      JSON.stringify(sets || []),
      mode ?? undefined,
      difficulty ?? undefined,
    ),
  );
}
