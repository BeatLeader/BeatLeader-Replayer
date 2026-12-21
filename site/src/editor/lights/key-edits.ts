import type { EnvGroup } from "../state/environments.ts";
import type { Kind, Obj } from "../state/model.ts";
import type { EditorState } from "../state/state.svelte.ts";
import { docs } from "../wasm.ts";
import { lightGroups, partnerGroup } from "./groups.ts";
import {
  EPS,
  LIGHT_KINDS,
  parseRef,
  PROP_LABEL,
  refKey,
  type ElementValues,
  type Key,
  type KeyContent,
  type KeyRef,
  type KeyWrite,
  type Prop,
  type TrackValues,
} from "./keys.ts";
import {
  contentOf,
  fillFor,
  keyBeat,
  keysAt,
  propsOf,
  propValue,
  trackKeys,
  trackValues,
} from "./track-read.ts";
import {
  chosenLights,
  chosenWrite,
  clearPending,
  pendingFor,
  trackUi,
} from "./track-ui.svelte.ts";

function partnerOf(s: EditorState, group: EnvGroup): EnvGroup | undefined {
  return s.mirrorLights ? partnerGroup(group, lightGroups(s)) : undefined;
}

function writeKeys(
  s: EditorState,
  group: EnvGroup,
  writes: (g: EnvGroup) => KeyWrite[],
  label: string,
) {
  const targets = [group];
  const partner = partnerOf(s, group);
  if (partner) targets.push(partner);
  const planned = targets.map((g) => [g, writes(g)] as const);
  s.edit(
    label,
    (e) => {
      for (const [g, list] of planned)
        for (const w of list) e.setKey(g.id, g.count, JSON.stringify(w));
    },
    LIGHT_KINDS,
  );
  s.status = `${label} at beat ${+(planned[0][1][0]?.beat ?? 0).toFixed(4)} on ${group.name}${partner ? ` and ${partner.name}` : ""}.`;
}

function firstChosen(
  values: TrackValues | null,
  count: number,
): ElementValues | undefined {
  const chosen = chosenLights(count);
  return values?.elements[chosen[0] ?? 0];
}

export function setProp(
  s: EditorState,
  group: EnvGroup,
  prop: Prop,
  patch: KeyContent,
  beat = keyBeat(s),
) {
  writeKeys(
    s,
    group,
    (g) => [
      {
        prop,
        beat,
        ...chosenWrite(g.count, patch),
        fill: fillFor(prop, firstChosen(trackValues(s, g, beat), g.count)),
      },
    ],
    `Key ${PROP_LABEL[prop]}`,
  );
  clearPending();
}

export function insertKeys(
  s: EditorState,
  group: EnvGroup,
  beat = keyBeat(s),
  props?: Prop[],
) {
  const typed = pendingFor(group, beat);
  writeKeys(
    s,
    group,
    (g) => {
      const values = trackValues(s, g, beat);
      if (!values) return [];
      const own = propsOf(s, g);
      const list =
        props ??
        (values.keyed.length || Object.keys(typed).length
          ? own.filter((p) => values.keyed.includes(p) || typed[p])
          : own);
      const chosen = chosenLights(g.count);
      return list.map((prop) => ({
        prop,
        beat,
        elements: trackUi.lights ? null : trackUi.elements,
        patch: {},
        fill: { transition: trackUi.transition, ease: trackUi.ease },
        perElement: chosen.map(
          (e) =>
            [e, { ...contentOf(prop, values.elements[e]), ...typed[prop] }] as [
              number,
              KeyContent,
            ],
        ),
      }));
    },
    props?.length === 1 ? `Key ${PROP_LABEL[props[0]]}` : "Insert keys",
  );
  clearPending();
}

