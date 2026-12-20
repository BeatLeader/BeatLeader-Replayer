// Unity space (left-handed, +z forward), column-major as glam's Mat4; view = the camera's TR inverse
export type Vec3 = [number, number, number];
export type Quat = [number, number, number, number];
export type Mat4 = number[];

export const add = (a: Vec3, b: Vec3): Vec3 => [
  a[0] + b[0],
  a[1] + b[1],
  a[2] + b[2],
];
export const sub = (a: Vec3, b: Vec3): Vec3 => [
  a[0] - b[0],
  a[1] - b[1],
  a[2] - b[2],
];
export const scale = (a: Vec3, k: number): Vec3 => [
  a[0] * k,
  a[1] * k,
  a[2] * k,
];
export const dot = (a: Vec3, b: Vec3) =>
  a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
export const length = (a: Vec3) => Math.hypot(a[0], a[1], a[2]);
export const normalize = (a: Vec3): Vec3 => {
  const l = length(a);
  return l > 0 ? scale(a, 1 / l) : [0, 0, 0];
};
export const mul3 = (a: Vec3, b: Vec3): Vec3 => [
  a[0] * b[0],
  a[1] * b[1],
  a[2] * b[2],
];

export const DEG = Math.PI / 180;

export function quatMul(a: Quat, b: Quat): Quat {
  const [ax, ay, az, aw] = a;
  const [bx, by, bz, bw] = b;
  return [
    aw * bx + ax * bw + ay * bz - az * by,
    aw * by - ax * bz + ay * bw + az * bx,
    aw * bz + ax * by - ay * bx + az * bw,
    aw * bw - ax * bx - ay * by - az * bz,
  ];
}

export const quatConj = (q: Quat): Quat => [-q[0], -q[1], -q[2], q[3]];

function quatNormalize(q: Quat): Quat {
  const l = Math.hypot(q[0], q[1], q[2], q[3]) || 1;
  return [q[0] / l, q[1] / l, q[2] / l, q[3] / l];
}

export function axisAngle(axis: Vec3, radians: number): Quat {
  const [x, y, z] = normalize(axis);
  const s = Math.sin(radians / 2);
  return [x * s, y * s, z * s, Math.cos(radians / 2)];
}

export function rotate(q: Quat, v: Vec3): Vec3 {
  const u: Vec3 = [q[0], q[1], q[2]];
  const t = scale(cross(u, v), 2);
  return add(add(v, scale(t, q[3])), cross(u, t));
}

// Unity's Quaternion.Euler(x, y, z): z first, then x, then y (degrees)
export function euler(e: Vec3): Quat {
  return quatMul(
    quatMul(axisAngle([0, 1, 0], e[1] * DEG), axisAngle([1, 0, 0], e[0] * DEG)),
    axisAngle([0, 0, 1], e[2] * DEG),
  );
}

// Quaternion.eulerAngles: each in [0, 360)
export function toEuler(q: Quat): Vec3 {
  const [x, y, z, w] = quatNormalize(q);
  const sinX = 2 * (w * x - y * z);
  let ex: number, ey: number, ez: number;
  if (Math.abs(sinX) > 0.99999) {
    ex = (Math.sign(sinX) * Math.PI) / 2;
    ey = Math.atan2(-2 * (x * z - w * y), 1 - 2 * (y * y + z * z));
    ez = 0;
  } else {
    ex = Math.asin(sinX);
    ey = Math.atan2(2 * (x * z + w * y), 1 - 2 * (x * x + y * y));
    ez = Math.atan2(2 * (x * y + w * z), 1 - 2 * (x * x + z * z));
  }
  const wrap = (r: number) => {
    const d = r / DEG;
    const m = ((d % 360) + 360) % 360;
    return Math.abs(m - 360) < 1e-6 ? 0 : m;
  };
  return [wrap(ex), wrap(ey), wrap(ez)];
}

// glam Mat4::from_scale_rotation_translation
export function compose(t: Vec3, q: Quat, s: Vec3): Mat4 {
  const [x, y, z, w] = q;
  const x2 = x + x,
    y2 = y + y,
    z2 = z + z;
  const xx = x * x2,
    xy = x * y2,
    xz = x * z2;
  const yy = y * y2,
    yz = y * z2,
    zz = z * z2;
  const wx = w * x2,
    wy = w * y2,
    wz = w * z2;
  return [
    (1 - (yy + zz)) * s[0],
    (xy + wz) * s[0],
    (xz - wy) * s[0],
    0,
    (xy - wz) * s[1],
    (1 - (xx + zz)) * s[1],
    (yz + wx) * s[1],
    0,
    (xz + wy) * s[2],
    (yz - wx) * s[2],
    (1 - (xx + yy)) * s[2],
    0,
    t[0],
    t[1],
    t[2],
    1,
  ];
}

