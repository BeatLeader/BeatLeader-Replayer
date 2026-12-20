// columns and rows count from 1 (the files count from 0)
export const COLUMNS = ["1 (left)", "2", "3", "4 (right)"];
export const ROWS = ["1 (bottom)", "2 (middle)", "3 (top)"];
export const DIRECTIONS = [
  "up",
  "down",
  "left",
  "right",
  "up-left",
  "up-right",
  "down-left",
  "down-right",
  "dot (any)",
];

// the 3 x 3 direction pad: [direction, glyph, key]
export const DIRECTION_PAD: [number, string, string][] = [
  [4, "↖", "Q"],
  [0, "↑", "W"],
  [5, "↗", "E"],
  [2, "←", "A"],
  [8, "•", "X"],
  [3, "→", "D"],
  [6, "↙", "Z"],
  [1, "↓", "S"],
  [7, "↘", "C"],
];

export const place = (x: number, y: number) => `column ${x + 1}, row ${y + 1}`;

const EASING_FAMILIES = [
  "quad",
  "sine",
  "cubic",
  "quart",
  "quint",
  "expo",
  "circ",
  "back",
  "elastic",
  "bounce",
];
// light event easing ids (-1 = none, 0 = linear, 1..30 = in / out / in-out per family, 100..102 Beat Saber's own)
export const EASING_IDS = [
  -1,
  0,
  ...Array.from({ length: 30 }, (_, i) => i + 1),
  100,
  101,
  102,
];
export function easingName(id: number): string {
  if (id < 0) return "none";
  if (id === 0) return "linear";
  if (id >= 1 && id <= 30)
    return `${["in", "out", "in-out"][(id - 1) % 3]} ${EASING_FAMILIES[Math.floor((id - 1) / 3)]}`;
  return (
    {
      100: "in-out back (BS)",
      101: "in-out elastic (BS)",
      102: "in-out bounce (BS)",
    }[id] ?? `easing ${id}`
  );
}

export const ARROWS = ["↑", "↓", "←", "→", "↖", "↗", "↙", "↘", "•"];

// the game's names where they differ from the scene's words
const ENVIRONMENT_NAMES: Record<string, string> = {
  BritneyEnvironment: "Britney Spears",
  DefaultEnvironment: "The First",
  Dragons2Environment: "Dragons 2.0",
  GridEnvironment: "Cube",
  Halloween2026Environment: "Ghastly",
  Halloween2Environment: "Spoooky",
  HalloweenEnvironment: "Spooky",
  HipHopEnvironment: "Hip Hop Mixtape",
  LinkinPark2Environment: "Linkin Park 2.0",
  Monstercat2Environment: "Monstercat 2.0",
  Panic2Environment: "Panic 2.0",
  PyroEnvironment: "Fall Out Boy",
};

export function environmentTitle(scene: string): string {
  if (!scene) return "";
  return (
    ENVIRONMENT_NAMES[scene] ??
    scene
      .replace(/Environment$/, "")
      .replace(/([a-z])([A-Z0-9])/g, "$1 $2")
      .replace(/([A-Z])([A-Z][a-z])/g, "$1 $2")
  );
}

const CHARACTERISTICS: Record<string, string> = {
  OneSaber: "One Saber",
  NoArrows: "No Arrows",
  "360Degree": "360°",
  "90Degree": "90°",
};

export const characteristicName = (c: string) => CHARACTERISTICS[c] ?? c;
export const difficultyLabel = (d: string) =>
  d === "ExpertPlus" ? "Expert+" : d;

export function difficultyName(characteristic: string, difficulty: string) {
  const d = difficultyLabel(difficulty);
  return characteristic === "Standard"
    ? d
    : `${characteristicName(characteristic)} ${d}`;
}

export const objectName = (id: string) =>
  (id.split(/[/.]/).pop() || id).replace(/^\[\d+\]/, "") || id;
