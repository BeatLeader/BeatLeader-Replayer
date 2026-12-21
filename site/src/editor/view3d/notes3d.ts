import type { GridMode, PlacementGhost } from "../../app/page/editor-view.ts";
import {
  CARDINAL_KEYS,
  DIRECTION_KEYS,
  diagonalOf,
} from "../direction-keys.ts";
import { logicalKey } from "../key-layout.ts";
import {
  afterBeatZero,
  maxWallY,
  nudgeRules,
  placeable,
} from "../state/edits.ts";
import { customOf, gridLimits, headKey, nudged } from "../state/nudge.ts";
import {
  selKey,
  WALL_COLUMNS,
  type Kind,
  type Obj,
  type ObjFields,
} from "../state/model.ts";
import { attach, type Moving } from "../timeline/drag.ts";
import { WheelSteps } from "../wheel.ts";
import type { Tool3D, View3D } from "./view3d.svelte.ts";
import {
  add,
  dot,
  rayPlane,
  scale,
  sub,
  type Projector,
  type Vec3,
} from "./math.ts";
import {
  ARC_ROW,
  BOMB_ROW,
  CHAIN_ROW,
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
  WALL_FLOOR,
  WALL_ROW,
  WALL_ROWS,
  type GridFrame,
} from "./note-grid.ts";
import {
  BLUE,
  drawLink,
  drawMoveLabel,
  drawSelectionBox,
  MOVE,
  outlineRow,
  RED,
} from "./notes-draw.ts";

type PlaceTool = "red" | "blue" | "bomb" | "wall";
type Cell = [number, number];

interface Hit {
  index: number;
  kind: Kind;
  obj: Obj | null;
  t: number;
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
  tool: "red" | "blue" | "bomb";
  x: number;
  y: number;
  from: Vec3;
  dir: number | null;
}

interface MoveDrag {
  type: "move";
  start: Vec3;
  anchor: Vec3;
  dx: number;
  dy: number;
  moving: Moving[];
  limits: ReturnType<typeof gridLimits>;
}

interface AltMoveDrag {
  type: "alt-move";
  orig: Obj;
  curB: number;
  curX: number;
  curY: number;
  fixedBeat: number | null;
  plane: Vec3 | null;
  zOffset: number;
}

type Drag =
  | PlaceDrag
  | MoveDrag
  | AltMoveDrag
  | { type: "link"; head: Obj; fresh: boolean }
  | { type: "empty"; shift: boolean };

interface WallStart {
  b: number;
  x: number;
  y: number;
}

interface BoxStart {
  b: number;
  x: number;
  y: number;
  walls: boolean;
}

const COMPASS = [0, 5, 3, 7, 1, 6, 2, 4];
const WALL_TOP = 5;

const clamp = (v: number, lo: number, hi: number) =>
  Math.max(lo, Math.min(hi, v));

type WallWheel = "length" | "bottom" | "height";

function lengthened(wall: Obj, up: number, snap: number): Obj | null {
  const step = 1 / snap;
  const d = Math.max(
    step,
    Math.round(((wall.d ?? step) + up * step) * snap) / snap,
  );
  return d === wall.d ? null : { ...wall, d };
}

function heightened(
  wall: Obj,
  up: number,
  maxY: number,
  bottom: boolean,
): Obj | null {
  const y = clamp(Math.round(wall.y ?? 0), 0, maxY);
  const h = clamp(Math.round(wall.h ?? 1), 1, WALL_TOP - y);
  if (!bottom) {
    const nh = clamp(h + up, 1, WALL_TOP - y);
    return nh === h ? null : { ...wall, h: nh };
  }
  const top = Math.min(WALL_TOP, y + h);
  const ny = clamp(y - up, 0, Math.min(maxY, top - 1));
  return ny === y && top - ny === h ? null : { ...wall, y: ny, h: top - ny };
}

export class NotesTool implements Tool3D {
  #hoverCell: Cell | null = null;
  #hover: Hit | null = null;
  #drag: Drag | null = null;
  #pendingWall: WallStart | null = null;
  #pendingBox: BoxStart | null = null;
  #altDirs = new Set<string>();
  #lastNoteColor: 0 | 1 = 0;
  #chainLinks = 5;
  #chainSquish = 1;
  #lastScrollEditAt = 0;
  #lastScrollKind: "arc" | "chain" | null = null;
  #lastScrollId: number | null = null;
  #hint = "";
  #ghostSent = "";
  #gridSent = "";
  #wheelSteps = new WheelSteps();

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

