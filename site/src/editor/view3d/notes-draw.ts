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
export const MOVE = "#3aa0ff";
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
  | {
      tool: "red" | "blue";
      cell: [number, number];
      direction: number;
      angleOffset?: number;
    };

export function drawGrid(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  f: GridFrame,
  label: string,
) {
  // The grid pane and lines are rendered depth-tested in WebGPU so notes pass through them.
  // Draw only the beat/snap label above the top-left corner on the 2D overlay.
  const x0 = lineX(0) - 0.3;
  const y1 = LAYER_Y[2] + 0.25 + f.jumpY;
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
  const rad = ((ghost.angleOffset ?? 0) * Math.PI) / 180;
  const cos = Math.cos(rad);
  const sin = Math.sin(rad);
  const corner = (dx: number, dy: number) =>
    gridPoint(f, cx + dx * cos - dy * sin, cy + dx * sin + dy * cos, f.cutZ);
  if (
    !polygonPath(ctx, p, [
      corner(-h, -h),
      corner(h, -h),
      corner(h, h),
      corner(-h, h),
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
