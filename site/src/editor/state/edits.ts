import {
  copySelectedKeys,
  deleteSelectedKeys,
  moveSelectedKeys,
  pasteGroups,
  withPartners,
} from "../lights/key-edits.ts";
import { LIGHT_KINDS } from "../lights/keys.ts";
import { trackUi } from "../lights/track-ui.svelte.ts";
import { earliestShift, moveLabel, shifted } from "../timeline/drag.ts";
import { selKey, type Kind, type Obj, type ObjFields } from "./model.ts";
import { mirrored } from "./mirror.ts";
import { nudged, NUDGED_KINDS, type NudgeRules } from "./nudge.ts";
import type { EditorState } from "./state.svelte.ts";

const OPPOSITE_DIRECTION = [1, 0, 3, 2, 7, 6, 5, 4, 8];

const kindsOf = (items: { kind: Kind }[]) => [
  ...new Set(items.map((i) => i.kind)),
];

// per object: kind, beat, x, y, color or width, arc tail beat
export function selectionMarks(s: EditorState): Float32Array {
  const out: number[] = [];
  for (const { kind, obj: o } of s.selected()) {
    if (kind === "note") out.push(0, o.b, o.x, o.y, o.c, 0);
    else if (kind === "bomb") out.push(1, o.b, o.x, o.y, 0, 0);
    else if (kind === "chain") out.push(2, o.b, o.x, o.y, o.c, 0);
    else if (kind === "wall") out.push(3, o.b, o.x, o.y, o.w, 0);
    else if (kind === "arc") out.push(4, o.b, o.x, o.y, o.c, o.tb);
  }
  return new Float32Array(out);
}

export function removeSelected(s: EditorState) {
  if (trackUi.keys.size) return deleteSelectedKeys(s);
  const items = s.selected();
  if (!items.length) return;
  s.edit(
    `Delete ${items.length}`,
    (e) => items.forEach((i) => e.remove(i.kind, i.obj.id)),
    kindsOf(items),
  );
  s.selection = new Set();
  s.flushPreview();
}

export function moveSelected(s: EditorState, db: number) {
  if (trackUi.keys.size) {
    moveSelectedKeys(s, db);
    return;
  }
  const moving = s
    .selected()
    .map(({ kind, obj }) => ({ kind, obj, head: true, tail: true }));
  const by = Math.max(db, earliestShift(moving));
  if (!moving.length || !by) return;
  const label = moveLabel({ selected: moving.length, db: by });
  s.edit(
    label,
    (e) =>
      moving.forEach((m) => {
        const { id, ...o } = shifted(m, by);
        e.set(m.kind, id, JSON.stringify(o));
      }),
    kindsOf(moving),
  );
  s.status = `${label}.`;
}

export const maxWallY = (s: EditorState) => (s.format === "v4" ? 4 : 2);

const isV2 = (s: EditorState) =>
  s.diffs.find((d) => d.current)?.version === "V2";

export const nudgeRules = (s: EditorState): NudgeRules => ({
  v2: isV2(s),
  maxWallY: maxWallY(s),
});

export function nudgeSelected(s: EditorState, dx: number, dy: number) {
  const rules = nudgeRules(s);
  const moved = s
    .selected()
    .filter(({ kind }) => NUDGED_KINDS.includes(kind))
    .map(({ kind, obj }) => ({
      kind,
      obj,
      to: nudged(kind, obj, dx, dy, rules),
    }))
    .filter(({ obj, to }) => JSON.stringify(obj) !== JSON.stringify(to));
  if (!moved.length) return;
  s.edit(
    "Move",
    (e) =>
      moved.forEach(({ kind, to: { id, ...o } }) =>
        e.set(kind, id, JSON.stringify(o)),
      ),
    kindsOf(moved),
  );
  s.flushPreview();
}

export function copySelected(s: EditorState) {
  if (trackUi.keys.size) return copySelectedKeys(s);
  const items = s.selected();
  if (!items.length) return;
  const from = Math.min(...items.map((i) => i.obj.b));
  const byKind = new Map<Kind, Obj[]>();
  for (const { kind, obj } of items) {
    const copy: Obj = JSON.parse(JSON.stringify(obj));
    copy.b -= from;
    if ("tb" in copy) copy.tb -= from;
    byKind.set(kind, [...(byKind.get(kind) || []), copy]);
  }
  s.shared.clipboard = [...byKind].map(([kind, list]) => ({
    kind,
    items: list,
  }));
  const beats = items.map((i) => i.obj.b).sort((a, b) => a - b);
  const uniqueBeats: string[] = [];
  let prev = -Infinity;
  for (const b of beats) {
    if (b - prev >= 1e-3) {
      uniqueBeats.push(String(+b.toFixed(3)));
      prev = b;
    }
  }
  if (uniqueBeats.length) {
    navigator.clipboard?.writeText(uniqueBeats.join(", ")).catch(() => {});
  }
  s.status = `Copied ${items.length} ${items.length === 1 ? "object" : "objects"}.`;
}

