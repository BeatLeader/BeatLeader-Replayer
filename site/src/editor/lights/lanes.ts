import { useOf, type Use } from "./basic.ts";
import type { EditorState } from "../state/state.svelte.ts";
import type { EnvGroup, EnvInfo } from "../state/environments.ts";
import type { LightLane, Obj } from "../state/model.ts";
import { lightGroups, partnerGroup } from "./groups.ts";
import { LIGHT_KINDS, PROP_LABEL, type Prop } from "./keys.ts";
import { propsOf } from "./track-read.ts";
import { trackUi } from "./track-ui.svelte.ts";

export const TRACK_H = 18;
export const PROP_H = 26;
export const EVENT_H = 18;

export interface Lane {
  key: string;
  label: string;
  kind: "track" | "prop" | "event" | "boost";
  h: number;
  type?: number;
  use?: Use;
  group?: EnvGroup;
  prop?: Prop;
  open?: boolean;
  objects: Obj[];
}

const BASIC_NAMES: Record<number, string> = {
  0: "Back lasers",
  1: "Ring lights",
  2: "Left lasers",
  3: "Right lasers",
  4: "Center lights",
  6: "Extra left lights",
  7: "Extra right lights",
  8: "Ring spin",
  9: "Ring zoom",
  10: "Extra left lights 2",
  11: "Extra right lights 2",
  12: "Left laser speed",
  13: "Right laser speed",
  14: "Early rotation",
  15: "Late rotation",
};
const DEFAULT_USE: Record<number, Use> = {
  8: "ring",
  9: "ring",
  12: "speed",
  13: "speed",
  14: "rotation",
  15: "rotation",
};

const SPECIAL_NAMES: Record<string, string> = {
  video: "Video",
  texSwitch: "Texture switch",
  intSwitch: "Switch",
  psysEmit: "Particles",
  psysEvent: "Particle burst",
  psysGate: "Particles on / off",
  rendererSwitch: "Show / hide",
  moveEvent: "Movement",
};

export function basicName(
  env: EnvInfo | null | undefined,
  type: number,
): string {
  const use = useOf(env, type);
  const special = [
    ...new Set(
      (env?.specialTypes[String(type)] ?? []).map((t) => SPECIAL_NAMES[t] ?? t),
    ),
  ];
  const usual = (DEFAULT_USE[type] ?? "light") === use;
  const own =
    use === "other"
      ? null
      : usual && BASIC_NAMES[type]
        ? BASIC_NAMES[type]
        : use === "light"
          ? `Lights ${type}`
          : use === "speed"
            ? `Laser speed ${type}`
            : use === "ring"
              ? `Rings ${type}`
              : `Rotation ${type}`;
  if (own) return special.length ? `${own} · ${special.join(", ")}` : own;
  if (special.length) return special.join(", ");
  return BASIC_NAMES[type] ?? `Event ${type}`;
}

export function laneKey(lane: LightLane): string {
  return lane.kind === "event"
    ? `event:${lane.type}`
    : lane.kind === "boost"
      ? "boost"
      : `track:${lane.group}`;
}

export function laneOf(lane: Lane): LightLane {
  if (lane.kind === "event") return { kind: "event", type: lane.type! };
  if (lane.kind === "boost") return { kind: "boost" };
  return { kind: "track", group: lane.group!.id };
}

export function lightLanes(
  s: EditorState,
  filter: "used" | "all" = s.laneFilter,
  withProps = true,
): Lane[] {
  const env = s.environment;
  const lanes: Lane[] = [];
  const byGroup = new Map<number, Obj[]>();
  for (const kind of LIGHT_KINDS)
    for (const o of s.lists[kind])
      byGroup.set(o.g, [...(byGroup.get(o.g) || []), o]);
  const open = trackUi.open;
  for (const group of lightGroups(s)) {
    const objects = (byGroup.get(group.id) || []).sort((a, b) => a.b - b.b);
    const isOpen = open.has(group.id);
    lanes.push({
      key: `track:${group.id}`,
      label: group.name,
      kind: "track",
      h: TRACK_H,
      group,
      open: isOpen,
      objects,
    });
    if (isOpen && withProps)
      for (const prop of propsOf(s, group))
        lanes.push({
          key: `prop:${group.id}:${prop}`,
          label: PROP_LABEL[prop],
          kind: "prop",
          h: PROP_H,
          group,
          prop,
          objects,
        });
  }
  const events = new Map<number, Obj[]>();
  for (const o of s.lists.event)
    events.set(o.et, [...(events.get(o.et) || []), o]);
  const types = new Set([
    ...(env ? env.basicEvents : [0, 1, 2, 3, 4, 8, 9, 12, 13]),
    ...events.keys(),
  ]);
  types.delete(5);
  for (const type of [...types].sort((a, b) => a - b)) {
    lanes.push({
      key: `event:${type}`,
      label: basicName(env, type),
      kind: "event",
      use: useOf(env, type),
      h: EVENT_H,
      type,
      objects: events.get(type) || [],
    });
  }
  lanes.push({
    key: "boost",
    label: "Boost colors",
    kind: "boost",
    h: EVENT_H,
    objects: s.lists.boost,
  });
  if (filter === "all") return lanes;
  const selected = s.lightLane ? laneKey(s.lightLane) : "";
  const used = lanes.filter(
    (l) =>
      l.objects.length ||
      l.key === selected ||
      (l.kind === "track" && l.open) ||
      (l.kind === "prop" && `track:${l.group!.id}` === selected),
  );
  return used.length ? used : lanes;
}

const BASIC_PARTNERS: Record<number, number> = {
  2: 3,
  3: 2,
  6: 7,
  7: 6,
  10: 11,
  11: 10,
  12: 13,
  13: 12,
};

export function partnerLane(lane: Lane, all: Lane[]): Lane | undefined {
  if (lane.kind === "event" && lane.type !== undefined) {
    const other = BASIC_PARTNERS[lane.type];
    return other === undefined
      ? undefined
      : all.find((o) => o.kind === "event" && o.type === other);
  }
  if (!lane.group) return undefined;
  const other = partnerGroup(
    lane.group,
    all.filter((o) => o.kind === "track").map((o) => o.group!),
  );
  return other && all.find((o) => o.kind === "track" && o.group === other);
}
