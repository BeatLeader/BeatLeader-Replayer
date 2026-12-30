import { FREE_CAMERA_POSE_ROWS } from "./free-camera-pose.ts";
import { AUDIO_KEYS, AUDIO_ROWS } from "./model.ts";
import type { Header, Item, RowBase, Special, Tab } from "./panel.ts";

export interface SearchHits {
  tabs: Set<string>;
  whole: Set<string>;
  filtered: Set<string>;
  hidden: Set<object>;
  first: Set<Header>;
}

type Matches = (text: string) => boolean;
type Texts = { one: string } | { rows: [RowBase, string][] } | null;

const LABEL_ONLY = new Set(["rendering"]);

const AUDIO_TEXTS: [RowBase, string][] = [
  [AUDIO_ROWS.mode, "volumeMixed"],
  ...AUDIO_KEYS,
];

const joined = (...parts: (string | undefined)[]) => parts.join("\n");

function specialTexts(item: Special): Texts {
  const search = item.search;
  switch (item.special) {
    case "subTabs":
      return null;
    case "audioVolume":
      return {
        rows: AUDIO_TEXTS.map(([row, key]) => [
          row,
          joined(row.label, row.title, key),
        ]),
      };
    case "freeCameraPose":
      return {
        rows: FREE_CAMERA_POSE_ROWS.map((row) => [
          row,
          joined(row.label, row.title),
        ]),
      };
    case "jumpDistance":
      return { one: joined(item.label, item.title) };
    case "schemeColors":
    case "profileColors":
      return {
        one: joined(
          search,
          ...item.cells.flatMap((cell) => [cell.label, cell.title, cell.key]),
        ),
      };
    case "customModel":
      return { one: joined(search, item.text) };
    case "environmentParts":
      return { one: joined(search, item.label) };
    default:
      return { one: search ?? "" };
  }
}

function texts(item: Exclude<Item, Header>): Texts {
  if ("special" in item) return specialTexts(item);
  if ("hint" in item || "group" in item) return null;
  const key =
    "switch" in item
      ? item.switch
      : "range" in item
        ? item.range
        : "select" in item
          ? item.select
          : "color" in item
            ? item.color
            : item.highlight;
  const options = "options" in item ? item.options.map(([, text]) => text) : [];
  return { one: joined(item.label, item.title, key, ...options) };
}

class Walk {
  #heading: Header | null = null;
  #whole = false;
  #first = false;
  readonly hits: SearchHits;
  readonly matches: Matches;
  readonly tab: string;
  readonly subs: Record<string, string>;

  constructor(
    hits: SearchHits,
    matches: Matches,
    tab: string,
    subs: Record<string, string>,
  ) {
    this.hits = hits;
    this.matches = matches;
    this.tab = tab;
    this.subs = subs;
  }

  items(items: Item[], sub: string): boolean {
    let found = false;
    for (const item of items) {
      if ("header" in item) {
        this.#heading = item;
        this.#whole = this.matches(joined(this.tab, sub, item.header));
        this.hits.hidden.add(item);
        if (this.#whole) this.#showHeading();
        found ||= this.#whole;
      } else if (this.#item(item, sub)) {
        this.#showHeading();
        found = true;
      } else this.hits.hidden.add(item);
    }
    return found;
  }

  #item(item: Exclude<Item, Header>, sub: string): boolean {
    if ("group" in item) {
      const inner = item.group["data-sub"];
      if (typeof inner !== "string")
        return (
          this.items(item.items, sub) || (this.#whole && !item.items.length)
        );
      this.#heading = null;
      this.#whole = false;
      return this.items(item.items, this.subs[inner] ?? sub);
    }
    const found = texts(item);
    if (!found) return this.#whole && "hint" in item;
    const heading = this.#heading?.header;
    if ("rows" in found) {
      let any = false;
      for (const [row, text] of found.rows) {
        if (this.#whole || this.matches(joined(this.tab, sub, heading, text)))
          any = true;
        else this.hits.hidden.add(row);
      }
      return any;
    }
    return (
      this.#whole || this.matches(joined(this.tab, sub, heading, found.one))
    );
  }

  #showHeading() {
    const heading = this.#heading;
    if (!heading || !this.hits.hidden.delete(heading)) return;
    if (!this.#first) this.hits.first.add(heading);
    this.#first = true;
  }
}

export function findHits(tabs: Tab[], matches: Matches): SearchHits {
  const hits: SearchHits = {
    tabs: new Set(),
    whole: new Set(),
    filtered: new Set(),
    hidden: new Set(),
    first: new Set(),
  };
  for (const tab of tabs) {
    if (matches(tab.label)) {
      hits.tabs.add(tab.id);
      hits.whole.add(tab.id);
      continue;
    }
    hits.filtered.add(tab.id);
    const strip = tab.items.find(
      (item) => "special" in item && item.special === "subTabs",
    );
    const subs =
      strip && "special" in strip && strip.special === "subTabs"
        ? Object.fromEntries(strip.tabs)
        : {};
    const walk = new Walk(
      hits,
      LABEL_ONLY.has(tab.id) ? () => false : matches,
      tab.label,
      subs,
    );
    if (walk.items(tab.items, "")) hits.tabs.add(tab.id);
  }
  return hits;
}