export function paste(s: EditorState, at: number) {
  if (!s.shared.clipboard.length) {
    s.status = "Nothing copied yet.";
    return;
  }
  const added: string[] = [];
  s.edit(
    "Paste",
    (e) => {
      for (const { kind, items } of withPartners(s, s.shared.clipboard))
        for (const item of items) {
          const { id: _, ...rest } = item;
          rest.b = item.b + at;
          if ("tb" in rest) rest.tb = item.tb + at;
          added.push(selKey(kind, e.add(kind, JSON.stringify(rest))));
        }
    },
    s.shared.clipboard.map((c) => c.kind),
  );
  s.selection = new Set(added);
  s.flushPreview();
}

export function pasteIntoLane(s: EditorState, at: number) {
  const lane = s.lightLane;
  if (!lane || lane.kind === "boost") {
    s.status = lane
      ? "Boost events can't be pasted onto a lane."
      : "Pick a lane first: click its name.";
    return;
  }
  const parts = s.shared.clipboard.filter((c) =>
    lane.kind === "track" ? LIGHT_KINDS.includes(c.kind) : c.kind === "event",
  );
  if (!parts.length) {
    s.status = s.shared.clipboard.length
      ? "Nothing copied fits this lane."
      : "Nothing copied yet.";
    return;
  }
  const added: string[] = [];
  s.edit(
    "Paste into lane",
    (e) => {
      for (const part of parts)
        for (const item of part.items) {
          const { id: _, ...rest } = item;
          rest.b = item.b + at;
          if (lane.kind === "event") rest.et = lane.type;
          for (const g of lane.kind === "track"
            ? pasteGroups(s, lane.group)
            : [null]) {
            if (g !== null) rest.g = g;
            added.push(
              selKey(part.kind, e.add(part.kind, JSON.stringify(rest))),
            );
          }
        }
    },
    parts.map((p) => p.kind),
  );
  s.selection = new Set(added);
  s.flushPreview();
}

export function mirrorSelected(s: EditorState) {
  const items = s.selected();
  if (!items.length) return;
  const v2 = isV2(s);
  s.edit(
    "Mirror",
    (e) =>
      items.forEach(({ kind, obj }) => {
        const { id, ...o } = mirrored(kind, obj, v2);
        e.set(kind, id, JSON.stringify(o));
      }),
    kindsOf(items),
  );
  s.flushPreview();
}

export function swapSelectedColors(s: EditorState) {
  const items = s
    .selected()
    .filter(
      ({ kind, obj }) =>
        (kind === "note" || kind === "arc" || kind === "chain") &&
        (obj.c === 0 || obj.c === 1),
    );
  if (!items.length) return;
  s.edit(
    "Swap colors",
    (e) =>
      items.forEach(({ kind, obj }) => {
        const { id, ...o } = obj;
        o.c = 1 - obj.c;
        e.set(kind, id, JSON.stringify(o));
      }),
    kindsOf(items),
  );
  s.flushPreview();
}

export function setDirection(s: EditorState, d: number, angleOffset = 0) {
  s.direction = d;
  s.angleOffset = angleOffset;
  const notes = s
    .selected()
    .filter((x) => x.kind === "note" || x.kind === "chain" || x.kind === "arc");
  if (!notes.length) return;
  s.edit(
    "Direction",
    (e) =>
      notes.forEach(({ kind, obj }) => {
        const { id, ...o } = obj;
        o.d = d;
        if (kind === "note") o.a = angleOffset;
        e.set(kind, id, JSON.stringify(o));
      }),
    kindsOf(notes),
  );
  s.flushPreview();
}

export const afterBeatZero = (b: number) => b > 1e-4;

export function placeable(s: EditorState, b: number): boolean {
  if (afterBeatZero(b)) return true;
  s.status = "Cannot place objects at beat 0.";
  return false;
}

export function placeOnCell(
  s: EditorState,
  kind: "note" | "bomb",
  fields: ObjFields & Pick<Obj, "b" | "x" | "y">,
) {
  const { b, x, y } = fields;
  if (!placeable(s, b)) return;
  const there = (["note", "bomb"] as const).flatMap((k) =>
    s.lists[k]
      .filter((o) => Math.abs(o.b - b) < 1e-3 && o.x === x && o.y === y)
      .map((o) => ({ kind: k, id: o.id })),
  );
  const what =
    kind === "bomb" ? "bomb" : fields.c === 0 ? "red note" : "blue note";
  s.edit(
    there.length ? `Replace with ${what}` : `Add ${what}`,
    (e) => {
      there.forEach((o) => e.remove(o.kind, o.id));
      e.add(kind, JSON.stringify(fields));
    },
    kindsOf([{ kind }, ...there]),
  );
  s.flushPreview();
}

export function suggestedDirection(
  s: EditorState,
  color: number,
  beat: number,
): number | null {
  const prev = s.lists.note
    .filter((n) => n.c === color && n.b < beat - 1 / 32)
    .reduce<Obj | null>((last, n) => (!last || n.b >= last.b ? n : last), null);
  if (!prev) return 1;
  return prev.d === 8 ? null : (OPPOSITE_DIRECTION[prev.d] ?? null);
}
