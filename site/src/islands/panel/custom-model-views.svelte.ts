import type {
  BeatModsCard,
  BeatModsPage,
} from "../../app/custom-models/beatmods.ts";

export type Kind = "saber" | "note" | "wall";

export interface KindInfo {
  formats: string;
  extensions: string[];
  enabledKey: string;
  unnamed: string;
  addButton: number;
  parts: { id: string; key: string; label: string; title: string }[];
  buttons: { label: string; title: string }[];
  platforms: { type: string; label: string }[];
  sorts: { id: string; label: string }[];
}

export interface PartRow {
  part: string;
  key: string;
  label: string;
  title: string;
  choice: string;
  state: string;
  name: string;
  author: string;
  icon: string;
  video: boolean;
  line: string;
  error: boolean;
  options: [value: string, label: string][];
  page: string | null;
}

export interface EntryRow {
  md5: string;
  source: string;
  name: string;
  sub: string;
  icon: string;
  video: boolean;
  uses: string;
  error: string;
  active: boolean[];
  page: string | null;
}

export interface KindView {
  parts: PartRow[];
  entries: EntryRow[];
  line: string;
}

export interface BrowseQuery {
  search: string;
  platform: number;
  tags: string[];
  sort: string;
  page: number;
}

export interface BrowseState {
  query: BrowseQuery;
  page: BeatModsPage | null;
  loading: boolean;
  error: string;
}

export interface ProfilesView {
  options: [name: string, label: string][];
  current: string;
}

export interface CustomModelsView {
  readonly browsing: Record<Kind, BrowseState>;
  readonly adding: Record<Kind, { line: string; error: boolean }>;
  info(kind: Kind): KindInfo;
  view(kind: Kind): KindView;
  choose(part: string, value: string): void;
  use(kind: Kind, button: number, source: string): void;
  cardActive(kind: Kind, source: string): boolean[];
  useCard(kind: Kind, button: number, card: BeatModsCard): void;
  add(kind: Kind, file: File): void;
  addUrl(kind: Kind, url: string): void;
  remove(kind: Kind, md5: string): void;
  browse(kind: Kind): void;
  profiles(): ProfilesView;
  checkProfile(
    name: string,
    renaming?: string,
  ): { name?: string; error?: string };
  applyProfile(name: string): void;
  saveProfile(name: string): void;
  renameProfile(from: string, to: string): void;
  deleteProfile(name: string): void;
}

export const pageModels: { models?: CustomModelsView } = $state({});
