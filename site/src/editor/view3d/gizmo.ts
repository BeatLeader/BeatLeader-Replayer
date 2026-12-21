import {
  add,
  axisAngle,
  cross,
  dot,
  normalize,
  quatMul,
  rayLineParam,
  rayPlane,
  rotate,
  scale,
  sub,
  type Projector,
  type Quat,
  type Vec3,
} from "./math.ts";

export type GizmoMode = "translate" | "rotate" | "scale";
export type GizmoSpace = "world" | "local";

export interface Pose {
  position: Vec3;
  rotation: Quat;
  scale: Vec3;
}

export interface FieldRow {
  label: string;
  unit: string;
  value: Vec3;
  step: number;
}

export type Handle =
  | { type: "axis"; axis: number }
  | { type: "plane"; axis: number }
  | { type: "center" }
  | { type: "ring"; axis: number }
  | { type: "view" };

export interface GizmoDrag {
  handle: Handle;
  start: Pose;
  axes: [Vec3, Vec3, Vec3];
  param: number;
  point: Vec3;
  screen: [number, number];
  normal: Vec3;
}

export const SNAP_MOVE = 0.1;
export const SNAP_ANGLE = 15;
export const SNAP_SCALE = 0.1;

const COLORS = ["#e5484d", "#46a758", "#3e8ef7"];
const ACTIVE = "#ffd60a";
const UNIT: [Vec3, Vec3, Vec3] = [
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
];

const same = (a: Handle | null, b: Handle | null) =>
  !!a &&
  !!b &&
  a.type === b.type &&
  ("axis" in a ? a.axis : -1) === ("axis" in b ? b.axis : -1);

function segmentDistance(
  p: [number, number],
  a: [number, number],
  b: [number, number],
) {
  const dx = b[0] - a[0],
    dy = b[1] - a[1];
  const len2 = dx * dx + dy * dy || 1;
  const t = Math.max(
    0,
    Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2),
  );
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
}

function inPolygon(p: [number, number], poly: [number, number][]) {
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i],
      [xj, yj] = poly[j];
    if (
      yi > p[1] !== yj > p[1] &&
      p[0] < ((xj - xi) * (p[1] - yi)) / (yj - yi) + xi
    )
      inside = !inside;
  }
  return inside;
}

const snapTo = (v: number, step: number) => Math.round(v / step) * step;

export class Gizmo {
  mode: GizmoMode = "translate";
  space: GizmoSpace = "world";
  size = 85;
  frame: [Vec3, Vec3, Vec3] | null = null;
  only: boolean[] | null = null;
  free = true;

