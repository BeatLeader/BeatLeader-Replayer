// The panel's rows and sections as the island runs them, from the JSON: controls, bound inputs, sub-tabs, conditions.
import type { CameraPlace } from "../../app/settings/camera.ts";
import type {
  Color,
  Header,
  Highlight,
  Item,
  Range,
  RowBase,
  Select,
  Special,
  Switch,
  Tab,
} from "./panel.ts";

// A setting's control: the input whose id is its key, one naming it in data-key, or (neither) the Simple | Mixer switch.
export interface Control {
  key: string;
  id?: string;
  dataKey?: string;
  // the free camera's: no setting, its value is the camera's own
  place?: PlaceRow;
  row: RowModel | null;
}

export function selectorOf(control: Control): string {
  if (control.id) return "#" + control.id;
  return control.dataKey
    ? `input[data-key="${control.dataKey}"]`
    : ".segmented.volumeMode";
}

// The rows shown only for some settings or page states, by the class the JSON gives them (the app's
// crates/bsr-app/src/ui/settings/panes/mod.rs reads the same classes) and the time dependence trail's colours by key.
export type Condition =
  | "uprightOn"
  | "uprightOff"
  | "trailGame"
  | "trailStyled"
  | "trailAny"
  | "tdColor"
  | "customSabers"
  | "previewStatic"
  | "previewSpeed"
  | "zen";

type BoundKind = "checkbox" | "range" | "select";

export interface RowModel {
  item: RowBase;
  tab: string;
  sub: string | null;
  // the camera tab section's view, for the peek
  camera: string | null;
  controls: Control[];
  // the input the island binds to its setting (its id is the key)
  bound: { key: string; kind: BoundKind } | null;
  // a switch row's label names its switch
  labelId: string | null;
  condition: Condition | null;
  // a highlight row's category switch (its row dims while off)
  category: string | null;
}

// The Audio tab's volume rows (the bar's popover has the same controls; the page binds both by data-key).
export const AUDIO_ROWS = {
  mode: {
    label: "Volume popover",
    title:
      "The bar's volume: the master alone, or the master, its parts and the delay.",
  },
  master: {
    label: "Master",
    title: "Everything you hear: music and hit sounds (↑ / ↓, M mutes)",
  },
  music: {
    label: "Music",
    title: "The music, relative to the master (100%: the master's level)",
  },
  hits: {
    label: "Hit sounds",
    title: "The hit sounds, relative to the master (100%: the master's level)",
  },
  delay: {
    label: "Sound delay",
    title: "How far the picture runs ahead of the sound (double-click: 0).",
  },
} satisfies Record<string, RowBase>;

export interface PlaceRow extends RowBase {
  part: keyof CameraPlace;
  // the slider's; a typed position may lie past them
  min: number;
  max: number;
  step: number;
  // the Center view's, the default
  value: number;
  unit: "m" | "°";
}

// The free camera's place (src/app/settings/camera.ts): no settings, Save keeps them.
export const PLACE_ROWS: PlaceRow[] = [
  {
    part: "x",
    label: "X position",
    title: "How far left (-) or right (+) of the middle the camera sits.",
    min: -5,
    max: 5,
    step: 0.05,
    value: 0,
    unit: "m",
  },
  {
    part: "y",
    label: "Y position",
    title: "How high above the floor the camera sits.",
    min: 0,
    max: 5,
    step: 0.05,
    value: 1.75,
    unit: "m",
  },
  {
    part: "z",
    label: "Z position",
    title: "How far behind (+) or in front of (-) the player the camera sits.",
    min: -5,
    max: 5,
    step: 0.05,
    value: 2,
    unit: "m",
  },
  {
    part: "pitch",
    label: "X rotation",
    title: "Tilt the camera up or down.",
    min: -90,
    max: 90,
    step: 1,
    value: 0,
    unit: "°",
  },
  {
    part: "yaw",
    label: "Y rotation",
    title: "Turn the camera left or right.",
    min: -180,
    max: 180,
    step: 1,
    value: 0,
    unit: "°",
  },
];

export const placeId = ({ part }: PlaceRow) =>
  "freeCamera" + part[0].toUpperCase() + part.slice(1);

const AUDIO_KEYS: [RowBase, string][] = [
  [AUDIO_ROWS.master, "volume"],
  [AUDIO_ROWS.music, "musicMix"],
  [AUDIO_ROWS.hits, "hitSoundMix"],
  [AUDIO_ROWS.delay, "soundDelay"],
];

// Groups whose controls are no settings.
const NOT_SETTINGS = new Set(["profileColors", "hsvEditor"]);

const CATEGORY_SWITCHES: Record<string, string> = {
  miss: "highlightErrors",
  badCut: "highlightErrors",
  perfect: "highlight115s",
};

const byId = (key: string, row: RowModel | null = null): Control => ({
  key,
  id: key,
  row,
});

export function conditionOf(item: {
  class?: string;
  color?: string;
}): Condition | null {
  const classes = (item.class ?? "").split(" ");
  if (classes.includes("mapViewZenOnly")) return "zen";
  if (classes.includes("uprightOn")) return "uprightOn";
  if (classes.includes("uprightOff")) return "uprightOff";
  if (classes.includes("trailGame")) return "trailGame";
  if (classes.includes("trailStyled")) return "trailStyled";
  if (classes.includes("trailAny")) return "trailAny";
  if (classes.includes("customSabers")) return "customSabers";
  if (classes.includes("previewStatic")) return "previewStatic";
  if (classes.includes("previewSpeed")) return "previewSpeed";
  if (item.color === "goodTdColor" || item.color === "badTdColor")
    return "tdColor";
  return null;
}

