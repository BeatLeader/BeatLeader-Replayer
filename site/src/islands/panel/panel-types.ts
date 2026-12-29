import type { IconPaths } from "#lib/icons.ts";
import type { PanelViews } from "./views.ts";

// The tabs shown only for some loads: a saved one opens once a load shows it.
const LOAD_TABS = ["cinema", "chroma", "mapview"] as const;
export type LoadTab = (typeof LOAD_TABS)[number];

export function isLoadTab(tab: string): tab is LoadTab {
  return (LOAD_TABS as readonly string[]).includes(tab);
}

// src/app/settings/settings.ts's Settings: the effective values, the layers, the listeners.
export interface SettingsStore {
  get(key: string): unknown;
  userValue(key: string): unknown;
  // 'page' or 'map' when another layer holds the key
  holder(key: string): string | null;
  set(key: string, value: unknown): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
  onLayers(listener: () => void): void;
}

export interface TrailRows {
  bright: boolean;
  styled: boolean;
  any: boolean;
  timeDependence: boolean;
  customSabers: boolean;
}

export interface TrailTypeRow {
  options: [value: string, text: string][];
  value: string;
  keys: string[];
  reset: string | null;
}

export interface TrailRules {
  rows(get: (key: string) => unknown): TrailRows;
  typeRow(get: (key: string) => unknown): TrailTypeRow;
  pick(get: (key: string) => unknown, value: string): [string, unknown][];
}

// The page's modules the panel uses, passed in by ./lazy.ts.
export interface PanelServices {
  settings: SettingsStore;
  // settings.ts's defaults and the object switches (query.ts), shown by default
  defaults: Readonly<Record<string, unknown>>;
  // the settings without a feature yet and what each needs
  unsupported: Readonly<Record<string, string>>;
  // a range's value as its label shows it
  rangeLabel(key: string, value: unknown): string;
  rangeUnit(key: string): string;
  trails: TrailRules;
  views: PanelViews;
  icons: IconPaths;
}

// A hint a page script writes (by its id).
export interface HintState {
  text?: string;
  hidden?: boolean;
}

// A map's request or its Vivify content holding a setting: tagged on the rows of the setting's controls (`key`: the
// input of that id, else those naming it in data-key; `id`: that input only) or on every row of a tab's inner tab,
// locked when `lock`.
export interface Mark {
  key?: string;
  id?: string;
  tab?: string;
  sub?: string;
  tag: string;
  title: string;
  lock: boolean;
}

export interface GroupView {
  id?: string;
  class?: string;
  sub?: string;
  hidden: boolean;
  style?: string;
}

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}
