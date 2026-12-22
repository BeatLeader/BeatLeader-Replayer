export const KINDS = [
  "note",
  "bomb",
  "wall",
  "arc",
  "chain",
  "event",
  "boost",
  "bpm",
  "rotation",
  "lightColor",
  "lightRotation",
  "lightTranslation",
  "fx",
] as const;

export type Kind = (typeof KINDS)[number];

export interface Obj {
  id: number;
  b: number;
  x: number;
  y: number;
  c: number;
  d: number;
  a: number;
  w: number;
  h: number;
  mu: number;
  tb: number;
  tx: number;
  ty: number;
  tc: number;
  tmu: number;
  m: number;
  sc: number;
  s: number;
  et: number;
  i: number;
  f: number;
  o: boolean;
  r: number;
  g: number;
  // a rotation event's 0 / 1, a light group event's boxes
  e: unknown;
  fake?: boolean;
  customData?: unknown;
}

export type ObjFields = Partial<Omit<Obj, "id">>;

export type NumberField = {
  [K in keyof Obj]-?: Obj[K] extends number ? K : never;
}[keyof Obj];

export const selKey = (kind: Kind, id: number) => `${kind}:${id}`;

export function emptyLists(): Record<Kind, Obj[]> {
  return Object.fromEntries(KINDS.map((k) => [k, []])) as unknown as Record<
    Kind,
    Obj[]
  >;
}

export interface DiffInfo {
  characteristic: string;
  difficulty: string;
  version: string;
  filename: string;
  current: boolean;
  counts: Record<Kind, number>;
}

export interface Want {
  difficulty: string | null;
  mode: string | null;
  ms: number | null;
}

export function openingDifficulty(
  diffs: DiffInfo[],
  want?: Want,
): DiffInfo | undefined {
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const wanted =
    want?.difficulty || want?.mode
      ? diffs.find(
          (d) =>
            same(d.characteristic, want.mode || "Standard") &&
            (!want.difficulty || same(d.difficulty, want.difficulty)),
        )
      : undefined;
  return (
    wanted ||
    diffs.filter((d) => d.characteristic === "Standard").pop() ||
    diffs[diffs.length - 1]
  );
}

export interface History {
  undo: string | null;
  redo: string | null;
  revision: number;
  state: number;
}

export interface Step {
  label: string;
  kinds: Kind[];
}

export type Mode = "notes" | "lights" | "timing" | "info" | "environment";

export type Tool =
  "select" | "red" | "blue" | "bomb" | "wall" | "delete" | "arc" | "chain";

export type LightLane =
  | { kind: "track"; group: number }
  | { kind: "event"; type: number }
  | { kind: "boost" };

export const WALL_COLUMNS = [-8, 11] as const;

export interface PresetSettings {
  color: number;
  brightness: number;
  length: number;
  // rotation presets: degrees
  amount: number;
  // translation presets: the event's units (1: from the middle to the far limit)
  distance: number;
  axis: number;
  speed: number;
  // a basic rotation lane's value (0–7: -60° … 60°)
  rotation: number;
  colorPreset: string;
  rotationPreset: string;
  translationPreset: string;
  eventEffect: "on" | "flash" | "fade" | "transition" | "off";
}

export const DEFAULT_PRESET: PresetSettings = {
  color: 0,
  brightness: 1,
  length: 1,
  amount: 45,
  distance: 1,
  axis: 1,
  speed: 3,
  rotation: 5,
  colorPreset: "on",
  rotationPreset: "sweep",
  translationPreset: "slide",
  eventEffect: "on",
};

export const SNAPS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];

export interface ClipboardPart {
  kind: Kind;
  items: Obj[];
}

export interface Rgba {
  r: number;
  g: number;
  b: number;
  a: number;
}

export interface ColorSchemeDoc {
  name: string;
  useOverride: boolean;
  overrideNotes?: boolean;
  overrideLights?: boolean;
  saberA: Rgba;
  saberB: Rgba;
  obstacles: Rgba;
  environment0: Rgba;
  environment1: Rgba;
  environment0Boost: Rgba;
  environment1Boost: Rgba;
  environmentW?: Rgba;
  environmentWBoost?: Rgba;
}

export interface DifficultyDoc {
  difficulty: string;
  rank: number;
  filename: string;
  njs: number;
  offset: number;
  colorScheme?: number;
  environment?: number;
  lightshowFilename?: string;
  mappers: string[];
  lighters: string[];
  customData?: unknown;
}

// "legacy": Info.dat 2.1 with v3 difficulties (v2 ones stay v2); "v4": Info.dat 4 with lightshow and audio data
export type SaveFormat = "legacy" | "v4";

export interface Bookmark {
  b: number;
  n: string;
  c?: [number, number, number, number];
}

export const DEFAULT_BOOKMARK_HEX = "#3aa0ff";

export function bookmarkHex(c?: [number, number, number, number]): string {
  if (!c || c.length < 3) return DEFAULT_BOOKMARK_HEX;
  const h = (v: number) =>
    Math.round(Math.max(0, Math.min(1, v)) * 255)
      .toString(16)
      .padStart(2, "0");
  return `#${h(c[0])}${h(c[1])}${h(c[2])}`;
}

export function hexToRgba(hex: string): [number, number, number, number] {
  const m = hex.trim().match(/^#?([0-9a-f]{6})$/i);
  if (!m) return [0.227, 0.627, 1, 1];
  const v = parseInt(m[1], 16);
  return [
    +(((v >> 16) & 255) / 255).toFixed(4),
    +(((v >> 8) & 255) / 255).toFixed(4),
    +((v & 255) / 255).toFixed(4),
    1,
  ];
}

export interface InfoDoc {
  songName: string;
  songSubName: string;
  songAuthorName: string;
  levelAuthorName: string;
  bpm: number;
  shuffle: number;
  shufflePeriod: number;
  previewStartTime: number;
  previewDuration: number;
  songFilename: string;
  coverImageFilename: string;
  environmentName: string;
  allDirectionsEnvironmentName: string;
  environmentNames: string[];
  colorSchemes: ColorSchemeDoc[];
  sets: {
    characteristic: string;
    difficulties: DifficultyDoc[];
    customData?: unknown;
  }[];
  customData?: unknown;
}