  #on(k: number) {
    return !this.only || this.only[k];
  }

  axes(pose: Pose): [Vec3, Vec3, Vec3] {
    if (this.frame) return this.frame;
    if (this.space === "world" && this.mode !== "scale") return UNIT;
    return [
      rotate(pose.rotation, [1, 0, 0]),
      rotate(pose.rotation, [0, 1, 0]),
      rotate(pose.rotation, [0, 0, 1]),
    ];
  }

  #length(p: Projector, pose: Pose) {
    return this.size * p.pixelSize(pose.position);
  }

  #ring(p: Projector, pose: Pose, axis: Vec3, radius: number) {
    const u = normalize(
      Math.abs(axis[1]) < 0.9 ? cross(axis, [0, 1, 0]) : cross(axis, [1, 0, 0]),
    );
    const v = cross(axis, u);
    const pts: [number, number, number][] = [];
    for (let i = 0; i <= 64; i++) {
      const a = (i / 64) * Math.PI * 2;
      const w = add(
        pose.position,
        add(scale(u, Math.cos(a) * radius), scale(v, Math.sin(a) * radius)),
      );
      pts.push(p.project(w));
    }
    return pts;
  }

  #planeQuad(
    p: Projector,
    pose: Pose,
    axes: [Vec3, Vec3, Vec3],
    k: number,
    len: number,
  ) {
    const a = axes[(k + 1) % 3],
      b = axes[(k + 2) % 3];
    const lo = len * 0.22,
      hi = len * 0.42;
    return [
      [lo, lo],
      [hi, lo],
      [hi, hi],
      [lo, hi],
    ].map(([s, t]) => {
      const q = p.project(add(pose.position, add(scale(a, s), scale(b, t))));
      return [q[0], q[1]] as [number, number];
    });
  }

  hit(p: Projector, x: number, y: number, pose: Pose): Handle | null {
    const o = p.project(pose.position);
    if (o[2] <= 0.01) return null;
    const m: [number, number] = [x, y];
    const len = this.#length(p, pose);
    const axes = this.axes(pose);
    if (
      this.free &&
      Math.hypot(x - o[0], y - o[1]) < 9 &&
      this.mode !== "rotate"
    )
      return { type: "center" };
    if (this.mode === "rotate") {
      const viewRing = Math.hypot(x - o[0], y - o[1]);
      let best: Handle | null = null;
      let bestD = 7;
      for (let k = 0; k < 3; k++) {
        if (!this.#on(k)) continue;
        const pts = this.#ring(p, pose, axes[k], len);
        for (let i = 1; i < pts.length; i++) {
          if (pts[i][2] <= 0 || pts[i - 1][2] <= 0) continue;
          const d = segmentDistance(
            m,
            [pts[i - 1][0], pts[i - 1][1]],
            [pts[i][0], pts[i][1]],
          );
          if (d < bestD) {
            bestD = d;
            best = { type: "ring", axis: k };
          }
        }
      }
      if (best) return best;
      if (this.free && Math.abs(viewRing - this.size * 1.2) < 7)
        return { type: "view" };
      return null;
    }
    for (let k = 0; k < 3; k++) {
      if (!this.#on(k)) continue;
      const e = p.project(add(pose.position, scale(axes[k], len)));
      if (e[2] <= 0) continue;
      if (segmentDistance(m, [o[0], o[1]], [e[0], e[1]]) < 7)
        return { type: "axis", axis: k };
    }
    if (this.mode === "translate" && this.free)
      for (let k = 0; k < 3; k++)
        if (inPolygon(m, this.#planeQuad(p, pose, axes, k, len)))
          return { type: "plane", axis: k };
    return null;
  }

  spots(p: Projector, pose: Pose, h: Handle): [number, number][] {
    const o = p.project(pose.position);
    if (o[2] <= 0.01 || (h.type !== "ring" && h.type !== "axis")) return [];
    const len = this.#length(p, pose);
    const axis = this.axes(pose)[h.axis];
    let points: [number, number, number][] = [];
    if (h.type === "ring")
      points = this.#ring(p, pose, axis, len)
        .filter((q) => q[2] > 0)
        .sort((a, b) => a[2] - b[2]);
    else {
      const e = p.project(add(pose.position, scale(axis, len)));
      if (e[2] > 0)
        points = [0.75, 0.6, 0.9, 0.45].map((t) => [
          o[0] + (e[0] - o[0]) * t,
          o[1] + (e[1] - o[1]) * t,
          0,
        ]);
    }
    const near = [
      [0, 0],
      [3, 0],
      [-3, 0],
      [0, 3],
      [0, -3],
    ];
    return points
      .filter(([x, y]) =>
        near.every(([dx, dy]) => same(this.hit(p, x + dx, y + dy, pose), h)),
      )
      .map(([x, y]) => [x, y]);
  }

  begin(
    p: Projector,
    x: number,
    y: number,
    handle: Handle,
    pose: Pose,
  ): GizmoDrag | null {
    const [origin, dir] = p.ray(x, y);
    const axes = this.axes(pose);
    const forward = normalize(sub(pose.position, p.camera.position));
    const drag: GizmoDrag = {
      handle,
      start: {
        position: [...pose.position],
        rotation: [...pose.rotation],
        scale: [...pose.scale],
      },
      axes,
      param: 0,
      point: [...pose.position],
      screen: [x, y],
      normal: forward,
    };
    if (handle.type === "axis")
      drag.param = rayLineParam(origin, dir, pose.position, axes[handle.axis]);
    else if (
      handle.type === "plane" ||
      handle.type === "ring" ||
      handle.type === "center" ||
      handle.type === "view"
    ) {
      const normal =
        handle.type === "plane" || handle.type === "ring"
          ? axes[handle.axis]
          : forward;
      const t = rayPlane(origin, dir, pose.position, normal);
      if (t === null && handle.type !== "ring" && handle.type !== "view")
        return null;
      if (t !== null) drag.point = add(origin, scale(dir, t));
    }
    return drag;
  }

  move(
    p: Projector,
    x: number,
    y: number,
    drag: GizmoDrag,
    snap: boolean,
  ): Pose {
    const [origin, dir] = p.ray(x, y);
    const { start, axes, handle } = drag;
    const out: Pose = {
      position: [...start.position],
      rotation: [...start.rotation],
      scale: [...start.scale],
    };
    const o = p.project(start.position);
    if (this.mode === "translate") {
      if (handle.type === "axis") {
        let d =
          rayLineParam(origin, dir, start.position, axes[handle.axis]) -
          drag.param;
        if (snap) d = snapTo(d, SNAP_MOVE);
        out.position = add(start.position, scale(axes[handle.axis], d));
      } else if (handle.type === "plane" || handle.type === "center") {
        const normal =
          handle.type === "plane" ? axes[handle.axis] : drag.normal;
        const t = rayPlane(origin, dir, start.position, normal);
        if (t === null) return out;
        let delta = sub(add(origin, scale(dir, t)), drag.point);
        if (snap)
          delta =
            handle.type === "plane"
              ? [1, 2]
                  .map((i) => axes[(handle.axis + i) % 3])
                  .reduce<Vec3>(
                    (acc, a) =>
                      add(acc, scale(a, snapTo(dot(delta, a), SNAP_MOVE))),
                    [0, 0, 0],
                  )
              : (delta.map((c) => snapTo(c, SNAP_MOVE)) as Vec3);
        out.position = add(start.position, delta);
      }
      return out;
    }
    if (this.mode === "rotate") {
      const axis = handle.type === "ring" ? axes[handle.axis] : drag.normal;
      let angle: number;
      const t = rayPlane(origin, dir, start.position, axis);
      const facing = Math.abs(
        dot(normalize(sub(start.position, p.camera.position)), axis),
      );
      if (t !== null && facing > 0.15) {
        const v0 = sub(drag.point, start.position);
        const v1 = sub(add(origin, scale(dir, t)), start.position);
        angle = Math.atan2(dot(axis, cross(v0, v1)), dot(v0, v1));
      } else {
        angle = ((x - drag.screen[0] - (y - drag.screen[1])) / this.size) * 1.5;
      }
      let deg = (angle * 180) / Math.PI;
      if (snap) deg = snapTo(deg, SNAP_ANGLE);
      out.rotation = quatMul(
        axisAngle(axis, (deg * Math.PI) / 180),
        start.rotation,
      );
      return out;
    }
    if (handle.type === "axis") {
      const k = handle.axis;
      const len = this.#length(p, start);
      const s = rayLineParam(origin, dir, start.position, axes[k]);
      let v = start.scale[k] * (1 + (s - drag.param) / len);
      if (snap) v = snapTo(v, SNAP_SCALE);
      out.scale[k] = v;
    } else if (handle.type === "center") {
      const d0 = Math.hypot(drag.screen[0] - o[0], drag.screen[1] - o[1]) || 1;
      const f = 1 + (Math.hypot(x - o[0], y - o[1]) - d0) / this.size;
      out.scale = start.scale.map((c) =>
        snap ? snapTo(c * f, SNAP_SCALE) : c * f,
      ) as Vec3;
    }
    return out;
  }

  draw(
    ctx: CanvasRenderingContext2D,
    p: Projector,
    pose: Pose,
    hover: Handle | null,
    drag: GizmoDrag | null,
  ) {
    const o = p.project(pose.position);
    if (o[2] <= 0.01) return;
    const len = this.#length(p, pose);
    const axes = drag ? drag.axes : this.axes(pose);
    const active = drag ? drag.handle : hover;
    const color = (h: Handle, k: number) =>
      same(h, active) ? ACTIVE : COLORS[k];
    ctx.save();
    ctx.lineCap = "round";
    if (this.mode === "rotate") {
      ctx.strokeStyle = "rgba(255,255,255,0.25)";
      ctx.lineWidth = 1;
      if (this.free) {
        ctx.beginPath();
        ctx.arc(o[0], o[1], this.size, 0, Math.PI * 2);
        ctx.stroke();
      }
      for (let k = 0; k < 3; k++) {
        if (!this.#on(k)) continue;
        const pts = this.#ring(p, pose, axes[k], len);
        ctx.strokeStyle = color({ type: "ring", axis: k }, k);
        ctx.lineWidth = same({ type: "ring", axis: k }, active) ? 3.5 : 2.5;
        ctx.beginPath();
        let pen = false;
        for (const q of pts) {
          if (q[2] <= 0) {
            pen = false;
            continue;
          }
          if (pen) ctx.lineTo(q[0], q[1]);
          else ctx.moveTo(q[0], q[1]);
          pen = true;
        }
        ctx.stroke();
      }
      ctx.strokeStyle = same({ type: "view" }, active)
        ? ACTIVE
        : "rgba(255,255,255,0.75)";
      ctx.lineWidth = 2;
      if (this.free) {
        ctx.beginPath();
        ctx.arc(o[0], o[1], this.size * 1.2, 0, Math.PI * 2);
        ctx.stroke();
      }
      if (drag) {
        const s = drag.screen;
        ctx.setLineDash([4, 4]);
        ctx.strokeStyle = "rgba(255,255,255,0.6)";
        ctx.beginPath();
        ctx.moveTo(o[0], o[1]);
        ctx.lineTo(s[0], s[1]);
        ctx.stroke();
      }
      ctx.restore();
      return;
    }
    if (this.mode === "translate" && this.free)
      for (let k = 0; k < 3; k++) {
        const quad = this.#planeQuad(p, pose, axes, k, len);
        const h: Handle = { type: "plane", axis: k };
        ctx.fillStyle = same(h, active)
          ? "rgba(255,214,10,0.55)"
          : COLORS[k] + "55";
        ctx.beginPath();
        quad.forEach((q, i) =>
          i ? ctx.lineTo(q[0], q[1]) : ctx.moveTo(q[0], q[1]),
        );
        ctx.closePath();
        ctx.fill();
      }
    const ends = axes.map((a) => p.project(add(pose.position, scale(a, len))));
    const order = [0, 1, 2].sort((a, b) => ends[b][2] - ends[a][2]);
    for (const k of order) {
      const e = ends[k];
      if (e[2] <= 0 || !this.#on(k)) continue;
      const h: Handle = { type: "axis", axis: k };
      ctx.strokeStyle = ctx.fillStyle = color(h, k);
      ctx.lineWidth = same(h, active) ? 3.5 : 2.5;
      ctx.beginPath();
      ctx.moveTo(o[0], o[1]);
      ctx.lineTo(e[0], e[1]);
      ctx.stroke();
      const dx = e[0] - o[0],
        dy = e[1] - o[1];
      const l = Math.hypot(dx, dy) || 1;
      const ux = dx / l,
        uy = dy / l;
      ctx.beginPath();
      if (this.mode === "translate") {
        ctx.moveTo(e[0] + ux * 12, e[1] + uy * 12);
        ctx.lineTo(e[0] - uy * 5, e[1] + ux * 5);
        ctx.lineTo(e[0] + uy * 5, e[1] - ux * 5);
      } else ctx.rect(e[0] - 5, e[1] - 5, 10, 10);
      ctx.fill();
    }
    const c: Handle = { type: "center" };
    ctx.strokeStyle = same(c, active) ? ACTIVE : "rgba(255,255,255,0.9)";
    ctx.lineWidth = 2;
    ctx.beginPath();
    if (this.mode === "scale") ctx.rect(o[0] - 6, o[1] - 6, 12, 12);
    else ctx.arc(o[0], o[1], this.free ? 6 : 3, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();
  }
}
