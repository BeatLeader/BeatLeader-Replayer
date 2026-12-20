import {
  copySelectedKeys,
  deleteSelectedKeys,
  moveSelectedKeys,
  pasteGroups,
  withPartners,
} from "../lights/key-edits.ts";
import { LIGHT_KINDS } from "../lights/keys.ts";
import { trackUi } from "../lights/track-ui.svelte.ts";
import { selKey, type Kind, type Obj } from "./model.ts";
import type { EditorState } from "./state.svelte.ts";

const MIRRORED_DIRECTION = [0, 1, 3, 2, 5, 4, 7, 6, 8, 9];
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
}

export function moveSelected(s: EditorState, deltaBeats: number) {
  if (trackUi.keys.size) return moveSelectedKeys(s, deltaBeats);
  const items = s.selected();
  if (!items.length || !deltaBeats) return;
  s.edit(
    "Move",
    (e) =>
      items.forEach(({ kind, obj }) => {
        const { id, ...rest } = obj;
        rest.b = Math.max(0, obj.b + deltaBeats);
        if ("tb" in rest) rest.tb = obj.tb + deltaBeats;
        e.set(kind, id, JSON.stringify(rest));
      }),
    kindsOf(items),
  );
}

export function nudgeSelected(s: EditorState, dx: number, dy: number) {
  const items = s.selected();
  if (!items.length || (!dx && !dy)) return;
  const maxWallY = s.format === "v4" ? 4 : 2;
  s.edit(
    "Move",
    (e) =>
      items.forEach(({ kind, obj }) => {
        const { id, ...o } = obj;
        if (kind === "wall") {
          o.x = Math.max(-8, Math.min(11, Math.round(o.x) + dx));
          if (dy !== 0) {
            const h = Math.max(1, Math.min(5, Math.round(o.h ?? 1)));
            o.y = Math.max(
              0,
              Math.min(maxWallY, 5 - h, Math.round(o.y ?? 0) + dy),
            );
          }
        } else if (kind === "note" || kind === "bomb") {
          o.x = Math.max(0, Math.min(3, Math.round(o.x) + dx));
          o.y = Math.max(0, Math.min(2, Math.round(o.y) + dy));
        } else if (kind === "arc" || kind === "chain") {
          o.x = Math.max(0, Math.min(3, Math.round(o.x) + dx));
          o.y = Math.max(0, Math.min(2, Math.round(o.y) + dy));
          if ("tx" in o) o.tx = Math.max(0, Math.min(3, Math.round(o.tx) + dx));
          if ("ty" in o) o.ty = Math.max(0, Math.min(2, Math.round(o.ty) + dy));
        }
        e.set(kind, id, JSON.stringify(o));
      }),
    kindsOf(items),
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
}

export function mirrorSelected(s: EditorState) {
  const items = s.selected();
  if (!items.length) return;
  s.edit(
    "Mirror",
    (e) =>
      items.forEach(({ kind, obj }) => {
        const { id, ...o } = obj;
        if (kind === "note" || kind === "arc" || kind === "chain") {
          o.x = 3 - o.x;
          if (o.c === 0 || o.c === 1) o.c = 1 - o.c;
          o.d = MIRRORED_DIRECTION[o.d] ?? o.d;
          if ("a" in o) o.a = -o.a;
        }
        if (kind === "arc" || kind === "chain") {
          o.tx = 3 - o.tx;
          if ("tc" in o) o.tc = MIRRORED_DIRECTION[o.tc] ?? o.tc;
          if (kind === "arc") o.m = o.m === 1 ? 2 : o.m === 2 ? 1 : o.m;
        }
        if (kind === "bomb") o.x = 3 - o.x;
        if (kind === "wall") o.x = 4 - o.x - o.w;
        e.set(kind, id, JSON.stringify(o));
      }),
    kindsOf(items),
  );
}

export function setDirection(s: EditorState, d: number, angleOffset = 0) {
  s.direction = d;
  s.angleOffset = angleOffset;
  if (s.placedKey && !s.autoDirection) return;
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
}

function existingNotesAt(
  s: EditorState,
  b: number,
  x: number,
  y: number,
): { kind: "note" | "bomb"; id: number }[] {
  const same = (o: Obj) => Math.abs(o.b - b) < 1e-3 && o.x === x && o.y === y;
  const out: { kind: "note" | "bomb"; id: number }[] = [];
  for (const o of s.lists.note) if (same(o)) out.push({ kind: "note", id: o.id });
  for (const o of s.lists.bomb) if (same(o)) out.push({ kind: "bomb", id: o.id });
  return out;
}

export function placeNote(
  s: EditorState,
  b: number,
  x: number,
  y: number,
  c: number,
) {
  if (b <= 1e-4) {
    s.status = "Cannot place notes at beat 0.";
    return;
  }
  const existing = existingNotesAt(s, b, x, y);
  const suggested = s.autoDirection ? suggestedDirection(s, c, b) : null;
  const d = suggested ?? s.direction;
  const a = d === 8 ? s.angleOffset : 0;
  let id: number | null = null;
  const kinds = new Set<Kind>(["note"]);
  existing.forEach((e) => kinds.add(e.kind));
  s.edit(
    existing.length
      ? c === 0
        ? "Replace with red note"
        : "Replace with blue note"
      : c === 0
        ? "Add red note"
        : "Add blue note",
    (e) => {
      existing.forEach((o) => e.remove(o.kind, o.id));
      id = e.add("note", JSON.stringify({ b, x, y, c, d, a }));
    },
    [...kinds],
  );
}

export function placeAt(s: EditorState, b: number, x: number, y: number) {
  if (b <= 1e-4) {
    s.status = "Cannot place objects at beat 0.";
    return;
  }
  const tool = s.tool;
  if (tool === "red" || tool === "blue")
    placeNote(s, b, x, y, tool === "red" ? 0 : 1);
  else if (tool === "bomb") {
    const existing = existingNotesAt(s, b, x, y);
    let id: number | null = null;
    const kinds = new Set<Kind>(["bomb"]);
    existing.forEach((e) => kinds.add(e.kind));
    s.edit(
      existing.length ? "Replace with bomb" : "Add bomb",
      (e) => {
        existing.forEach((o) => e.remove(o.kind, o.id));
        id = e.add("bomb", JSON.stringify({ b, x, y }));
      },
      [...kinds],
    );
  } else if (tool === "wall") {
    const [wy, h] =
      s.wallShape === "full"
        ? [0, 5]
        : s.wallShape === "crouch"
          ? [2, 3]
          : [s.wallY, s.wallH];
    s.add("wall", { b, x, y: wy, d: 1, w: 1, h }, "Add wall");
  } else s.status = "Pick a note, bomb or wall tool to place objects.";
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
