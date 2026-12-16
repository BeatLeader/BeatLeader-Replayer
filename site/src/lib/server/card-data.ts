// /preview.png's queries, and the map, live and home cards' fields from BeatLeader's and BeatSaver's answers.

export type CardQuery =
  | { kind: "playlist"; playlist: string; scoreId?: string; link?: string }
  | { kind: "replay"; scoreId: string }
  | { kind: "live"; player: string }
  | {
      kind: "map";
      hash?: string;
      key?: string;
      difficulty?: string;
      mode?: string;
    }
  | { kind: "home" };

const SCORE_ID = /^\d{1,10}$/;
const PLAYLIST = /^[A-Za-z0-9-]{1,64}$/;
const CHANNEL = /^[A-Za-z0-9_-]{1,32}$/;
const HASH = /^[0-9a-f]{40}$/i;
const KEY = /^[0-9a-f]{1,8}$/i;
const MODE = /^[A-Za-z0-9_-]{1,64}$/;
// BeatSaver's CDN names a map's zip by its hash
const ZIP_HASH = /\/([0-9a-f]{40})\.zip$/i;
const MAX_LINK = 2048;

const DIFFICULTIES = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

export function normalizeDifficulty(name: string): string | undefined {
  const lower = name.trim().toLowerCase();
  if (lower === "expert+" || lower === "e+") return "ExpertPlus";
  return DIFFICULTIES.find((d) => d.toLowerCase() === lower);
}

function httpUrl(text: string): boolean {
  if (text.length > MAX_LINK) return false;
  try {
    return /^https?:$/.test(new URL(text).protocol);
  } catch {
    return false;
  }
}

function zipHash(link: string): string | undefined {
  try {
    return new URL(link).pathname.match(ZIP_HASH)?.[1];
  } catch {
    return undefined;
  }
}

// null: a value its kind can't take. The kinds in BeatLeader's preview order: playlist, score, live, map, home.
export function cardQuery(params: URLSearchParams): CardQuery | null {
  const get = (name: string) => params.get(name)?.trim() || undefined;
  const scoreId = get("scoreId");
  if (scoreId !== undefined && !SCORE_ID.test(scoreId)) return null;

  const playlist = get("playlist");
  if (playlist !== undefined) {
    const link = get("link");
    if (!PLAYLIST.test(playlist)) return null;
    if (scoreId) return { kind: "playlist", playlist, scoreId };
    if (link === undefined) return { kind: "playlist", playlist };
    return httpUrl(link) ? { kind: "playlist", playlist, link } : null;
  }
  if (scoreId) return { kind: "replay", scoreId };

  const live = get("live");
  if (live !== undefined)
    return CHANNEL.test(live) ? { kind: "live", player: live } : null;

  const mapLink = get("mapLink");
  const hash = get("hash") ?? (mapLink && zipHash(mapLink));
  const key = get("id");
  if (hash === undefined && key === undefined) return { kind: "home" };
  if (hash !== undefined ? !HASH.test(hash) : !KEY.test(key!)) return null;
  const difficulty = normalizeDifficulty(get("difficulty") ?? "");
  const mode = get("mode");
  return {
    kind: "map",
    ...(hash !== undefined ? { hash: hash.toLowerCase() } : {}),
    ...(hash === undefined ? { key: key!.toLowerCase() } : {}),
    ...(difficulty ? { difficulty } : {}),
    ...(mode && MODE.test(mode) ? { mode } : {}),
  };
}

// The query's own form, which the cache keys on
export function cardSearch(query: CardQuery): string {
  const { kind: _, ...fields } = query;
  const search = new URLSearchParams(
    Object.entries(fields) as [string, string][],
  ).toString();
  return search ? `?${search}` : "";
}

interface BeatLeaderDifficulty {
  difficultyName: string;
  modeName: string;
  value?: number;
  njs?: number;
  stars?: number | null;
  status?: number;
}

interface BeatLeaderSong {
  id?: string;
  name: string;
  subName?: string | null;
  author?: string | null;
  mapper?: string | null;
  bpm?: number;
  duration?: number;
  coverImage?: string | null;
}

