// The Hit scores editor's state: the edited config, each config's view for the page's life, the replay's cuts, the font.
import { HSV_TEXT, SCORE_TEXT } from "../../../app/hud/hit-scores.ts";
import type {
  Entry,
  HitScoreConfigs,
} from "../../../app/hud/hit-score-configs.svelte.ts";
import {
  canonicalKeys,
  type HsvItem,
  type HsvJson,
} from "../../../app/hud/hsv-edit.ts";
import {
  loadPreviewFont,
  type PreviewAssets,
  type TextOptions,
} from "./render2d.ts";
import { replayStats, type Stats, type StatsPlayer } from "./replay-stats.ts";

export { HSV_TEXT };

// a text builder's selection [first, last], kept for the text it was made in
interface Selection {
  range: [number, number];
  text: string;
}

interface ViewState {
  tab: string;
  // each list's selected region
  regions: Record<string, number>;
  sel: Record<string, Selection | null>;
  // each list's bar zoomed in on the replay's cuts
  zoom: Record<string, boolean>;
}

const views = new Map<string, ViewState>();

function viewOf(id: string): ViewState {
  const known = views.get(id);
  if (known) return known;
  const view = $state<ViewState>({
    tab: "scores",
    regions: {},
    sel: {},
    zoom: {},
  });
  views.set(id, view);
  return view;
}

const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value));

export class EditSession {
  entry: Entry;
  readonly readOnly: boolean;
  readonly view: ViewState;
  // the stored JSON the session copied
  readonly source: HsvJson;
  json = $state<HsvJson>({});
  stats = $state.raw<Stats>({ state: "none" });
  readonly #configs: HitScoreConfigs;

  constructor(configs: HitScoreConfigs, entry: Entry) {
    this.#configs = configs;
    this.entry = entry;
    this.source = entry.json!;
    this.readOnly = !entry.editable;
    const copy = clone(entry.json!);
    this.json = this.readOnly ? copy : canonicalKeys(copy).config;
    this.view = viewOf(entry.id);
  }

  get italics(): boolean {
    return this.#configs.italics;
  }

  // a server config's size shows to the logged-in
  get sized(): boolean {
    return !!this.entry.server || !!this.#configs.user;
  }

  // A change made: saved (a local config at once, a BeatLeader one after a pause), the look that plays updated.
  commit() {
    if (!this.readOnly)
      this.#configs.changed(this.entry, $state.snapshot(this.json));
  }

  // the whole config replaced (a fix, Apply JSON)
  replace(json: HsvJson) {
    this.json = json;
    this.commit();
  }

  say(text: string, error = false) {
    this.#configs.say(text, error);
  }

  // The replay's cuts: counted again for each session and tab (the replay may have changed), then once they are in.
  countCuts() {
    const count = () =>
      (this.stats = replayStats(
        this.#configs.player as StatsPlayer | null,
        count,
      ));
    count();
  }
}

let current: EditSession | null = null;

// The selected config's session: the same one while its stored JSON is the same object.
export function sessionFor(
  configs: HitScoreConfigs,
  entry: Entry,
): EditSession | null {
  if (!entry.json) return null;
  if (
    current &&
    current.entry.id === entry.id &&
    current.source === entry.json
  ) {
    current.entry = entry;
    return current;
  }
  current = new EditSession(configs, entry);
  return current;
}

export const DPR = Math.min(2, Math.max(1, window.devicePixelRatio || 1));
export const BG = "#0b0b12";
export const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
export const css = (c: number[]) =>
  `rgb(${Math.round(clamp01(c[0]) * 255)},${Math.round(clamp01(c[1]) * 255)},${Math.round(clamp01(c[2]) * 255)})`;
// the effects take the colour's rgb; the fade replaces its 4th value (FlyingScoreEffect / FlyingTextEffect)
export const opaque = (c: number[]) => [c[0], c[1], c[2], 1];
// FlyingScoreEffect's text with HSV's rich text and the Italic setting
export const scoreOpts = (italics: boolean): TextOptions => ({
  ...SCORE_TEXT,
  richText: true,
  style: italics ? 2 : 0,
});
// a colour's 4th value, kept by the colour inputs
export const fourth = (item: HsvItem) =>
  Array.isArray(item.color) && item.color.length > 3 ? item.color[3] : 1;

let assets = $state.raw<PreviewAssets | null>(null);
let requested = false;

// The previews' font, null until it is in (reading it asks for it).
export function previewAssets(): PreviewAssets | null {
  if (!requested) {
    requested = true;
    loadPreviewFont().then(
      (loaded) => (assets = loaded),
      () => (requested = false),
    );
  }
  return assets;
}

// A field's value as the config has it, unless the field has the focus (its text as typed stays).
export const shownValue = (value: unknown) => (el: HTMLInputElement) => {
  if (document.activeElement !== el)
    el.value =
      value === undefined ||
      value === null ||
      (typeof value === "number" && Number.isNaN(value))
        ? ""
        : String(value);
};
