// The map preview's difficulty names and colours, and the difficulty picker's columns.
import { normalizeDifficulty, DIFFICULTIES } from "../load/query.ts";

const NAMES: Record<string, string> = { ExpertPlus: "Expert+" };
export const DIFFICULTY_COLORS: Record<string, string> = {
  Easy: "#3cb371",
  Normal: "#59b0f4",
  Hard: "#ff6347",
  Expert: "#bf2a42",
  ExpertPlus: "#8f48db",
};

export function difficultyName(d: string | null | undefined): string {
  const n: string | null = normalizeDifficulty(d);
  return (n && NAMES[n]) || n || d || "";
}

export interface DifficultySet {
  characteristic: string;
  difficulties: { difficulty: string; label?: string | null }[];
}

// Every difficulty the sets have, normalized, in the game's order; unknown names after them in first-seen order.
export function pickerColumns(
  sets: DifficultySet[] | null | undefined,
): string[] {
  const seen: string[] = [];
  for (const set of sets || []) {
    for (const d of set.difficulties || []) {
      const n: string = normalizeDifficulty(d.difficulty) || d.difficulty;
      if (!seen.includes(n)) seen.push(n);
    }
  }
  const order: string[] = DIFFICULTIES;
  const rank = (n: string) =>
    order.includes(n) ? order.indexOf(n) : order.length;
  return seen
    .map((n, i) => [n, i] as const)
    .sort((a, b) => rank(a[0]) - rank(b[0]) || a[1] - b[1])
    .map((x) => x[0]);
}
