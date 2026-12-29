// The Hit scores editor's previews: the engine's TextMeshPro layouts (crates/bsr-shell-hud tmp_text) in a 2D canvas.
// The SDF becomes coverage as TextMesh Pro's shader makes it (edge at 0.5 - weight), one alpha atlas per weight.

import { TmpText } from "../../../app/pkg/bsr_web.js";
import {
  fallbackGlyph,
  fallbackLines,
} from "../../../app/hud/fallback-glyphs.ts";
import { imagePixels, type Pixels } from "../../../app/hud/text-atlas.ts";
import type { TextOptions } from "../../../app/hud/hit-scores.ts";

export type { TextOptions };

export interface PreviewAssets {
  text: TmpText;
  // the atlases start this many texels above the font's (HSV's %d arrows sit in a band above it)
  vOffset: number;
  normal: HTMLCanvasElement;
  bold: HTMLCanvasElement;
  // the characters the font lacks (font 1), their own atlases
  fallback: { normal: HTMLCanvasElement; bold: HTMLCanvasElement };
  sprites: { missed: HTMLCanvasElement; bad: HTMLCanvasElement };
}

// TmpText.quads' floats per quad: corners TL, BL, TR, BR, uv, bold, rgb (NaN: the component's), alpha (NaN: 255), solid,
// font
const QUAD = 19;

// TMP's coverage at about one screen pixel per texel: saturate((a - (0.5 - weight)) · 3 + 0.5)
function coverage(a: number, weight: number): number {
  return Math.round(
    Math.min(1, Math.max(0, (a - (0.5 - weight)) * 3 + 0.5)) * 255,
  );
}

function putPatches(assets: PreviewAssets) {
  const { text, fallback } = assets;
  for (const [x, y, width, height, sdf] of text.take_patches()) {
    for (const bold of [false, true]) {
      const canvas = bold ? fallback.bold : fallback.normal;
      const weight = text.weight(bold, 1);
      const ctx = canvas.getContext("2d")!;
      const img = ctx.createImageData(width, height);
      for (let i = 0; i < width * height; i++) {
        img.data[i * 4] = img.data[i * 4 + 1] = img.data[i * 4 + 2] = 255;
        img.data[i * 4 + 3] = coverage(sdf[i] / 255, weight);
      }
      ctx.putImageData(img, x, y);
    }
  }
}

let loading: Promise<PreviewAssets> | null = null;

export function loadPreviewFont(): Promise<PreviewAssets> {
  loading ??= (async () => {
    const [json, sdf, missed, bad]: [string, Pixels, Pixels, Pixels] =
      await Promise.all([
        fetch("assets/hitscores/teko-medium-sdf.json").then((r) => r.text()),
        imagePixels("assets/hitscores/teko-medium-sdf.png"),
        imagePixels("assets/hitscores/missed-note.png"),
        imagePixels("assets/hitscores/bad-cut-note.png"),
      ]);
    const text = new TmpText(json);
    const [arrowsX, arrowsY, arrowsW, arrowsH] = text.arrows_place();
    const arrows = text.arrows_alpha();
    const vOffset = Math.max(0, -arrowsY);
    const atlas = (weight: number) => {
      const c = document.createElement("canvas");
      c.width = sdf.width;
      c.height = sdf.height + vOffset;
      const ctx = c.getContext("2d")!;
      const img = ctx.createImageData(c.width, c.height);
      const put = (i: number, a: number) => {
        img.data[i * 4] = img.data[i * 4 + 1] = img.data[i * 4 + 2] = 255;
        img.data[i * 4 + 3] = coverage(a, weight);
      };
      for (let i = 0; i < sdf.width * sdf.height; i++)
        put(i + vOffset * c.width, sdf.data[i * 4 + 3] / 255);
      for (let y = 0; y < arrowsH; y++)
        for (let x = 0; x < arrowsW; x++)
          put(
            (y + arrowsY + vOffset) * c.width + arrowsX + x,
            arrows[y * arrowsW + x] / 255,
          );
      ctx.putImageData(img, 0, 0);
      return c;
    };
    const sprite = (p: Pixels) => {
      const c = document.createElement("canvas");
      c.width = p.width;
      c.height = p.height;
      const ctx = c.getContext("2d")!;
      const img = ctx.createImageData(p.width, p.height);
      img.data.set(p.data);
      ctx.putImageData(img, 0, 0);
      return c;
    };
    const [fallbackWidth, fallbackHeight] = text.fallback_size();
    const fallbackAtlas = () => {
      const c = document.createElement("canvas");
      c.width = fallbackWidth;
      c.height = fallbackHeight;
      return c;
    };
    text.set_glyph_source(fallbackLines, fallbackGlyph);
    const assets = {
      text,
      vOffset,
      normal: atlas(text.weight(false, 0)),
      bold: atlas(text.weight(true, 0)),
      fallback: { normal: fallbackAtlas(), bold: fallbackAtlas() },
      sprites: { missed: sprite(missed), bad: sprite(bad) },
    };
    putPatches(assets);
    return assets;
  })().catch((e) => {
    loading = null;
    throw e;
  });
  return loading;
}

