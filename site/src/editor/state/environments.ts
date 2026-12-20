import environments from "../environments.json";

export interface EnvGroup {
  id: number;
  count: number;
  name: string;
  kinds: ("color" | "rotation" | "translation" | "fx")[];
  rotation: string[];
  translation: { axis: string; limits: [number, number] }[];
  fx: string[];
}

export interface EnvInfo {
  scene: string;
  system: "none" | "v2-basic" | "v3-groups";
  boost: boolean;
  basicEvents: number[];
  lightTypes: number[];
  ringTypes: number[];
  laserSpeedTypes: number[];
  specialTypes: Record<string, string[]>;
  groups: EnvGroup[];
  // gamma RGBA: sabers, obstacle, lights 0 / 1 and their boosts
  colors?: Record<string, [number, number, number, number]>;
}

export const ENVIRONMENTS = environments as unknown as Record<string, EnvInfo>;

export const ENVIRONMENT_COLORS = JSON.stringify(
  Object.fromEntries(
    Object.entries(ENVIRONMENTS).map(([name, e]) => [
      name,
      { boost: e.boost, colors: e.colors ?? null },
    ]),
  ),
);
