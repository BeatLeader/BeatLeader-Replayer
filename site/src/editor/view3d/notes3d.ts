import { selKey, type Kind, type Obj, type ObjFields } from "../state/model.ts";
import type { Tool3D, View3D } from "./view3d.svelte.ts";
import {
  add,
  dot,
  rayLineParam,
  rayPlane,
  scale,
  sub,
  type Projector,
  type Vec3,
} from "./math.ts";
import {
  ARC_ROW,
  curvePoints,
  directionOf,
  gridFrame,
  gridPoint,
  LAYER,
  LAYER_Y,
  LINE,
  lineX,
  MARK_KINDS,
  NOTE_ROW,
  noteRow,
  objectOf,
  pickRow,
  placedDirection,
  rowOrigin,
  wallSpan,
  type GridFrame,
} from "./note-grid.ts";
import {
  arcCurve,
  BLUE,
  drawLink,
  drawMoveLabel,
  MOVE,
  outlineRow,
  RED,
  type Ghost,
} from "./notes-draw.ts";

type PlaceTool = "red" | "blue" | "bomb" | "wall";

interface Hit {
  index: number;
  kind: Kind;
  obj: Obj | null;
  t: number;
}

interface Moving {
  kind: Kind;
  obj: Obj;
  head: boolean;
  tail: boolean;
}

interface End {
  b: number;
  x: number;
  y: number;
  d: number;
  c: number | null;
  point: Vec3;
  note: Obj | null;
}

type Link =
  | { kind: "chain"; fields: ObjFields }
  | { kind: "arc"; fields: ObjFields & Pick<Obj, "d" | "tc"> };

interface PlaceDrag {
  type: "place";
  x: number;
  y: number;
  from: Vec3;
  dir: number | null;
  to: number;
}

interface MoveDrag {
  type: "move";
  start: Vec3;
  anchor: Vec3;
  param: number;
  dx: number;
  dy: number;
  db: number;
  time: boolean;
  items: Moving[];
  range: MoveRange;
}

type MoveRange = [
  beatsBack: number,
  left: number,
  right: number,
  down: number,
  up: number,
];

interface AltMoveDrag {
  type: "alt-move";
  orig: Obj;
  curB: number;
  curX: number;
  curY: number;
}

type Drag =
  | PlaceDrag
  | MoveDrag
  | AltMoveDrag
  | { type: "link"; head: Obj; fresh: boolean }
  | { type: "empty"; shift: boolean };

function shifted(m: Moving, db: number, dx: number, dy: number): Obj {
  const o = { ...m.obj };
  if (m.head) {
    o.b += db;
    o.x += dx;
    o.y += dy;
  }
  if (m.tail && "tb" in o) {
    o.tb += db;
    o.tx += dx;
    o.ty += dy;
  }
  return o;
}

const COMPASS = [0, 5, 3, 7, 1, 6, 2, 4];
const CARDINAL_DIR: Record<string, number> = { w: 0, s: 1, a: 2, d: 3 };

export class NotesTool implements Tool3D {
  #hoverCell: [number, number] | null = null;
  #hover: Hit | null = null;
  #drag: Drag | null = null;
  #pendingWall: { b: number; x: number; y: number } | null = null;
  #altDirs = new Set<string>();
  #hint = "";
  #ghostSent = "";
  #gridSent = "";

  readonly v: View3D;

  constructor(v: View3D) {
    this.v = v;
  }