export interface LeaderboardsByHash {
  song: BeatLeaderSong;
  leaderboards: { difficulty: BeatLeaderDifficulty }[];
}

export interface BeatSaverMap {
  metadata: {
    bpm: number;
    duration: number;
    songName: string;
    songSubName?: string;
    songAuthorName?: string;
    levelAuthorName?: string;
  };
  versions: {
    hash: string;
    coverURL?: string;
    diffs: {
      characteristic: string;
      difficulty: string;
      njs?: number;
      blStars?: number | null;
    }[];
  }[];
  blRanked?: boolean;
  blQualified?: boolean;
}

interface Difficulty {
  mode: string;
  name: string;
  rank: number;
  njs: number;
  stars: number | null;
}

export interface MapFacts {
  cover: string | null;
  songName: string;
  subName: string;
  author: string;
  mapper: string;
  bpm: number;
  duration: number;
  difficulties: Difficulty[];
}

// nominated, qualified, ranked: the replay card's rule
const RATED = new Set([1, 2, 3]);

function rated(difficulty: BeatLeaderDifficulty): number | null {
  return RATED.has(difficulty.status ?? 0) ? (difficulty.stars ?? null) : null;
}

export function mapFromBeatLeader(answer: LeaderboardsByHash): MapFacts {
  const { song } = answer;
  return {
    cover: song.coverImage ?? null,
    songName: song.name,
    subName: song.subName ?? "",
    author: song.author ?? "",
    mapper: song.mapper ?? "",
    bpm: song.bpm ?? 0,
    duration: song.duration ?? 0,
    difficulties: answer.leaderboards.map(({ difficulty: d }) => ({
      mode: d.modeName,
      name: d.difficultyName,
      rank: d.value ?? 0,
      njs: d.njs ?? 0,
      stars: rated(d),
    })),
  };
}

export function mapFromBeatSaver(answer: BeatSaverMap): MapFacts | null {
  const version = answer.versions[0];
  if (!version) return null;
  const { metadata } = answer;
  const rated = answer.blRanked || answer.blQualified;
  return {
    cover: version.coverURL ?? null,
    songName: metadata.songName,
    subName: metadata.songSubName ?? "",
    author: metadata.songAuthorName ?? "",
    mapper: metadata.levelAuthorName ?? "",
    bpm: metadata.bpm,
    duration: metadata.duration,
    difficulties: version.diffs.map((d) => ({
      mode: d.characteristic,
      name: d.difficulty,
      rank: 0,
      njs: d.njs ?? 0,
      stars: rated ? (d.blStars ?? null) : null,
    })),
  };
}

// The asked mode and difficulty, else Standard's (or the first mode's) hardest
function pick(
  difficulties: Difficulty[],
  difficulty?: string,
  mode?: string,
): Difficulty | undefined {
  const asked =
    mode &&
    difficulty &&
    difficulties.find(
      (d) =>
        d.mode.toLowerCase() === mode.toLowerCase() &&
        normalizeDifficulty(d.name) === difficulty,
    );
  if (asked) return asked;
  const first = difficulties[0];
  if (!first) return undefined;
  const shown =
    difficulties.find((d) => d.mode.toLowerCase() === "standard")?.mode ??
    first.mode;
  const order = (d: Difficulty) =>
    Math.max(d.rank, 0) * 10 +
    DIFFICULTIES.indexOf(normalizeDifficulty(d.name) ?? "");
  // the later one wins a tie
  return difficulties
    .filter((d) => d.mode === shown)
    .reduce((best, d) => (order(d) >= order(best) ? d : best));
}

// The JSON bsr-card's MapCard reads
export interface MapCard {
  cover: string | null;
  songName: string;
  subName: string;
  author: string;
  mapper: string;
  bpm: number;
  duration: number;
  njs: number;
  difficulty: string;
  difficulties: string[];
  stars: number | null;
  otherModes: number;
}

