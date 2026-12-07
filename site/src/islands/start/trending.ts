// The start page's trending replays and maps from BeatLeader's API (crates/bsr-shell-library's leaderboard).

export type ListName = "replays" | "maps";

export interface ScoreItem {
  id?: number | string;
  song?: string;
  mapper?: string;
  cover?: string | null;
  difficulty?: string;
  mode?: string;
  player?: string;
  avatar?: string | null;
  accuracy?: number;
  views?: number;
}

export interface MapItem {
  hash?: string;
  song?: string;
  mapper?: string;
  cover?: string | null;
  plays: number;
  difficulties: number;
}

// The lists' rules (the engine package's trending_url, trending_items, compact_count, trending_accuracy,
// difficulties_text).
export interface TrendingRules {
  // the list's URL now
  url(name: ListName, apiUrl: string): string;
  // the API's reply as the list's items, null when it has no list
  items(name: ListName, reply: string): ScoreItem[] | MapItem[] | null;
  // a count as the cards show it: 1.2k
  compact(value: unknown): string;
  accuracy(accuracy: number | undefined): string;
  difficulties(count: number): string;
}

// The cards write a missing value's attribute empty (Svelte would leave the attribute out).
export function attributeText(value: unknown): string {
  return value === undefined || value === null ? "" : String(value);
}
