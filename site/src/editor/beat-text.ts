export { parseBeat } from "../lib/beat-parse.ts";

const DENOMINATORS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];

const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);

export function beatFraction(b: number): string {
  if (!Number.isFinite(b) || b <= 0) return "1/1";
  const frac = b - Math.floor(b + 1e-4);
  if (Math.abs(frac) < 1e-3) return "1/1";
  for (const d of DENOMINATORS) {
    const k = Math.round(frac * d);
    if (Math.abs(frac - k / d) >= 2e-3) continue;
    if (k === 0 || k === d) return "1/1";
    const g = gcd(k, d);
    return `${k / g}/${d / g}`;
  }
  return "—";
}
