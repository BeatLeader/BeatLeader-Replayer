import { lightValue, useOf } from "./basic.ts";
import { lightLanes, partnerLane, type Lane } from "./lanes.ts";
import type { EditorState } from "../state/state.svelte.ts";
import type { EnvGroup } from "../state/environments.ts";
import type { Kind, ObjFields } from "../state/model.ts";
import { selKey } from "../state/model.ts";
import { lightGroups, partnerGroup } from "./groups.ts";
import { docs } from "../wasm.ts";

const AXES = ["x", "y", "z"];

function groupPreset(
  s: EditorState,
  kind: Kind,
  group: number,
  beat: number,
  axisNames?: string[],
): ObjFields | null {
  const p = s.preset;
  let axis = p.axis;
  if (axisNames && axisNames.length && !axisNames.includes(AXES[axis]))
    axis = AXES.indexOf(axisNames[0]);
  const name =
    kind === "lightColor"
      ? p.colorPreset
      : kind === "lightRotation"
        ? p.rotationPreset
        : p.translationPreset;
  if (name === "mine") {
    const boxes = s.shared.presets[kind];
    if (!boxes) return null;
    return { b: beat, g: group, e: JSON.parse(JSON.stringify(boxes)) };
  }
  return docs.preset(kind, {
    name,
    group,
    beat,
    length: p.length,
    color: p.color,
    brightness: p.brightness,
    axis,
    amount: kind === "lightTranslation" ? p.distance : p.amount,
    seed: Math.floor(Math.random() * 65536),
  });
}

export function addPreset(
  s: EditorState,
  kind: "lightColor" | "lightRotation" | "lightTranslation",
  group: EnvGroup,
  beat: number,
): string[] {
  const targets = [group];
  const partner = s.mirrorLights
    ? partnerGroup(group, lightGroups(s))
    : undefined;
  if (partner) targets.push(partner);
  const added: string[] = [];
  const objs = targets
    .map((g) =>
      groupPreset(
        s,
        kind,
        g.id,
        beat,
        kind === "lightRotation"
          ? g.rotation
          : kind === "lightTranslation"
            ? g.translation.map((t) => t.axis)
            : undefined,
      ),
    )
    .filter(Boolean);
  if (!objs.length) return [];
  s.edit(
    "Add preset",
    (e) => {
      for (const o of objs)
        added.push(selKey(kind, e.add(kind, JSON.stringify(o))));
    },
    [kind],
  );
  return added;
}

function lightEvent(
  s: EditorState,
  lane: Lane,
  beat: number,
): { kind: Kind; obj: Record<string, unknown> } | null {
  const p = s.preset;
  if (lane.kind === "event") {
    const type = lane.type!;
    const use = lane.use ?? useOf(s.environment, type);
    const light = use === "light";
    const i = light
      ? lightValue(p.color, p.eventEffect)
      : use === "speed"
        ? Math.round(p.speed)
        : use === "rotation"
          ? p.rotation
          : 0;
    return {
      kind: "event",
      obj: { b: beat, et: type, i, f: light ? p.brightness : 1 },
    };
  }
  if (lane.kind === "boost") {
    const before = s.lists.boost.filter((o) => o.b < beat).pop();
    return { kind: "boost", obj: { b: beat, o: !(before && before.o) } };
  }
  return null;
}

export function addLightMirrored(
  s: EditorState,
  lane: Lane,
  beat: number,
): string[] {
  const other = s.mirrorLights
    ? partnerLane(lane, lightLanes(s, "all"))
    : undefined;
  const adds = [lane, other]
    .map((l) => l && lightEvent(s, l, beat))
    .filter((a) => !!a);
  if (!adds.length) return [];
  const keys: string[] = [];
  s.edit(
    adds[0].kind === "boost" ? "Add boost" : "Add event",
    (e) => {
      for (const a of adds)
        keys.push(selKey(a.kind, e.add(a.kind, JSON.stringify(a.obj))));
    },
    [...new Set(adds.map((a) => a.kind))],
  );
  return keys;
}
