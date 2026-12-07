// The Hit scores editor's model: crates/bsr-shell-hud's hsvedit as the lazy wasm package ./pkg-hsvedit.
import init, * as wasm from "../pkg-hsvedit/bsr_hsvedit_web.js";

await init();

export type TokenContext = "format" | "td" | "plain";
export type ItemKind = "text" | "tok" | "tag";
export interface TextItem {
  k: ItemKind;
  v: string;
}
export type Gameplay = "normal" | "chainHead" | "chainLink";
export type StyleName =
  | "b"
  | "i"
  | "u"
  | "s"
  | "size"
  | "color"
  | "alpha"
  | "mark"
  | "sup"
  | "sub"
  | "uppercase"
  | "lowercase";
export type StyleValue = string | number | boolean | null;

export interface HsvItem {
  threshold?: number;
  text?: string;
  color?: number[];
  fade?: boolean;
  type?: string;
  [key: string]: unknown;
}
export interface HsvVector {
  x?: number;
  y?: number;
  z?: number;
  [key: string]: unknown;
}
export interface HsvJson {
  displayMode?: string;
  chainLinkDisplay?: HsvItem;
  fixedPosition?: HsvVector | number[];
  targetPositionOffset?: HsvVector | number[];
  timeDependenceDecimalPrecision?: number;
  timeDependenceDecimalOffset?: number;
  [key: string]: unknown;
}

export interface Token {
  letter: string;
  label: string;
  hint: string;
}
export interface ListSpec {
  key: string;
  title: string;
  min: number;
  max: number;
  step: number;
  colored: boolean;
  value: "total" | "before" | "center" | "after" | "td";
  cuts: Gameplay[];
  gameplay: Gameplay;
  token: string | null;
  ctx: "td" | null;
  hint: string;
}
export interface ModeCard {
  name: string;
  label: string;
  description: string;
}
export interface SampleCut {
  label: string;
  before: number;
  center: number;
  after: number;
}
export interface FormList {
  key: string;
  label: string;
  kind: "judgment" | "segment" | "display";
  fractional: boolean;
  badCut: boolean;
  nullable: boolean;
}
export interface TagInfo {
  name: string;
  value: string | null;
  close: boolean;
}
export interface Region {
  index: number;
  from: number;
  to: number;
}
export interface View {
  min: number;
  max: number;
  step: number;
  cells: number;
  zoomed: boolean;
  zoomable: boolean;
}
export interface RegionNumbers {
  middle: number;
  canSplit: boolean;
  upper: string;
}
export interface CutDetails {
  gameplay: Gameplay;
  before: number;
  center: number;
  after: number;
  total: number;
  max: number;
  cutNormal: number[];
  notePosition: number[];
  cutPoint: number[];
}
export interface Problem {
  list: string;
  message: string;
  label: string;
}
export interface StartPoint {
  id: string;
  name: string;
  note: string;
  json: HsvJson;
}
export type Imported =
  { config: HsvJson; message: string; warns: boolean } | { error: string };

const json = (value: unknown) => JSON.stringify(value) ?? "null";
const pairs = (items: readonly TextItem[]) =>
  JSON.stringify(items.map((item) => [item.k, item.v]));
const itemsOf = (text: string): TextItem[] =>
  (JSON.parse(text) as [ItemKind, string][]).map(([k, v]) => ({ k, v }));

const tables = JSON.parse(wasm.tables());
export const TOKENS: readonly Token[] = tables.TOKENS;
export const CONTEXT_TOKENS: Readonly<Record<TokenContext, readonly string[]>> =
  tables.CONTEXT_TOKENS;
export const LISTS: readonly ListSpec[] = tables.LISTS;
export const MODES: readonly ModeCard[] = tables.MODES;
export const SAMPLE_CUTS: readonly SampleCut[] = tables.SAMPLE_CUTS;
export const FORM_LISTS: readonly FormList[] = tables.FORM_LISTS;
export const DISPLAY_MODES: readonly string[] = tables.DISPLAY_MODES;