export function removeKeysAt(
  s: EditorState,
  group: EnvGroup,
  prop: Prop | null,
  beat = keyBeat(s),
) {
  const targets = [group];
  const partner = partnerOf(s, group);
  if (partner) targets.push(partner);
  let removed = 0;
  const elements = trackUi.lights
    ? JSON.stringify(trackUi.lights)
    : trackUi.elements
      ? JSON.stringify(trackUi.elements)
      : undefined;
  s.edit(
    prop ? `Delete ${PROP_LABEL[prop]} key` : "Delete keys",
    (e) => {
      for (const g of targets)
        removed += e.removeKeys(
          g.id,
          g.count,
          prop ?? undefined,
          beat,
          elements,
        );
    },
    LIGHT_KINDS,
  );
  s.status = removed
    ? `Deleted ${removed} key event${removed === 1 ? "" : "s"} at beat ${+beat.toFixed(4)}.`
    : `No key at beat ${+beat.toFixed(4)}${trackUi.elements || trackUi.lights ? " on boxes taking only the chosen lights" : ""}.`;
}

export function nudgeBase(
  s: EditorState,
  group: EnvGroup,
  prop: Prop,
  e: number,
  beat: number,
  chosen = chosenLights(group.count),
): number {
  const k = keysAt(trackKeys(s, group), beat, prop).find(
    (x) =>
      x.transition !== "extend" &&
      x.live.includes(e) &&
      x.live.every((l) => chosen.includes(l)),
  );
  if (k) return k.value ?? 0;
  const v = trackValues(s, group, beat)?.elements[e];
  return v ? propValue(v, prop) : 0;
}

export function nudged(prop: Prop, value: number, delta: number): number {
  const x = value + delta;
  if (prop.startsWith("translation")) return Math.max(-1, Math.min(1, x));
  return Math.abs(x) >= 360 ? x % 360 : x;
}

export function nudgeKeys(
  s: EditorState,
  group: EnvGroup,
  prop: Prop,
  delta: number,
  beat = keyBeat(s),
) {
  writeKeys(
    s,
    group,
    (g) => {
      const chosen = chosenLights(g.count);
      const perElement = chosen.map((e): [number, KeyContent] => [
        e,
        {
          value: +nudged(
            prop,
            nudgeBase(s, g, prop, e, beat, chosen),
            delta,
          ).toFixed(4),
        },
      ]);
      return [
        {
          prop,
          beat,
          elements: null,
          patch: {},
          fill: { transition: trackUi.transition, ease: trackUi.ease },
          perElement,
        },
      ];
    },
    `Key ${PROP_LABEL[prop]}`,
  );
  clearPending();
}

export function selectedRefs(): KeyRef[] {
  return [...trackUi.keys].map(parseRef);
}

export function selectKeys(s: EditorState, refs: KeyRef[], add: boolean) {
  const next = add ? new Set(trackUi.keys) : new Set<string>();
  const keys = refs.map(refKey);
  const all = add && keys.every((k) => next.has(k));
  if (s.selection.size) s.selection = new Set();
  for (const k of keys) {
    if (all) next.delete(k);
    else next.add(k);
  }
  trackUi.keys = next;
}

export function selectedKeys(s: EditorState): { group: EnvGroup; key: Key }[] {
  if (!trackUi.keys.size) return [];
  const out: { group: EnvGroup; key: Key }[] = [];
  const groups = new Set<number>();
  for (const k of trackUi.keys) {
    const { kind, id } = parseRef(k);
    const o = s.find(kind, id);
    if (o) groups.add(o.g);
  }
  for (const g of lightGroups(s))
    if (groups.has(g.id))
      for (const key of trackKeys(s, g))
        if (trackUi.keys.has(refKey(key))) out.push({ group: g, key });
  return out;
}

export function selectionToKeys(s: EditorState) {
  const groups = new Set(
    [...s.selection].filter((k) =>
      LIGHT_KINDS.includes(k.slice(0, k.indexOf(":")) as Kind),
    ),
  );
  if (!groups.size) return;
  const keys: string[] = [];
  for (const g of lightGroups(s))
    for (const k of trackKeys(s, g))
      if (groups.has(`${k.kind}:${k.id}`)) keys.push(refKey(k));
  s.selection = new Set([...s.selection].filter((k) => !groups.has(k)));
  trackUi.keys = new Set(keys);
}