export interface Trs {
  t: Vec3;
  q: Quat;
  s: Vec3;
}

export const det3 = (m: Mat4) =>
  m[0] * (m[5] * m[10] - m[9] * m[6]) -
  m[4] * (m[1] * m[10] - m[9] * m[2]) +
  m[8] * (m[1] * m[6] - m[5] * m[2]);

export function decompose(m: Mat4): Trs {
  let sx = Math.hypot(m[0], m[1], m[2]);
  const sy = Math.hypot(m[4], m[5], m[6]);
  const sz = Math.hypot(m[8], m[9], m[10]);
  if (det3(m) < 0) sx = -sx;
  const r = [
    m[0] / (sx || 1),
    m[1] / (sx || 1),
    m[2] / (sx || 1),
    m[4] / (sy || 1),
    m[5] / (sy || 1),
    m[6] / (sy || 1),
    m[8] / (sz || 1),
    m[9] / (sz || 1),
    m[10] / (sz || 1),
  ];
  return { t: [m[12], m[13], m[14]], q: matToQuat(r), s: [sx, sy, sz] };
}

function matToQuat(r: number[]): Quat {
  const [m00, m10, m20, m01, m11, m21, m02, m12, m22] = r;
  const trace = m00 + m11 + m22;
  let q: Quat;
  if (trace > 0) {
    const s = Math.sqrt(trace + 1) * 2;
    q = [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s];
  } else if (m00 > m11 && m00 > m22) {
    const s = Math.sqrt(1 + m00 - m11 - m22) * 2;
    q = [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s];
  } else if (m11 > m22) {
    const s = Math.sqrt(1 + m11 - m00 - m22) * 2;
    q = [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s];
  } else {
    const s = Math.sqrt(1 + m22 - m00 - m11) * 2;
    q = [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s];
  }
  return quatNormalize(q);
}

export const localPoint = (parent: Trs, p: Vec3): Vec3 =>
  mul3(
    rotate(quatConj(parent.q), sub(p, parent.t)),
    parent.s.map((c) => 1 / (c || 1)) as Vec3,
  );
export const localRotation = (parent: Trs, q: Quat): Quat =>
  quatMul(quatConj(parent.q), q);

function mat4Invert(m: Mat4): Mat4 {
  const inv = new Array(16);
  const [
    a00,
    a01,
    a02,
    a03,
    a10,
    a11,
    a12,
    a13,
    a20,
    a21,
    a22,
    a23,
    a30,
    a31,
    a32,
    a33,
  ] = m;
  const b00 = a00 * a11 - a01 * a10;
  const b01 = a00 * a12 - a02 * a10;
  const b02 = a00 * a13 - a03 * a10;
  const b03 = a01 * a12 - a02 * a11;
  const b04 = a01 * a13 - a03 * a11;
  const b05 = a02 * a13 - a03 * a12;
  const b06 = a20 * a31 - a21 * a30;
  const b07 = a20 * a32 - a22 * a30;
  const b08 = a20 * a33 - a23 * a30;
  const b09 = a21 * a32 - a22 * a31;
  const b10 = a21 * a33 - a23 * a31;
  const b11 = a22 * a33 - a23 * a32;
  let det =
    b00 * b11 - b01 * b10 + b02 * b09 + b03 * b08 - b04 * b07 + b05 * b06;
  if (!det) return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  det = 1 / det;
  inv[0] = (a11 * b11 - a12 * b10 + a13 * b09) * det;
  inv[1] = (a02 * b10 - a01 * b11 - a03 * b09) * det;
  inv[2] = (a31 * b05 - a32 * b04 + a33 * b03) * det;
  inv[3] = (a22 * b04 - a21 * b05 - a23 * b03) * det;
  inv[4] = (a12 * b08 - a10 * b11 - a13 * b07) * det;
  inv[5] = (a00 * b11 - a02 * b08 + a03 * b07) * det;
  inv[6] = (a32 * b02 - a30 * b05 - a33 * b01) * det;
  inv[7] = (a20 * b05 - a22 * b02 + a23 * b01) * det;
  inv[8] = (a10 * b10 - a11 * b08 + a13 * b06) * det;
  inv[9] = (a01 * b08 - a00 * b10 - a03 * b06) * det;
  inv[10] = (a30 * b04 - a31 * b02 + a33 * b00) * det;
  inv[11] = (a21 * b02 - a20 * b04 - a23 * b00) * det;
  inv[12] = (a11 * b07 - a10 * b09 - a12 * b06) * det;
  inv[13] = (a00 * b09 - a01 * b07 + a02 * b06) * det;
  inv[14] = (a31 * b01 - a30 * b03 - a32 * b00) * det;
  inv[15] = (a20 * b03 - a21 * b01 + a22 * b00) * det;
  return inv;
}