  get #s() {
    return this.v.s;
  }

  #frame(): GridFrame | null {
    const g = this.v.scene?.grid;
    return g ? gridFrame(g) : null;
  }

  #placing(): PlaceTool | null {
    if (this.v.shiftHeld) return null;
    const t = this.#s.tool;
    return t === "red" || t === "blue" || t === "bomb" || t === "wall"
      ? t
      : null;
  }

  #deleting(): boolean {
    return !this.v.shiftHeld && this.#s.tool === "delete";
  }

  #selecting(): boolean {
    return this.v.shiftHeld || this.#s.tool === "select";
  }

  #linking(): boolean {
    if (this.v.shiftHeld) return false;
    const t = this.#s.tool;
    return t === "arc" || t === "chain";
  }

  #cellAt(
    x: number,
    y: number,
    through?: Vec3,
    wallGrid = this.#s.tool === "wall",
  ): { cell: [number, number]; local: [number, number]; point: Vec3 } | null {
    const p = this.v.projector;
    const f = this.#frame();
    if (!p || !f) return null;
    const [o, d] = p.ray(x, y);
    const point = through ?? gridPoint(f, 0, 0, f.cutZ);
    const t = rayPlane(o, d, point, f.forward);
    if (t === null) return null;
    const hit = add(o, scale(d, t));
    const lx = dot(hit, f.right),
      ly = dot(hit, f.up) - f.jumpY;
    const cx = Math.round(lx / LINE + 1.5);
    let cy = 0;
    if (wallGrid) {
      cy = Math.max(0, Math.min(4, Math.floor((ly - 0.1) / LINE)));
    } else {
      LAYER_Y.forEach((h, i) => {
        if (Math.abs(ly - h) < Math.abs(ly - LAYER_Y[cy])) cy = i;
      });
    }
    return { cell: [cx, cy], local: [lx, ly], point: hit };
  }

  #inGrid(
    c: [number, number],
    local: [number, number],
    wallGrid = this.#s.tool === "wall",
  ) {
    if (wallGrid) {
      return (
        c[0] >= -8 &&
        c[0] <= 11 &&
        c[1] >= 0 &&
        c[1] <= 4 &&
        local[1] >= 0.1 &&
        local[1] <= 3.1
      );
    }
    if (
      c[0] < 0 ||
      c[0] > 3 ||
      Math.abs(local[0] - lineX(c[0])) > LINE / 2
    ) {
      return false;
    }
    return local[1] >= LAYER_Y[0] - 0.275 && local[1] <= LAYER_Y[2] + 0.25;
  }

  #drawnNote(n: Obj): number[] | null {
    const scene = this.v.scene;
    return scene ? noteRow(scene.objects, n) : null;
  }

  #spot(b: number, x: number, y: number): Vec3 | null {
    const f = this.#frame();
    const g = this.v.scene?.grid;
    if (!f || !g) return null;
    return gridPoint(
      f,
      lineX(x),
      LAYER_Y[Math.max(0, Math.min(2, y))] + f.jumpY,
      f.cutZ + (b - g.beat) * g.perBeat,
    );
  }

  #notePoint(n: Obj): Vec3 | null {
    const o = this.#drawnNote(n);
    return o ? rowOrigin(o) : this.#spot(n.b, n.x, n.y);
  }

  #pick(x: number, y: number, only?: number): Hit | null {
    const p = this.v.projector;
    const scene = this.v.scene;
    if (!p || !scene) return null;
    const best = pickRow(p, scene.objects, x, y, only);
    if (!best) return null;
    return { ...best, ...objectOf(this.#s.lists, scene.objects[best.index]) };
  }

  #noteAt(x: number, y: number): { obj: Obj; index: number | null } | null {
    const hit = this.#pick(x, y, NOTE_ROW);
    if (hit?.obj) {
      return { obj: hit.obj, index: hit.index };
    }
    const s = this.#s;
    const cursor = s.snapBeat(s.beat);
    const c = this.#cellAt(x, y, undefined, false);
    if (c && this.#inGrid(c.cell, c.local, false)) {
      const obj = s.lists.note.find(
        (n) =>
          Math.abs(n.b - cursor) < 1e-2 &&
          n.x === c.cell[0] &&
          n.y === c.cell[1],
      );
      if (obj) return { obj, index: null };
    }
    return null;
  }

  #applyAltMove(d: AltMoveDrag, b: number, x: number, y: number) {
    if (
      Math.abs(b - d.curB) < 1e-4 &&
      x === d.curX &&
      y === d.curY
    ) {
      return;
    }
    d.curB = b;
    d.curX = x;
    d.curY = y;
    const s = this.#s;
    s.edit(
      "Move note",
      (ed) => {
        const { id, ...o } = d.orig;
        o.b = b;
        o.x = x;
        o.y = y;
        ed.set("note", id, JSON.stringify(o));
      },
      ["note"],
    );
    s.flushPreview();
  }

  #altDirection(key: string): number {
    if (this.#altDirs.has("w") && this.#altDirs.has("a")) return 4;
    if (this.#altDirs.has("w") && this.#altDirs.has("d")) return 5;
    if (this.#altDirs.has("s") && this.#altDirs.has("a")) return 6;
    if (this.#altDirs.has("s") && this.#altDirs.has("d")) return 7;
    return CARDINAL_DIR[key] ?? 0;
  }

  #maxWallY(): number {
    return this.#s.format === "v4" ? 4 : 2;
  }

  #wallSpec(
    start: { b: number; x: number; y: number },
    endB: number,
    endX: number,
    endY: number,
  ): { b: number; x: number; y: number; w: number; h: number; d: number } {
    const step = 1 / this.#s.snap;
    const b0 = Math.min(start.b, endB);
    const dur = Math.max(step, Math.abs(endB - start.b));
    const x0 = Math.min(start.x, endX);
    const w = Math.abs(endX - start.x) + 1;
    const y0 = Math.min(this.#maxWallY(), Math.min(start.y, endY));
    const top = Math.min(5, Math.max(start.y, endY) + 1);
    const h = Math.max(1, top - y0);
    return { b: b0, x: x0, y: y0, w, h, d: dur };
  }

  middleClick(x: number, y: number): boolean {
    const hit = this.#pick(x, y, NOTE_ROW);
    if (hit?.obj && (hit.obj.c === 0 || hit.obj.c === 1)) {
      this.#s.update("note", { ...hit.obj, c: 1 - hit.obj.c }, "Swap note color");
      this.#s.flushPreview();
      return true;
    }
    return false;
  }

  wheel(e: WheelEvent, x: number, y: number): boolean {
    const s = this.#s;
    const rawDelta =
      Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
    if (!rawDelta) return false;
    const dir = rawDelta < 0 ? 1 : -1;
    if (e.ctrlKey || e.metaKey || e.altKey) {
      const hit = this.#pick(x, y);
      if (hit?.kind === "wall" && hit.obj) {
        if (e.ctrlKey || e.metaKey) {
          const maxY = this.#maxWallY();
          const curY = Math.max(0, Math.min(maxY, Math.round(hit.obj.y ?? 0)));
          const curH = Math.max(1, Math.min(5 - curY, Math.round(hit.obj.h ?? 1)));
          if (e.shiftKey) {
            // Anchor from the top edge (top = y + h stays fixed)
            const top = Math.min(5, curY + curH);
            const nextY = Math.max(0, Math.min(maxY, top - 1, curY - dir));
            const nextH = top - nextY;
            if (nextY !== curY || nextH !== curH) {
              s.update("wall", { ...hit.obj, y: nextY, h: nextH }, "Wall height");
              s.flushPreview();
            }
          } else {
            const nextH = Math.max(1, Math.min(5 - curY, curH + dir));
            if (nextH !== curH) {
              s.update("wall", { ...hit.obj, h: nextH }, "Wall height");
              s.flushPreview();
            }
          }
          return true;
        }
        if (e.altKey) {
          const step = 1 / s.snap;
          const nextD = Math.max(
            step,
            Math.round(((hit.obj.d ?? step) + dir * step) * s.snap) / s.snap,
          );
          s.update("wall", { ...hit.obj, d: nextD }, "Wall length");
          s.flushPreview();
          return true;
        }
      }
    }
    if (e.altKey && !e.ctrlKey && !e.metaKey) {
      const gn = this.#noteAt(x, y);
      if (gn) {
        const o = gn.obj;
        if (o.d === 8) {
          const a = (o.a || 0) === 0 ? -45 : 0;
          s.update("note", { ...o, a }, "Note angle");
        } else {
          const idx = COMPASS.indexOf(o.d);
          const nextD = COMPASS[((idx < 0 ? 0 : idx) + dir + 8) % 8];
          s.update("note", { ...o, d: nextD, a: 0 }, "Note direction");
        }
        s.flushPreview();
        return true;
      }
    }
    return false;
  }

  #setHint(text: string) {
    if (text !== this.#hint) {
      this.#hint = text;
      this.v.hint = text;
    }
  }

  hover(x: number, y: number) {
    if (x < 0) {
      this.#hover = null;
      this.#hoverCell = null;
      this.#setHint("");
      return;
    }
    this.#hover = this.#pick(x, y);
    const c = this.#cellAt(x, y);
    this.#hoverCell = c && this.#inGrid(c.cell, c.local) ? c.cell : null;
    const s = this.#s;
    const what = s.tool === "arc" ? "arc" : "chain";
    if (this.#deleting()) {
      this.#setHint(
        this.#hover?.obj
          ? `Click to delete ${this.#hover.kind} at beat ${+this.#hover.obj.b.toFixed(3)}`
          : "Click an object to delete it",
      );
      return;
    }
    if (this.#linking() && s.pendingHead)
      this.#setHint(
        `Click the ${what}'s tail: a note, or a grid cell at the cursor (the wheel moves it). Esc cancels.`,
      );
    else if (this.#linking() && this.#hover?.kind === "note")
      this.#setHint(
        `Drag from this note to the ${what}'s tail (a note, or a grid cell); the wheel moves the cursor while dragging. A click makes it the head.`,
      );
    else if (this.#selecting() && this.#hover?.obj)
      this.#setHint(
        `${this.#hover.kind} at beat ${+this.#hover.obj.b.toFixed(3)}: click selects (Shift adds), drag moves across cells, Alt+drag moves in time, Del deletes`,
      );
    else if (this.#hoverCell && this.#placing())
      this.#setHint(
        s.tool === "wall"
          ? this.#pendingWall
            ? "Wall: scroll to the end beat and click the end cell (Esc cancels)"
            : "Click a grid cell to set the wall's start"
          : s.tool === "bomb"
            ? "Click places a bomb"
            : "Click places a note; drag while placing sets the cut direction",
      );
    else if (this.#linking())
      this.#setHint(
        `Drag from a note to make ${s.tool === "arc" ? "an arc" : "a chain"}.`,
      );
    else this.#setHint("");
  }

  down(e: PointerEvent, x: number, y: number): boolean {
    const s = this.#s;
    const plain = !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (s.tool !== "wall") this.#pendingWall = null;
    if (e.altKey && !e.ctrlKey && !e.metaKey) {
      const gn = this.#noteAt(x, y);
      if (gn) {
        const orig = { ...gn.obj };
        const targetB = s.snapBeat(s.beat);
        const c = this.#cellAt(x, y, undefined, false);
        const targetX =
          c && this.#inGrid(c.cell, c.local, false) ? c.cell[0] : orig.x;
        const targetY =
          c && this.#inGrid(c.cell, c.local, false) ? c.cell[1] : orig.y;
        s.liveStart();
        const altDrag: AltMoveDrag = {
          type: "alt-move",
          orig,
          curB: orig.b,
          curX: orig.x,
          curY: orig.y,
        };
        this.#drag = altDrag;
        this.#applyAltMove(altDrag, targetB, targetX, targetY);
        return true;
      }
      return false;
    }
    if (s.tool === "delete" && !e.shiftKey && !e.altKey) {
      const hit = this.#pick(x, y);
      if (hit?.obj) {
        this.#deleteHit(hit);
      }
      return true;
    }
    if (this.#linking() && plain) {
      const note = this.#pick(x, y, NOTE_ROW);
      const head = s.pendingHead ?? (note?.obj ? note.obj : null);
      if (head) {
        this.#drag = { type: "link", head, fresh: !s.pendingHead };
        return true;
      }
    }
    const placing = !e.shiftKey && !e.altKey && this.#placing();
    if (placing) {
      const c = this.#cellAt(x, y);
      if (c && this.#inGrid(c.cell, c.local)) {
        const b = s.snapBeat(s.beat);
        if (b <= 1e-4) {
          s.status = "Cannot place objects at beat 0.";
          return true;
        }
        if (s.tool === "wall") {
          if (!this.#pendingWall) {
            this.#pendingWall = { b, x: c.cell[0], y: c.cell[1] };
            s.status =
              "Wall start set: scroll to the end beat and click the end cell (Esc cancels).";
          } else {
            const w = this.#wallSpec(this.#pendingWall, b, c.cell[0], c.cell[1]);
            s.add("wall", w, "Add wall");
            s.flushPreview();
            this.#pendingWall = null;
            s.status = "Wall placed.";
          }
          return true;
        }
        this.#drag = {
          type: "place",
          x: c.cell[0],
          y: c.cell[1],
          from: c.point,
          dir: null,
          to: c.cell[0],
        };
        return true;
      }
      return false;
    }
    const shiftSelect = e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (!this.#selecting() && !shiftSelect) return false;
    const hit = this.#pick(x, y);
    if (hit?.obj) {
      const key = selKey(hit.kind, hit.obj.id);
      if (e.shiftKey || e.ctrlKey || e.metaKey) {
        const next = new Set(s.selection);
        if (next.has(key)) next.delete(key);
        else next.add(key);
        s.selection = next;
      } else if (!s.selection.has(key)) s.selection = new Set([key]);
      const o = this.v.scene!.objects[hit.index];
      const anchor: Vec3 =
        o[0] === ARC_ROW ? (curvePoints(o)[0] ?? rowOrigin(o)) : rowOrigin(o);
      const start = this.#cellAt(x, y, anchor)?.point ?? anchor;
      const [origin, dir] = this.v.projector!.ray(x, y);
      const f = this.#frame()!;
      const items = this.#moving();
      this.#drag = {
        type: "move",
        start,
        anchor,
        param: rayLineParam(origin, dir, anchor, f.forward),
        dx: 0,
        dy: 0,
        db: 0,
        time: e.altKey,
        items,
        range: this.#range(items),
      };
      return true;
    }
    if (e.altKey) return false;
    this.#drag = { type: "empty", shift: e.shiftKey };
    return true;
  }

  #deleteHit(hit: Hit) {
    if (!hit.obj) return;
    const s = this.#s;
    const { kind, obj } = hit;
    s.edit(`Delete ${kind}`, (ed) => ed.remove(kind, obj.id), [kind]);
    const key = selKey(kind, obj.id);
    if (s.selection.has(key)) {
      const next = new Set(s.selection);
      next.delete(key);
      s.selection = next;
    }
    this.#hover = null;
  }

  #moving(): Moving[] {
    const s = this.#s;
    const items = s
      .selected()
      .filter((i) => MARK_KINDS.includes(i.kind))
      .map((i) => ({ ...i, head: true, tail: true }));
    const spot = (b: number, x: number, y: number) => `${b}|${x}|${y}`;
    const notes = new Set<string>();
    for (const m of items)
      if (m.kind === "note") notes.add(spot(m.obj.b, m.obj.x, m.obj.y));
    if (!notes.size) return items;
    const taken = new Set(items.map((m) => selKey(m.kind, m.obj.id)));
    for (const kind of ["arc", "chain"] as const)
      for (const o of s.lists[kind]) {
        if (taken.has(selKey(kind, o.id))) continue;
        const head = notes.has(spot(o.b, o.x, o.y));
        const tail = kind === "arc" && notes.has(spot(o.tb, o.tx, o.ty));
        if (head || tail)
          items.push({
            kind,
            obj: o,
            head: head || kind === "chain",
            tail: tail || kind === "chain",
          });
      }
    return items;
  }

  #range(items: Moving[]): MoveRange {
    let dbMin = -Infinity;
    let [c0, c1, l0, l1] = [-3, 3, -2, 2];
    const fit = (x: number, y: number, w = 1) => {
      if (Number.isInteger(x) && x >= 0 && x + w <= 4) {
        c0 = Math.max(c0, -x);
        c1 = Math.min(c1, 4 - w - x);
      }
      if (Number.isInteger(y) && y >= 0 && y <= 2) {
        l0 = Math.max(l0, -y);
        l1 = Math.min(l1, 2 - y);
      }
    };
    for (const m of items) {
      const o = m.obj;
      if (m.head) {
        dbMin = Math.max(dbMin, -o.b);
        fit(o.x, o.y, m.kind === "wall" ? Math.max(1, o.w ?? 1) : 1);
      }
      if (m.tail && "tb" in o) fit(o.tx, o.ty);
    }
    return [
      dbMin,
      Math.min(0, c0),
      Math.max(0, c1),
      Math.min(0, l0),
      Math.max(0, l1),
    ];
  }

  drag(_e: PointerEvent, x: number, y: number) {
    const d = this.#drag;
    const f = this.#frame();
    if (!d || !f) return;
    if (d.type === "alt-move") {
      const c = this.#cellAt(x, y, undefined, false);
      if (!c) return;
      const nx = Math.max(0, Math.min(3, c.cell[0]));
      const ny = Math.max(0, Math.min(2, c.cell[1]));
      const nb = this.#s.snapBeat(this.#s.beat);
      this.#applyAltMove(d, nb, nx, ny);
      return;
    }
    if (d.type === "place") {
      const c = this.#cellAt(x, y);
      if (!c) return;
      if (this.#s.tool === "wall") {
        d.to = Math.max(0, Math.min(3, c.cell[0]));
        return;
      }
      const delta = sub(c.point, d.from);
      const dx = dot(delta, f.right),
        dy = dot(delta, f.up);
      d.dir = Math.hypot(dx, dy) > 0.12 ? directionOf(dx, dy) : null;
    } else if (d.type === "move") {
      if (d.time) {
        const [o, dir] = this.v.projector!.ray(x, y);
        const moved = rayLineParam(o, dir, d.anchor, f.forward) - d.param;
        const perBeat = this.v.scene!.grid.perBeat;
        const snap = this.#s.snap;
        const db =
          perBeat > 0 ? Math.round((moved / perBeat) * snap) / snap : 0;
        d.db = Math.max(d.range[0], db);
      } else {
        const c = this.#cellAt(x, y, d.anchor);
        if (!c) return;
        const delta = sub(c.point, d.start);
        const [, c0, c1, l0, l1] = d.range;
        d.dx = Math.max(
          c0,
          Math.min(c1, Math.round(dot(delta, f.right) / LINE)),
        );
        d.dy = Math.max(l0, Math.min(l1, Math.round(dot(delta, f.up) / LAYER)));
      }
    }
  }

  #endAt(x: number, y: number, head: Obj): End | null {
    const s = this.#s;
    const f = this.#frame();
    if (!f) return null;
    const hit = this.#pick(x, y, NOTE_ROW);
    if (hit?.obj) {
      if (hit.obj.id === head.id) return null;
      return {
        b: hit.obj.b,
        x: hit.obj.x,
        y: hit.obj.y,
        d: hit.obj.d,
        c: hit.obj.c,
        point: rowOrigin(this.v.scene!.objects[hit.index]),
        note: hit.obj,
      };
    }
    const c = this.#cellAt(x, y);
    if (!c || !this.#inGrid(c.cell, c.local)) return null;
    return {
      b: s.snapBeat(s.beat),
      x: c.cell[0],
      y: c.cell[1],
      d: s.direction,
      c: null,
      point: gridPoint(
        f,
        lineX(c.cell[0]),
        LAYER_Y[c.cell[1]] + f.jumpY,
        f.cutZ,
      ),
      note: null,
    };
  }

  #linked(head: Obj, end: End): Link | string {
    const s = this.#s;
    const h = { c: head.c, b: head.b, x: head.x, y: head.y, d: head.d };
    if (s.tool === "chain") {
      if (end.b <= head.b)
        return "A chain ends after its head note: the wheel moves the cursor to a later beat.";
      return {
        kind: "chain",
        fields: { ...h, tb: end.b, tx: end.x, ty: end.y, sc: 5, s: 1 },
      };
    }
    if (Math.abs(end.b - head.b) < 1e-6)
      return "An arc's tail is at another beat than its head: the wheel moves the cursor.";
    const e = { c: end.c ?? head.c, b: end.b, x: end.x, y: end.y, d: end.d };
    const [first, last] = end.b < head.b ? [e, h] : [h, e];
    return {
      kind: "arc",
      fields: {
        ...first,
        mu: 1,
        tb: last.b,
        tx: last.x,
        ty: last.y,
        tc: last.d,
        tmu: 1,
        m: 0,
      },
    };
  }

  #link(head: Obj, end: End) {
    const s = this.#s;
    const made = this.#linked(head, end);
    if (typeof made === "string") {
      s.status = made;
      return;
    }
    const { kind, fields } = made;
    s.add(kind, fields, kind === "arc" ? "Add arc" : "Add chain");
    s.pendingHead = null;
    s.status = kind === "arc" ? "Arc added." : "Chain added.";
  }

  #place(d: PlaceDrag) {
    const s = this.#s;
    const b = s.snapBeat(s.beat);
    if (b <= 1e-4) {
      s.status = "Cannot place objects at beat 0.";
      return;
    }
    const tool = s.tool;
    if (tool === "wall") {
      const x0 = Math.min(d.x, d.to),
        w = Math.abs(d.to - d.x) + 1;
      const [wy, h] = wallSpan(s);
      s.add("wall", { b, x: x0, y: wy, d: 1, w, h }, "Add wall");
    } else if (tool === "bomb") {
      const existing = [
        ...s.lists.note
          .filter((o) => Math.abs(o.b - b) < 1e-3 && o.x === d.x && o.y === d.y)
          .map((o) => ({ kind: "note" as const, id: o.id })),
        ...s.lists.bomb
          .filter((o) => Math.abs(o.b - b) < 1e-3 && o.x === d.x && o.y === d.y)
          .map((o) => ({ kind: "bomb" as const, id: o.id })),
      ];
      const kinds = new Set<Kind>(["bomb"]);
      existing.forEach((o) => kinds.add(o.kind));
      s.edit(
        existing.length ? "Replace with bomb" : "Add bomb",
        (ed) => {
          existing.forEach((o) => ed.remove(o.kind, o.id));
          ed.add("bomb", JSON.stringify({ b, x: d.x, y: d.y }));
        },
        [...kinds],
      );
      s.flushPreview();
    } else {
      const existing = [
        ...s.lists.note
          .filter((o) => Math.abs(o.b - b) < 1e-3 && o.x === d.x && o.y === d.y)
          .map((o) => ({ kind: "note" as const, id: o.id })),
        ...s.lists.bomb
          .filter((o) => Math.abs(o.b - b) < 1e-3 && o.x === d.x && o.y === d.y)
          .map((o) => ({ kind: "bomb" as const, id: o.id })),
      ];
      const c = tool === "red" ? 0 : 1;
      const dir = placedDirection(s, c, b, d.dir);
      const a = dir === 8 && d.dir === null ? s.angleOffset : 0;
      const kinds = new Set<Kind>(["note"]);
      existing.forEach((o) => kinds.add(o.kind));
      s.edit(
        existing.length
          ? c === 0
            ? "Replace with red note"
            : "Replace with blue note"
          : c === 0
            ? "Add red note"
            : "Add blue note",
        (ed) => {
          existing.forEach((o) => ed.remove(o.kind, o.id));
          ed.add(
            "note",
            JSON.stringify({ b, x: d.x, y: d.y, c, d: dir, a }),
          );
        },
        [...kinds],
      );
      s.flushPreview();
    }
  }

  up(_e: PointerEvent, x: number, y: number, moved: boolean) {
    const d = this.#drag;
    this.#drag = null;
    const s = this.#s;
    if (!d) return;
    if (d.type === "alt-move") {
      s.liveEnd(false);
      return;
    }
    if (d.type === "empty") {
      if (!moved && !d.shift) s.selection = new Set();
      return;
    }
    if (d.type === "link") {
      const end = this.#endAt(x, y, d.head);
      if (end) {
        this.#link(d.head, end);
        return;
      }
      const onHead = this.#pick(x, y, NOTE_ROW)?.obj?.id === d.head.id;
      const what = s.tool === "arc" ? "Arc" : "Chain";
      if (d.fresh && onHead) {
        s.pendingHead = d.head;
        s.status = `${what}: now click the tail (a note, or a grid cell at the cursor).`;
      } else if (!d.fresh && onHead) {
        s.pendingHead = null;
        s.status = `${what}: head cleared.`;
      }
      return;
    }
    if (d.type === "place") {
      this.#place(d);
      return;
    }
    const [db, dx, dy] = d.time ? [d.db, 0, 0] : [0, d.dx, d.dy];
    if (!db && !dx && !dy) return;
    const items = d.items;
    s.edit(
      d.time ? "Move in time" : "Move",
      (ed) =>
        items.forEach((m) => {
          const { id, ...o } = shifted(m, db, dx, dy);
          ed.set(m.kind, id, JSON.stringify(o));
        }),
      [...new Set(items.map((m) => m.kind))],
    );
  }

  rightClick(_x: number, _y: number) {
    // Delete only via the Delete tool or Del key on selected objects.
  }

  key(e: KeyboardEvent): boolean {
    if (e.key === "Escape") {
      if (this.#drag) {
        const wasAlt = this.#drag.type === "alt-move";
        this.#drag = null;
        if (wasAlt) {
          this.#s.liveEnd(true);
          this.#s.flushPreview();
        }
        return true;
      }
      if (this.#pendingWall) {
        this.#pendingWall = null;
        this.#s.status = "Wall cancelled.";
        return true;
      }
    }
    if (e.altKey && !e.ctrlKey && !e.metaKey) {
      const key = e.key.toLowerCase();
      if (key === "f" || key in CARDINAL_DIR) {
        const ptr = this.v.pointer;
        const gn = ptr ? this.#noteAt(ptr[0], ptr[1]) : null;
        if (gn) {
          if (key === "f") {
            if (!e.repeat) {
              const o = gn.obj;
              const nextA = o.d === 8 && (o.a || 0) === 0 ? -45 : 0;
              this.#s.update("note", { ...o, d: 8, a: nextA }, "Note direction");
              this.#s.flushPreview();
            }
          } else {
            this.#altDirs.add(key);
            if (!e.repeat) {
              const d = this.#altDirection(key);
              this.#s.update("note", { ...gn.obj, d, a: 0 }, "Note direction");
              this.#s.flushPreview();
            }
          }
          return true;
        }
      }
    }
    return false;
  }

  keyUp(e: KeyboardEvent) {
    this.#altDirs.delete(e.key.toLowerCase());
    if (e.key === "Alt") this.#altDirs.clear();
  }

  cancel() {
    if (this.#drag?.type === "alt-move") {
      this.#s.liveEnd(true);
      this.#s.flushPreview();
    }
    this.#drag = null;
    this.#pendingWall = null;
    this.#altDirs.clear();
  }

  leave() {
    if (this.#drag?.type === "alt-move") {
      this.#s.liveEnd(true);
      this.#s.flushPreview();
    }
    this.#drag = null;
    this.#pendingWall = null;
    this.#altDirs.clear();
    this.#hover = null;
    this.#hoverCell = null;
    this.#syncGhost(null);
    this.#syncGrid(0);
  }

  #syncGrid(mode: number, minCol = 0, maxCol = 3) {
    const key = `${mode},${minCol},${maxCol}`;
    if (this.#gridSent === key) return;
    this.#gridSent = key;
    this.v.api.grid(mode, minCol, maxCol);
  }

  #syncGhost(spec: number[] | null) {
    const key = spec ? spec.join(",") : "";
    if (this.#ghostSent === key) return;
    this.#ghostSent = key;
    this.v.api.ghost(spec ? Float32Array.from(spec) : null);
  }

  focus(): Vec3 | null {
    const scene = this.v.scene;
    if (!scene) return null;
    const s = this.#s;
    const pts: Vec3[] = [];
    for (const o of scene.objects) {
      const f = objectOf(s.lists, o);
      if (f.obj && s.selection.has(selKey(f.kind, f.obj.id)))
        pts.push(rowOrigin(o));
    }
    if (!pts.length) return null;
    return scale(
      pts.reduce((a, b) => add(a, b)),
      1 / pts.length,
    );
  }

  draw(ctx: CanvasRenderingContext2D, p: Projector) {
    const scene = this.v.scene;
    const f = this.#frame();
    if (!scene || !f) {
      this.#syncGrid(0);
      return;
    }
    const s = this.#s;
    const d = this.#drag;
    const place = d?.type === "place" ? d : null;
    const tool = this.#placing();
    if (tool === "wall") {
      let minCol = 0;
      let maxCol = 3;
      if (this.#hoverCell) {
        if (this.#hoverCell[0] < 0) minCol = Math.min(minCol, this.#hoverCell[0] - 1);
        if (this.#hoverCell[0] > 3) maxCol = Math.max(maxCol, this.#hoverCell[0] + 1);
      }
      if (this.#pendingWall) {
        minCol = Math.min(minCol, this.#pendingWall.x);
        maxCol = Math.max(maxCol, this.#pendingWall.x);
      }
      this.#syncGrid(2, minCol, maxCol);
    } else {
      this.#syncGrid(1, 0, 3);
    }
    if (tool !== "wall") this.#pendingWall = null;
    const cell: [number, number] | null =
      d?.type === "alt-move"
        ? null
        : place
          ? [place.x, place.y]
          : tool
            ? this.#hoverCell
            : null;
    if (d?.type === "alt-move" || s.snapBeat(s.beat) <= 1e-4) {
      this.#syncGhost(null);
    } else if (tool === "wall") {
      const b = s.snapBeat(s.beat);
      if (this.#pendingWall) {
        const endX = cell ? cell[0] : this.#pendingWall.x;
        const endY = cell ? cell[1] : this.#pendingWall.y;
        const w = this.#wallSpec(this.#pendingWall, b, endX, endY);
        this.#syncGhost([3, w.b, w.x, w.y, w.w, w.h, w.d]);
      } else if (cell) {
        const y0 = Math.min(this.#maxWallY(), cell[1]);
        const h = Math.max(1, cell[1] - y0 + 1);
        this.#syncGhost([3, b, cell[0], y0, 1, h, 1 / s.snap]);
      } else {
        this.#syncGhost(null);
      }
    } else if (cell && tool) {
      const g = this.#ghost(tool, cell, place);
      if (g.tool === "bomb") {
        this.#syncGhost([2, cell[0], cell[1], 8, 0]);
      } else if (g.tool === "red" || g.tool === "blue") {
        this.#syncGhost([
          g.tool === "red" ? 0 : 1,
          cell[0],
          cell[1],
          g.direction,
          g.angleOffset ?? 0,
        ]);
      }
    } else {
      this.#syncGhost(null);
    }
    const head =
      d?.type === "link" ? d.head : this.#linking() ? s.pendingHead : null;
    if (head) this.#linkPreview(ctx, p, f, head);
    if (
      this.#hover &&
      !d &&
      (this.#selecting() ||
        this.#deleting() ||
        (this.#linking() && this.#hover.kind === "note"))
    ) {
      ctx.strokeStyle = this.#deleting() ? RED : "rgba(255,255,255,0.95)";
      ctx.lineWidth = this.#deleting() ? 3 : 2;
      outlineRow(ctx, p, scene.objects[this.#hover.index], [0, 0, 0]);
    }
    if (d?.type === "move" && (d.dx || d.dy || d.db))
      this.#moveTargets(ctx, p, f, d);
  }

  #ghost(
    tool: PlaceTool,
    cell: [number, number],
    place: PlaceDrag | null,
  ): Ghost {
    const s = this.#s;
    if (tool === "wall")
      return {
        tool,
        from: place ? Math.min(place.x, place.to) : cell[0],
        to: place ? Math.max(place.x, place.to) : cell[0],
        span: wallSpan(s),
        length: this.v.scene!.grid.perBeat,
      };
    if (tool === "bomb") return { tool, cell };
    const c = tool === "red" ? 0 : 1;
    const direction = placedDirection(s, c, s.snapBeat(s.beat), place?.dir);
    return {
      tool,
      cell,
      direction,
      angleOffset: direction === 8 && place?.dir == null ? s.angleOffset : 0,
    };
  }

  #linkPreview(
    ctx: CanvasRenderingContext2D,
    p: Projector,
    f: GridFrame,
    head: Obj,
  ) {
    const drawn = this.#drawnNote(head);
    const from = this.#notePoint(head);
    if (!from) return;
    const color = head.c === 0 ? RED : head.c === 1 ? BLUE : "#ffffff";
    ctx.strokeStyle = color;
    ctx.lineWidth = 2.5;
    if (drawn) outlineRow(ctx, p, drawn, [0, 0, 0]);
    const ptr = this.v.pointer;
    const end = ptr ? this.#endAt(ptr[0], ptr[1], head) : null;
    if (!end) return;
    const made = this.#linked(head, end);
    const ok = typeof made !== "string";
    let points: Vec3[] = [from, end.point];
    if (ok && made.kind === "arc") {
      const [a, b] = end.b < head.b ? [end.point, from] : [from, end.point];
      points = arcCurve(f, a, b, made.fields.d, made.fields.tc);
    }
    drawLink(
      ctx,
      p,
      points,
      end.point,
      `${end.note ? "note" : "cell"} · beat ${+end.b.toFixed(3)}`,
      ok ? color : null,
    );
  }

  #moveTargets(
    ctx: CanvasRenderingContext2D,
    p: Projector,
    f: GridFrame,
    d: MoveDrag,
  ) {
    const scene = this.v.scene!;
    const lists = this.#s.lists;
    const shift: Vec3 = d.time
      ? scale(f.forward, d.db * scene.grid.perBeat)
      : add(scale(f.right, d.dx * LINE), scale(f.up, d.dy * LAYER));
    const whole = new Set(
      d.items
        .filter((m) => m.head && m.tail)
        .map((m) => selKey(m.kind, m.obj.id)),
    );
    ctx.strokeStyle = MOVE;
    ctx.lineWidth = 2;
    ctx.setLineDash([5, 4]);
    for (const o of scene.objects) {
      const found = objectOf(lists, o);
      if (found.obj && whole.has(selKey(found.kind, found.obj.id)))
        outlineRow(ctx, p, o, shift);
    }
    ctx.setLineDash([]);
    drawMoveLabel(
      ctx,
      d.time
        ? `${d.db > 0 ? "+" : ""}${+d.db.toFixed(3)} beats`
        : `${d.dx > 0 ? "+" : ""}${d.dx}, ${d.dy > 0 ? "+" : ""}${d.dy}`,
      this.v.pointer,
    );
  }
}
