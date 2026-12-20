import { boxPath, polygonPath, polylinePath } from "./draw.ts";
import { add, length, scale, sub, type Projector, type Vec3 } from "./math.ts";
import {
  ARC_ROW,
  curvePoints,
  gridPoint,
  LAYER_Y,
  LINE,
  lineX,
  rowBounds,
  rowWorld,
  unitDir,
  type GridFrame,
} from "./note-grid.ts";

export const RED = "#ff4a5c";
export const BLUE = "#3aa0ff";
export const MOVE = "#ffd60a";
const FONT = "12px system-ui, sans-serif";

export type Ghost =
  | {
      tool: "wall";
      from: number;
      to: number;
      span: [number, number];
      length: number;
    }
  | { tool: "bomb"; cell: [number, number] }
  | { tool: "red" | "blue"; cell: [number, number]; direction: number };

export function drawGrid(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  f: GridFrame,
  label: string,
) {
  const line = (a: Vec3, b: Vec3) => {
    const pa = p.project(a),
      pb = p.project(b);
    if (pa[2] <= 0.01 || pb[2] <= 0.01) return;
    ctx.moveTo(pa[0], pa[1]);
    ctx.lineTo(pb[0], pb[1]);
  };
  const square = (cx: number, cy: number, half: number) => {
    const c = [
      gridPoint(f, cx - half, cy - half, f.cutZ),
      gridPoint(f, cx + half, cy - half, f.cutZ),
      gridPoint(f, cx + half, cy + half, f.cutZ),
      gridPoint(f, cx - half, cy + half, f.cutZ),
    ];
    for (let i = 0; i < 4; i++) line(c[i], c[(i + 1) % 4]);
  };
  ctx.lineWidth = 1;
  ctx.strokeStyle = "rgba(255,255,255,0.28)";
  ctx.beginPath();
  for (let y = 0; y < 3; y++)
    for (let x = 0; x < 4; x++) square(lineX(x), LAYER_Y[y] + f.jumpY, 0.25);
  ctx.stroke();
  ctx.strokeStyle = "rgba(255,255,255,0.5)";
  ctx.beginPath();
  const x0 = lineX(0) - 0.3,
    x1 = lineX(3) + 0.3;
  const y0 = LAYER_Y[0] - 0.3 + f.jumpY,
    y1 = LAYER_Y[2] + 0.3 + f.jumpY;
  line(gridPoint(f, x0, y0, f.cutZ), gridPoint(f, x1, y0, f.cutZ));
  line(gridPoint(f, x1, y0, f.cutZ), gridPoint(f, x1, y1, f.cutZ));
  line(gridPoint(f, x1, y1, f.cutZ), gridPoint(f, x0, y1, f.cutZ));
  line(gridPoint(f, x0, y1, f.cutZ), gridPoint(f, x0, y0, f.cutZ));
  ctx.stroke();
  const at = p.project(gridPoint(f, x0, y1 + 0.08, f.cutZ));
  if (at[2] > 0.01) {
    ctx.font = FONT;
    ctx.fillStyle = "rgba(255,255,255,0.8)";
    ctx.fillText(label, at[0], at[1]);
  }
}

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

export function drawGhost(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  f: GridFrame,
  ghost: Ghost,
) {
  if (ghost.tool === "wall") {
    const [wy, h] = ghost.span;
    const bottom = 0.1 + wy * LINE + f.jumpY;
    const top = Math.min(3.1 + f.jumpY, bottom + h * LINE);
    const xa = lineX(ghost.from) - 0.3,
      xb = lineX(ghost.to) + 0.3;
    ctx.fillStyle = "rgba(255,80,80,0.18)";
    ctx.strokeStyle = "rgba(255,120,120,0.9)";
    ctx.lineWidth = 1.5;
    for (const z of [f.cutZ, f.cutZ + ghost.length]) {
      if (
        polygonPath(ctx, p, [
          gridPoint(f, xa, bottom, z),
          gridPoint(f, xb, bottom, z),
          gridPoint(f, xb, top, z),
          gridPoint(f, xa, top, z),
        ])
      ) {
        ctx.fill();
        ctx.stroke();
      }
    }
    return;
  }
  const [x, y] = ghost.cell;
  const cx = lineX(x),
    cy = LAYER_Y[y] + f.jumpY;
  const center = gridPoint(f, cx, cy, f.cutZ);
  if (ghost.tool === "bomb") {
    const c = p.project(center);
    const r = 0.2 / p.pixelSize(center);
    if (c[2] <= 0.01) return;
    ctx.fillStyle = "rgba(60,60,60,0.6)";
    ctx.strokeStyle = "rgba(230,230,230,0.9)";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.arc(c[0], c[1], r, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    return;
  }
  const color = ghost.tool === "red" ? RED : BLUE;
  const h = 0.22;
  if (
    !polygonPath(ctx, p, [
      gridPoint(f, cx - h, cy - h, f.cutZ),
      gridPoint(f, cx + h, cy - h, f.cutZ),
      gridPoint(f, cx + h, cy + h, f.cutZ),
      gridPoint(f, cx - h, cy + h, f.cutZ),
    ])
  )
    return;
  ctx.fillStyle = color + "66";
  ctx.strokeStyle = color;
  ctx.lineWidth = 2;
  ctx.fill();
  ctx.stroke();
  const dir = ghost.direction;
  ctx.fillStyle = "rgba(255,255,255,0.95)";
  if (dir >= 0 && dir < 8) {
    const [nx, ny] = unitDir(dir);
    const tip = gridPoint(f, cx + nx * 0.17, cy + ny * 0.17, f.cutZ);
    const left = gridPoint(
      f,
      cx + nx * 0.02 - ny * 0.12,
      cy + ny * 0.02 + nx * 0.12,
      f.cutZ,
    );
    const right = gridPoint(
      f,
      cx + nx * 0.02 + ny * 0.12,
      cy + ny * 0.02 - nx * 0.12,
      f.cutZ,
    );
    if (polygonPath(ctx, p, [tip, left, right])) ctx.fill();
  } else {
    const c = p.project(center);
    ctx.beginPath();
    ctx.arc(c[0], c[1], 0.06 / p.pixelSize(center), 0, Math.PI * 2);
    ctx.fill();
  }
}
