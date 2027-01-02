// shared/settings-panel.json: the settings panel's tabs and panes, rendered by this island and read by the app
// (crates/bsr-app/src/ui/settings/panes). Every setting input's id is its settings.ts key.
import json from "../../../../shared/settings-panel.json";

interface Panel {
  tabs: Tab[];
}

interface Commented {
  comment?: string;
}

export interface Tab extends Commented {
  id: string;
  label: string;
  // shared/icons.json's name
  icon: string;
  active?: boolean;
  // the mapview, cinema and chroma tabs show only for the loads they apply to
  hidden?: boolean;
  items: Item[];
}

type TextPart = string | { b: string } | { goto: string; text: string };
export type Text = string | TextPart[];

export interface Header extends Commented {
  header: string;
  id?: string;
  // data-camera: the section's view for the panel's camera peek
  camera?: string;
  // the page's classes hide the section's rows by mode
  class?: string;
}

export interface Hint extends Commented {
  hint: Text;
  id?: string;
  class?: string;
  // data-mod: the map mod tab the hint links to
  mod?: string;
  role?: string;
  hidden?: boolean;
}

export interface RowBase extends Commented {
  label: string;
  title?: string;
  // an image before the label
  marker?: string;
  id?: string;
  class?: string;
  // data-jump: the note jump type showing the row
  jump?: string;
  style?: string;
  hidden?: boolean;
}

export type Option = [value: string, text: string];

export interface Switch extends RowBase {
  switch: string;
}

export interface Range extends RowBase {
  range: string;
  min: number;
  max: number;
  step: number;
  value: number;
}

export interface Select extends RowBase {
  select: string;
  options: Option[];
  selected?: string;
  // the ‹ / › buttons' titles
  stepper?: [previous: string, next: string];
  stepSkip?: string;
}

export interface Color extends RowBase {
  color: string;
  value?: string;
}

// The mode select, its colour, the gradient's swatch and the gradient's hidden input.
export interface Highlight extends RowBase {
  highlight: string;
  cat: string;
  aria: string;
  options: Option[];
}

export interface Group extends Commented {
  group: Record<string, string | true>;
  items: Item[];
}

interface SchemeCell {
  key: string;
  label: string;
  title: string;
  lights?: true;
}

interface ProfileCell {
  key: string;
  label: string;
  title: string;
  value?: string;
}

// One union member per name, each narrowed apart.
type Markup<Name extends string> = Name extends string
  ? { special: Name }
  : never;

export type Special = Commented & {
  search?: string;
} & (
    | Markup<
        | "mapViewNotes"
        | "mapViewFolder"
        | "cinemaOffset"
        | "resetColors"
        | "hsvConfigs"
        | "cameraModes"
      >
    | Markup<
        | "cameraButtons"
        | "freeCameraPose"
        | "audioVolume"
        | "customHitSound"
        | "analyzeSong"
        | "phoneSpeed"
        | "autoplayWarning"
      >
    | Markup<
        | "openReplayFiles"
        | "openInApp"
        | "customLevelsFolder"
        | "openPlaylist"
        | "settingsFile"
        | "renderQueue"
      >
    | { special: "jumpDistance"; label: string; title: string; jump: string }
    | { special: "subTabs"; label: string; tabs: [sub: string, text: string][] }
    | { special: "customModel"; kind: string; accept: string; text: string }
    | { special: "environmentParts"; label: string }
    | { special: "schemeColors"; cells: SchemeCell[] }
    | { special: "profileColors"; cells: ProfileCell[] }
  );

export type Item =
  Header | Hint | Switch | Range | Select | Color | Highlight | Group | Special;

// The page's own, as the app has its own: shown where the browser encodes video (views.render).
const RENDERING: Tab = {
  id: "rendering",
  label: "Rendering",
  icon: "clapperboard",
  hidden: true,
  items: [{ special: "renderQueue" }],
};

// JSON's types are too wide for the unions; the app's loader checks the file's shape.
export const panel: Panel = {
  tabs: [...(json as unknown as Panel).tabs, RENDERING],
};

export function unknownItem(item: never): never {
  throw new Error(
    "settings-panel.json: an item of no known kind: " + JSON.stringify(item),
  );
}
