const DENOMINATORS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];
const MIXED = /^(\d+(?:\.\d+)?)\s*(?:\+|\s|\()\s*(\d+)\s*\/\s*(\d+)\s*\)?$/;
const FRACTION = /^(\d+)\s*\/\s*(\d+)$/;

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

export function parseBeat(text: string): number | null {
  const t = text.trim();
  if (!t) return null;
  const mixed = t.match(MIXED);
  if (mixed && +mixed[3] > 0)
    return Math.floor(+mixed[1]) + +mixed[2] / +mixed[3];
  const fraction = t.match(FRACTION);
  if (fraction && +fraction[2] > 0) return +fraction[1] / +fraction[2];
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}