export function transformPoint(m: Mat4, p: Vec3): Vec3 {
  return [
    m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
    m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
    m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
  ];
}

export function transformVector(m: Mat4, v: Vec3): Vec3 {
  return [
    m[0] * v[0] + m[4] * v[1] + m[8] * v[2],
    m[1] * v[0] + m[5] * v[1] + m[9] * v[2],
    m[2] * v[0] + m[6] * v[1] + m[10] * v[2],
  ];
}

export interface CameraPose {
  position: Vec3;
  rotation: Quat;
  // vertical, degrees (Unity)
  fov: number;
}

// `aspect`: the engine's, from the canvas' drawing size
export class Projector {
  readonly camera: CameraPose;
  readonly width: number;
  readonly height: number;
  readonly aspect: number;
  readonly view: Mat4;
  readonly f: number;
  constructor(
    camera: CameraPose,
    width: number,
    height: number,
    aspect = width / height,
  ) {
    this.camera = camera;
    this.width = width;
    this.height = height;
    this.aspect = aspect;
    this.view = mat4Invert(
      compose(camera.position, camera.rotation, [1, 1, 1]),
    );
    this.f = 1 / Math.tan((camera.fov * DEG) / 2);
  }

  // [x, y, view depth]; depth <= near: behind the camera
  project(p: Vec3): [number, number, number] {
    const v = transformPoint(this.view, p);
    const aspect = this.aspect;
    const z = Math.max(v[2], 1e-6);
    const nx = ((this.f / aspect) * v[0]) / z;
    const ny = (this.f * v[1]) / z;
    return [
      (nx * 0.5 + 0.5) * this.width,
      (0.5 - ny * 0.5) * this.height,
      v[2],
    ];
  }

  depth(p: Vec3): number {
    return transformPoint(this.view, p)[2];
  }

  segment(
    a: Vec3,
    b: Vec3,
    near = 0.02,
  ): [number, number, number, number] | null {
    const da = this.depth(a),
      db = this.depth(b);
    if (da < near && db < near) return null;
    const cut = (from: Vec3, to: Vec3, df: number, dt: number): Vec3 => {
      const t = (near - df) / (dt - df);
      return [
        from[0] + (to[0] - from[0]) * t,
        from[1] + (to[1] - from[1]) * t,
        from[2] + (to[2] - from[2]) * t,
      ];
    };
    const pa = this.project(da < near ? cut(a, b, da, db) : a);
    const pb = this.project(db < near ? cut(b, a, db, da) : b);
    return [pa[0], pa[1], pb[0], pb[1]];
  }

  ray(x: number, y: number): [Vec3, Vec3] {
    const aspect = this.aspect;
    const nx = (x / this.width) * 2 - 1;
    const ny = 1 - (y / this.height) * 2;
    const d: Vec3 = [(nx * aspect) / this.f, ny / this.f, 1];
    return [this.camera.position, normalize(rotate(this.camera.rotation, d))];
  }

  pixelSize(p: Vec3): number {
    const z = Math.max(this.depth(p), 0.01);
    return (2 * z) / (this.f * this.height);
  }
}

export function rayPlane(
  origin: Vec3,
  dir: Vec3,
  point: Vec3,
  normal: Vec3,
): number | null {
  const d = dot(dir, normal);
  if (Math.abs(d) < 1e-9) return null;
  const t = dot(sub(point, origin), normal) / d;
  return t > 0 ? t : null;
}

export function rayLineParam(
  origin: Vec3,
  dir: Vec3,
  point: Vec3,
  axis: Vec3,
): number {
  const w0 = sub(point, origin);
  const a = dot(axis, axis),
    b = dot(axis, dir),
    c = dot(dir, dir);
  const d = dot(axis, w0),
    e = dot(dir, w0);
  const den = a * c - b * b;
  if (Math.abs(den) < 1e-9) return 0;
  return (b * e - c * d) / den;
}

export function rayBox(
  world: Mat4,
  min: Vec3,
  max: Vec3,
  origin: Vec3,
  dir: Vec3,
): number | null {
  const inv = mat4Invert(world);
  const o = transformPoint(inv, origin);
  const d = transformVector(inv, dir);
  let near = -Infinity,
    far = Infinity;
  for (let k = 0; k < 3; k++) {
    if (Math.abs(d[k]) < 1e-12) {
      if (o[k] < min[k] || o[k] > max[k]) return null;
      continue;
    }
    const a = (min[k] - o[k]) / d[k],
      b = (max[k] - o[k]) / d[k];
    near = Math.max(near, Math.min(a, b));
    far = Math.min(far, Math.max(a, b));
  }
  return near <= far && near > 0 ? near : null;
}
