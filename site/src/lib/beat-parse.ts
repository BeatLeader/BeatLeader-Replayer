const MIXED = /^(\d+(?:\.\d+)?)\s*(?:\+|\s|\()\s*(\d+)\s*\/\s*(\d+)\s*\)?$/;
const FRACTION = /^(\d+)\s*\/\s*(\d+)$/;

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
