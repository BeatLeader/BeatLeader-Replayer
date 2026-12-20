import { COLOR_NAMES } from "./keys.ts";

// event values: 0 off; 1–4 blue, 5–8 red, 9–12 white (on / flash / fade / transition); rotation 0–7: -60° … 60°
export type Effect = "on" | "flash" | "fade" | "transition" | "off";
export const EFFECTS: [Effect, string, string][] = [
  ["on", "On", "The lights come on"],
  ["flash", "Flash", "A bright flash that settles"],
  ["fade", "Fade", "A flash that fades out"],
  ["transition", "Transition", "The previous event blends into this one"],
  ["off", "Off", "The lights go off"],
];

export type Use = "light" | "speed" | "ring" | "rotation" | "other";

export interface LaneTypes {
  lightTypes: number[];
  ringTypes: number[];
  laserSpeedTypes: number[];
}

export function useOf(env: LaneTypes | null | undefined, type: number): Use {
  if (env ? env.lightTypes.includes(type) : [0, 1, 2, 3, 4].includes(type))
    return "light";
  if (env ? env.laserSpeedTypes.includes(type) : type === 12 || type === 13)
    return "speed";
  if (env ? env.ringTypes.includes(type) : type === 8 || type === 9)
    return "ring";
  if (type === 14 || type === 15) return "rotation";
  return "other";
}

const BASE = [5, 1, 9];

// color: 0 red, 1 blue, 2 white
export function lightValue(color: number, effect: Effect): number {
  if (effect === "off") return 0;
  return (
    (BASE[color] ?? 1) +
    Math.max(
      0,
      EFFECTS.findIndex(([e]) => e === effect),
    )
  );
}

// null: a value the game does not read as a light
export function lightOf(
  value: number,
): { color: number; effect: Effect } | null {
  if (value === 0) return { color: 0, effect: "off" };
  if (!Number.isInteger(value) || value < 1 || value > 12) return null;
  const color = value <= 4 ? 1 : value <= 8 ? 0 : 2;
  return { color, effect: EFFECTS[(value - 1) % 4][0] };
}

export const ROTATION_ANGLES = [-60, -45, -30, -15, 15, 30, 45, 60];

export const angleOf = (value: number): number | null =>
  ROTATION_ANGLES[value] ?? null;

export function angleValue(angle: number): number {
  let best = 0;
  ROTATION_ANGLES.forEach((a, i) => {
    if (Math.abs(a - angle) < Math.abs(ROTATION_ANGLES[best] - angle)) best = i;
  });
  return best;
}

export function eventText(
  env: LaneTypes | null | undefined,
  type: number,
  value: number,
  brightness = 1,
): string {
  switch (useOf(env, type)) {
    case "light": {
      const l = lightOf(value);
      if (!l) return `value ${value}`;
      if (l.effect === "off") return "off";
      const name = EFFECTS.find(([e]) => e === l.effect)![1].toLowerCase();
      return `${COLOR_NAMES[l.color]} ${name} · brightness ${+brightness.toFixed(2)}`;
    }
    case "speed":
      return `speed ${value}`;
    case "rotation": {
      const a = angleOf(value);
      return a === null ? `value ${value}` : `${a}°`;
    }
    case "ring":
      return "trigger";
    default:
      return `value ${value}`;
  }
}
