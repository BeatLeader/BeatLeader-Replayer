import { logicalKey } from "../key-layout.ts";
import type { Tool3D, View3D } from "./view3d.svelte.ts";
import type { EditorLightElement } from "../../app/page/editor-view.ts";
import type { EnvGroup } from "../state/environments.ts";
import {
  Gizmo,
  SNAP_ANGLE,
  SNAP_MOVE,
  type GizmoDrag,
  type Handle,
  type Pose,
} from "./gizmo.ts";
import { strokeBoxRows } from "./draw.ts";
import { PickCycle } from "./pick-cycle.ts";
import {
  axisAngle,
  compose,
  DEG,
  det3,
  dot,
  length,
  normalize,
  quatConj,
  quatMul,
  rotate,
  scale,
  sub,
  transformVector,
  type Projector,
  type Quat,
  type Vec3,
} from "./math.ts";
import {
  chooseLights,
  chosenLights,
  setPending,
  trackUi,
} from "../lights/track-ui.svelte.ts";
import { keyBeat } from "../lights/track-read.ts";
import {
  lightGroups,
  limitsOf,
  partnerGroup,
  pickedGroup,
  toMetres,
} from "../lights/groups.ts";
import { nudgeBase, nudged, nudgeKeys } from "../lights/key-edits.ts";
import { PROP_LABEL, type Prop } from "../lights/keys.ts";

const AXES: [Vec3, Vec3, Vec3] = [
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
];
const MAX_BOXES = 800;
const XYZ = "XYZ";

type Tag = EditorLightElement["axes"][number];

interface AxisRef {
  node: EditorLightElement;
  tag: Tag;
  world: Vec3;
  stretch: number;
}

interface LightAxes {
  position: Vec3;
  rotation: (AxisRef | null)[];
  translation: (AxisRef | null)[];
}

interface LightDrag {
  gizmo: GizmoDrag;
  group: EnvGroup;
  prop: Prop;
  axis: number;
  translation: boolean;
  anchor: AxisRef;
  element: number;
  base: number;
  delta: number;
  raw: number;
  turns: number;
  targets: Map<number, Set<number>>;
  nodes: EditorLightElement[];
}

const snapTo = (v: number, step: number) => Math.round(v / step) * step;

// a LightRotationGroupEffect per tag, in order
function tagRotation(n: EditorLightElement, values: number[]): Quat {
  let q: Quat = [0, 0, 0, 1];
  n.axes.forEach((a, j) => {
    if (!a[3]) q = quatMul(q, axisAngle(AXES[a[2]], values[j] * DEG));
  });
  return q;
}

function localAt(n: EditorLightElement, values: number[]): number[] {
  const t: Vec3 = [n.now[0], n.now[1], n.now[2]];
  const q: Quat = [n.now[3], n.now[4], n.now[5], n.now[6]];
  const sc: Vec3 = [n.now[7], n.now[8], n.now[9]];
  const before = quatMul(
    q,
    quatConj(
      tagRotation(
        n,
        n.axes.map((a) => a[5]),
      ),
    ),
  );
  n.axes.forEach((a, j) => {
    if (a[3]) t[a[2]] = values[j];
  });
  return compose(t, quatMul(before, tagRotation(n, values)), sc);
}

export class LightsTool implements Tool3D {
  mode: "rotate" | "translate" = $state("rotate");
  readonly gizmo = new Gizmo();
  #hover: { group: number; element: number } | null = null;
  #hoverHandle: Handle | null = null;
  #pointer: [number, number] | null = null;
  #picked = "";
  #drag: LightDrag | null = null;
  #frameKey = "";
  #elements: { key: string; at: number; list: EditorLightElement[] } | null =
    null;
  #boxes: { key: string; at: number; rows: number[][] } | null = null;
  #clicks = new PickCycle();
  #held = false;

  readonly v: View3D;

  constructor(v: View3D) {
    this.v = v;
  }

