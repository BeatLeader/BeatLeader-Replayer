// The free flat view's camera as the page turns, pans and zooms it. Unity's axes: x right, y up, z ahead of the player.

export type Vector = [number, number, number];

export type Follow = "room" | "head" | "sabers" | "left" | "right" | "cut";

export interface FreeView {
  follow: Follow;
  // metres from what it follows
  offset: Vector;
  // degrees: 0 looks where the player does, 90 to their right
  yaw: number;
  // degrees: 90 looks straight down
  pitch: number;
  // metres from the middle to the top of the canvas
  halfHeight: number;
  // metres drawn in front of the middle and behind it
  depth: number;
}

export type Side = "front" | "back" | "left" | "right" | "top" | "bottom";

// Named by where the viewer stands: from behind the player it looks along with them.
export const SIDES: Record<Side, [yaw: number, pitch: number]> = {
  back: [0, 0],
  front: [180, 0],
  left: [90, 0],
  right: [-90, 0],
  top: [0, 90],
  bottom: [0, -90],
};

export const MIN_HALF_HEIGHT = 0.02;
export const MAX_HALF_HEIGHT = 30;

const ROOM_MIDDLE: Vector = [0, 1.15, 0.6];

export function defaultView(follow: Follow = "room"): FreeView {
  return {
    follow,
    offset: follow === "room" ? [...ROOM_MIDDLE] : [0, 0, 0],
    yaw: 0,
    pitch: 0,
    halfHeight: follow === "room" ? 1.4 : follow === "cut" ? 0.8 : 0.9,
    depth: 30,
  };
}

const radians = (degrees: number) => (degrees * Math.PI) / 180;

// The canvas's right and up in the room (rotation = turn about y, then tilt about x).
export function screenAxes(view: Pick<FreeView, "yaw" | "pitch">): {
  right: Vector;
  up: Vector;
} {
  const [yaw, pitch] = [radians(view.yaw), radians(view.pitch)];
  return {
    right: [Math.cos(yaw), 0, -Math.sin(yaw)],
    up: [
      Math.sin(yaw) * Math.sin(pitch),
      Math.cos(pitch),
      Math.cos(yaw) * Math.sin(pitch),
    ],
  };
}

const moved = (from: Vector, by: Vector, metres: number): Vector => [
  from[0] + by[0] * metres,
  from[1] + by[1] * metres,
  from[2] + by[2] * metres,
];

// Dragged by pixels on a canvas `height` pixels high: what is under the pointer stays under it.
export function panned(
  view: FreeView,
  dx: number,
  dy: number,
  height: number,
): FreeView {
  const metre = (2 * view.halfHeight) / Math.max(1, height);
  const { right, up } = screenAxes(view);
  return {
    ...view,
    offset: moved(moved(view.offset, right, -dx * metre), up, dy * metre),
  };
}

const wrapped = (degrees: number) =>
  ((((degrees + 180) % 360) + 360) % 360) - 180;

export function turned(view: FreeView, dx: number, dy: number): FreeView {
  return {
    ...view,
    yaw: wrapped(view.yaw + dx * 0.3),
    pitch: Math.max(-90, Math.min(90, view.pitch + dy * 0.3)),
  };
}

// `x`, `y`: the pointer from the canvas's middle, in canvas heights (y down). What it points at stays there.
export function zoomed(view: FreeView, factor: number, x = 0, y = 0): FreeView {
  const halfHeight = Math.max(
    MIN_HALF_HEIGHT,
    Math.min(MAX_HALF_HEIGHT, view.halfHeight * factor),
  );
  const change = 2 * (view.halfHeight - halfHeight);
  const { right, up } = screenAxes(view);
  return {
    ...view,
    halfHeight,
    offset: moved(moved(view.offset, right, x * change), up, -y * change),
  };
}
