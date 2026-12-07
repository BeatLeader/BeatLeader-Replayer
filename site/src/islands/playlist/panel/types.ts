import type { IconPaths } from "#lib/icons.ts";
import type { Api, Network } from "../api.ts";
import type { MapEntries } from "../entries.ts";
import type { Library, Settings } from "../library.ts";

// The page's currentSource
export interface ReplaySource {
  scoreId?: string;
  link?: string;
  playlistId?: string;
  playlistItemId?: number;
  playlistEntry?: string;
  auto?: boolean;
}

// What the panel asks of the page (src/app/page).
export interface PlaylistActions {
  openReplay(
    source: ReplaySource,
    options: { replaceUrl?: boolean; auto?: boolean },
  ): void;
  openPlaylist(id: string): void;
  source(): ReplaySource | null;
  finished(): boolean;
  notify(text: string, icon: string): void;
  prefetch(scoreId: number | string): void;
}

// The page's modules the panel uses, from ../lazy.ts.
export interface PlaylistServices extends Network {
  icons: IconPaths;
  library: Library;
  settings: Settings;
  // the logged-in player's id, '' when logged out (one request per page)
  loginId(): Promise<string>;
}

export interface PlaylistClient {
  actions: PlaylistActions;
  services: PlaylistServices;
  api: Api;
  entries: MapEntries;
  website: string;
}

export type PlaylistOption =
  "playlistAutoplay" | "playlistPick" | "playlistDifficulties";

export interface StatusView {
  text: string;
  error: boolean;
  link: { text: string; href: string } | null;
}

export interface BadgeView {
  text: string;
  color: string | undefined;
  // a map entry's key (difficulty/mode): a chip that plays it
  entry?: string;
  empty?: boolean;
  current?: boolean;
  title?: string;
}

export interface ScoreView {
  player: { name: string; avatar: string | null } | null;
  endType: string | null;
  accuracy: string | null;
  pp: string | null;
}

export interface RowView {
  id: number;
  number: number;
  editable: boolean;
  unavailable: boolean;
  title: string | undefined;
  cover: string | null | undefined;
  coverIcon: string;
  song: string;
  map: { badges: BadgeView[]; stars: string | null; mapper: string } | null;
  score: ScoreView | null;
  reason: string | null;
  note: string | null;
}

export interface NavView {
  position: string;
  previous: boolean;
  next: boolean;
}