export const token = (letter: string): Token | undefined =>
  TOKENS.find((t) => t.letter === letter);
export const listSpec = (key: string): ListSpec =>
  LISTS.find((list) => list.key === key) ?? LISTS[0];

export const parse = (text: string, ctx: TokenContext = "format"): TextItem[] =>
  itemsOf(wasm.parse(String(text ?? ""), ctx));
export const serialize = (
  items: readonly TextItem[],
  ctx: TokenContext = "format",
): string => wasm.serialize(pairs(items), ctx);
export const labels = (items: readonly TextItem[]): string[] =>
  wasm.labels(pairs(items));
export const tagInfo = (raw: string): TagInfo => JSON.parse(wasm.tag_info(raw));
export const partner = (items: readonly TextItem[], i: number): number =>
  wasm.partner(pairs(items), i);
export const applyStyle = (
  items: readonly TextItem[],
  from: number,
  to: number,
  style: StyleName,
  value: StyleValue,
): TextItem[] =>
  itemsOf(wasm.apply_style(pairs(items), from, to, style, value));
export const wrappedBy = (
  items: readonly TextItem[],
  from: number,
  to: number,
  style: StyleName,
): boolean => wasm.wrapped_by(pairs(items), from, to, style);
export const sizeAt = (items: readonly TextItem[], i: number): string | null =>
  wasm.size_at(pairs(items), i) ?? null;
export const removeItem = (items: readonly TextItem[], i: number): TextItem[] =>
  itemsOf(wasm.remove_item(pairs(items), i));
export const insertItem = (
  items: readonly TextItem[],
  at: number,
  item: TextItem,
): TextItem[] => itemsOf(wasm.insert_item(pairs(items), at, item.k, item.v));
// A text's opacity (0-255) is a leading <alpha=#xx> tag: the effects' fade replaces the colour's 4th value.
export const opacityOf = (text: string): number => wasm.opacity_of(text);
export const withOpacity = (text: string, opacity: number): string =>
  wasm.with_opacity(text, opacity);

export const regions = (list: readonly HsvItem[], max: number): Region[] =>
  JSON.parse(wasm.regions(json(list), max));
export const regionAt = (list: readonly HsvItem[], value: number): number =>
  wasm.region_at(json(list), value);
export const splitRegion = (
  list: readonly HsvItem[],
  index: number,
  value: number,
): HsvItem[] => JSON.parse(wasm.split_region(json(list), index, value));
export const moveThreshold = (
  list: readonly HsvItem[],
  index: number,
  value: number,
  step: number,
): HsvItem[] => JSON.parse(wasm.move_threshold(json(list), index, value, step));
// the region below grows up to the removed one's top; the top region cannot fade (HSV's rule)
export const removeRegion = (
  list: readonly HsvItem[],
  index: number,
): HsvItem[] => JSON.parse(wasm.remove_region(json(list), index));
export const coverage = (
  list: readonly HsvItem[],
  min: number,
  required: boolean,
): string | null => wasm.coverage(json(list), min, required) ?? null;
export const colorAt = (list: readonly HsvItem[], value: number): number[] =>
  Array.from(wasm.color_at(json(list), value));
export const viewOf = (
  key: string,
  list: readonly HsvItem[],
  values: readonly number[] | null,
  zoom: boolean,
): View =>
  JSON.parse(
    wasm.view_of(
      key,
      json(list),
      values ? Float64Array.from(values) : null,
      zoom,
    ),
  );
export const cellValue = (view: View, k: number): number =>
  wasm.cell_value(view.min, view.step, k);
export const formatValue = (key: string, value: number): string =>
  wasm.format_value(key, value);
export const regionNumbers = (
  key: string,
  list: readonly HsvItem[],
  i: number,
): RegionNumbers => JSON.parse(wasm.region_numbers(key, json(list), i));
export const newRegion = (key: string): HsvItem =>
  JSON.parse(wasm.new_region(key));