  get #s() {
    return this.v.s;
  }

  #sync() {
    const st = this.v.api.state();
    const key = st ? `${st.reloads}:${st.ready}:${st.loading}` : "";
    if (key !== this.#frameKey) {
      this.#frameKey = key;
      this.#elements = null;
      this.#boxes = null;
      if (!this.#drag) this.#held = false;
    }
  }

  #now() {
    return `${this.#frameKey}:${this.v.scene?.time ?? 0}`;
  }

  elements(): EditorLightElement[] {
    const key = this.#now();
    const at = performance.now();
    const c = this.#elements;
    if (c && c.key === key && at - c.at < 100) return c.list;
    const list = this.v.api.lightElements() ?? [];
    this.#elements = { key, at, list };
    return list;
  }

  #boxesOf(groups: number[]): number[][] {
    if (!groups.length) return [];
    const key = `${this.#now()}:${groups.join(",")}`;
    const at = performance.now();
    const c = this.#boxes;
    if (c && c.key === key && at - c.at < 100) return c.rows;
    const rows = this.v.api.lightBoxes(Int32Array.from(groups)) ?? [];
    this.#boxes = { key, at, rows };
    return rows;
  }

  axesOf(group: number, element: number): LightAxes | null {
    const nodes = this.elements().filter((n) =>
      n.axes.some((a) => a[0] === group && a[1] === element),
    );
    if (!nodes.length) return null;
    const rotation: (AxisRef | null)[] = [null, null, null];
    const translation: (AxisRef | null)[] = [null, null, null];
    for (const n of nodes) {
      const values = n.axes.map((a) => a[5]);
      const now: Quat = [n.now[3], n.now[4], n.now[5], n.now[6]];
      let acc = quatMul(now, quatConj(tagRotation(n, values)));
      // a mirrored parent turns the other way
      const flip = det3(n.parent) < 0 ? -1 : 1;
      for (const a of n.axes) {
        const mine = a[0] === group && a[1] === element;
        if (a[3]) {
          if (mine && !translation[a[2]]) {
            const w = transformVector(n.parent, AXES[a[2]]);
            translation[a[2]] = {
              node: n,
              tag: a,
              world: normalize(w),
              stretch: length(w) || 1,
            };
          }
          continue;
        }
        if (mine && !rotation[a[2]])
          rotation[a[2]] = {
            node: n,
            tag: a,
            world: scale(
              normalize(transformVector(n.parent, rotate(acc, AXES[a[2]]))),
              flip,
            ),
            stretch: 1,
          };
        acc = quatMul(acc, axisAngle(AXES[a[2]], a[5] * DEG));
      }
    }
    const w = nodes[0].world;
    return { position: [w[12], w[13], w[14]], rotation, translation };
  }

  #target(): {
    group: EnvGroup;
    element: number;
    axes: LightAxes;
    translation: boolean;
    pose: Pose;
  } | null {
    const s = this.#s;
    const group = pickedGroup(s);
    if (!group) return null;
    const chosen = chosenLights(group.count);
    if (!chosen.length) return null;
    const element =
      trackUi.anchor !== null && chosen.includes(trackUi.anchor)
        ? trackUi.anchor
        : chosen[0];
    const axes = this.axesOf(group.id, element);
    if (!axes) return null;
    const hasRot = axes.rotation.some((a) => a);
    const hasTrans = axes.translation.some((a) => a);
    if (!hasRot && !hasTrans) return null;
    const translation = this.mode === "translate" ? hasTrans : !hasRot;
    const list = translation ? axes.translation : axes.rotation;
    const g = this.gizmo;
    g.mode = translation ? "translate" : "rotate";
    g.free = false;
    g.only = list.map((a) => !!a);
    g.frame = [0, 1, 2].map((k) => list[k]?.world ?? AXES[k]) as [
      Vec3,
      Vec3,
      Vec3,
    ];
    return {
      group,
      element,
      axes,
      translation,
      pose: {
        position: axes.position,
        rotation: [0, 0, 0, 1],
        scale: [1, 1, 1],
      },
    };
  }

  #pick(x: number, y: number, max: number): [number, number, number][] {
    const p = this.v.projector;
    if (!p) return [];
    const [o, d] = p.ray(x, y);
    return this.v.api.lightPick(Float32Array.from([...o, ...d]), max) ?? [];
  }

  #first(hits: [number, number, number][]): number {
    const g = pickedGroup(this.#s)?.id;
    return Math.max(
      0,
      hits.findIndex((h) => h[0] === g),
    );
  }

  lightAt(x: number, y: number): { group: number; element: number } | null {
    const hits = this.#pick(x, y, 8);
    const hit = hits[this.#first(hits)];
    return hit ? { group: hit[0], element: hit[1] } : null;
  }

  shownGizmo(): { gizmo: Gizmo; pose: Pose } | null {
    const t = this.#target();
    return t ? { gizmo: this.gizmo, pose: t.pose } : null;
  }

  #name(group: number): string {
    const g = lightGroups(this.#s).find((x) => x.id === group);
    return g ? g.name : `Group ${group}`;
  }

  hover(x: number, y: number) {
    if (x < 0) {
      this.#pointer = null;
      this.#hover = null;
      this.#hoverHandle = null;
      this.v.hint = "";
      return;
    }
    const t = this.#target();
    this.#hoverHandle =
      t && this.v.projector
        ? this.gizmo.hit(this.v.projector, x, y, t.pose)
        : null;
    if (this.#hoverHandle) {
      this.#pointer = null;
      this.#hover = null;
      const k = "axis" in this.#hoverHandle ? this.#hoverHandle.axis : 0;
      this.v.hint = `${t!.translation ? "Move" : "Turn"} on ${XYZ[k]}: drag (Ctrl snaps ${t!.translation ? "0.1 m" : "15°"}); ${trackUi.autoKey ? `the release keys it at beat ${+keyBeat(this.#s).toFixed(3)}` : "auto-key is off: the release types it"}`;
      return;
    }
    this.#pointer = [x, y];
  }

  #hoverPick() {
    const at = this.#pointer;
    if (!at) return;
    const key = `${at[0]},${at[1]},${this.#now()}`;
    if (key === this.#picked) return;
    this.#picked = key;
    this.#hover = this.lightAt(at[0], at[1]);
    this.v.hint = this.#hover
      ? `${this.#name(this.#hover.group)} · light ${this.#hover.element + 1}: click picks it, Shift+click adds (click again: what is behind)`
      : "";
  }

  down(e: PointerEvent, x: number, y: number): boolean {
    const p = this.v.projector!;
    const t = this.#target();
    const handle = t ? this.gizmo.hit(p, x, y, t.pose) : null;
    if (t && handle && (handle.type === "ring" || handle.type === "axis")) {
      const gizmo = this.gizmo.begin(p, x, y, handle, t.pose);
      const k = handle.axis;
      const anchor = (t.translation ? t.axes.translation : t.axes.rotation)[k];
      if (gizmo && anchor) {
        const s = this.#s;
        const prop =
          `${t.translation ? "translation" : "rotation"}${XYZ[k]}` as Prop;
        const targets = new Map<number, Set<number>>();
        targets.set(t.group.id, new Set(chosenLights(t.group.count)));
        const partner = s.mirrorLights
          ? partnerGroup(t.group, lightGroups(s))
          : undefined;
        if (partner)
          targets.set(partner.id, new Set(chosenLights(partner.count)));
        this.#drag = {
          gizmo,
          group: t.group,
          prop,
          axis: k,
          translation: t.translation,
          anchor,
          element: t.element,
          base: nudgeBase(s, t.group, prop, t.element, keyBeat(s)),
          delta: 0,
          raw: 0,
          turns: 0,
          targets,
          nodes: this.elements().filter((n) =>
            n.axes.some((a) => targets.get(a[0])?.has(a[1])),
          ),
        };
        return true;
      }
    }
    return !e.altKey;
  }

  drag(e: PointerEvent, x: number, y: number) {
    const d = this.#drag;
    const p = this.v.projector;
    if (!d || !p) return;
    const pose = this.gizmo.move(p, x, y, d.gizmo, false);
    const tag = d.anchor.tag;
    const sign = tag[4] ? -1 : 1;
    const snap = e.ctrlKey || e.metaKey;
    let delta: number;
    if (!d.translation) {
      const axis = d.gizmo.axes[d.axis];
      const q = pose.rotation;
      const raw = (2 * Math.atan2(dot([q[0], q[1], q[2]], axis), q[3])) / DEG;
      if (raw - d.raw > 180) d.turns -= 360;
      else if (raw - d.raw < -180) d.turns += 360;
      d.raw = raw;
      delta = sign * (raw + d.turns);
      if (snap) delta = snapTo(d.base + delta, SNAP_ANGLE) - d.base;
    } else {
      let metres =
        dot(sub(pose.position, d.gizmo.start.position), d.gizmo.axes[d.axis]) /
        d.anchor.stretch;
      if (snap) metres = snapTo(tag[5] + metres, SNAP_MOVE) - tag[5];
      const span = (tag[7] - tag[6]) / 2 || 1;
      delta = nudged(d.prop, d.base, (sign * metres) / span) - d.base;
    }
    d.delta = delta;
    this.#hold(d);
    const value = nudged(d.prop, d.base, delta);
    const limits = d.translation ? limitsOf(d.group, d.prop) : undefined;
    const shown = d.translation
      ? `${+toMetres(d.group, d.prop, value).toFixed(3)} m`
      : `${+value.toFixed(3)}°`;
    const step = limits
      ? `${+((delta * (limits[1] - limits[0])) / 2).toFixed(3)} m`
      : `${+delta.toFixed(3)}°`;
    const s = this.#s;
    const partner = [...d.targets.keys()].find((g) => g !== d.group.id);
    this.v.hint = `${PROP_LABEL[d.prop]} ${shown} on light ${d.element + 1}${d.targets.get(d.group.id)!.size > 1 ? ` (${delta >= 0 ? "+" : ""}${step} on every picked light)` : ""}${partner !== undefined ? `, and ${this.#name(partner)}` : ""} · ${trackUi.autoKey ? `the release keys it at beat ${+keyBeat(s).toFixed(3)}` : "auto-key is off: the release types it"} · Esc cancels`;
  }

  #hold(d: LightDrag) {
    const items: number[] = [];
    for (const n of d.nodes) {
      let moved = false;
      const values = n.axes.map((a) => {
        if (a[3] !== d.translation || a[2] !== d.axis) return a[5];
        if (!d.targets.get(a[0])?.has(a[1])) return a[5];
        moved = true;
        const m = a[4] ? -1 : 1;
        return d.translation
          ? a[5] + (m * d.delta * (a[7] - a[6])) / 2
          : a[5] + m * d.delta;
      });
      if (moved) items.push(0, n.node, ...localAt(n, values));
    }
    if (!items.length) return;
    this.v.api.envHold(Float32Array.from(items));
    this.#held = true;
    this.#boxes = null;
  }

  #release() {
    if (!this.#held) return;
    this.#held = false;
    this.v.api.envRelease();
  }

  up(e: PointerEvent, x: number, y: number, moved: boolean) {
    const s = this.#s;
    const d = this.#drag;
    this.#drag = null;
    if (d) {
      if (!moved || Math.abs(d.delta) < 1e-6) {
        this.#release();
        return;
      }
      const beat = keyBeat(s);
      if (trackUi.autoKey) nudgeKeys(s, d.group, d.prop, d.delta, beat);
      else {
        this.#release();
        setPending(d.group, beat, d.prop, {
          value: +nudged(d.prop, d.base, d.delta).toFixed(4),
        });
        s.status = `${PROP_LABEL[d.prop]} typed at beat ${+beat.toFixed(4)}: not keyed yet (auto-key is off).`;
      }
      this.v.hint = "";
      return;
    }
    if (moved) return;
    const hits = this.#pick(x, y, 8);
    if (!hits.length) {
      this.#clicks.reset();
      return;
    }
    const ids = hits.map((h) => `${h[0]}:${h[1]}`).join(",");
    const picked = pickedGroup(s);
    let n = this.#first(hits);
    if (this.#clicks.repeats(x, y, ids) && !e.shiftKey)
      n =
        (hits.findIndex((h) => h[0] === picked?.id && h[1] === trackUi.anchor) +
          1) %
        hits.length;
    const [g, element] = hits[n];
    const group = lightGroups(s).find((x) => x.id === g);
    if (!group) return;
    const same = picked?.id === g;
    s.lightLane = { kind: "track", group: g };
    const chosen = same ? chosenLights(group.count) : [];
    if (e.shiftKey && same && chosen.length < group.count) {
      const next = chosen.includes(element)
        ? chosen.filter((x) => x !== element)
        : [...chosen, element];
      chooseLights(group, next.length ? next : [element]);
    } else chooseLights(group, [element]);
    trackUi.anchor = element;
    const now = chosenLights(group.count);
    s.status = `Picked ${group.name}, light ${element + 1}${now.length > 1 ? ` (lights ${now.map((x) => x + 1).join(", ")})` : ""}.`;
  }

  key(e: KeyboardEvent): boolean {
    const key = logicalKey(e);
    if (e.ctrlKey || e.metaKey || e.altKey) return false;
    if (key === "escape" && this.#drag) {
      this.cancel();
      return true;
    }
    if (key === "w" || key === "e") {
      this.mode = key === "w" ? "translate" : "rotate";
      return true;
    }
    return false;
  }

  cancel() {
    this.#drag = null;
    this.#release();
    this.v.hint = "";
  }

  leave() {
    this.cancel();
    this.#hover = null;
    this.#hoverHandle = null;
    this.#pointer = null;
  }

  #drawBoxes(
    ctx: CanvasRenderingContext2D,
    p: Projector,
    rows: number[][],
    keep: (g: number, e: number) => boolean,
  ) {
    strokeBoxRows(
      ctx,
      p,
      rows.filter((b) => keep(b[0], b[1])).slice(0, MAX_BOXES),
    );
  }

  draw(ctx: CanvasRenderingContext2D, p: Projector) {
    this.#sync();
    if (!this.#drag) this.#hoverPick();
    const s = this.#s;
    const group = pickedGroup(s);
    const chosen = new Set(group ? chosenLights(group.count) : []);
    const over = trackUi.hover;
    const hover = this.#drag ? null : this.#hover;
    const groups = new Set<number>();
    if (group) groups.add(group.id);
    if (over !== null) groups.add(over);
    if (hover) groups.add(hover.group);
    const rows = this.#boxesOf([...groups].sort((a, b) => a - b));
    ctx.save();
    if (over !== null && over !== group?.id) {
      ctx.strokeStyle = "rgba(120,200,255,0.9)";
      ctx.lineWidth = 1.5;
      this.#drawBoxes(ctx, p, rows, (g) => g === over);
    }
    if (group) {
      ctx.strokeStyle = "rgba(255,170,40,0.55)";
      ctx.lineWidth = 1;
      this.#drawBoxes(ctx, p, rows, (g, e) => g === group.id && !chosen.has(e));
      ctx.strokeStyle = "rgba(255,214,10,0.95)";
      ctx.lineWidth = 2;
      this.#drawBoxes(ctx, p, rows, (g, e) => g === group.id && chosen.has(e));
    }
    if (hover) {
      ctx.strokeStyle = "rgba(255,255,255,0.9)";
      ctx.lineWidth = 1.5;
      this.#drawBoxes(
        ctx,
        p,
        rows,
        (g, e) => g === hover.group && e === hover.element,
      );
    }
    ctx.restore();
    const t = this.#target();
    if (t)
      this.gizmo.draw(
        ctx,
        p,
        t.pose,
        this.#hoverHandle,
        this.#drag?.gizmo ?? null,
      );
  }
}