export function mapCard(
  facts: MapFacts,
  difficulty?: string,
  mode?: string,
): MapCard | null {
  const shown = pick(facts.difficulties, difficulty, mode);
  if (!shown) return null;
  const modes = new Set(facts.difficulties.map((d) => d.mode));
  return {
    cover: facts.cover,
    songName: facts.songName,
    subName: facts.subName,
    author: facts.author,
    mapper: facts.mapper,
    bpm: facts.bpm,
    duration: facts.duration,
    njs: shown.njs,
    difficulty: shown.name,
    difficulties: facts.difficulties
      .filter((d) => d.mode === shown.mode)
      .map((d) => d.name),
    stars: shown.stars,
    otherModes: modes.size - 1,
  };
}

// The stream server's /stream/player/{id}/snapshot
export interface LiveSnapshot {
  playerId: string;
  online: boolean;
  activity: "map" | "menu" | "offline";
  status?: string | null;
  viewers?: number;
  map?: {
    song?: BeatLeaderSong | null;
    difficulty?: BeatLeaderDifficulty | null;
  } | null;
  about?: string | null;
}

export interface PlayerAnswer {
  name: string;
  avatar?: string | null;
  profileSettings?: {
    effectName?: string | null;
    hue?: number | null;
    saturation?: number | null;
    leftSaberColor?: string | null;
    rightSaberColor?: string | null;
  } | null;
}

const ASSETS_CDN = "https://cdn.assets.beatleader.com";

// the stream's coarse menu statuses
const MENU_STATUS: Record<string, string> = {
  SoloSongSelection: "Picking a song",
  MultiplayerLobby: "In a multiplayer lobby",
  Campaign: "Playing the campaign",
};

export type LiveState = "playing" | "menu" | "offline";

export interface LiveSong {
  name: string;
  author: string;
  mapper: string;
  key: string;
  difficulty: string;
  stars: number | null;
}

// The JSON bsr-card's LiveCard reads
export interface LiveCard {
  state: LiveState;
  viewers: number;
  playerName: string;
  avatar: string | null;
  effect: string | null;
  hue: number;
  saturation: number;
  left: string | null;
  right: string | null;
  cover: string | null;
  song: LiveSong | null;
  status: string;
  lastSong: string;
  about: string;
}

export function liveCard(
  snapshot: LiveSnapshot,
  player: PlayerAnswer,
): LiveCard {
  const settings = player.profileSettings ?? {};
  const song = snapshot.map?.song ?? null;
  const difficulty = snapshot.map?.difficulty ?? null;
  const live = snapshot.online && snapshot.activity !== "offline";
  const playing = live && snapshot.activity === "map" && song && difficulty;
  return {
    state: !live ? "offline" : playing ? "playing" : "menu",
    viewers: snapshot.viewers ?? 0,
    playerName: player.name,
    avatar: player.avatar ?? null,
    effect: settings.effectName
      ? `${ASSETS_CDN}/${settings.effectName}_Effect.png`
      : null,
    hue: settings.hue ?? 0,
    saturation: settings.saturation ?? 1,
    left: settings.leftSaberColor ?? null,
    right: settings.rightSaberColor ?? null,
    cover: song?.coverImage ?? null,
    song: playing
      ? {
          name: song.name,
          author: song.author ?? "",
          mapper: song.mapper ?? "",
          key: song.id ?? "",
          difficulty: difficulty.difficultyName,
          stars: rated(difficulty),
        }
      : null,
    status:
      snapshot.activity === "map"
        ? "Playing a map"
        : (MENU_STATUS[snapshot.status ?? ""] ?? "In the menu"),
    lastSong: song?.name ?? "",
    about: snapshot.about ?? "",
  };
}

// web/assets/env-shots/manifest.json
export interface EnvShots {
  shots: Record<string, { small: string }[]>;
}

// The JSON bsr-card's HomeCard reads
export interface HomeCard {
  cover: string | null;
}

// One of the start page's environment shots, `random` in [0, 1)
export function homeCard(
  shots: EnvShots,
  origin: string,
  random: number,
): HomeCard {
  const all = Object.values(shots.shots).flat();
  const shot = all[Math.floor(random * all.length)];
  return { cover: shot ? `${origin}/assets/env-shots/${shot.small}` : null };
}
