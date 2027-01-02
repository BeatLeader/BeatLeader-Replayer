import type { RecordedModel } from "../custom-models/custom-models.svelte.ts";
import type {
  CustomLevels,
  DirEntry,
  MapFiles,
} from "../library/custom-levels.ts";
import type { Tarf } from "../live/tarf-shell.ts";
import type { Loader } from "./loader.ts";
import type { DifficultySet } from "./query.ts";

export interface ScoreJson {
  id?: number | string;
  player?: { name?: string };
  song: { name?: string; mapper?: string };
}

// A replay file's byte ranges; the tail starts one frame early (that frame's time is the replay's end).
export interface Layout {
  framesAt: number;
  framesEnd: number;
  customDataAt: number | null;
  framesFrom: number;
  tailFrom: number;
  lead: number;
}

export interface Failed {
  failure: string;
}

export interface ScoreLoad {
  mode: string;
  difficulty: string;
  hash: string;
  mapHash: string;
  // absent: looked up by the hash; null: no mirror
  mapFolderUrl?: string | null;
  replay: string;
  layout: Layout | null;
  duration: number;
}

export interface PreviewMap {
  hash: string;
  mapFolderUrl?: string | null;
  song?: string;
  mapper?: string;
  sets: DifficultySet[] | null;
}

export interface LeaderboardMap extends PreviewMap {
  difficulty: { difficulty?: string; mode?: string } | null;
}

export interface MapSources {
  key?: string;
  zip?: string;
  coverZips: string[];
}

export interface ReplayHeadInfo {
  playerName?: string;
  songName?: string;
  mapper?: string;
  difficulty: string;
  mode: string;
  hash: string;
  framesAt: number;
  framesEnd: number;
  frameCount: number;
  [key: string]: unknown;
}

export interface MapInfo {
  songName?: string;
  environment?: string;
  songFilename?: string;
  songDuration: number;
  coverImageFilename?: string;
  files: [string, string][];
}

export interface LoaderSession {
  environment?: string;
  [key: string]: unknown;
}

export interface PrefetchedReplay {
  head: ArrayBuffer;
  tail: ArrayBuffer;
  frames: ArrayBuffer | null;
  framesResponse?: Response | null;
  lead: number;
}

export type InfoHandler = (
  bytes: ArrayBuffer | Uint8Array,
  mode: string,
  difficulty: string,
) => unknown;

export interface LoaderHooks {
  status(text: string): void;
  timing(name: string, at?: number): void;
  now?: (() => number) | null;
  zenWalls(): number;
  info(info: unknown): void;
  recorded?(header: {
    colors?: unknown;
    hsv?: { json: unknown } | null;
    effects?: number | null;
    saber?: RecordedModel | null;
  }): void;
  score?(data: unknown): void;
  mapSource?(url: string): void;
  difficulties?(
    sets: DifficultySet[],
    pick: { characteristic: string; difficulty: string; requested?: boolean },
  ): void;
  previewResolved?(source: {
    hash?: string;
    difficulty?: string;
    mode?: string;
  }): void;
  customData?(): void;
  environment(scene: string): void;
  unswap?(): void;
  song: {
    url(url: string, duration: number): void;
    pushed(duration: number): void;
    push(bytes: Uint8Array): void;
    end(): void;
    restart(): void;
    whole(bytes: Uint8Array): void;
  };
  ready(session: unknown): void;
  failed(message: string): void;
}

export interface LoaderResources {
  bytes(url: string): Promise<ArrayBuffer>;
  tarf(url: string): Promise<Tarf>;
}

export type HeldMap =
  | { zip: Blob }
  | { folder: MapFiles }
  | { mirror: [string, Uint8Array][]; folder: string; zips: string[] };

export interface LoaderOptions {
  startTime?: number;
  whole?: boolean;
  mirror?: boolean;
  customLevels?: CustomLevels | null;
  song?: boolean;
  keepSong?: boolean;
  keepMap?: Loader | null;
  resources?: LoaderResources | null;
  holdMap?: boolean;
}

export interface LocalWatchTarget {
  dir: DirEntry;
  folder: string;
  infoName: string;
  files: [string, ...unknown[]][];
}

export interface PreviewState {
  passThrough: boolean;
  zen: boolean;
  mode: string | null;
  difficulty: string | null;
  chosen: {
    characteristic: string;
    difficulty: string;
    requested: boolean;
  } | null;
  sets: DifficultySet[] | null;
  hash: string | null;
}

export interface PreviewRequest {
  key?: string;
  hash?: string | null;
  zip?: string;
  file?: File;
  local?: { dir: DirEntry; folder: string };
  leaderboard?: string;
}

export interface LiveSummary {
  id?: unknown;
  info?: {
    mode?: string;
    difficulty?: string;
    hash?: string;
    songName?: string;
    mapper?: string;
    playerName?: string;
    playerID?: string;
  } | null;
}

export interface MenuFiles {
  info: Uint8Array;
  difficulty: Uint8Array;
  difficultyName: string;
  infoBytes: Uint8Array;
}

export interface ReplayParts {
  tail: Promise<ArrayBuffer>;
  frames: Promise<Response | null>;
  lead: number;
  prefix: ArrayBuffer | null;
}
