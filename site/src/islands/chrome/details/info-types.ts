// What the chips and cards show: the loads' data and crates/bsr-shell-library's cards (info_cards).
export interface Song {
  name?: string;
  subName?: string;
  author?: string;
  mapper?: string;
  cover?: string;
  hash?: string;
}

export interface Player {
  id: string | number;
  name: string;
  alias?: string;
  avatar?: string;
  country?: string;
  rank?: number;
  countryRank?: number;
  pp?: number;
  profileSettings?: { hsvConfigId?: number | string | null } & Record<
    string,
    unknown
  >;
}

// BeatLeader's score as the loader passes it
export interface ScoreData {
  leaderboardId: string;
  song: Song;
  modifiers?: string;
  player: Player;
  difficulty?: Record<string, unknown>;
  accuracy: number;
  pp: number;
  rank?: number;
  modifiedScore?: number;
  baseScore?: number;
  fcAccuracy?: number;
  maxCombo?: number;
  missedNotes?: number;
  badCuts?: number;
  bombCuts?: number;
  wallsHit?: number;
  pauses?: number;
  fullCombo?: boolean;
  timeset?: string;
  // the leaderboard contexts the score counts in (a bit mask)
  validContexts?: number | null;
}

// the BSOR header
export interface ReplayInfo {
  hash?: string;
  modifiers?: string;
  playerId?: string;
  playerName?: string;
  leftHanded?: boolean;
  score?: number;
  hmd?: string;
  gameVersion?: string;
  platform?: string;
}

// the map's info.dat as the session reads it
export interface SessionInfo {
  songName?: string;
  songSubName?: string;
  songAuthor?: string;
  mapper?: string;
  difficulty?: string;
  difficultyLabel?: string;
  songDuration?: number;
  notes?: number;
  bpm?: number;
  njs?: number;
  njsOffset?: number;
}

type StatIcon = { fa: string } | { file: string };

interface StatPart {
  label: string;
  value: string;
  title?: string;
  // the value before its label
  after?: boolean;
}

export interface StatLine {
  icon: StatIcon;
  parts: StatPart[];
}

export interface Badge {
  text: string;
  title?: string;
  class?: string;
  background?: string;
  star?: boolean;
}

export interface CardLine {
  text: string;
  bold?: string;
}

export interface PlayerStat {
  label: string;
  value: string;
  class: string;
}

export interface MapType {
  bit: number;
  name: string;
  title: string;
  fg: string;
  bg: string;
  file: string;
}

export type ChipId = "songChip" | "playerChip";

export interface InfoServices {
  net(url: string): string;
  apiUrl(): string;
  leaderboardId(
    hash: string,
    difficulty: string,
    mode: string,
  ): Promise<string | null>;
}

export interface Summary {
  song:
    | (Required<Omit<Song, "cover" | "hash">> & { cover: string; hash: string })
    | null;
  player: {
    id: string | number;
    name: string;
    avatar: string;
    country: string;
  } | null;
  difficulty: string | null;
  mode: string | null;
  leaderboardId: string | null;
  accuracy: number | null;
  pp: number | null;
}

// info_cards' answer
export interface CardsView {
  replayPlayer: Player | null;
  difficultyBadge: string;
  difficultyColor: string | null;
  playerSub: string;
  songBadges: Badge[];
  mapTypes: MapType[];
  mapStats: StatLine[];
  playerBadges: Badge[];
  playerRanks: string[];
  playerStats: PlayerStat[];
  playerLines: (CardLine & { date?: number })[];
  songLink: { href: string; site: boolean } | null;
  leaderboardUrl: string | null;
  beatsaverUrl: string | null;
  playerLink: string | null;
  title: {
    title: string;
    description: string;
    album: string;
    artist: string;
  } | null;
}
