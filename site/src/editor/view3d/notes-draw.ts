import { boxPath, polygonPath, polylinePath } from "./draw.ts";
import {
  add,
  length,
  scale,
  sub,
  transformPoint,
  type Mat4,
  type Projector,
  type Vec3,
} from "./math.ts";
import {
  ARC_ROW,
  curvePoints,
  gridPoint,
  rowBounds,
  rowWorld,
  unitDir,
  type GridFrame,
} from "./note-grid.ts";

export const RED = "#ff4a5c";
export const BLUE = "#3aa0ff";
export const MOVE = "#3aa0ff";
const FONT = "12px system-ui, sans-serif";

export function outlineRow(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  o: number[],
  shift: Vec3,
) {
  ctx.beginPath();
  if (o[0] === ARC_ROW)
    polylinePath(
      ctx,
      p,
      curvePoints(o).map((q) => add(q, shift)),
    );
  else {
    const world = rowWorld(o);
    world[12] += shift[0];
    world[13] += shift[1];
    world[14] += shift[2];
    const [min, max] = rowBounds(o);
    boxPath(ctx, p, world, min, max);
  }
  ctx.stroke();
}

export function arcCurve(
  f: GridFrame,
  a: Vec3,
  b: Vec3,
  headDirection: number,
  tailDirection: number,
): Vec3[] {
  const len = Math.min(2.5, 0.5 * length(sub(b, a)));
  const [hx, hy] = unitDir(headDirection);
  const [tx, ty] = unitDir(tailDirection);
  const c1 = add(a, gridPoint(f, hx * len, hy * len, 0));
  const c2 = sub(b, gridPoint(f, tx * len, ty * len, 0));
  const pts: Vec3[] = [];
  for (let i = 0; i <= 24; i++) {
    const t = i / 24,
      u = 1 - t;
    pts.push(
      add(
        add(scale(a, u * u * u), scale(c1, 3 * u * u * t)),
        add(scale(c2, 3 * u * t * t), scale(b, t * t * t)),
      ),
    );
  }
  return pts;
}

export function drawLink(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  points: Vec3[],
  tail: Vec3,
  label: string,
  color: string | null,
) {
  ctx.strokeStyle = color ?? "rgba(255,255,255,0.5)";
  ctx.lineWidth = 2;
  ctx.setLineDash([6, 4]);
  ctx.beginPath();
  polylinePath(ctx, p, points);
  ctx.stroke();
  ctx.setLineDash([]);
  const tip = p.project(tail);
  if (tip[2] > 0.01) {
    ctx.beginPath();
    ctx.arc(tip[0], tip[1], 6, 0, Math.PI * 2);
    ctx.stroke();
    ctx.font = FONT;
    ctx.fillStyle = color ?? "rgba(255,255,255,0.7)";
    ctx.fillText(label, tip[0] + 10, tip[1] - 8);
  }
}

export function drawMoveLabel(
  ctx: CanvasRenderingContext2D,
  text: string,
  at: [number, number] | null,
) {
  ctx.font = FONT;
  ctx.fillStyle = MOVE;
  if (at) ctx.fillText(text, at[0] + 14, at[1] - 10);
}

const BOX_FACES: [number, number, number, number][] = [
  [0, 1, 3, 2],
  [4, 5, 7, 6],
  [0, 1, 5, 4],
  [2, 3, 7, 6],
  [0, 2, 6, 4],
  [1, 3, 7, 5],
];

export function drawSelectionBox(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  world: Mat4,
  min: Vec3,
  max: Vec3,
) {
  const corners: Vec3[] = [];
  for (let i = 0; i < 8; i++)
    corners.push(
      transformPoint(world, [
        i & 1 ? max[0] : min[0],
        i & 2 ? max[1] : min[1],
        i & 4 ? max[2] : min[2],
      ]),
    );
  ctx.fillStyle = "rgba(58, 160, 255, 0.10)";
  for (const [a, b, c, d] of BOX_FACES) {
    ctx.beginPath();
    if (polygonPath(ctx, p, [corners[a], corners[b], corners[c], corners[d]]))
      ctx.fill();
  }
  ctx.strokeStyle = BLUE;
  ctx.lineWidth = 2;
  ctx.beginPath();
  boxPath(ctx, p, world, min, max);
  ctx.stroke();
}
