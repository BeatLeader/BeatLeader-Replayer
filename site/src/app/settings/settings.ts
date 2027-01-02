// Settings stored as the JS player stores them (localStorage 'settings'), in layers: the user's, a map's request, the page's.
import * as boot from "../boot-pkg.ts";
import { phone, wide } from "./device.ts";

export type Values = Record<string, unknown>;
export type Listener = (settings: Values, key: string | null) => void;

export interface MapRequest {
  values: Values;
  sources: Record<string, string>;
}

interface MapLayer extends MapRequest {
  applied: boolean;
}

interface Difference {
  keys: string[];
  set: [string, unknown][];
}

const TABLES: { game: Values; unsupported: Record<string, string> } =
  JSON.parse(boot.settings_tables());

// The game's view for comparisons with game captures and benchmarks: a stored choice must not change a comparison.
export const GAME_SETTINGS: Values = TABLES.game;

export const UNSUPPORTED: Record<string, string> = TABLES.unsupported;

export function defaults(): Values {
  return JSON.parse(boot.settings_defaults(wide(), phone()));
}

export const rangeUnit = (key: string): string => boot.setting_unit(key);
export const isSettingsQuery = (query: string): boolean =>
  boot.settings_search_is_query(query);
export const settingsSearchMatches = (query: string, text: string): boolean =>
  boot.settings_search_matches(query, text);

export class Settings {
  // the effective values; always the same object: modules keep `settings.settings`
  readonly settings: Values = {};
  readonly #layers: boot.SettingsStore;
  readonly #listeners: Listener[] = [];
  readonly #layerListeners: ((settings: Settings) => void)[] = [];

  constructor(page: Values = {}) {
    let stored: string | null = null;
    try {
      stored = localStorage.getItem("settings");
    } catch {}
    this.#layers = new boot.SettingsStore(
      stored ?? undefined,
      JSON.stringify(page),
      wide(),
      phone(),
    );
    Object.assign(this.settings, JSON.parse(this.#layers.effective()));
  }

  get user(): Values {
    return JSON.parse(this.#layers.user());
  }

  get page(): Values {
    return JSON.parse(this.#layers.page());
  }

  get map(): MapLayer | null {
    return JSON.parse(this.#layers.map());
  }

  get(key: string): unknown {
    return this.settings[key];
  }

  userValue(key: string): unknown {
    const value = this.#layers.user_value(key);
    return value === undefined ? undefined : JSON.parse(value);
  }

  // Ranges store their input's string value, as the JS player does. A missing or unparseable value
  // falls back to the key's default for this device (as the Rust Settings::num does).
  num(key: string): number {
    const value = parseFloat(this.settings[key] as string);
    return Number.isNaN(value) ? parseFloat(defaults()[key] as string) : value;
  }

  onChange(listener: Listener) {
    this.#listeners.push(listener);
  }

  onLayers(listener: (settings: Settings) => void) {
    this.#layerListeners.push(listener);
  }

  clearListeners() {
    this.#listeners.length = 0;
    this.#layerListeners.length = 0;
  }

  set(key: string, value: unknown) {
    this.settings[key] = value;
    this.sync(key);
  }

  sync(key: string | null = null) {
    this.absorb();
    this.save();
    this.#listeners.forEach((fn) => fn(this.settings, key));
  }

  save() {
    try {
      localStorage.setItem("settings", this.#layers.stored_text());
    } catch {}
  }

  compose() {
    this.#apply(this.#layers.compose(this.#effective()));
  }

  // A key an applied map request holds keeps the map's value; the write becomes the user's, shown once the request is reverted.
  absorb() {
    const reverted: [string, unknown][] = JSON.parse(
      this.#layers.absorb(this.#effective()),
    );
    for (const [key, value] of reverted) this.settings[key] = value;
  }

  relayer(): string[] {
    return this.#relayered(this.#layers.relayer(this.#effective()));
  }

  setMap(request: MapRequest | null, applied: boolean): string[] {
    return this.#relayered(
      this.#layers.set_map(
        this.#effective(),
        request ? JSON.stringify(request) : undefined,
        !!applied,
      ),
    );
  }

  applyMap(on: boolean): string[] {
    const difference = this.#layers.apply_map(this.#effective(), !!on);
    return difference === undefined ? [] : this.#relayered(difference);
  }

  holder(key: string): "page" | "map" | null {
    return (this.#layers.holder(key) as "page" | "map" | undefined) ?? null;
  }

  setPage(values: Values): string[] {
    return this.#relayered(
      this.#layers.set_page(this.#effective(), JSON.stringify(values)),
    );
  }

  replacePage(values: Values): string[] {
    return this.#relayered(
      this.#layers.replace_page(this.#effective(), JSON.stringify(values)),
    );
  }

  resetUser() {
    this.#apply(this.#layers.reset_user(this.#effective(), wide(), phone()));
  }

  configured(key: string): boolean {
    return this.#layers.configured(key);
  }

  // An iframe's `loop` / `autoplay` params override unless the page configuration supplied one.
  shouldLoopReplays(): boolean {
    return this.#layers.frame_switch(
      true,
      !!this.settings.loopReplays,
      ...Settings.#frame("loop"),
    );
  }

  shouldAutoplayOnLoad(): boolean {
    return this.#layers.frame_switch(
      false,
      !!this.settings.autoplayOnLoad,
      ...Settings.#frame("autoplay"),
    );
  }

  static #frame(name: string): [boolean, string | undefined] {
    const inFrame = window.location !== window.parent.location;
    return [
      inFrame,
      inFrame
        ? (new URLSearchParams(location.search).get(name) ?? undefined)
        : undefined,
    ];
  }

  exportFile() {
    const blob = new Blob([this.#layers.export_text()], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = "web-replays-settings.json";
    document.body.appendChild(link);
    link.click();
    document.body.removeChild(link);
    URL.revokeObjectURL(url);
  }

  importText(text: string) {
    const answer: { alert?: string; difference?: Difference; error?: string } =
      JSON.parse(
        this.#layers.import_text(this.#effective(), text, wide(), phone()),
      );
    if (answer.error !== undefined) throw new Error(answer.error);
    if (answer.difference) {
      this.#apply(answer.difference);
      this.save();
      this.#listeners.forEach((fn) => fn(this.settings, null));
    }
    alert(answer.alert);
  }

  #effective(): string {
    return JSON.stringify(this.settings);
  }

  // The effective object follows the layers: a value that does not change keeps its object.
  #apply(text: string | Difference) {
    const difference: Difference =
      typeof text === "string" ? JSON.parse(text) : text;
    const values = this.settings;
    const set = new Map(difference.set);
    const keys = Object.keys(values);
    let same = 0;
    while (same < keys.length && keys[same] === difference.keys[same]) same++;
    if (same < keys.length || keys.length !== difference.keys.length) {
      const kept: Values = { ...values };
      for (const key of keys.slice(same)) delete values[key];
      for (const key of difference.keys.slice(same))
        values[key] = set.has(key) ? set.get(key) : kept[key];
    }
    for (const [key, value] of set) values[key] = value;
  }

  #relayered(text: string): string[] {
    const difference: Difference = JSON.parse(text);
    this.#apply(difference);
    const changed = difference.set.map(([key]) => key);
    changed.forEach((key) =>
      this.#listeners.forEach((fn) => fn(this.settings, key)),
    );
    this.#layerListeners.forEach((fn) => fn(this));
    return changed;
  }
}
