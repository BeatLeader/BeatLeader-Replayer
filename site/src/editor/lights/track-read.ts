import { easingName } from "../labels.ts";
import type { EnvGroup } from "../state/environments.ts";
import type { EditorState } from "../state/state.svelte.ts";
import {
  lightGroups,
  palette,
  pickedGroup,
  toMetres,
  unitOf,
} from "./groups.ts";
import {
  COLOR_NAMES,
  EPS,
  PROP_LABEL,
  PROPS,
  type ElementValues,
  type Key,
  type KeyContent,
  type Prop,
  type TrackValues,
} from "./keys.ts";
import { trackUi } from "./track-ui.svelte.ts";
import { docs } from "../wasm.ts";

export function propsOf(s: EditorState, group: EnvGroup): Prop[] {
  const has = new Set<Prop>();
  if (group.kinds.includes("color")) has.add("color");
  for (const a of group.rotation) has.add(`rotation${a.toUpperCase()}` as Prop);
  for (const t of group.translation)
    has.add(`translation${t.axis.toUpperCase()}` as Prop);
  if (group.kinds.includes("fx") || group.fx.length) has.add("fx");
  for (const k of trackKeys(s, group)) has.add(k.prop);
  return PROPS.filter((p) => has.has(p));
}

const keyCache = new WeakMap<object, Map<string, Key[]>>();

export function trackKeys(s: EditorState, group: EnvGroup): Key[] {
  const editor = s.editor;
  if (!editor) return [];
  const lists = s.lists;
  let byGroup = keyCache.get(lists);
  if (!byGroup) keyCache.set(lists, (byGroup = new Map()));
  const k = `${group.id}:${group.count}`;
  let keys = byGroup.get(k);
  if (!keys) {
    keys = docs
      .trackKeys(editor, group.id, group.count)
      .sort((a, b) => a.beat - b.beat);
    byGroup.set(k, keys);
  }
  return keys;
}

export function trackValues(
  s: EditorState,
  group: EnvGroup,
  beat: number,
): TrackValues | null {
  const editor = s.editor;
  void s.lists;
  if (!editor) return null;
  return docs.trackValues(editor, group.id, group.count, beat, palette(s));
}

export function propValue(v: ElementValues, prop: Prop): number {
  switch (prop) {
    case "rotationX":
      return v.rotation[0];
    case "rotationY":
      return v.rotation[1];
    case "rotationZ":
      return v.rotation[2];
    case "translationX":
      return v.translation[0];
    case "translationY":
      return v.translation[1];
    case "translationZ":
      return v.translation[2];
    case "fx":
      return v.fx;
    default:
      return v.brightness;
  }
}

export function contentOf(prop: Prop, v: ElementValues): KeyContent {
  if (prop === "color")
    return {
      color: v.on ? (v.mix >= 0.5 ? v.toSlot : v.slot) : 0,
      brightness: v.on ? +v.brightness.toFixed(4) : 0,
      strobe: v.strobe,
    };
  return { value: +propValue(v, prop).toFixed(4) };
}

export function fillFor(prop: Prop, v: ElementValues | undefined): KeyContent {
  const t: KeyContent = {
    transition: trackUi.transition,
    ease: trackUi.ease,
  };
  return v ? { ...t, ...contentOf(prop, v) } : t;
}

export const keyBeat = (s: EditorState) => s.snapBeat(s.beat);

export function keysAt(keys: Key[], beat: number, prop?: Prop): Key[] {
  return keys.filter(
    (k) => Math.abs(k.beat - beat) < EPS && (!prop || k.prop === prop),
  );
}

export function transitionName(k: KeyContent, prop: Prop): string {
  if (k.transition === "hold") return prop === "color" ? "instant" : "hold";
  if (k.transition === "extend") return "keep previous";
  return prop === "color" ? "fade" : `ease ${easingName(k.ease ?? 0)}`;
}

export function keyText(k: Key, group: EnvGroup): string {
  const count = group.count;
  let value = "";
  if (k.prop === "color")
    value =
      k.transition === "extend"
        ? ""
        : `${COLOR_NAMES[k.color ?? 0] ?? "?"} ${+(k.brightness ?? 0).toFixed(3)}${k.strobe ? ` · strobe ${k.strobe}` : ""}`;
  else if (k.transition !== "extend")
    value = `${+toMetres(group, k.prop, k.value ?? 0).toFixed(3)}${unitOf(group, k.prop)}`;
  const lights =
    k.elements.length === count
      ? "all lights"
      : `lights ${k.elements.map((e) => e + 1).join(", ")}`;
  return `${PROP_LABEL[k.prop]} · beat ${+k.beat.toFixed(4)} · ${value ? `${value} · ` : ""}${transitionName(k, k.prop)} · ${lights}${k.spread.chase ? " · chase" : ""}${k.spread.fan ? " · fan" : ""}`;
}

export function seekKey(s: EditorState, dir: 1 | -1): boolean {
  const picked = pickedGroup(s);
  const groups = picked ? [picked] : lightGroups(s);
  const now = s.beat;
  let best: number | null = null;
  for (const g of groups)
    for (const k of trackKeys(s, g)) {
      if (dir > 0 ? k.beat <= now + EPS : k.beat >= now - EPS) continue;
      if (best === null || (dir > 0 ? k.beat < best : k.beat > best))
        best = k.beat;
    }
  if (best === null) {
    s.status = `No ${dir > 0 ? "later" : "earlier"} key${picked ? ` on ${picked.name}` : ""}.`;
    return false;
  }
  s.seekBeat(best);
  return true;
}
