// The free camera's pose in the panel: metres, and degrees up and to the right.
import type { CameraPose } from "../../app/settings/camera.ts";
import type { RowBase } from "./panel.ts";

const DEGREES_PER_RADIAN = 180 / Math.PI;
const METRE_DECIMALS = 2;
const DEGREE_DECIMALS = 1;

export interface FreeCameraPoseRow extends RowBase {
  inputId: string;
  part: keyof CameraPose;
  sliderMin: number;
  sliderMax: number;
  step: number;
  defaultValue: number;
  unit: "m" | "°";
}

export const FREE_CAMERA_POSE_ROWS: FreeCameraPoseRow[] = [
  {
    inputId: "freeCameraX",
    part: "px",
    label: "X position",
    title: "How far left (-) or right (+) of the middle the camera sits.",
    sliderMin: -5,
    sliderMax: 5,
    step: 0.05,
    defaultValue: 0,
    unit: "m",
  },
  {
    inputId: "freeCameraY",
    part: "py",
    label: "Y position",
    title: "How high above the floor the camera sits.",
    sliderMin: 0,
    sliderMax: 5,
    step: 0.05,
    defaultValue: 1.75,
    unit: "m",
  },
  {
    inputId: "freeCameraZ",
    part: "pz",
    label: "Z position",
    title: "How far behind (+) or in front of (-) the player the camera sits.",
    sliderMin: -5,
    sliderMax: 5,
    step: 0.05,
    defaultValue: 2,
    unit: "m",
  },
  {
    inputId: "freeCameraPitch",
    part: "rx",
    label: "X rotation",
    title: "Tilt the camera up or down.",
    sliderMin: -90,
    sliderMax: 90,
    step: 1,
    defaultValue: 0,
    unit: "°",
  },
  {
    inputId: "freeCameraYaw",
    part: "ry",
    label: "Y rotation",
    title: "Turn the camera left or right.",
    sliderMin: -180,
    sliderMax: 180,
    step: 1,
    defaultValue: 0,
    unit: "°",
  },
];

function rounded(value: number, decimals: number): number {
  const scale = 10 ** decimals;
  return Math.round(value * scale) / scale;
}

function wrappedDegrees(degrees: number): number {
  return Math.abs(degrees) > 180
    ? rounded(degrees - 360 * Math.round(degrees / 360), DEGREE_DECIMALS)
    : degrees;
}

export function displayedPoseValue(
  part: keyof CameraPose,
  value: number,
): number {
  switch (part) {
    case "rx":
      return rounded(value * DEGREES_PER_RADIAN, DEGREE_DECIMALS);
    case "ry":
      return wrappedDegrees(
        rounded(-value * DEGREES_PER_RADIAN, DEGREE_DECIMALS),
      );
    default:
      return rounded(value, METRE_DECIMALS);
  }
}

export function poseFromDisplayed(
  part: keyof CameraPose,
  displayed: number,
): CameraPose {
  switch (part) {
    case "rx":
      return { rx: displayed / DEGREES_PER_RADIAN };
    case "ry":
      return { ry: 0 - displayed / DEGREES_PER_RADIAN };
    default:
      return { [part]: displayed };
  }
}