export const sampleAt = (
  total: number,
  gameplay: Gameplay = "normal",
  td = 0.12,
): CutDetails => JSON.parse(wasm.sample_at(total, gameplay, td));
export const sampleDetails = (
  cut: { before: number; center: number; after: number },
  gameplay: Gameplay = "normal",
  td = 0.12,
): CutDetails =>
  JSON.parse(
    wasm.sample_details(cut.before, cut.center, cut.after, gameplay, td),
  );
export const timeDependencePreview = (text: string, config: HsvJson): string =>
  wasm.time_dependence_preview(text, json(config));
export const timeDependenceText = (config: HsvJson, td: number): string =>
  wasm.time_dependence_text(json(config), td);
export const tokenSetFor = (config: HsvJson): TokenContext =>
  wasm.token_set_for(json(config)) as TokenContext;

export const explain = (config: HsvJson): Problem[] =>
  JSON.parse(wasm.explain(json(config)));
export const applyFix = (config: HsvJson, index: number): HsvJson =>
  JSON.parse(wasm.apply_fix(json(config), index));
// HSV reads property names case-insensitively: the keys that differ from the camelCase ones only in case are renamed
export const canonicalKeys = (
  config: HsvJson,
): { config: HsvJson; renamed: number } =>
  JSON.parse(wasm.canonical_keys(json(config)));

export const startPoints = (
  current: { name: string; json: HsvJson } | null,
): StartPoint[] =>
  JSON.parse(
    wasm.start_points(
      current?.name ?? null,
      current ? json(current.json) : null,
    ),
  );
export const configIdOf = (text: string): string | null =>
  wasm.config_id_of(String(text ?? "")) ?? null;
export const toHex = (color: readonly number[]): string =>
  wasm.to_hex(Float64Array.from(color, Number));
export const fromHex = (hex: string): number[] =>
  Array.from(wasm.from_hex(hex));
export const importText = (text: string, name: string): Imported =>
  JSON.parse(wasm.import_text(text, name));
export const exportName = (name: string): string => wasm.export_name(name);
export const importName = (file: string): string => wasm.import_name(file);

export const newChainLink = (): HsvItem => JSON.parse(wasm.new_chain_link());
export const formNumber = (
  text: string,
  integer: boolean,
  def: number,
): number => wasm.form_number(text, integer, def);
export const numberOrZero = (text: string): number => wasm.number_or_zero(text);
export const displayMode = (config: HsvJson): number =>
  wasm.display_mode(json(config));
export const vector = (config: HsvJson, key: string): number[] | null => {
  const v = wasm.vector(json(config), key);
  return v === undefined ? null : Array.from(v);
};
export const vectorToggle = (
  config: HsvJson,
  key: string,
  on: boolean,
): HsvJson => JSON.parse(wasm.vector_toggle(json(config), key, on));
export const vectorSet = (
  config: HsvJson,
  key: string,
  axis: number,
  value: number,
): HsvJson => JSON.parse(wasm.vector_set(json(config), key, axis, value));
export const colorRgb = (item: HsvItem, hex: string): HsvItem =>
  JSON.parse(wasm.color_rgb(json(item), hex));
export const colorAlpha = (item: HsvItem, text: string): HsvItem =>
  JSON.parse(wasm.color_alpha(json(item), text));
export const listUp = (config: HsvJson, key: string, i: number): HsvJson =>
  JSON.parse(wasm.list_up(json(config), key, i));
export const listRemove = (config: HsvJson, key: string, i: number): HsvJson =>
  JSON.parse(wasm.list_remove(json(config), key, i));
export const listAdd = (config: HsvJson, key: string): HsvJson =>
  JSON.parse(wasm.list_add(json(config), key));
export const listEnable = (
  config: HsvJson,
  key: string,
  on: boolean,
): HsvJson => JSON.parse(wasm.list_enable(json(config), key, on));
