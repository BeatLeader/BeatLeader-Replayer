import type { EnvGroup } from "../state/environments.ts";
import type { EditorState } from "../state/state.svelte.ts";
import { editorClass } from "../wasm.ts";
import { LIGHT_KINDS, type Filter, type Prop } from "./keys.ts";

export function lightGroups(s: EditorState): EnvGroup[] {
  const env = s.environment;
  const groups = env ? env.groups : [];
  const known = new Set(groups.map((g) => g.id));
  const extra = new Set<number>();
  for (const kind of LIGHT_KINDS)
    for (const o of s.lists[kind]) if (!known.has(o.g)) extra.add(o.g);
  return [
    ...groups,
    ...[...extra].map((id): EnvGroup => ({
      id,
      count: 1,
      name: `Group ${id} (not in this environment)`,
      kinds: ["color", "rotation", "translation", "fx"],
      rotation: ["x", "y", "z"],
      translation: [],
      fx: [],
    })),
  ].sort((a, b) => a.id - b.id);
}

export function partnerGroup(
  group: EnvGroup,
  groups: EnvGroup[],
): EnvGroup | undefined {
  const name = group.name;
  const swapped = name
    .replace(/\bL\b/g, "\u0000")
    .replace(/\bR\b/g, "L")
    .replace(/\u0000/g, "R");
  if (swapped === name) return undefined;
  return groups.find((o) => o.id !== group.id && o.name === swapped);
}

export function pickedGroup(s: EditorState): EnvGroup | undefined {
  const lane = s.lightLane;
  if (lane?.kind !== "track") return undefined;
  return lightGroups(s).find((g) => g.id === lane.group);
}

export function limitsOf(
  group: EnvGroup,
  prop: Prop,
): [number, number] | undefined {
  if (!prop.startsWith("translation")) return undefined;
  const axis = prop.slice(-1).toLowerCase();
  return group.translation.find((t) => t.axis === axis)?.limits;
}

// the event's -1 … 1 spans the group's limits
export function toMetres(group: EnvGroup, prop: Prop, v: number): number {
  const l = limitsOf(group, prop);
  return l ? l[0] + ((v + 1) * (l[1] - l[0])) / 2 : v;
}

export function fromMetres(group: EnvGroup, prop: Prop, m: number): number {
  const l = limitsOf(group, prop);
  return l && l[1] !== l[0] ? (2 * (m - l[0])) / (l[1] - l[0]) - 1 : m;
}

export const unitOf = (group: EnvGroup, prop: Prop) =>
  prop.startsWith("rotation") ? "°" : limitsOf(group, prop) ? " m" : "";

const DEFAULT_PALETTE = [
  0.878, 0.22, 0.29, 0.184, 0.486, 0.965, 0.91, 0.91, 0.94,
];

export function palette(s: EditorState): Float32Array {
  const current = s.diffs.find((d) => d.current);
  const doc = s.info?.sets
    .find((x) => x.characteristic === current?.characteristic)
    ?.difficulties.find((d) => d.difficulty === current?.difficulty);
  const scheme =
    doc?.colorScheme !== undefined && doc.colorScheme >= 0
      ? s.info?.colorSchemes[doc.colorScheme]
      : undefined;
  if (!scheme)
    return new Float32Array([...DEFAULT_PALETTE, ...DEFAULT_PALETTE]);
  const rgb = (
    c: { r: number; g: number; b: number } | undefined,
    i: number,
  ) => (c ? [c.r, c.g, c.b] : DEFAULT_PALETTE.slice(i * 3, i * 3 + 3));
  return new Float32Array([
    ...rgb(scheme.environment0, 0),
    ...rgb(scheme.environment1, 1),
    ...rgb(scheme.environmentW, 2),
    ...rgb(scheme.environment0Boost, 0),
    ...rgb(scheme.environment1Boost, 1),
    ...rgb(scheme.environmentWBoost ?? scheme.environmentW, 2),
  ]);
}

export function lightColorOptions(
  s: EditorState,
): { value: number; name: string; css: string }[] {
  const p = palette(s);
  const css = (i: number) =>
    `rgb(${[0, 1, 2].map((c) => Math.round(Math.max(0, Math.min(1, p[i * 3 + c])) * 255)).join(",")})`;
  return ["Red", "Blue", "White"].map((name, i) => ({
    value: i,
    name,
    css: css(i),
  }));
}

export function filterElements(filter: Filter | null, count: number): number[] {
  if (!filter) return Array.from({ length: count }, (_, i) => i);
  try {
    return [...editorClass().filterElements(JSON.stringify(filter), count)];
  } catch {
    return [];
  }
}
