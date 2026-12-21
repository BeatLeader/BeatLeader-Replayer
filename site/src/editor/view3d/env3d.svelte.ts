import { logicalKey } from "../key-layout.ts";
import type { Tool3D, View3D } from "./view3d.svelte.ts";
import type { EnvObject } from "../../app/page/editor-view.ts";
import { objectName } from "../labels.ts";
import { strokeBoxRows } from "./draw.ts";
import {
  clearPose,
  duplicateOf,
  entryPose,
  geometryEntry,
  geometryOf,
  poseFields,
  SCRIPTED,
  suggestingChroma,
  unitOf,
  writePose,
  writesLocal,
  type Entry,
  type EntryPose,
  type EnvRef,
} from "./env-entries.ts";
import { EnvObjects, type EnvTarget } from "./env-objects.ts";
import {
  add,
  compose,
  decompose,
  euler,
  localPoint,
  localRotation,
  quatMul,
  rotate,
  scale,
  transformPoint,
  type Projector,
  type Quat,
  type Vec3,
} from "./math.ts";
import { type Gizmo, type GizmoDrag, type Handle, type Pose } from "./gizmo.ts";
import { PickCycle } from "./pick-cycle.ts";

const MAX_BOXES = 400;

interface EnvDrag {
  gizmo: GizmoDrag;
  pose: Pose;
  hold: EnvTarget[];
}

export class EnvTool implements Tool3D {
  entries: Entry[] = $state.raw([]);
  v2 = $state(false);
  selected: number | null = $state(null);
  picked: EnvRef | null = $state.raw(null);
  hoverEntry: number | null = $state(null);
  idPreview: { id: string; method: string } | null = $state.raw(null);
  writeLocal = $state(false);
  pose: Pose | null = $state.raw(null);
  objectsVersion = $state(0);
  #loadedFor: { editor: unknown; key: string } | null = null;
  #raw = "";
  #revision = -1;
  #objects: EnvObjects;
  #frameKey = "";
  #hover: EnvRef | null = null;
  #hoverHandle: Handle | null = null;
  #drag: EnvDrag | null = null;
  #clicks = new PickCycle();

  readonly v: View3D;

  constructor(v: View3D) {
    this.v = v;
    this.#objects = new EnvObjects(() => v.api);
  }

