// Unity Euler (pitch, yaw, 0): positive pitch looks down
import {
  add,
  euler,
  rotate,
  scale,
  sub,
  type CameraPose,
  type Quat,
  type Vec3,
} from "./math.ts";

export type ViewName = "player" | "behind" | "top" | "side";

export const VIEWS: Record<
  ViewName,
  {
    label: string;
    position: Vec3;
    yaw: number;
    pitch: number;
    fov: number;
    key: string;
  }
> = {
  player: {
    label: "Player",
    position: [0, 1.7, 0],
    yaw: 0,
    pitch: 0,
    fov: 70,
    key: "1",
  },
  behind: {
    label: "Behind",
    position: [0, 2.4, -3.2],
    yaw: 0,
    pitch: 12,
    fov: 60,
    key: "2",
  },
  top: {
    label: "Top",
    position: [0, 13, 7],
    yaw: 0,
    pitch: 89.9,
    fov: 60,
    key: "3",
  },
  side: {
    label: "Side",
    position: [-9, 1.4, 7],
    yaw: 90,
    pitch: 0,
    fov: 60,
    key: "4",
  },
};

const LOOK = 0.25;
const ORBIT = 0.35;
const FLY_SPEED = 4;

export interface CameraFields {
  x: number;
  y: number;
  z: number;
  yaw: number;
  pitch: number;
  fov: number;
}

export class EditCamera {
  position: Vec3 = [...VIEWS.behind.position];
  yaw = VIEWS.behind.yaw;
  pitch = VIEWS.behind.pitch;
  fov = VIEWS.behind.fov;
  focus = 6;
  revision = 0;

  rotation(): Quat {
    return euler([this.pitch, this.yaw, 0]);
  }

  forward(): Vec3 {
    return rotate(this.rotation(), [0, 0, 1]);
  }

  right(): Vec3 {
    return rotate(this.rotation(), [1, 0, 0]);
  }

  up(): Vec3 {
    return rotate(this.rotation(), [0, 1, 0]);
  }

  pose(): CameraPose {
    return {
      position: [...this.position],
      rotation: this.rotation(),
      fov: this.fov,
    };
  }

  // [x, y, z, qx, qy, qz, qw, fov]
  packed(): Float32Array {
    const q = this.rotation();
    return Float32Array.from([...this.position, ...q, this.fov]);
  }

  fields(): CameraFields {
    const [x, y, z] = this.position;
    return { x, y, z, yaw: this.yaw, pitch: this.pitch, fov: this.fov };
  }

  setFields(f: Partial<CameraFields>) {
    const [x, y, z] = this.position;
    this.position = [f.x ?? x, f.y ?? y, f.z ?? z];
    if (f.yaw !== undefined) this.yaw = f.yaw;
    if (f.pitch !== undefined) this.pitch = clampPitch(f.pitch);
    if (f.fov !== undefined) this.fov = Math.max(10, Math.min(150, f.fov));
    this.revision++;
  }

  adopt(state: number[]) {
    if (state.length < 8) return;
    const q: Quat = [state[3], state[4], state[5], state[6]];
    const f = rotate(q, [0, 0, 1]);
    this.position = [state[0], state[1], state[2]];
    this.yaw = (Math.atan2(f[0], f[2]) * 180) / Math.PI;
    this.pitch = clampPitch(
      (Math.asin(Math.max(-1, Math.min(1, -f[1]))) * 180) / Math.PI,
    );
    this.fov = state[7] || 60;
    this.revision++;
  }

  view(name: ViewName) {
    const v = VIEWS[name];
    this.position = [...v.position];
    this.yaw = v.yaw;
    this.pitch = v.pitch;
    this.fov = v.fov;
    this.focus = name === "top" ? 12 : name === "side" ? 9 : 6;
    this.revision++;
  }

  lookAt(p: Vec3) {
    const d = sub(p, this.position);
    const len = Math.hypot(d[0], d[1], d[2]);
    if (len < 1e-4) return;
    this.yaw = (Math.atan2(d[0], d[2]) * 180) / Math.PI;
    this.pitch = clampPitch((Math.asin(-d[1] / len) * 180) / Math.PI);
    this.focus = len;
    this.revision++;
  }

  frame(p: Vec3, distance = this.focus) {
    this.focus = Math.max(0.5, distance);
    this.position = sub(p, scale(this.forward(), this.focus));
    this.revision++;
  }

  pivot(): Vec3 {
    return add(this.position, scale(this.forward(), this.focus));
  }

  orbit(dx: number, dy: number) {
    const pivot = this.pivot();
    this.yaw += dx * ORBIT;
    this.pitch = clampPitch(this.pitch + dy * ORBIT);
    this.position = sub(pivot, scale(this.forward(), this.focus));
    this.revision++;
  }

  pan(dx: number, dy: number, metresPerPixel: number) {
    const move = add(
      scale(this.right(), -dx * metresPerPixel),
      scale(this.up(), dy * metresPerPixel),
    );
    this.position = add(this.position, move);
    this.revision++;
  }

  dolly(steps: number) {
    const pivot = this.pivot();
    const k = Math.pow(1.15, steps);
    this.focus = Math.max(0.3, Math.min(400, this.focus * k));
    this.position = sub(pivot, scale(this.forward(), this.focus));
    this.revision++;
  }

  look(dx: number, dy: number) {
    this.yaw += dx * LOOK;
    this.pitch = clampPitch(this.pitch + dy * LOOK);
    this.revision++;
  }

  fly(dt: number, keys: Set<string>, fast: boolean) {
    const v: Vec3 = [
      (keys.has("d") ? 1 : 0) - (keys.has("a") ? 1 : 0),
      (keys.has("e") ? 1 : 0) - (keys.has("q") ? 1 : 0),
      (keys.has("w") ? 1 : 0) - (keys.has("s") ? 1 : 0),
    ];
    if (!v[0] && !v[1] && !v[2]) return;
    const speed = FLY_SPEED * (fast ? 4 : 1) * dt;
    const move = add(
      add(scale(this.right(), v[0] * speed), scale([0, 1, 0], v[1] * speed)),
      scale(this.forward(), v[2] * speed),
    );
    this.position = add(this.position, move);
    this.revision++;
  }
}

function clampPitch(p: number) {
  return Math.max(-89.9, Math.min(89.9, p));
}