const tmp = document.createElement("canvas");

function clearCanvas(
  canvas: HTMLCanvasElement,
  background: string | null,
): CanvasRenderingContext2D {
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  if (background) {
    ctx.fillStyle = background;
    ctx.fillRect(0, 0, canvas.width, canvas.height);
  }
  return ctx;
}

interface Fit {
  maxScale?: number;
  pad?: number;
  background?: string | null;
}

// Centred in the canvas; rgb: the component's colour (0..1, alpha), opts: the text's options. Returns px per metre.
export function drawText(
  canvas: HTMLCanvasElement,
  assets: PreviewAssets,
  text: string,
  rgb: number[],
  opts: TextOptions,
  { maxScale = 520, pad = 6, background = null }: Fit = {},
): number {
  const ctx = clearCanvas(canvas, background);
  const q = assets.text.quads(text, opts.hsv, opts.richText, opts.style);
  putPatches(assets);
  if (!q.length) return 0;
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (let i = 0; i < q.length; i += QUAD) {
    for (let p = i; p < i + 8; p += 2) {
      x0 = Math.min(x0, q[p]);
      x1 = Math.max(x1, q[p]);
      y0 = Math.min(y0, q[p + 1]);
      y1 = Math.max(y1, q[p + 1]);
    }
  }
  const W = canvas.width;
  const H = canvas.height;
  const scale = Math.min(
    maxScale,
    (W - pad * 2) / Math.max(1e-6, x1 - x0),
    (H - pad * 2) / Math.max(1e-6, y1 - y0),
  );
  const cx = W / 2 - ((x0 + x1) / 2) * scale;
  const cy = H / 2 + ((y0 + y1) / 2) * scale;
  const P = (p: [number, number]) => [cx + p[0] * scale, cy - p[1] * scale];
  const byte = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * 255);
  const base = [byte(rgb[0]), byte(rgb[1]), byte(rgb[2])];
  const fa = byte(rgb[3] === undefined ? 1 : rgb[3]);
  const tctx = tmp.getContext("2d")!;
  for (let i = 0; i < q.length; i += QUAD) {
    const c = Number.isNaN(q[i + 13])
      ? base
      : [q[i + 13], q[i + 14], q[i + 15]];
    const a = Math.min(fa, Number.isNaN(q[i + 16]) ? 255 : q[i + 16]) / 255;
    if (a <= 0) continue;
    const [tl, bl, tr] = [
      P([q[i], q[i + 1]]),
      P([q[i + 2], q[i + 3]]),
      P([q[i + 4], q[i + 5]]),
    ];
    const fill = `rgba(${c[0]},${c[1]},${c[2]},${a})`;
    if (q[i + 17]) {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.fillStyle = fill;
      ctx.beginPath();
      ctx.moveTo(tl[0], tl[1]);
      ctx.lineTo(tr[0], tr[1]);
      ctx.lineTo(tr[0] + bl[0] - tl[0], tr[1] + bl[1] - tl[1]);
      ctx.lineTo(bl[0], bl[1]);
      ctx.fill();
      continue;
    }
    const [u0, v0, u1, v1] = [q[i + 8], q[i + 9], q[i + 10], q[i + 11]];
    const sw = Math.max(1, Math.ceil(u1 - u0));
    const sh = Math.max(1, Math.ceil(v1 - v0));
    if (tmp.width < sw || tmp.height < sh) {
      tmp.width = Math.max(tmp.width, sw);
      tmp.height = Math.max(tmp.height, sh);
    }
    tctx.globalCompositeOperation = "source-over";
    tctx.clearRect(0, 0, sw, sh);
    const fallback = q[i + 18] > 0;
    const atlases = fallback ? assets.fallback : assets;
    tctx.drawImage(
      q[i + 12] ? atlases.bold : atlases.normal,
      u0,
      v0 + (fallback ? 0 : assets.vOffset || 0),
      u1 - u0,
      v1 - v0,
      0,
      0,
      u1 - u0,
      v1 - v0,
    );
    tctx.globalCompositeOperation = "source-in";
    tctx.fillStyle = fill;
    tctx.fillRect(0, 0, sw, sh);
    ctx.setTransform(
      tr[0] - tl[0],
      tr[1] - tl[1],
      bl[0] - tl[0],
      bl[1] - tl[1],
      tl[0],
      tl[1],
    );
    ctx.drawImage(tmp, 0, 0, u1 - u0, v1 - v0, 0, 0, 1, 1);
  }
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  return scale;
}

// The game's MISS / X sprite, centred.
export function drawSprite(
  canvas: HTMLCanvasElement,
  assets: PreviewAssets,
  name: "missed" | "bad",
  { background = null }: { background?: string | null } = {},
) {
  const ctx = clearCanvas(canvas, background);
  const img = assets.sprites[name];
  const s = Math.min(
    (canvas.width - 12) / img.width,
    (canvas.height - 12) / img.height,
  );
  ctx.drawImage(
    img,
    (canvas.width - img.width * s) / 2,
    (canvas.height - img.height * s) / 2,
    img.width * s,
    img.height * s,
  );
}
