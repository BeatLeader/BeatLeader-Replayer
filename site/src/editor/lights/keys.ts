import type { Kind } from "../state/model.ts";

export const PROPS = [
  "color",
  "rotationX",
  "rotationY",
  "rotationZ",
  "translationX",
  "translationY",
  "translationZ",
  "fx",
] as const;
export type Prop = (typeof PROPS)[number];
export type Transition = "hold" | "ease" | "extend";

export const PROP_LABEL: Record<Prop, string> = {
  color: "Color",
  rotationX: "Rotation X",
  rotationY: "Rotation Y",
  rotationZ: "Rotation Z",
  translationX: "Translation X",
  translationY: "Translation Y",
  translationZ: "Translation Z",
  fx: "FX",
};

export const PROP_KIND: Record<Prop, Kind> = {
  color: "lightColor",
  rotationX: "lightRotation",
  rotationY: "lightRotation",
  rotationZ: "lightRotation",
  translationX: "lightTranslation",
  translationY: "lightTranslation",
  translationZ: "lightTranslation",
  fx: "fx",
};

export const LIGHT_KINDS: Kind[] = [
  "lightColor",
  "lightRotation",
  "lightTranslation",
  "fx",
];

export const COLOR_NAMES = ["red", "blue", "white"];

export interface Filter {
  f: number;
  p: number;
  t: number;
  r: number;
  c?: number;
  n?: number;
  s?: number;
  l?: number;
  d?: number;
}

export interface KeyContent {
  transition?: Transition;
  ease?: number;
  color?: number;
  brightness?: number;
  strobe?: number;
  strobeBrightness?: number;
  strobeFade?: boolean;
  value?: number;
  loops?: number;
  direction?: number;
}

export interface KeyRef {
  kind: Kind;
  id: number;
  box: number;
  event: number;
}

export interface Key extends KeyRef, KeyContent {
  prop: Prop;
  beat: number;
  elements: number[];
  // the lights it still drives at the key: later events take lights over
  live: number[];
  filter: Filter;
  spread: Spread;
}

export type Order = "forward" | "backward" | "shuffled";

// chase and fan over all the lights, or from one light to the next when per light
export interface Spread {
  order: Order;
  seed: number;
  blocks: number;
  share: number;
  pickRandom: boolean;
  closeGaps: boolean | null;
  chase: number;
  chasePerLight: boolean;
  chaseSteps: number;
  fan: number;
  fanPerLight: boolean;
  fanSteps: number;
  fanFirst: boolean;
  fanEase: number;
  flip: boolean | null;
}

export type SpreadPatch = Partial<
  Omit<Spread, "chaseSteps" | "fanSteps" | "closeGaps" | "flip">
> & {
  lights?: { f: number; p: number; t: number };
  closeGaps?: boolean;
  flip?: boolean;
};

export const spreads = (k: Key) => k.spread.chase !== 0 || k.spread.fan !== 0;

export interface KeyWrite {
  prop: Prop;
  beat: number;
  elements: Filter | null;
  patch: KeyContent;
  fill: KeyContent;
  perElement: [number, KeyContent][];
}

export interface ElementValues {
  color: [number, number, number, number];
  on: boolean;
  slot: number;
  brightness: number;
  toSlot: number;
  mix: number;
  strobe: number;
  rotation: [number, number, number];
  translation: [number, number, number];
  fx: number;
}

export interface TrackValues {
  beat: number;
  keyed: Prop[];
  elements: ElementValues[];
}

export const EPS = 1e-4;
export const ALL: Filter = { f: 1, p: 1, t: 0, r: 0 };

export const refKey = (r: KeyRef) => `${r.kind}:${r.id}:${r.box}:${r.event}`;
export function parseRef(key: string): KeyRef {
  const [kind, id, box, event] = key.split(":");
  return { kind: kind as Kind, id: +id, box: +box, event: +event };
}

export const RANGE_INDEX: Partial<Record<Prop, number>> = {
  rotationX: 0,
  rotationY: 1,
  rotationZ: 2,
  translationX: 3,
  translationY: 4,
  translationZ: 5,
  fx: 6,
};