export function deleteSelectedKeys(s: EditorState) {
  const refs = selectedRefs();
  if (!refs.length) return;
  const partners = partnerKeys(s, refs);
  let removed = 0;
  s.edit(
    `Delete ${refs.length} key${refs.length === 1 ? "" : "s"}`,
    (e) => (removed = e.deleteKeys(JSON.stringify([...refs, ...partners]))),
    LIGHT_KINDS,
  );
  trackUi.keys = new Set();
  s.status = partners.length
    ? `Deleted ${refs.length} key${refs.length === 1 ? "" : "s"} and ${partners.length} on the other side.`
    : `Deleted ${removed} key${removed === 1 ? "" : "s"}.`;
}

export function partnerKeys(s: EditorState, refs: KeyRef[]): KeyRef[] {
  if (!s.mirrorLights) return [];
  const chosen = new Set(refs.map(refKey));
  const groups = lightGroups(s);
  const out: KeyRef[] = [];
  const byGroup = new Map<number, Key[]>();
  for (const { group, key } of selectedKeys(s))
    byGroup.set(group.id, [...(byGroup.get(group.id) ?? []), key]);
  for (const [id, keys] of byGroup) {
    const partner = partnerGroup(
      groups.find((g) => g.id === id)!,
      groups,
    );
    if (!partner) continue;
    for (const q of trackKeys(s, partner))
      if (
        !chosen.has(refKey(q)) &&
        keys.some(
          (k) =>
            k.prop === q.prop &&
            Math.abs(k.beat - q.beat) < EPS &&
            k.elements.length === q.elements.length &&
            k.elements.every((e, i) => e === q.elements[i]),
        )
      ) {
        chosen.add(refKey(q));
        out.push({ kind: q.kind, id: q.id, box: q.box, event: q.event });
      }
  }
  return out;
}

export function moveSelectedKeys(s: EditorState, delta: number): number {
  const refs = selectedRefs();
  if (!refs.length || !delta) return 0;
  const partners = partnerKeys(s, refs);
  let moved: KeyRef[] = refs;
  s.edit(
    `Move ${refs.length} key${refs.length === 1 ? "" : "s"}`,
    (e) => {
      moved = docs.moveKeys(e, refs, delta);
      if (partners.length) e.moveKeys(JSON.stringify(partners), delta);
    },
    LIGHT_KINDS,
  );
  trackUi.keys = new Set(moved.map(refKey));
  if (partners.length)
    s.status = `Moved ${refs.length} key${refs.length === 1 ? "" : "s"} and ${partners.length} on the other side.`;
  return partners.length;
}

export function withPartners(
  s: EditorState,
  parts: { kind: Kind; items: Obj[] }[],
): { kind: Kind; items: Obj[] }[] {
  if (!s.mirrorLights) return parts;
  const groups = lightGroups(s);
  return parts.map((part) => {
    if (!LIGHT_KINDS.includes(part.kind)) return part;
    const extra: Obj[] = [];
    for (const item of part.items) {
      const own = groups.find((g) => g.id === item.g);
      const partner = own && partnerGroup(own, groups);
      if (
        partner &&
        !part.items.some(
          (o) => o.g === partner.id && Math.abs(o.b - item.b) < EPS,
        )
      )
        extra.push({ ...JSON.parse(JSON.stringify(item)), g: partner.id });
    }
    return { kind: part.kind, items: [...part.items, ...extra] };
  });
}

export function pasteGroups(s: EditorState, group: number): number[] {
  const groups = lightGroups(s);
  const own = groups.find((g) => g.id === group);
  const partner = own && partnerOf(s, own);
  return partner ? [group, partner.id] : [group];
}

export function copySelectedKeys(s: EditorState) {
  const refs = selectedRefs();
  const editor = s.editor;
  if (!refs.length || !editor) return;
  const parts = docs.copyKeys(editor, refs);
  const from = Math.min(...parts.flatMap((p) => p.items.map((o) => o.b)));
  for (const p of parts) for (const o of p.items) o.b -= from;
  s.shared.clipboard = parts;
  s.status = `Copied ${refs.length} key${refs.length === 1 ? "" : "s"}.`;
}