interface Place {
  tab: string;
  sub: string | null;
  camera: string | null;
}

export class PanelModel {
  readonly rows = new Map<RowBase, RowModel>();
  readonly sections = new Map<Header, Control[]>();
  // the rows a special renders, by the special's item
  readonly specialRows = new Map<Special, RowBase[]>();
  readonly bound = new Map<string, RowModel>();
  // the free camera's place, by its sliders' ids
  readonly placed = new Map<string, RowModel>();
  #labels = 0;

  constructor(tabs: Tab[]) {
    const headings: [Header, Item[]][] = [];
    for (const tab of tabs)
      this.#items(
        tab.items,
        { tab: tab.id, sub: null, camera: null },
        headings,
      );
    for (const [header, after] of headings) {
      const controls = this.#sectionControls(after);
      if (controls.length) this.sections.set(header, controls);
    }
  }

  row(item: RowBase): RowModel {
    const row = this.rows.get(item);
    if (!row)
      throw new Error("settings panel: a row of no model: " + item.label);
    return row;
  }

  // The sub-tab names of each tab with a strip: the first is the one shown.
  subTabs(tabs: Tab[]): Record<string, string[]> {
    const out: Record<string, string[]> = {};
    for (const tab of tabs) {
      const strip = tab.items.find(
        (item) => "special" in item && item.special === "subTabs",
      );
      if (strip && "special" in strip && strip.special === "subTabs")
        out[tab.id] = strip.tabs.map(([sub]) => sub);
    }
    return out;
  }

  #items(items: Item[], place: Place, headings: [Header, Item[]][]) {
    let camera: string | null = null;
    items.forEach((item, i) => {
      if ("header" in item) {
        camera = place.tab === "camera" ? (item.camera ?? null) : null;
        headings.push([item, items.slice(i + 1)]);
      } else if ("group" in item) {
        const sub = item.group["data-sub"];
        this.#items(
          item.items,
          { ...place, sub: typeof sub === "string" ? sub : place.sub },
          headings,
        );
      } else if ("special" in item) {
        this.#special(item, { ...place, camera });
      } else if (!("hint" in item)) {
        this.#row(item, { ...place, camera });
      }
    });
  }

  #row(item: Switch | Range | Select | Color | Highlight, place: Place) {
    const row = this.#add(item, place, null);
    if ("switch" in item) this.#bind(row, item.switch, "checkbox");
    else if ("range" in item) this.#bind(row, item.range, "range");
    else if ("select" in item) this.#bind(row, item.select, "select");
    else if ("color" in item) row.controls.push(byId(item.color, row));
    else if ("highlight" in item) {
      this.#bind(row, item.highlight, "select");
      row.controls.push(
        byId(item.highlight + "Color", row),
        byId(item.highlight + "Gradient", row),
      );
      row.category = CATEGORY_SWITCHES[item.cat] ?? null;
    }
    if ("switch" in item) row.labelId = "rowLabel" + this.#labels++;
  }

  #add(item: RowBase, place: Place, condition: Condition | null): RowModel {
    const row: RowModel = {
      item,
      ...place,
      controls: [],
      bound: null,
      labelId: null,
      condition: condition ?? conditionOf(item),
      category: null,
    };
    this.rows.set(item, row);
    return row;
  }

  #bind(row: RowModel, key: string, kind: BoundKind) {
    row.bound = { key, kind };
    row.controls.push(byId(key, row));
    this.bound.set(key, row);
  }

  #special(item: Special, place: Place) {
    if (item.special === "audioVolume") {
      const mode = this.#add(AUDIO_ROWS.mode, place, null);
      mode.controls.push({ key: "volumeMixed", row: mode });
      for (const [rowItem, key] of AUDIO_KEYS) {
        const row = this.#add(rowItem, place, null);
        row.controls.push({ key, dataKey: key, row });
      }
    } else if (item.special === "freeCameraPlace") {
      for (const rowItem of PLACE_ROWS) {
        const row = this.#add(rowItem, place, null);
        const id = placeId(rowItem);
        row.controls.push({ key: id, id, place: rowItem, row });
        this.placed.set(id, row);
      }
    } else if (item.special === "jumpDistance") {
      const row: RowBase = {
        label: item.label,
        title: item.title,
        jump: item.jump,
        class: "jumpOption jdRow",
      };
      this.specialRows.set(item, [row]);
      this.#add(row, place, null);
    }
  }

  // A section: the items after a heading up to the next heading or an item holding one.
  #sectionControls(items: Item[]): Control[] {
    const controls: Control[] = [];
    for (const item of items) {
      if ("header" in item || holdsHeading(item)) break;
      controls.push(...this.#controlsIn(item));
    }
    return controls;
  }

  #controlsIn(item: Item): Control[] {
    if ("header" in item || "hint" in item) return [];
    if ("group" in item) {
      const id = item.group.id;
      return typeof id === "string" && NOT_SETTINGS.has(id)
        ? []
        : item.items.flatMap((child) => this.#controlsIn(child));
    }
    if ("special" in item) {
      if (item.special === "audioVolume")
        return [AUDIO_ROWS.mode, ...AUDIO_KEYS.map(([row]) => row)].flatMap(
          (row) => this.row(row).controls,
        );
      if (item.special === "freeCameraPlace")
        return PLACE_ROWS.flatMap((row) => this.row(row).controls);
      if (item.special === "schemeColors")
        return item.cells.map((cell) => byId(cell.key));
      return [];
    }
    return this.row(item).controls;
  }
}

function holdsHeading(item: Item): boolean {
  if ("group" in item)
    return item.items.some((child) => "header" in child || holdsHeading(child));
  if ("special" in item) return item.special === "environmentParts";
  return false;
}