  get #s() {
    return this.v.s;
  }

  get readOnly(): boolean {
    return this.entries.length > SCRIPTED;
  }

  k = (name: string): string => (this.v2 ? `_${name}` : name);

  get #unit() {
    return unitOf(this.v2);
  }

  get #entry(): Entry | null {
    return this.selected !== null ? this.entries[this.selected] : null;
  }

  sync() {
    const s = this.#s;
    const current = s.diffs.find((d) => d.current);
    const key =
      s.editor && current
        ? `${current.characteristic}/${current.difficulty}`
        : "";
    const st = this.v.api.state();
    const frameKey = st ? `${st.reloads}:${st.ready}:${st.loading}` : "";
    if (frameKey !== this.#frameKey) {
      this.#frameKey = frameKey;
      this.#objects.clear();
      if (st?.ready && !st.loading) {
        this.objectsVersion++;
        if (!this.#drag) this.#refreshPose();
      }
    }
    const loaded = this.#loadedFor;
    if (!loaded || loaded.editor !== s.editor || loaded.key !== key) {
      this.#loadedFor = { editor: s.editor, key };
      this.load();
    } else if (s.history.revision !== this.#revision) this.#reread();
  }

  load() {
    this.#read();
    this.selected = null;
    this.picked = null;
    this.pose = null;
  }

  #read(): boolean {
    const s = this.#s;
    this.#revision = s.history.revision;
    const raw = s.editor?.envEnhancement() ?? "";
    if (raw === this.#raw) return false;
    this.#raw = raw;
    const r = raw ? JSON.parse(raw) : {};
    this.v2 = !!r.v2;
    this.entries = Array.isArray(r.entries) ? r.entries : [];
    return true;
  }

  #reread() {
    const selected = this.#entry;
    const count = this.entries.length;
    if (!this.#read()) return;
    this.#drag = null;
    this.#release();
    if (selected && this.entries.length !== count) {
      const was = JSON.stringify(selected);
      const at = this.entries.findIndex((e) => JSON.stringify(e) === was);
      this.selected = at < 0 ? null : at;
    } else if (this.selected !== null && this.selected >= this.entries.length)
      this.selected = null;
    this.#refreshPose();
  }

  commit(entries: Entry[], label: string) {
    const s = this.#s;
    if (this.readOnly || !s.editor) return;
    s.edit(
      `Environment: ${label}`,
      (editor) => editor.setEnvEnhancement(JSON.stringify(entries)),
      [],
    );
    if (!this.#read()) return;
    if (this.entries.length) this.#ensureChroma();
    s.status = `Environment: ${label}.`;
  }

  #ensureChroma() {
    const s = this.#s;
    const current = s.diffs.find((d) => d.current);
    if (!s.info || !current) return;
    const next = suggestingChroma(
      s.info,
      current.characteristic,
      current.difficulty,
    );
    if (!next) return;
    s.setInfo(next);
    s.status =
      "Chroma added to this difficulty's suggestions: it runs the environment changes.";
  }

  objects(): EnvObject[] {
    return this.#objects.list();
  }

  // Chroma: geometry and duplicates act on the objects they make
  #makes(e: Entry): boolean {
    return !!this.geometryOf(e) || typeof e[this.k("duplicate")] === "number";
  }

  match(id: string, method: string): number[] | null {
    return this.#objects.match(id, method);
  }

  geometryOf(entry: Entry): Record<string, unknown> | null {
    return geometryOf(entry, this.k);
  }

  targetsOf(i: number): number[] {
    const e = this.entries[i];
    if (!e) return [];
    if (this.#makes(e)) {
      const out: number[] = [];
      for (const [instance, node] of this.#objects.madeBy(i)) {
        const index = this.#objects.indexOf(instance, node);
        if (index !== undefined) out.push(index);
      }
      return out;
    }
    const id = e[this.k("id")],
      method = e[this.k("lookupMethod")];
    if (typeof id !== "string" || typeof method !== "string") return [];
    return this.match(id, method) ?? [];
  }

  found(i: number): number {
    const e = this.entries[i];
    const id = e?.[this.k("id")],
      method = e?.[this.k("lookupMethod")];
    if (typeof id !== "string" || typeof method !== "string") return 0;
    return (this.match(id, method) ?? []).length;
  }

  // Chroma applies the entries in order
  entryOf(ref: EnvRef): number | null {
    let found: number | null = null;
    for (let i = 0; i < this.entries.length; i++)
      if (this.targetsOf(i).includes(ref.index)) found = i;
    return found;
  }

  select(i: number | null) {
    this.#release();
    this.selected = i;
    this.picked = null;
    this.#refreshPose();
  }

  pick(ref: EnvRef) {
    this.#release();
    const i = this.entryOf(ref);
    this.selected = i;
    this.picked = i === null ? ref : null;
    this.#refreshPose();
    this.#s.status =
      i === null
        ? `Picked ${objectName(ref.id)}.`
        : `Picked ${objectName(ref.id)}: change ${i + 1}.`;
  }

  pickById(id: string) {
    const index = this.objects().findIndex((o) => o[0] === id);
    if (index < 0) return false;
    const [, instance, node] = this.objects()[index];
    this.pick({ index, id, instance, node });
    return true;
  }

  parent() {
    const id =
      this.picked?.id ??
      (this.selected !== null
        ? (this.entries[this.selected][this.k("id")] as string)
        : null);
    if (!id) return;
    const at = id.lastIndexOf(".");
    if (at <= 0 || !this.pickById(id.slice(0, at)))
      this.#s.status = `${objectName(id)} has no parent to pick.`;
  }

  isLocal(e: Entry | null): boolean {
    return e ? writesLocal(e, this.k) : this.writeLocal;
  }

  #poseOf(): EntryPose | null {
    const index = this.picked
      ? this.picked.index
      : this.selected !== null
        ? this.targetsOf(this.selected)[0]
        : undefined;
    const t = index !== undefined ? this.#objects.target(index) : null;
    return entryPose(t, this.#entry, this.k, this.#unit);
  }

  #refreshPose() {
    if (this.selected === null && !this.picked) {
      this.pose = null;
      return;
    }
    this.pose = this.#poseOf()?.pose ?? null;
  }

  fields(): [Vec3, Vec3, Vec3] | null {
    const pose = this.pose;
    if (!pose) return null;
    if (!this.isLocal(this.#entry)) return poseFields(pose, null);
    const parent = this.#poseOf()?.parent;
    return parent ? poseFields(pose, parent) : null;
  }

  #entryFor(): { entries: Entry[]; at: number } {
    const entries = this.entries.map((e) => ({ ...e }));
    if (this.selected !== null) return { entries, at: this.selected };
    const ref = this.picked!;
    entries.push({ [this.k("id")]: ref.id, [this.k("lookupMethod")]: "Exact" });
    return { entries, at: entries.length - 1 };
  }

  setPose(pose: Pose, rows: boolean[], label: string) {
    const base = this.#poseOf();
    if (!base || this.readOnly) return;
    const local = this.isLocal(this.#entry);
    const { entries, at } = this.#entryFor();
    writePose(entries[at], this.k, this.#unit, pose, rows, base.parent, local);
    this.commit(entries, label);
    this.selected = at;
    this.picked = null;
    this.pose = pose;
  }

  setField(row: number, value: Vec3) {
    const pose = this.pose;
    const base = this.#poseOf();
    if (!pose || !base) return;
    const next: Pose = {
      position: [...pose.position],
      rotation: [...pose.rotation],
      scale: [...pose.scale],
    };
    const local = this.isLocal(this.#entry);
    if (row === 0)
      next.position = local ? transformPoint(base.parent, value) : value;
    else if (row === 1)
      next.rotation = local
        ? quatMul(decompose(base.parent).q, euler(value))
        : euler(value);
    else next.scale = value;
    this.#release();
    this.setPose(
      next,
      [row === 0, row === 1, row === 2],
      ["Move", "Rotate", "Scale"][row],
    );
  }

  setLocal(local: boolean) {
    const e = this.#entry;
    if (!e) {
      this.writeLocal = local;
      return;
    }
    if (this.isLocal(e) === local || !this.pose) return;
    const base = this.#poseOf();
    if (!base) return;
    const had = [
      e[this.k("position")] !== undefined ||
        e[this.k("localPosition")] !== undefined,
      e[this.k("rotation")] !== undefined ||
        e[this.k("localRotation")] !== undefined,
    ];
    const entries = this.entries.map((x) => ({ ...x }));
    const next = entries[this.selected!];
    clearPose(next, this.k);
    this.writeLocal = local;
    // Chroma reads an entry as local only with a local field
    writePose(
      next,
      this.k,
      this.#unit,
      this.pose,
      [had[0] || local, had[1], false],
      base.parent,
      local,
    );
    this.commit(
      entries,
      local ? "relative to the parent" : "relative to the world",
    );
  }

  setEntry(i: number, change: (e: Entry) => void, label: string) {
    const entries = this.entries.map((e) => ({ ...e }));
    change(entries[i]);
    this.commit(entries, label);
    this.#refreshPose();
  }

  toggleHidden() {
    if (this.readOnly) return;
    const { entries, at } = this.#entryFor();
    const key = this.k("active");
    if (entries[at][key] === false) delete entries[at][key];
    else entries[at][key] = false;
    const hidden = entries[at][key] === false;
    this.commit(entries, hidden ? "hidden" : "shown");
    this.selected = at;
    this.picked = null;
  }

  duplicate() {
    if (this.readOnly || !this.pose) return;
    const base = this.#poseOf();
    if (!base) return;
    const entries = this.entries.map((e) => ({ ...e }));
    const source = this.selected !== null ? entries[this.selected] : null;
    const copy = duplicateOf(source, this.picked, this.k);
    const right = rotate(this.v.camera.rotation(), [1, 0, 0]);
    const pose: Pose = {
      position: add(this.pose.position, scale(right, 1)),
      rotation: this.pose.rotation,
      scale: this.pose.scale,
    };
    entries.push(copy);
    const local = this.isLocal(source);
    clearPose(copy, this.k);
    writePose(
      copy,
      this.k,
      this.#unit,
      pose,
      [true, true, !!source?.[this.k("scale")]],
      base.parent,
      local,
    );
    this.commit(entries, "duplicated");
    this.selected = entries.length - 1;
    this.picked = null;
    this.pose = pose;
  }

  addGeometry(
    shape: string,
    shader: string,
    color: [number, number, number, number],
  ) {
    if (this.readOnly) return;
    const cam = this.v.camera;
    const position = add(cam.position, scale(cam.forward(), 3)).map(
      (c) => Math.round(c * 10) / 10,
    ) as Vec3;
    const entry = geometryEntry(
      this.k,
      this.#unit,
      shape,
      shader,
      color,
      position,
      cam.yaw,
    );
    const entries = [...this.entries, entry];
    this.commit(entries, `${shape} added`);
    this.selected = entries.length - 1;
    this.picked = null;
    this.pose = {
      position,
      rotation: euler([0, cam.yaw, 0]),
      scale: [1, 1, 1],
    };
  }

  remove(i: number) {
    const entries = this.entries.filter((_, j) => j !== i);
    this.#release();
    this.commit(entries, "change removed");
    this.selected = null;
    this.picked = null;
    this.pose = null;
  }

  #ray(x: number, y: number): Float32Array | null {
    const p = this.v.projector;
    if (!p) return null;
    const [o, d] = p.ray(x, y);
    return Float32Array.from([...o, ...d]);
  }

  shownGizmo(): { gizmo: Gizmo; pose: Pose } | null {
    this.#syncGizmo();
    return this.pose && !this.readOnly
      ? { gizmo: this.v.gizmo, pose: this.pose }
      : null;
  }

  #handleAt(x: number, y: number): Handle | null {
    const g = this.shownGizmo();
    return g ? g.gizmo.hit(this.v.projector!, x, y, g.pose) : null;
  }

  hover(x: number, y: number) {
    if (x < 0) {
      this.#hover = null;
      this.#hoverHandle = null;
      this.v.hint = "";
      return;
    }
    this.#hoverHandle = this.#handleAt(x, y);
    if (this.#hoverHandle) {
      this.#hover = null;
      this.v.hint = "Drag the handle (Ctrl snaps: 0.1 m, 15°, 0.1)";
      return;
    }
    const ray = this.#ray(x, y);
    const hit = ray ? (this.v.api.envPick(ray, 1) ?? []) : [];
    this.#hover = hit[0]
      ? {
          index: hit[0][0],
          id: hit[0][1],
          instance: hit[0][2],
          node: hit[0][3],
        }
      : null;
    this.v.hint = this.#hover
      ? `${objectName(this.#hover.id)}: click picks it (click again: what is behind)`
      : "";
  }

  down(e: PointerEvent, x: number, y: number): boolean {
    const handle = this.#handleAt(x, y);
    if (handle && this.pose) {
      const gizmo = this.v.gizmo.begin(
        this.v.projector!,
        x,
        y,
        handle,
        this.pose,
      );
      if (gizmo) {
        this.#drag = { gizmo, pose: this.pose, hold: this.#dragTargets() };
        return true;
      }
    }
    return !e.altKey;
  }

  #dragTargets(): EnvTarget[] {
    const indices = this.picked
      ? [this.picked.index]
      : this.selected !== null
        ? this.targetsOf(this.selected)
        : [];
    const hold: EnvTarget[] = [];
    for (const index of indices.slice(0, 200)) {
      const t = this.#objects.target(index);
      if (t) hold.push(t);
    }
    return hold;
  }

  drag(e: PointerEvent, x: number, y: number) {
    const d = this.#drag;
    if (!d) return;
    const pose = this.v.gizmo.move(
      this.v.projector!,
      x,
      y,
      d.gizmo,
      e.ctrlKey || e.metaKey,
    );
    d.pose = pose;
    this.pose = pose;
    this.#hold(d, pose);
  }

  // Chroma gives every target the entry's same world (or local) values
  #hold(d: EnvDrag, pose: Pose) {
    if (!d.hold.length) return;
    const local = this.isLocal(this.#entry);
    const pivotParent = decompose(d.hold[0].parent);
    const lpPivot = localPoint(pivotParent, pose.position);
    const lqPivot = localRotation(pivotParent, pose.rotation);
    const rows = this.#rows();
    const items: number[] = [];
    for (const t of d.hold) {
      const pd = decompose(t.parent);
      const ld = decompose(t.local);
      let lp = ld.t,
        lq: Quat = ld.q,
        ls = ld.s;
      if (rows[0]) lp = local ? lpPivot : localPoint(pd, pose.position);
      if (rows[1]) lq = local ? lqPivot : localRotation(pd, pose.rotation);
      if (rows[2]) ls = pose.scale;
      items.push(t.instance, t.node, ...compose(lp, lq, ls));
    }
    this.v.api.envHold(Float32Array.from(items));
  }

  #rows(): boolean[] {
    const mode = this.v.gizmo.mode;
    return [mode === "translate", mode === "rotate", mode === "scale"];
  }

  up(_e: PointerEvent, x: number, y: number, moved: boolean) {
    const d = this.#drag;
    this.#drag = null;
    if (d) {
      if (!moved) {
        this.#release();
        this.pose = d.gizmo.start;
        return;
      }
      const label = { translate: "moved", rotate: "rotated", scale: "scaled" }[
        this.v.gizmo.mode
      ];
      this.setPose(d.pose, this.#rows(), label);
      return;
    }
    if (moved) return;
    const ray = this.#ray(x, y);
    const hits = ray ? (this.v.api.envPick(ray, 8) ?? []) : [];
    if (!hits.length) {
      this.select(null);
      this.#clicks.reset();
      return;
    }
    const ids = hits.map((h) => `${h[2]}:${h[3]}`).join(",");
    let n = 0;
    if (this.#clicks.repeats(x, y, ids))
      n =
        (hits.findIndex(
          (h) =>
            this.picked?.index === h[0] ||
            (this.selected !== null &&
              this.targetsOf(this.selected).includes(h[0])),
        ) +
          1) %
        hits.length;
    const h = hits[Math.max(0, n)];
    this.pick({ index: h[0], id: h[1], instance: h[2], node: h[3] });
  }

  #release() {
    this.v.api.envRelease();
  }

  key(e: KeyboardEvent): boolean {
    const key = logicalKey(e);
    const ctrl = e.ctrlKey || e.metaKey;
    if (ctrl && key === "d") {
      this.duplicate();
      return true;
    }
    if (ctrl || e.altKey) return false;
    if (key === "escape") {
      if (this.#drag) this.cancel();
      else this.select(null);
      return true;
    }
    if (key === "w" || key === "e" || key === "r") {
      this.v.gizmoMode =
        key === "w" ? "translate" : key === "e" ? "rotate" : "scale";
      return true;
    }
    if (key === "h") {
      if (this.selected !== null || this.picked) this.toggleHidden();
      return true;
    }
    if ((key === "delete" || key === "backspace") && this.selected !== null) {
      if (!this.readOnly) this.remove(this.selected);
      return true;
    }
    if (key === "delete" || key === "backspace" || key === "m") return true;
    return false;
  }

  cancel() {
    const d = this.#drag;
    this.#drag = null;
    this.#release();
    if (d) this.pose = d.gizmo.start;
  }

  leave() {
    this.cancel();
    this.#hover = null;
  }

  #syncGizmo() {
    this.v.gizmo.mode = this.v.gizmoMode;
    this.v.gizmo.space = this.v.gizmoSpace;
  }

  #shown(): { indices: number[]; key: string; listed: boolean } | null {
    const list = this.hoverEntry;
    const typed = this.idPreview;
    const version = this.objectsVersion;
    if (typed)
      return {
        indices: this.match(typed.id, typed.method) ?? [],
        key: `i${typed.method}:${typed.id}:${version}`,
        listed: true,
      };
    if (list !== null)
      return {
        indices: this.targetsOf(list),
        key: `e${list}:${version}`,
        listed: true,
      };
    if (this.picked)
      return {
        indices: [this.picked.index],
        key: `p${this.picked.index}:${version}`,
        listed: false,
      };
    if (this.selected !== null)
      return {
        indices: this.targetsOf(this.selected),
        key: `e${this.selected}:${version}`,
        listed: false,
      };
    return null;
  }

  draw(ctx: CanvasRenderingContext2D, p: Projector) {
    this.sync();
    this.#syncGizmo();
    const shown = this.#shown();
    if (this.#hover && !this.#drag) {
      const o = this.#hover;
      const boxes =
        this.v.api.envBoxes(Uint32Array.from([o.instance, o.node])) ?? [];
      ctx.strokeStyle = "rgba(255,255,255,0.85)";
      ctx.lineWidth = 1.5;
      strokeBoxRows(ctx, p, boxes.slice(0, MAX_BOXES));
    }
    if (shown) {
      ctx.strokeStyle = shown.listed
        ? "rgba(120,200,255,0.95)"
        : "rgba(255,170,40,0.95)";
      ctx.lineWidth = 2;
      strokeBoxRows(
        ctx,
        p,
        this.#objects.boxes(shown.indices, shown.key).slice(0, MAX_BOXES),
      );
    }
    if (this.pose && !this.readOnly && !shown?.listed)
      this.v.gizmo.draw(
        ctx,
        p,
        this.pose,
        this.#hoverHandle,
        this.#drag?.gizmo ?? null,
      );
  }
}
