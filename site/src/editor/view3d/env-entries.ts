import type { InfoDoc } from "../state/model.ts";
import type { EnvTarget } from "./env-objects.ts";
import type { Pose } from "./gizmo.ts";
import {
  compose,
  decompose,
  euler,
  localPoint,
  localRotation,
  quatMul,
  scale,
  toEuler,
  transformPoint,
  type Mat4,
  type Vec3,
} from "./math.ts";

export type Entry = Record<string, unknown>;

export interface EnvRef {
  index: number;
  id: string;
  instance: number;
  node: number;
}

export const LOOKUPS = ["Exact", "Contains", "Regex", "StartsWith", "EndsWith"];
export const SHAPES = [
  "Cube",
  "Sphere",
  "Cylinder",
  "Capsule",
  "Plane",
  "Quad",
  "Triangle",
];
export const SHADERS = [
  "Standard",
  "OpaqueLight",
  "TransparentLight",
  "Glowing",
];
export const SCRIPTED = 100;
// v2 positions are in note lanes
const V2_UNIT = 0.6;

// v2 keys start with `_`
export type KeyOf = (name: string) => string;

export const unitOf = (v2: boolean) => (v2 ? V2_UNIT : 1);

export const r3 = (v: number) => Math.round(v * 1000) / 1000 || 0;
export const angle = (a: number) => r3(a > 180 ? a - 360 : a);
const vec = (v: unknown): Vec3 | null =>
  Array.isArray(v) &&
  v.length >= 3 &&
  v.slice(0, 3).every((c) => typeof c === "number")
    ? [v[0], v[1], v[2]]
    : null;

const POSE_KEYS = ["position", "rotation", "localPosition", "localRotation"];

export function clearPose(e: Entry, k: KeyOf) {
  for (const key of POSE_KEYS) delete e[k(key)];
}

export const writesLocal = (e: Entry, k: KeyOf): boolean =>
  e[k("localPosition")] !== undefined || e[k("localRotation")] !== undefined;

export function geometryOf(e: Entry, k: KeyOf): Record<string, unknown> | null {
  const g = e[k("geometry")];
  return g && typeof g === "object" ? (g as Record<string, unknown>) : null;
}

function applyEntry(
  pose: Pose,
  e: Entry,
  k: KeyOf,
  unit: number,
  parent: Mat4,
) {
  const p = vec(e[k("position")]);
  const lp = vec(e[k("localPosition")]);
  const r = vec(e[k("rotation")]);
  const lr = vec(e[k("localRotation")]);
  const sc = vec(e[k("scale")]);
  if (lp) pose.position = transformPoint(parent, scale(lp, unit));
  else if (p) pose.position = scale(p, unit);
  const pq = decompose(parent).q;
  if (lr) pose.rotation = quatMul(pq, euler(lr));
  else if (r) pose.rotation = euler(r);
  if (sc) pose.scale = sc;
}

export interface EntryPose {
  pose: Pose;
  parent: Mat4;
  local: Mat4;
}

export function entryPose(
  target: EnvTarget | null,
  e: Entry | null,
  k: KeyOf,
  unit: number,
): EntryPose | null {
  const identity = compose([0, 0, 0], [0, 0, 0, 1], [1, 1, 1]);
  const world = target?.world ?? identity;
  const parent = target?.parent ?? identity;
  const local = target?.local ?? identity;
  const w = decompose(world);
  const l = decompose(local);
  const pose: Pose = { position: w.t, rotation: w.q, scale: l.s };
  if (e) applyEntry(pose, e, k, unit, parent);
  if (!target && !e) return null;
  return { pose, parent, local };
}

export function poseFields(
  pose: Pose,
  parent: Mat4 | null,
): [Vec3, Vec3, Vec3] {
  if (parent) {
    const pd = decompose(parent);
    return [
      localPoint(pd, pose.position).map(r3) as Vec3,
      toEuler(localRotation(pd, pose.rotation)).map(angle) as Vec3,
      pose.scale.map(r3) as Vec3,
    ];
  }
  return [
    pose.position.map(r3) as Vec3,
    toEuler(pose.rotation).map(angle) as Vec3,
    pose.scale.map(r3) as Vec3,
  ];
}

export function writePose(
  e: Entry,
  k: KeyOf,
  unit: number,
  pose: Pose,
  rows: boolean[],
  parent: Mat4,
  local: boolean,
) {
  const pd = decompose(parent);
  if (rows[0]) {
    if (local)
      e[k("localPosition")] = localPoint(pd, pose.position).map((c) =>
        r3(c / unit),
      );
    else e[k("position")] = pose.position.map((c) => r3(c / unit));
  }
  if (rows[1]) {
    if (local)
      e[k("localRotation")] = toEuler(localRotation(pd, pose.rotation)).map(
        angle,
      );
    else e[k("rotation")] = toEuler(pose.rotation).map(angle);
  }
  if (rows[2]) e[k("scale")] = pose.scale.map(r3);
}

// Chroma runs the list only when the difficulty requires or suggests it
export function suggestingChroma(
  info: InfoDoc,
  characteristic: string,
  difficulty: string,
): InfoDoc | null {
  const set = info.sets.find((x) => x.characteristic === characteristic);
  const diff = set?.difficulties.find((d) => d.difficulty === difficulty);
  if (!diff) return null;
  const custom = (diff.customData ?? {}) as Record<string, unknown>;
  const has = (key: string) =>
    Array.isArray(custom[key]) && (custom[key] as unknown[]).includes("Chroma");
  if (has("_requirements") || has("_suggestions")) return null;
  const next: InfoDoc = JSON.parse(JSON.stringify(info));
  const d = next.sets
    .find((x) => x.characteristic === characteristic)!
    .difficulties.find((x) => x.difficulty === difficulty)!;
  const c = { ...((d.customData ?? {}) as Record<string, unknown>) };
  c._suggestions = [...((c._suggestions as string[]) ?? []), "Chroma"];
  d.customData = c;
  return next;
}

export function duplicateOf(
  source: Entry | null,
  picked: EnvRef | null,
  k: KeyOf,
): Entry {
  if (source && geometryOf(source, k))
    return JSON.parse(JSON.stringify(source));
  const id = picked?.id ?? (source?.[k("id")] as string);
  return {
    [k("id")]: id,
    [k("lookupMethod")]: picked
      ? "Exact"
      : (source?.[k("lookupMethod")] ?? "Exact"),
    [k("duplicate")]: 1,
  };
}

export function geometryEntry(
  k: KeyOf,
  unit: number,
  shape: string,
  shader: string,
  color: [number, number, number, number],
  position: Vec3,
  yaw: number,
): Entry {
  return {
    [k("geometry")]: {
      [k("type")]: shape,
      [k("material")]: { [k("shader")]: shader, [k("color")]: color.map(r3) },
    },
    [k("position")]: position.map((c) => r3(c / unit)),
    [k("rotation")]: [0, angle(((yaw % 360) + 360) % 360), 0],
    [k("scale")]: [1, 1, 1],
  };
}
