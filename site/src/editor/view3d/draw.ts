import {
  transformPoint,
  type Mat4,
  type Projector,
  type Vec3,
} from "./math.ts";

const BOX_EDGES: [number, number][] = [
  [0, 1],
  [2, 3],
  [4, 5],
  [6, 7],
  [0, 2],
  [1, 3],
  [4, 6],
  [5, 7],
  [0, 4],
  [1, 5],
  [2, 6],
  [3, 7],
];

function boxCorners(world: Mat4, min: Vec3, max: Vec3): Vec3[] {
  const out: Vec3[] = [];
  for (let i = 0; i < 8; i++)
    out.push(
      transformPoint(world, [
        i & 1 ? max[0] : min[0],
        i & 2 ? max[1] : min[1],
        i & 4 ? max[2] : min[2],
      ]),
    );
  return out;
}

function segmentPath(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  a: Vec3,
  b: Vec3,
) {
  const seg = p.segment(a, b);
  if (!seg) return;
  ctx.moveTo(seg[0], seg[1]);
  ctx.lineTo(seg[2], seg[3]);
}

export function polylinePath(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  points: Vec3[],
) {
  for (let i = 0; i + 1 < points.length; i++)
    segmentPath(ctx, p, points[i], points[i + 1]);
}

export function boxPath(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  world: Mat4,
  min: Vec3,
  max: Vec3,
) {
  const corners = boxCorners(world, min, max);
  for (const [i, j] of BOX_EDGES) segmentPath(ctx, p, corners[i], corners[j]);
}

// rows [group or instance, element or node, world x16, min x3, max x3]
export function strokeBoxRows(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  rows: Iterable<number[]>,
) {
  ctx.beginPath();
  for (const row of rows)
    boxPath(
      ctx,
      p,
      row.slice(2, 18),
      row.slice(18, 21) as Vec3,
      row.slice(21, 24) as Vec3,
    );
  ctx.stroke();
}

// false when a corner is behind the camera
export function polygonPath(
  ctx: CanvasRenderingContext2D,
  p: Projector,
  points: Vec3[],
): boolean {
  const q = points.map((w) => p.project(w));
  if (q.some((c) => c[2] <= 0.01)) return false;
  ctx.beginPath();
  q.forEach((c, i) => (i ? ctx.lineTo(c[0], c[1]) : ctx.moveTo(c[0], c[1])));
  ctx.closePath();
  return true;
}
