// The characters Teko-Medium SDF lacks, drawn by the system's fonts in the order BSML makes them its fallbacks (the
// browser's own fallback after them). Emoji come out as their silhouette: the score's single colour.

const FAMILIES = [
  "Segoe UI",
  "Segoe UI Emoji",
  "Segoe UI Symbol",
  "Segoe UI Historic",
  "Microsoft Sans Serif",
  "Microsoft Himalaya",
  "Microsoft JhengHei UI",
  "Microsoft New Tai Lue",
  "Microsoft PhagsPa",
  "Microsoft Tai Le",
  "Microsoft YaHei UI",
  "Microsoft Yi Baiti",
  "Gadugi",
  "Nirmala UI",
  "Malgun Gothic",
  "SimSun",
]
  .map((name) => `"${name}"`)
  .concat(["system-ui", "sans-serif"])
  .join(", ");
// a code point no font has: what a missing character looks like
const UNASSIGNED = 0x10fffd;
const MARGIN = 2;

type Context2D = OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D;

interface Raster {
  left: number;
  top: number;
  width: number;
  height: number;
  advance: number;
  coverage: Uint8Array;
}

function context(width: number, height: number): Context2D | null {
  if (typeof OffscreenCanvas !== "undefined")
    return new OffscreenCanvas(width, height).getContext("2d", {
      willReadFrequently: true,
    });
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas.getContext("2d", { willReadFrequently: true });
}

function draw(text: string, em: number): Raster | null {
  const probe = context(1, 1);
  if (!probe) return null;
  probe.font = `${em}px ${FAMILIES}`;
  const m = probe.measureText(text);
  const left = Math.floor(-m.actualBoundingBoxLeft) - MARGIN;
  const top = Math.ceil(m.actualBoundingBoxAscent) + MARGIN;
  const width = Math.ceil(m.actualBoundingBoxRight) + MARGIN - left;
  const height = top - Math.floor(-m.actualBoundingBoxDescent) + MARGIN;
  const empty = { left: 0, top: 0, width: 0, height: 0 };
  if (!(width > MARGIN * 2 && height > MARGIN * 2))
    return { ...empty, advance: m.width, coverage: new Uint8Array(0) };
  const ctx = context(width, height);
  if (!ctx) return null;
  ctx.font = probe.font;
  ctx.fillStyle = "#fff";
  ctx.fillText(text, -left, top);
  const rgba = ctx.getImageData(0, 0, width, height).data;
  const coverage = new Uint8Array(width * height);
  for (let i = 0; i < coverage.length; i++) coverage[i] = rgba[i * 4 + 3];
  return { left, top, width, height, advance: m.width, coverage };
}

function same(a: Raster, b: Raster): boolean {
  return (
    a.left === b.left &&
    a.top === b.top &&
    a.width === b.width &&
    a.height === b.height &&
    a.advance === b.advance &&
    a.coverage.every((v, i) => v === b.coverage[i])
  );
}

const unassigned = new Map<number, Raster | null>();

// [left, top, width, height, advance, coverage] at em pixels per em, y up from the pen; null: no font has it
export function fallbackGlyph(code: number, em: number): unknown[] | null {
  if (!unassigned.has(em))
    unassigned.set(em, draw(String.fromCodePoint(UNASSIGNED), em));
  const missing = unassigned.get(em);
  const glyph = draw(String.fromCodePoint(code), em);
  if (!glyph || (missing && same(glyph, missing))) return null;
  const { left, top, width, height, advance, coverage } = glyph;
  return [left, top, width, height, advance, coverage];
}

// [ascent, descent (negative), cap, mean, line height] at em pixels per em; null: no canvas
export function fallbackLines(em: number): number[] | null {
  const ctx = context(1, 1);
  if (!ctx) return null;
  ctx.font = `${em}px ${FAMILIES}`;
  const cap = ctx.measureText("H");
  const mean = ctx.measureText("x");
  const ascent = cap.fontBoundingBoxAscent ?? em * 0.8;
  const descent = cap.fontBoundingBoxDescent ?? em * 0.2;
  return [
    ascent,
    -descent,
    cap.actualBoundingBoxAscent,
    mean.actualBoundingBoxAscent,
    ascent + descent,
  ];
}
