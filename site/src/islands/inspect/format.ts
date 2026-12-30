import type { Cut } from "../../app/anticheat/cuts.ts";

export function clock(seconds: number): string {
  const whole = Math.max(0, seconds);
  const minutes = Math.floor(whole / 60);
  return `${minutes}:${(whole - minutes * 60).toFixed(2).padStart(5, "0")}`;
}

export const millimetres = (value: number): string =>
  Math.abs(value) >= 100
    ? `${(value / 10).toFixed(1)} cm`
    : `${value.toFixed(1)} mm`;

export const degrees = (value: number): string => `${value.toFixed(1)}°`;

// Clockwise from up, for the game's cut directions; null: a dot.
export function arrowTurn(direction: number): number | null {
  return [0, 180, -90, 90, -45, 45, -135, 135][direction] ?? null;
}

const LANES = ["left", "middle left", "middle right", "right"];
const LAYERS = ["bottom", "middle", "top"];
const KINDS = {
  note: "Note",
  bomb: "Bomb",
  chain: "Chain",
  link: "Chain link",
};

export function placeOf(cut: Cut): string {
  const note = cut.note;
  if (!note) return "A note the map doesn't have";
  const lane = LANES[note.line];
  const layer = LAYERS[note.layer];
  const color = note.kind === "bomb" ? "" : note.color ? "right " : "left ";
  const where = lane && layer ? `, ${lane} lane, ${layer} row` : "";
  return `${KINDS[note.kind]} for the ${color || "either "}saber${where}`.replace(
    "Bomb for the either saber",
    "Bomb",
  );
}

// A row's one figure: what it is sorted or listed by.
export function gapText(cut: Cut): string {
  if (cut.kind === "miss") return "Missed";
  if (cut.kind === "bomb") return "Bomb hit";
  if (!cut.blade) return "Not measured";
  const { gap } = cut.blade;
  return gap > 0
    ? `${millimetres(gap)} outside`
    : `${millimetres(-gap)} inside`;
}
