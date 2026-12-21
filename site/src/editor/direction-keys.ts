export const DIRECTION_KEYS: Record<string, number> = {
  w: 0,
  s: 1,
  a: 2,
  d: 3,
  q: 4,
  e: 5,
  z: 6,
  c: 7,
  x: 8,
};

export const CARDINAL_KEYS = new Set(["w", "a", "s", "d"]);

const DIAGONALS: [string, string, number][] = [
  ["w", "a", 4],
  ["w", "d", 5],
  ["s", "a", 6],
  ["s", "d", 7],
];

export const diagonalOf = (held: Set<string>): number | null =>
  DIAGONALS.find(([a, b]) => held.has(a) && held.has(b))?.[2] ?? null;