  #wallGridActive(): boolean {
    return this.#pendingBox ? this.#pendingBox.walls : this.#s.tool === "wall";
  }

  #cellAt(
    x: number,
    y: number,
    through?: Vec3,
    walls = this.#wallGridActive(),
  ): { cell: Cell; local: [number, number]; point: Vec3 } | null {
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
    if (walls)
      cy = clamp(Math.floor((ly - WALL_FLOOR) / LINE), 0, WALL_ROWS - 1);
    else
      LAYER_Y.forEach((h, i) => {
        if (Math.abs(ly - h) < Math.abs(ly - LAYER_Y[cy])) cy = i;
      });
    return { cell: [cx, cy], local: [lx, ly], point: hit };
  }

  #inGrid(c: Cell, local: [number, number], walls = this.#wallGridActive()) {
    if (walls)
      return (
        c[0] >= WALL_COLUMNS[0] &&
        c[0] <= WALL_COLUMNS[1] &&
        local[1] >= WALL_FLOOR &&
        local[1] <= WALL_FLOOR + WALL_ROWS * LINE
      );
    return (
      c[0] >= 0 &&
      c[0] <= 3 &&
      Math.abs(local[0] - lineX(c[0])) <= LINE / 2 &&
      local[1] > LAYER_Y[0] - 0.33 &&
      local[1] < LAYER_Y[2] + 0.33
    );
  }

  #gridCell(x: number, y: number, walls?: boolean): Cell | null {
    const c = this.#cellAt(x, y, undefined, walls);
    return c && this.#inGrid(c.cell, c.local, walls) ? c.cell : null;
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
      LAYER_Y[clamp(y, 0, 2)] + f.jumpY,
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
    const preferOpaque =
      this.v.preferOpaqueNotes && this.v.transparentPassedNotes;
    const preferNonWalls =
      only === undefined && this.v.preferNonWalls && this.#s.tool !== "wall";
    const curBeat = this.#s.beat;
    const priority =
      preferOpaque || preferNonWalls
        ? (o: number[]) => {
            if (preferNonWalls && o[0] === WALL_ROW) return 2;
            if (
              preferOpaque &&
              (o[0] === NOTE_ROW || o[0] === BOMB_ROW || o[0] === CHAIN_ROW) &&
              o[1] < curBeat - 1e-3
            ) {
              return 1;
            }
            return 0;
          }
        : undefined;
    const best = pickRow(p, scene.objects, x, y, only, priority);
    if (!best) return null;
    return { ...best, ...objectOf(this.#s.lists, scene.objects[best.index]) };
  }

  #noteAt(x: number, y: number): Obj | null {
    const hit = this.#pick(x, y, NOTE_ROW);
    if (hit?.obj) return hit.obj;
    const s = this.#s;
    const cursor = s.cursorBeat;
    const cell = this.#gridCell(x, y, false);
    if (!cell) return null;
    return (
      s.lists.note.find(
        (n) =>
          Math.abs(n.b - cursor) < 1e-2 && n.x === cell[0] && n.y === cell[1],
      ) ?? null
    );
  }

  #applyAltMove(d: AltMoveDrag, b: number, x: number, y: number) {
    if (Math.abs(b - d.curB) < 1e-4 && x === d.curX && y === d.curY) return;
    d.curB = b;
    d.curX = x;
    d.curY = y;
    const s = this.#s;
    const to = { ...d.orig, b, x, y };
    const custom = customOf(to);
    const key = headKey(nudgeRules(s).v2);
    const coords = custom?.[key];
    // Noodle coordinates: lanes from -2, layers from 0
    if (custom && Array.isArray(coords)) {
      custom[key] = coords.map((c, axis) =>
        typeof c === "number" && axis < 2 ? (axis ? y : x - 2) : c,
      );
      to.customData = custom;
    }
    s.update("note", to, "Move note");
    s.flushPreview();
  }

  #wallSpec(start: WallStart, endB: number, endX: number, endY: number) {
    const s = this.#s;
    const step = 1 / s.snap;
    const y = Math.min(maxWallY(s), start.y, endY);
    const top = Math.min(WALL_TOP, Math.max(start.y, endY) + 1);
    return {
      b: Math.min(start.b, endB),
      x: Math.min(start.x, endX),
      y,
      w: Math.abs(endX - start.x) + 1,
      h: Math.max(1, top - y),
      d: Math.max(step, Math.abs(endB - start.b)),
    };
  }

  middleClick(e: PointerEvent, x: number, y: number): boolean {
    if (e.shiftKey) {
      const hit = this.#pick(x, y);
      if (hit?.obj) {
        this.#deleteHit(hit);
        return true;
      }
      return false;
    }
    const hit = this.#pick(x, y, NOTE_ROW);
    if (hit?.obj && (hit.obj.c === 0 || hit.obj.c === 1)) {
      this.#s.update(
        "note",
        { ...hit.obj, c: 1 - hit.obj.c },
        "Swap note color",
      );
      this.#s.flushPreview();
      return true;
    }
    return false;
  }

  wheel(e: WheelEvent, x: number, y: number): boolean {
    const ctrl = e.ctrlKey || e.metaKey;
    const scrollGrace =
      this.#lastScrollKind !== null &&
      this.#lastScrollId !== null &&
      performance.now() - this.#lastScrollEditAt < 700;
    if (!ctrl && e.shiftKey && !e.altKey) {
      const hit = this.#pick(x, y);
      if (hit?.kind === "arc" && hit.obj) {
        const up = -this.#wheelSteps.steps(e, "arc-tail");
        if (up) this.#arcCurve(hit.obj, "tmu", up);
        return true;
      }
      if (hit?.kind === "chain" && hit.obj) {
        const up = -this.#wheelSteps.steps(e, "chain-squish");
        if (up) this.#chainParam(hit.obj, "s", up);
        return true;
      }
      if (scrollGrace) {
        const recent = this.#s.find(this.#lastScrollKind!, this.#lastScrollId!);
        if (recent) {
          if (this.#lastScrollKind === "arc") {
            const up = -this.#wheelSteps.steps(e, "arc-tail");
            if (up) this.#arcCurve(recent, "tmu", up);
          } else {
            const up = -this.#wheelSteps.steps(e, "chain-squish");
            if (up) this.#chainParam(recent, "s", up);
          }
          return true;
        }
      }
      if (this.#s.tool === "chain" && (this.#drag?.type === "link" || this.#s.pendingHead)) {
        const up = -this.#wheelSteps.steps(e, "chain-squish");
        if (up) {
          this.#chainSquish = clamp(
            Math.round((this.#chainSquish + up * 0.1) * 10) / 10,
            0.1,
            2,
          );
          this.#s.status = `Chain squish: ${this.#chainSquish.toFixed(1)}`;
        }
        return true;
      }
      return false;
    }
    if (ctrl || e.altKey) {
      const hit = this.#pick(x, y);
      if (hit?.kind === "wall" && hit.obj) {
        const action = !ctrl ? "length" : e.shiftKey ? "bottom" : "height";
        const up = -this.#wheelSteps.steps(e, action);
        if (up) this.#wallWheel(hit.obj, action, up);
        return true;
      }
      if (!ctrl && e.altKey && !e.shiftKey && hit?.kind === "arc" && hit.obj) {
        const up = -this.#wheelSteps.steps(e, "arc-head");
        if (up) this.#arcCurve(hit.obj, "mu", up);
        return true;
      }
      if (!ctrl && e.altKey && !e.shiftKey && hit?.kind === "chain" && hit.obj) {
        const up = -this.#wheelSteps.steps(e, "chain-links");
        if (up) this.#chainParam(hit.obj, "sc", up);
        return true;
      }
      if (!ctrl && e.altKey && !e.shiftKey && scrollGrace) {
        const recent = this.#s.find(this.#lastScrollKind!, this.#lastScrollId!);
        if (recent) {
          if (this.#lastScrollKind === "arc") {
            const up = -this.#wheelSteps.steps(e, "arc-head");
            if (up) this.#arcCurve(recent, "mu", up);
          } else {
            const up = -this.#wheelSteps.steps(e, "chain-links");
            if (up) this.#chainParam(recent, "sc", up);
          }
        }
        return true;
      }
      if (
        !ctrl &&
        e.altKey &&
        !e.shiftKey &&
        this.#s.tool === "chain" &&
        (this.#drag?.type === "link" || this.#s.pendingHead)
      ) {
        const up = -this.#wheelSteps.steps(e, "chain-links");
        if (up) {
          this.#chainLinks = clamp(this.#chainLinks + up, 2, 32);
          this.#s.status = `Chain links: ${this.#chainLinks}`;
        }
        return true;
      }
    }
    if (!e.altKey || ctrl) return false;
    const note = this.#noteAt(x, y);
    if (!note) return false;
    if (e.shiftKey) {
      const up = -this.#wheelSteps.steps(e, "angle");
      if (up) this.#nudgeAngle(note, up * 5);
      return true;
    }
    const up = -this.#wheelSteps.steps(e, "turn");
    if (up) this.#turn(note, up);
    return true;
  }

  #arcCurve(arc: Obj, field: "mu" | "tmu", up: number) {
    this.#lastScrollEditAt = performance.now();
    this.#lastScrollKind = "arc";
    this.#lastScrollId = arc.id;
    const s = this.#s;
    const cur = arc[field] ?? 1;
    const next = Math.max(0, Math.round((cur + up * 0.1) * 10) / 10);
    if (next === cur) return;
    const label = field === "mu" ? "Arc head curve" : "Arc tail curve";
    s.update("arc", { ...arc, [field]: next }, label);
    s.flushPreview();
    s.status = `${label}: ${next.toFixed(1)}`;
  }

  #chainParam(chain: Obj, field: "sc" | "s", up: number) {
    this.#lastScrollEditAt = performance.now();
    this.#lastScrollKind = "chain";
    this.#lastScrollId = chain.id;
    const s = this.#s;
    if (field === "sc") {
      const cur = Math.round(chain.sc ?? 5);
      const next = clamp(cur + up, 2, 32);
      if (next === cur) return;
      s.update("chain", { ...chain, sc: next }, "Chain link count");
      s.flushPreview();
      s.status = `Chain links: ${next}`;
    } else {
      const cur = chain.s ?? 1;
      const next = clamp(Math.round((cur + up * 0.1) * 10) / 10, 0.1, 2);
      if (next === cur) return;
      s.update("chain", { ...chain, s: next }, "Chain squish");
      s.flushPreview();
      s.status = `Chain squish: ${next.toFixed(1)}`;
    }
  }

  #wallWheel(wall: Obj, action: WallWheel, up: number) {
    const s = this.#s;
    const next =
      action === "length"
        ? lengthened(wall, up, s.snap)
        : heightened(wall, up, maxWallY(s), action === "bottom");
    if (!next) return;
    s.update("wall", next, action === "length" ? "Wall length" : "Wall height");
    s.flushPreview();
  }

  #turn(note: Obj, by: number) {
    const s = this.#s;
    if (note.d === 8)
      s.update("note", { ...note, a: note.a ? 0 : -45 }, "Note angle");
    else {
      const at = Math.max(0, COMPASS.indexOf(note.d));
      const d = COMPASS[(((at + by) % 8) + 8) % 8];
      s.update("note", { ...note, d, a: 0 }, "Note direction");
    }
    s.flushPreview();
  }

  #nudgeAngle(note: Obj, deg: number) {
    const s = this.#s;
    let a = Math.round((note.a ?? 0) + deg);
    while (a > 180) a -= 360;
    while (a <= -180) a += 360;
    s.update("note", { ...note, a }, "Note angle");
    s.flushPreview();
    s.status = `Note angle: ${a}°`;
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
    this.#hoverCell = this.#gridCell(x, y);
    this.#setHint(this.#hintText());
  }

  #hintText(): string {
    const s = this.#s;
    const hover = this.#hover;
    const at = hover?.obj
      ? `${hover.kind} at beat ${+hover.obj.b.toFixed(3)}`
      : "";
    const isChain = s.tool === "chain";
    if (this.#pendingBox)
      return "Box select: click the end cell (Shift adds); wheel moves the cursor. Esc cancels.";
    if (this.v.ctrlHeld && this.#hoverCell)
      return "Box select: click a grid cell to start (Shift adds)";
    if (this.#deleting())
      return at ? `Click to delete ${at}` : "Click an object to delete it";
    if (this.#linking() && s.pendingHead)
      return isChain
        ? "Click the chain's tail (note or grid cell; wheel moves cursor). Alt+wheel: links, Shift+wheel: squish. Esc cancels."
        : "Click the arc's tail (note or grid cell; wheel moves cursor). Esc cancels.";
    if (this.#linking() && hover?.kind === "note")
      return isChain
        ? "Drag to the chain's tail or click to set head (Alt/Shift+wheel: links/squish)"
        : "Drag from this note to the arc's tail, or click to set the head";
    if (this.#selecting() && at) {
      const kind = hover!.kind;
      if (kind === "note")
        return `${at}: click selects (Shift adds), drag moves, Alt+LMB/RMB drags to cursor/in-place, Alt+wheel rotates (+Shift 5°), MMB swaps color, Shift+MMB deletes`;
      if (kind === "wall")
        return `${at}: click selects (Shift adds), drag moves, Ctrl+wheel height (+Shift bottom), Alt+wheel length, Shift+MMB deletes`;
      if (kind === "arc")
        return `${at}: click selects (Shift adds), Alt+wheel head curve, Shift+wheel tail curve, Shift+MMB deletes`;
      if (kind === "chain")
        return `${at}: click selects (Shift adds), Alt+wheel links, Shift+wheel squish, Shift+MMB deletes`;
      return `${at}: click selects (Shift adds), drag moves, Shift+MMB deletes`;
    }
    const tool = this.#placing();
    if (this.#hoverCell && tool)
      return tool === "wall"
        ? this.#pendingWall
          ? "Wall: click its end cell; wheel moves the cursor. Esc cancels."
          : "Click a grid cell to start a wall"
        : tool === "bomb"
          ? "Click places a bomb"
          : "Click places a note; drag sets cut direction";
    if (this.#linking())
      return isChain
        ? "Click or drag from a note or empty grid cell to make a chain"
        : "Click or drag from a note to make an arc";
    return "";
  }

  down(e: PointerEvent, x: number, y: number): boolean {
    const s = this.#s;
    if (s.tool !== "wall") this.#pendingWall = null;
    if ((this.#pendingBox || e.ctrlKey || e.metaKey) && !e.altKey)
      return this.#boxDown(e, x, y);
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && e.button === 0) {
      const hit = this.#pick(x, y);
      if (!hit?.obj) return false;
      s.seekBeat(hit.obj.b);
      s.status = `Jumped to ${hit.kind} at beat ${+hit.obj.b.toFixed(3)}.`;
      return true;
    }
    if (e.altKey && !e.ctrlKey && !e.metaKey)
      return this.#altDown(x, y, e.button === 2);
    if (s.tool === "delete" && !e.shiftKey && !e.altKey) {
      const hit = this.#pick(x, y);
      if (hit?.obj) this.#deleteHit(hit);
      return true;
    }
    const plain = !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (this.#linking() && plain) {
      let head = s.pendingHead ?? this.#pick(x, y, NOTE_ROW)?.obj ?? null;
      if (!head && s.tool === "chain") {
        const cell = this.#gridCell(x, y, false);
        const b = s.cursorBeat;
        if (cell && placeable(s, b)) {
          const c = this.#lastNoteColor;
          const d = placedDirection(s, c, b, null);
          head = {
            id: -1,
            b,
            x: cell[0],
            y: cell[1],
            c,
            d,
            a: d === 8 ? s.angleOffset : 0,
          } as Obj;
        }
      }
      if (head) {
        this.#drag = { type: "link", head, fresh: !s.pendingHead };
        return true;
      }
    }
    const tool = !e.shiftKey && !e.altKey && this.#placing();
    if (tool) return this.#placeDown(tool, x, y);
    const shiftSelect = e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (!this.#selecting() && !shiftSelect) return false;
    return this.#selectDown(e, x, y);
  }

  #boxSelectKinds(): Kind[] {
    if (!this.v.boxSelectActiveOnly) return MARK_KINDS;
    switch (this.#s.tool) {
      case "red":
      case "blue":
        return ["note"];
      case "bomb":
        return ["bomb"];
      case "wall":
        return ["wall"];
      case "arc":
        return ["arc"];
      case "chain":
        return ["chain"];
      default:
        return MARK_KINDS;
    }
  }

  #boxMatches(
    start: BoxStart,
    endB: number,
    endX: number,
    endY: number,
  ): Set<string> {
    const eps = 1e-3;
    const b0 = Math.min(start.b, endB);
    const b1 = Math.max(start.b, endB);
    const x0 = Math.min(start.x, endX);
    const x1 = Math.max(start.x, endX);
    const y0 = Math.min(start.y, endY);
    const y1 = Math.max(start.y, endY);
    const walls = start.walls;
    const noteGridY0 = LAYER_Y[0] - 0.3;
    const noteRowH = (LAYER_Y[2] + 0.3 - noteGridY0) / 3;
    const wy0 = walls
      ? WALL_FLOOR + y0 * LINE
      : noteGridY0 + y0 * noteRowH;
    const wy1 = walls
      ? WALL_FLOOR + (y1 + 1) * LINE
      : noteGridY0 + (y1 + 1) * noteRowH;

    const pointIn = (b: number, x: number, y: number) => {
      if (b < b0 - eps || b > b1 + eps || x < x0 || x > x1) return false;
      if (!walls) return y >= y0 && y <= y1;
      const py = LAYER_Y[clamp(Math.round(y), 0, 2)];
      return py >= wy0 - 1e-3 && py <= wy1 + 1e-3;
    };

    const out = new Set<string>();
    const lists = this.#s.lists;
    for (const kind of this.#boxSelectKinds()) {
      for (const obj of lists[kind]) {
        let hit = false;
        if (kind === "wall") {
          const wb0 = obj.b;
          const wb1 = obj.b + (obj.d ?? 0);
          const wx0 = obj.x;
          const wx1 = obj.x + (obj.w ?? 1) - 1;
          const beatHit = wb0 <= b1 + eps && wb1 >= b0 - eps;
          const colHit = wx0 <= x1 && wx1 >= x0;
          if (beatHit && colHit) {
            if (walls) {
              const oy0 = obj.y ?? 0;
              const oy1 = oy0 + (obj.h ?? 1) - 1;
              hit = oy0 <= y1 && oy1 >= y0;
            } else {
              const oy0 = WALL_FLOOR + (obj.y ?? 0) * LINE;
              const oy1 = WALL_FLOOR + ((obj.y ?? 0) + (obj.h ?? 1)) * LINE;
              hit = oy0 < wy1 - 1e-3 && oy1 > wy0 + 1e-3;
            }
          }
        } else if (kind === "arc" || kind === "chain") {
          hit =
            pointIn(obj.b, obj.x, obj.y) ||
            pointIn(obj.tb, obj.tx, obj.ty);
        } else {
          hit = pointIn(obj.b, obj.x, obj.y);
        }
        if (hit) out.add(selKey(kind, obj.id));
      }
    }
    return out;
  }

  #boxDown(e: PointerEvent, x: number, y: number): boolean {
    const s = this.#s;
    const walls = this.#wallGridActive();
    const c = this.#cellAt(x, y, undefined, walls);
    if (!c || !this.#inGrid(c.cell, c.local, walls)) return false;
    const b = s.cursorBeat;
    const [cx, cy] = c.cell;
    this.#pendingWall = null;
    if (!this.#pendingBox) {
      this.#pendingBox = { b, x: cx, y: cy, walls };
      s.status =
        "Box select start set: click the end cell; wheel moves the cursor to the end beat. Esc cancels.";
      return true;
    }
    const matched = this.#boxMatches(this.#pendingBox, b, cx, cy);
    this.#pendingBox = null;
    if (e.shiftKey) {
      const next = new Set(s.selection);
      for (const k of matched) next.add(k);
      s.selection = next;
    } else {
      s.selection = matched;
    }
    s.status = matched.size
      ? `Box selected ${matched.size} object${matched.size === 1 ? "" : "s"}.`
      : "Box select: no objects in range.";
    return true;
  }

  #altDown(x: number, y: number, inPlace = false): boolean {
    const s = this.#s;
    const note = this.#noteAt(x, y);
    if (!note) return false;
    const f = this.#frame();
    let plane: Vec3 | null = null;
    let zOffset = 0;
    if (inPlace && f) {
      plane = this.#notePoint(note);
      if (plane) zOffset = dot(plane, f.forward) - f.cutZ;
    }
    const targetBeat = inPlace ? note.b : s.cursorBeat;
    const c = inPlace
      ? this.#cellAt(x, y, plane ?? undefined, false)
      : this.#cellAt(x, y, undefined, false);
    const cell: Cell = c
      ? [clamp(c.cell[0], 0, 3), clamp(c.cell[1], 0, 2)]
      : [note.x, note.y];
    s.liveStart();
    const drag: AltMoveDrag = {
      type: "alt-move",
      orig: { ...note },
      curB: note.b,
      curX: note.x,
      curY: note.y,
      fixedBeat: inPlace ? note.b : null,
      plane,
      zOffset,
    };
    this.#drag = drag;
    this.#applyAltMove(drag, targetBeat, cell[0], cell[1]);
    return true;
  }

  #placeDown(tool: PlaceTool, x: number, y: number): boolean {
    const s = this.#s;
    const c = this.#cellAt(x, y);
    if (!c || !this.#inGrid(c.cell, c.local)) return false;
    const b = s.cursorBeat;
    if (!placeable(s, b)) return true;
    const [cx, cy] = c.cell;
    if (tool !== "wall") {
      this.#drag = {
        type: "place",
        tool,
        x: cx,
        y: cy,
        from: c.point,
        dir: null,
      };
      return true;
    }
    if (!this.#pendingWall) {
      this.#pendingWall = { b, x: cx, y: cy };
      s.status =
        "Wall start set: click its end cell; the wheel moves the cursor to the end beat. Esc cancels.";
      return true;
    }
    s.add("wall", this.#wallSpec(this.#pendingWall, b, cx, cy), "Add wall");
    s.flushPreview();
    this.#pendingWall = null;
    s.status = "Wall placed.";
    return true;
  }

  #selectDown(e: PointerEvent, x: number, y: number): boolean {
    const s = this.#s;
    const hit = this.#pick(x, y);
    if (!hit?.obj) {
      if (e.altKey) return false;
      this.#drag = { type: "empty", shift: e.shiftKey };
      return true;
    }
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
    const moving = this.#moving();
    this.#drag = {
      type: "move",
      start: this.#cellAt(x, y, anchor)?.point ?? anchor,
      anchor,
      dx: 0,
      dy: 0,
      moving,
      limits: gridLimits(moving, nudgeRules(s)),
    };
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
    s.flushPreview();
  }

  #moving(): Moving[] {
    const s = this.#s;
    const moving = new Map<string, Moving>();
    for (const { kind, obj } of s.selected())
      if (MARK_KINDS.includes(kind))
        moving.set(selKey(kind, obj.id), { kind, obj, head: true, tail: true });
    attach(s.lists, moving);
    return [...moving.values()];
  }

  drag(_e: PointerEvent, x: number, y: number) {
    const d = this.#drag;
    const f = this.#frame();
    if (!d || !f) return;
    const s = this.#s;
    if (d.type === "alt-move") {
      const c = this.#cellAt(x, y, d.plane ?? undefined, false);
      if (c)
        this.#applyAltMove(
          d,
          d.fixedBeat ?? s.cursorBeat,
          clamp(c.cell[0], 0, 3),
          clamp(c.cell[1], 0, 2),
        );
    } else if (d.type === "place") {
      const c = this.#cellAt(x, y);
      if (!c) return;
      const delta = sub(c.point, d.from);
      const dx = dot(delta, f.right),
        dy = dot(delta, f.up);
      d.dir = Math.hypot(dx, dy) > 0.12 ? directionOf(dx, dy) : null;
    } else if (d.type === "move") {
      const c = this.#cellAt(x, y, d.anchor);
      if (!c) return;
      const delta = sub(c.point, d.start);
      const { dc0, dc1, dl0, dl1 } = d.limits;
      d.dx = clamp(Math.round(dot(delta, f.right) / LINE), dc0, dc1);
      d.dy = clamp(Math.round(dot(delta, f.up) / LAYER), dl0, dl1);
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
    const cell = this.#gridCell(x, y);
    if (!cell) return null;
    return {
      b: s.cursorBeat,
      x: cell[0],
      y: cell[1],
      d: s.direction,
      c: null,
      point: gridPoint(f, lineX(cell[0]), LAYER_Y[cell[1]] + f.jumpY, f.cutZ),
      note: null,
    };
  }

  #linked(head: Obj, end: End): Link | string {
    const s = this.#s;
    const h = { c: head.c, b: head.b, x: head.x, y: head.y, d: head.d };
    if (s.tool === "chain") {
      if (end.b < head.b - 1e-6)
        return "A chain cannot end before its head note.";
      if (
        Math.abs(end.b - head.b) < 1e-6 &&
        end.x === head.x &&
        end.y === head.y
      )
        return "A chain's tail must be at another cell or a later beat.";
      return {
        kind: "chain",
        fields: {
          ...h,
          tb: end.b,
          tx: end.x,
          ty: end.y,
          sc: this.#chainLinks,
          s: this.#chainSquish,
        },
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
    if (kind === "chain" && head.id < 0) {
      s.edit(
        "Add chain",
        (ed) => {
          ed.add(
            "note",
            JSON.stringify({
              b: head.b,
              x: head.x,
              y: head.y,
              c: head.c,
              d: head.d,
              a: head.a ?? 0,
            }),
          );
          ed.add("chain", JSON.stringify(fields));
        },
        ["note", "chain"],
      );
    } else {
      s.add(kind, fields, kind === "arc" ? "Add arc" : "Add chain");
    }
    s.flushPreview();
    s.pendingHead = null;
    s.status = kind === "arc" ? "Arc added." : "Chain added.";
  }

  #place(d: PlaceDrag) {
    const s = this.#s;
    const at = { b: s.cursorBeat, x: d.x, y: d.y };
    if (d.tool === "bomb") {
      s.placeOnCell("bomb", at);
      return;
    }
    const c = d.tool === "red" ? 0 : 1;
    const dir = placedDirection(s, c, at.b, d.dir);
    const a = dir === 8 && d.dir === null ? s.angleOffset : 0;
    s.placeOnCell("note", { ...at, c, d: dir, a });
  }

  up(_e: PointerEvent, x: number, y: number, moved: boolean) {
    const d = this.#drag;
    this.#drag = null;
    const s = this.#s;
    if (!d) return;
    if (d.type === "alt-move") s.liveEnd(false);
    else if (d.type === "empty") {
      if (!moved && !d.shift) s.selection = new Set();
    } else if (d.type === "link") this.#linkUp(d.head, d.fresh, x, y);
    else if (d.type === "place") this.#place(d);
    else if (d.dx || d.dy) {
      const rules = nudgeRules(s);
      s.edit(
        "Move",
        (ed) =>
          d.moving.forEach((m) => {
            const { id, ...o } = nudged(m.kind, m.obj, d.dx, d.dy, rules, m);
            ed.set(m.kind, id, JSON.stringify(o));
          }),
        [...new Set(d.moving.map((m) => m.kind))],
      );
    }
  }

  #linkUp(head: Obj, fresh: boolean, x: number, y: number) {
    const s = this.#s;
    const end = this.#endAt(x, y, head);
    const sameSpot =
      !end ||
      (Math.abs(end.b - head.b) < 1e-6 &&
        end.x === head.x &&
        end.y === head.y);
    if (fresh && head.id < 0 && sameSpot) {
      s.pendingHead = head;
      s.status =
        "Chain: now click the tail (another cell or a later beat). Alt+scroll links, Shift+scroll squish.";
      return;
    }
    if (end && !(fresh && sameSpot)) {
      this.#link(head, end);
      return;
    }
    if (head.id >= 0 && this.#pick(x, y, NOTE_ROW)?.obj?.id !== head.id) return;
    const what = s.tool === "arc" ? "Arc" : "Chain";
    if (fresh) {
      s.pendingHead = head;
      s.status = `${what}: now click the tail (a note, or a grid cell at the cursor).`;
    } else {
      s.pendingHead = null;
      s.status = `${what}: head cleared.`;
    }
  }

  key(e: KeyboardEvent): boolean {
    if (e.key === "Escape") {
      if (this.#drag) {
        this.#dropDrag();
        return true;
      }
      if (this.#pendingBox) {
        this.#pendingBox = null;
        this.#s.status = "Box select cancelled.";
        return true;
      }
      if (this.#pendingWall) {
        this.#pendingWall = null;
        this.#s.status = "Wall cancelled.";
        return true;
      }
    }
    if (!e.altKey || e.ctrlKey || e.metaKey) return false;
    const key = logicalKey(e);
    if (key !== "f" && !CARDINAL_KEYS.has(key)) return false;
    const ptr = this.v.pointer;
    const note = ptr ? this.#noteAt(ptr[0], ptr[1]) : null;
    if (!note) return false;
    const s = this.#s;
    if (key === "f") {
      if (!e.repeat) {
        const a = note.d === 8 && !note.a ? -45 : 0;
        s.update("note", { ...note, d: 8, a }, "Note direction");
        s.flushPreview();
      }
    } else {
      this.#altDirs.add(key);
      if (!e.repeat) {
        const d = diagonalOf(this.#altDirs) ?? DIRECTION_KEYS[key];
        s.update("note", { ...note, d, a: 0 }, "Note direction");
        s.flushPreview();
      }
    }
    return true;
  }

  keyUp(e: KeyboardEvent) {
    this.#altDirs.delete(logicalKey(e));
    if (e.key === "Alt") {
      this.#altDirs.clear();
      this.#lastScrollEditAt = 0;
      this.#lastScrollKind = null;
      this.#lastScrollId = null;
    } else if (e.key === "Shift") {
      this.#lastScrollEditAt = 0;
      this.#lastScrollKind = null;
      this.#lastScrollId = null;
    }
  }

  #dropDrag() {
    if (this.#drag?.type === "alt-move") {
      this.#s.liveEnd(true);
      this.#s.flushPreview();
    }
    this.#drag = null;
  }

  cancel() {
    this.#dropDrag();
    this.#pendingWall = null;
    this.#pendingBox = null;
    this.#altDirs.clear();
  }

  leave() {
    this.cancel();
    this.#hover = null;
    this.#hoverCell = null;
    this.#syncGhost(null);
    this.#syncGrid("off");
  }

  #syncGrid(mode: GridMode, minCol = 0, maxCol = 3, zOffset = 0) {
    const key = `${mode},${minCol},${maxCol},${zOffset.toFixed(4)}`;
    if (this.#gridSent === key) return;
    this.#gridSent = key;
    this.v.api.grid(mode, minCol, maxCol, zOffset);
  }

  #syncGhost(ghost: PlacementGhost | null) {
    const key = ghost ? JSON.stringify(ghost) : "";
    if (this.#ghostSent === key) return;
    this.#ghostSent = key;
    this.v.api.ghost(ghost);
  }

  draw(ctx: CanvasRenderingContext2D, p: Projector) {
    const scene = this.v.scene;
    const f = this.#frame();
    if (!scene || !f) {
      this.#syncGrid("off");
      return;
    }
    this.#syncPlacement();
    const s = this.#s;
    const d = this.#drag;
    const head =
      d?.type === "link" ? d.head : this.#linking() ? s.pendingHead : null;
    if (head) this.#linkPreview(ctx, p, f, head);
    // Draw a crisp blue outline on selected arcs so selection is always visible in 3D.
    if (s.selection.size) {
      ctx.strokeStyle = BLUE;
      ctx.lineWidth = 3;
      for (const o of scene.objects) {
        if (o[0] !== ARC_ROW) continue;
        const found = objectOf(s.lists, o);
        if (found.obj && s.selection.has(selKey("arc", found.obj.id)))
          outlineRow(ctx, p, o, [0, 0, 0]);
      }
    }
    if (
      this.#hover &&
      !d &&
      !this.v.altShiftHeld &&
      (this.#selecting() ||
        this.#deleting() ||
        (this.#linking() && this.#hover.kind === "note"))
    ) {
      ctx.strokeStyle = this.#deleting() ? RED : "rgba(255,255,255,0.95)";
      ctx.lineWidth = this.#deleting() ? 3 : 2;
      outlineRow(ctx, p, scene.objects[this.#hover.index], [0, 0, 0]);
    }
    if (this.#pendingBox) this.#boxPreview(ctx, p, f, this.#pendingBox);
    else if (this.v.ctrlHeld && !d && this.#hoverCell)
      this.#boxPreview(
        ctx,
        p,
        f,
        {
          b: s.cursorBeat,
          x: this.#hoverCell[0],
          y: this.#hoverCell[1],
          walls: this.#wallGridActive(),
        },
        true,
      );
    if (d?.type === "move" && (d.dx || d.dy)) this.#moveTargets(ctx, p, f, d);
  }

  #boxPreview(
    ctx: CanvasRenderingContext2D,
    p: Projector,
    f: GridFrame,
    start: BoxStart,
    hoverOnly = false,
  ) {
    const g = this.v.scene?.grid;
    if (!g) return;
    const s = this.#s;
    const endB = s.cursorBeat;
    const [endX, endY] = this.#hoverCell ?? [start.x, start.y];
    const b0 = Math.min(start.b, endB);
    const b1 = Math.max(start.b, endB);
    const x0 = Math.min(start.x, endX);
    const x1 = Math.max(start.x, endX);
    const y0 = Math.min(start.y, endY);
    const y1 = Math.max(start.y, endY);
    const noteGridY0 = LAYER_Y[0] - 0.3;
    const noteRowH = (LAYER_Y[2] + 0.3 - noteGridY0) / 3;
    const wy0 =
      (start.walls ? WALL_FLOOR + y0 * LINE : noteGridY0 + y0 * noteRowH) +
      f.jumpY;
    const wy1 =
      (start.walls
        ? WALL_FLOOR + (y1 + 1) * LINE
        : noteGridY0 + (y1 + 1) * noteRowH) + f.jumpY;
    const wx0 = lineX(x0) - LINE / 2;
    const wx1 = lineX(x1) + LINE / 2;
    const wz0 = f.cutZ + (b0 - g.beat) * g.perBeat - 0.25;
    const wz1 = f.cutZ + (b1 - g.beat) * g.perBeat + 0.25;
    const world = [
      f.right[0],
      f.right[1],
      f.right[2],
      0,
      f.up[0],
      f.up[1],
      f.up[2],
      0,
      f.forward[0],
      f.forward[1],
      f.forward[2],
      0,
      0,
      0,
      0,
      1,
    ];
    drawSelectionBox(ctx, p, world, [wx0, wy0, wz0], [wx1, wy1, wz1]);
    const matched = hoverOnly
      ? new Set<string>()
      : this.#boxMatches(start, endB, endX, endY);
    if (matched.size) {
      ctx.strokeStyle = BLUE;
      ctx.lineWidth = 2;
      ctx.setLineDash([5, 4]);
      for (const o of this.v.scene!.objects) {
        const found = objectOf(s.lists, o);
        if (found.obj && matched.has(selKey(found.kind, found.obj.id)))
          outlineRow(ctx, p, o, [0, 0, 0]);
      }
      ctx.setLineDash([]);
    }
    if (!hoverOnly) {
      const beats =
        Math.abs(b1 - b0) < 1e-3
          ? `beat ${+b0.toFixed(2)}`
          : `beats ${+b0.toFixed(2)}–${+b1.toFixed(2)}`;
      drawMoveLabel(
        ctx,
        `${matched.size} selected · ${beats}`,
        this.v.pointer,
      );
    }
  }

  #syncPlacement() {
    const s = this.#s;
    if (s.tool === "red") this.#lastNoteColor = 0;
    else if (s.tool === "blue") this.#lastNoteColor = 1;
    const tool = this.#placing();
    if (tool !== "wall") this.#pendingWall = null;
    if (this.#drag?.type === "alt-move") {
      this.#syncGrid("notes", 0, 3, this.#drag.zOffset);
    } else if (this.#wallGridActive()) {
      this.#syncGrid("walls", ...this.#wallColumns());
    } else {
      this.#syncGrid("notes");
    }
    const linkGhost = this.#linkGhost();
    if (linkGhost) {
      this.#syncGhost(linkGhost);
      return;
    }
    const shown =
      !this.#pendingBox &&
      !this.v.ctrlHeld &&
      !this.v.altShiftHeld &&
      this.#drag?.type !== "alt-move" &&
      afterBeatZero(s.cursorBeat);
    const ghostTool =
      tool ??
      (this.#linking() && s.tool === "chain" && !s.pendingHead
        ? this.#lastNoteColor === 0
          ? "red"
          : "blue"
        : null);
    this.#syncGhost(shown ? this.#ghost(ghostTool) : null);
  }

  #linkGhost(): PlacementGhost | null {
    const s = this.#s;
    if (this.#pendingBox || this.v.ctrlHeld || !this.#linking()) return null;
    const head = this.#drag?.type === "link" ? this.#drag.head : s.pendingHead;
    const ptr = this.v.pointer;
    if (!head || !ptr) return null;
    const end = this.#endAt(ptr[0], ptr[1], head);
    if (!end) return null;
    const made = this.#linked(head, end);
    if (typeof made === "string") return null;
    if (made.kind === "arc") {
      const f = made.fields;
      return {
        kind: "arc",
        c: f.c ?? 0,
        b: f.b ?? 0,
        x: f.x ?? 0,
        y: f.y ?? 0,
        d: f.d,
        mu: f.mu ?? 1,
        tb: f.tb ?? 0,
        tx: f.tx ?? 0,
        ty: f.ty ?? 0,
        tc: f.tc,
        tmu: f.tmu ?? 1,
        m: f.m ?? 0,
      };
    }
    const f = made.fields;
    return {
      kind: "chain",
      c: f.c ?? 0,
      b: f.b ?? 0,
      x: f.x ?? 0,
      y: f.y ?? 0,
      d: f.d ?? 1,
      tb: f.tb ?? 0,
      tx: f.tx ?? 0,
      ty: f.ty ?? 0,
      sc: f.sc ?? this.#chainLinks,
      s: f.s ?? this.#chainSquish,
    };
  }

  #wallColumns(): [number, number] {
    let [minCol, maxCol] = [0, 3];
    const hover = this.#hoverCell;
    if (hover && hover[0] < 0) minCol = hover[0] - 1;
    if (hover && hover[0] > 3) maxCol = hover[0] + 1;
    const start = this.#pendingWall;
    if (start) {
      minCol = Math.min(minCol, start.x);
      maxCol = Math.max(maxCol, start.x);
    }
    if (this.#pendingBox?.walls) {
      minCol = Math.min(minCol, this.#pendingBox.x);
      maxCol = Math.max(maxCol, this.#pendingBox.x);
    }
    return [minCol, maxCol];
  }

  #ghost(tool: PlaceTool | null): PlacementGhost | null {
    const s = this.#s;
    const b = s.cursorBeat;
    const place = this.#drag?.type === "place" ? this.#drag : null;
    const cell: Cell | null = place
      ? [place.x, place.y]
      : tool
        ? this.#hoverCell
        : null;
    if (tool === "wall") {
      const start = this.#pendingWall;
      if (start) {
        const [x, y] = cell ?? [start.x, start.y];
        return { kind: "wall", ...this.#wallSpec(start, b, x, y) };
      }
      if (!cell) return null;
      const y = Math.min(maxWallY(s), cell[1]);
      const h = Math.max(1, cell[1] - y + 1);
      return { kind: "wall", b, x: cell[0], y, w: 1, h, d: 1 / s.snap };
    }
    const kind = place?.tool ?? tool;
    if (!cell || !kind) return null;
    const [x, y] = cell;
    if (kind === "bomb") return { kind, x, y, direction: 8, angle: 0 };
    const direction = placedDirection(s, kind === "red" ? 0 : 1, b, place?.dir);
    const angle = direction === 8 && place?.dir == null ? s.angleOffset : 0;
    return { kind, x, y, direction, angle };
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
    // Valid arcs and chains render as actual 3D ghosts in the engine; keep only the tail label.
    if (ok) {
      drawLink(
        ctx,
        p,
        [],
        end.point,
        `${end.note ? "note" : "cell"} · beat ${+end.b.toFixed(3)}`,
        color,
      );
      return;
    }
    const points: Vec3[] = [from, end.point];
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
    const shift = add(scale(f.right, d.dx * LINE), scale(f.up, d.dy * LAYER));
    const whole = new Set(
      d.moving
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
    const signed = (n: number) => `${n > 0 ? "+" : ""}${n}`;
    drawMoveLabel(ctx, `${signed(d.dx)}, ${signed(d.dy)}`, this.v.pointer);
  }
}
