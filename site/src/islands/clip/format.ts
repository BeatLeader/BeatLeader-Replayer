// The Clip tool's numbers as shown.

export const clamp = (x: number, lo = 0, hi = 1) =>
  Math.max(lo, Math.min(hi, x));

// a fraction as a CSS length
export const percent = (x: number) => (x * 100).toFixed(3) + "%";

// 83.25 -> "1:23.3"
export function clock(t: number): string {
  const tenths = Math.round(Math.max(0, t) * 10);
  const s = (tenths % 600) / 10;
  return `${Math.floor(tenths / 600)}:${s.toFixed(1).padStart(4, "0")}`;
}

// 83.25 -> "1m23s"
export function stamp(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}m${String(s % 60).padStart(2, "0")}s`;
}

export function bytes(n: number): string {
  return n < 1048576
    ? `${Math.max(1, Math.round(n / 1024))} KB`
    : `${(n / 1048576).toFixed(1)} MB`;
}
