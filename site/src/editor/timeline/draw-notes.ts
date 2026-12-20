import { SOUND_COLORS, type SoundLink } from "../sound/sounds.ts";
import { selKey } from "../state/model.ts";
import { noteColor, withAlpha } from "./colors.ts";
import {
  cellY,
  clampCol,
  clampLayer,
  outline,
  visible,
  type Frame,
} from "./layout.ts";

const DIRS: [number, number][] = [
  [0, -1],
  [0, 1],
  [-1, 0],
  [1, 0],
  [-1, -1],
  [1, -1],
  [-1, 1],
  [1, 1],
];

export function drawNotes(f: Frame, noteLinks: Map<number, SoundLink>) {
  const { ctx, s, C, grid, from, to, X, w, at, hits } = f;
  const { header: HEADER, lane: LANE, row: ROW } = grid;
  for (let c = 0; c < 4; c++) {
    const y = HEADER + c * LANE;
    ctx.fillStyle = c % 2 ? C.row : C.rowAlt;
    ctx.fillRect(0, y, w, LANE);
    ctx.fillStyle = C.border;
    ctx.fillRect(0, y + LANE - 1, w, 1);
  }
  ctx.font = `10px ${f.font}`;
  ctx.fillStyle = C.faint;
  for (let c = 0; c < 4; c++)
    ctx.fillText(`column ${c + 1}`, 4, HEADER + c * LANE + 9);

  for (const raw of visible(s.lists.wall, from, to, 64)) {
    const o = at("wall", raw);
    const b0 = Math.min(o.b, o.b + o.d);
    const b1 = Math.max(o.b, o.b + o.d);
    if (b1 < from) continue;
    const x0 = X(b0);
    const x1 = Math.max(X(b1), x0 + 3);
    const cols = [Math.min(o.x, o.x + o.w), Math.max(o.x, o.x + o.w) - 1].map(
      clampCol,
    );
    const top = clampLayer(Math.min(2, o.y + o.h - 1));
    const bottom = clampLayer(o.y);
    const y0 = cellY(grid, cols[0], top);
    const y1 = cellY(grid, cols[1], bottom) + ROW;
    ctx.fillStyle = withAlpha(C.wall, o.fake ? 0.09 : 0.22);
    ctx.fillRect(x0, y0, x1 - x0, y1 - y0);
    ctx.strokeStyle = withAlpha(C.wall, 0.67);
    ctx.strokeRect(x0 + 0.5, y0 + 0.5, x1 - x0 - 1, y1 - y0 - 1);
    outline(f, selKey("wall", o.id), x0, y0, x1 - x0, y1 - y0);
    hits.push({ kind: "wall", id: o.id, obj: o, x0, y0, x1, y1 });
  }

  const center = (b: number, x: number, y: number): [number, number] => [
    X(b),
    cellY(grid, x, y) + ROW / 2,
  ];
  for (const raw of visible(s.lists.arc, from, to, 64)) {
    const o = at("arc", raw);
    const [hx, hy] = center(o.b, o.x, o.y);
    const [tx, ty] = center(o.tb, o.tx, o.ty);
    if (tx < 0) continue;
    const sel = s.selection.has(selKey("arc", o.id));
    const dx = (tx - hx) / 3;
    const curve = () => {
      ctx.beginPath();
      ctx.moveTo(hx, hy);
      ctx.bezierCurveTo(hx + dx, hy, tx - dx, ty, tx, ty);
      ctx.stroke();
    };
    if (sel) {
      ctx.strokeStyle = C.select;
      ctx.lineWidth = 6;
      curve();
    }
    ctx.strokeStyle = withAlpha(o.c === 0 ? C.red : C.blue, 0.8);
    ctx.lineWidth = 2.5;
    curve();
    ctx.lineWidth = 1;
    const mx = (hx + tx) / 2;
    const my = (hy + ty) / 2;
    ctx.fillStyle = sel ? C.select : C.text;
    ctx.beginPath();
    ctx.moveTo(mx, my - 4);
    ctx.lineTo(mx + 4, my);
    ctx.lineTo(mx, my + 4);
    ctx.lineTo(mx - 4, my);
    ctx.fill();
    hits.push({
      kind: "arc",
      id: o.id,
      obj: o,
      x0: mx - 5,
      y0: my - 5,
      x1: mx + 5,
      y1: my + 5,
    });
  }
  for (const raw of visible(s.lists.chain, from, to, 64)) {
    const o = at("chain", raw);
    const [hx, hy] = center(o.b, o.x, o.y);
    const [tx, ty] = center(o.tb, o.tx, o.ty);
    if (tx < 0) continue;
    const sel = s.selection.has(selKey("chain", o.id));
    ctx.strokeStyle = noteColor(C, o.c);
    ctx.lineWidth = sel ? 3 : 1.5;
    ctx.beginPath();
    ctx.moveTo(hx, hy);
    ctx.lineTo(tx, ty);
    ctx.stroke();
    ctx.lineWidth = 1;
    ctx.fillStyle = noteColor(C, o.c);
    const n = Math.max(2, o.sc);
    for (let i = 1; i < n; i++) {
      const t = i / (n - 1);
      ctx.fillRect(hx + (tx - hx) * t - 2, hy + (ty - hy) * t - 2, 4, 4);
    }
    if (sel) {
      ctx.strokeStyle = C.select;
      ctx.strokeRect(tx - 5, ty - 5, 10, 10);
    }
    hits.push({
      kind: "chain",
      id: o.id,
      obj: o,
      x0: tx - 6,
      y0: ty - 6,
      x1: tx + 6,
      y1: ty + 6,
    });
  }

  const size = ROW - 3;
  for (const raw of visible(s.lists.bomb, from, to)) {
    const o = at("bomb", raw);
    const x = X(o.b);
    const y = cellY(grid, o.x, o.y) + ROW / 2;
    ctx.fillStyle = C.bomb;
    ctx.strokeStyle = C.bombEdge;
    ctx.beginPath();
    ctx.arc(x, y, size / 2, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    outline(f, selKey("bomb", o.id), x - size / 2, y - size / 2, size, size);
    hits.push({
      kind: "bomb",
      id: o.id,
      obj: o,
      x0: x - size / 2,
      y0: y - size / 2,
      x1: x + size / 2,
      y1: y + size / 2,
    });
  }
  for (const raw of visible(s.lists.note, from, to)) {
    const o = at("note", raw);
    const x = X(o.b) - size / 2;
    const y = cellY(grid, o.x, o.y) + 1.5;
    ctx.globalAlpha = o.fake ? 0.4 : 1;
    ctx.fillStyle = noteColor(C, o.c);
    drawNote(ctx, x + size / 2, y + size / 2, o.d, o.a || 0, size);
    ctx.globalAlpha = 1;
    if (s.pendingHead && s.pendingHead.id === o.id) {
      ctx.strokeStyle = C.text;
      ctx.setLineDash([3, 2]);
      ctx.strokeRect(x - 3, y - 3, size + 6, size + 6);
      ctx.setLineDash([]);
    }
    const link = noteLinks.get(raw.id);
    if (link) {
      ctx.fillStyle = SOUND_COLORS[link.channel];
      ctx.fillRect(x + 1, y + size + 0.5, size - 2, 2);
    }
    outline(f, selKey("note", o.id), x, y, size, size);
    hits.push({
      kind: "note",
      id: o.id,
      obj: o,
      x0: x,
      y0: y,
      x1: x + size,
      y1: y + size,
    });
  }
}

function drawNote(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  d: number,
  a: number,
  size: number,
) {
  const r = size / 2;
  ctx.beginPath();
  if (d < 0 || d >= 8) {
    ctx.arc(x, y, r * 0.6, 0, Math.PI * 2);
    ctx.fill();
    return;
  }
  const [dx, dy] = DIRS[d];
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(Math.atan2(dy, dx) - (a * Math.PI) / 180);
  ctx.moveTo(r, 0);
  ctx.lineTo(-r * 0.05, -r * 0.9);
  ctx.lineTo(-r * 0.05, -r * 0.34);
  ctx.lineTo(-r, -r * 0.34);
  ctx.lineTo(-r, r * 0.34);
  ctx.lineTo(-r * 0.05, r * 0.34);
  ctx.lineTo(-r * 0.05, r * 0.9);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}
