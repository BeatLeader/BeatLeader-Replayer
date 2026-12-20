import { editorWasm } from "../wasm.ts";

export interface SongImage {
  // frames per second
  rate: number;
  bins: number;
  frames: number;
  // frame-major, 0..255
  data: Uint8Array;
  tiles: HTMLCanvasElement[];
}

const TILE = 4096;

// magma
const STOPS = [
  [0, 0, 4],
  [28, 16, 68],
  [79, 18, 123],
  [129, 37, 129],
  [181, 54, 122],
  [229, 80, 100],
  [251, 135, 97],
  [254, 194, 135],
  [252, 253, 191],
];
const LUT = (() => {
  const lut = new Uint8Array(256 * 3);
  for (let v = 0; v < 256; v++) {
    const t = (v / 255) * (STOPS.length - 1);
    const i = Math.min(STOPS.length - 2, Math.floor(t));
    const f = t - i;
    for (let c = 0; c < 3; c++)
      lut[v * 3 + c] = Math.round(
        STOPS[i][c] + (STOPS[i + 1][c] - STOPS[i][c]) * f,
      );
  }
  return lut;
})();

export async function songImage(
  samples: Float32Array,
  sampleRate: number,
): Promise<SongImage> {
  const Editor = await editorWasm();
  const spec = Editor.spectrogram(samples, sampleRate);
  const { rate, bins } = spec;
  const data = spec.data;
  spec.free();
  const frames = Math.floor(data.length / bins);
  const tiles: HTMLCanvasElement[] = [];
  for (let start = 0; start < frames; start += TILE) {
    const width = Math.min(TILE, frames - start);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = bins;
    const ctx = canvas.getContext("2d")!;
    const image = ctx.createImageData(width, bins);
    const px = image.data;
    for (let x = 0; x < width; x++) {
      const frame = (start + x) * bins;
      for (let b = 0; b < bins; b++) {
        const v = data[frame + b];
        const o = ((bins - 1 - b) * width + x) * 4;
        px[o] = LUT[v * 3];
        px[o + 1] = LUT[v * 3 + 1];
        px[o + 2] = LUT[v * 3 + 2];
        px[o + 3] = 255;
      }
    }
    ctx.putImageData(image, 0, 0);
    tiles.push(canvas);
  }
  return { rate, bins, frames, data, tiles };
}

// frame i is centred on i / rate
export function drawSongImage(
  ctx: CanvasRenderingContext2D,
  img: SongImage,
  x0: number,
  x1: number,
  t0: number,
  t1: number,
  y: number,
  h: number,
) {
  if (x1 <= x0 || t1 <= t0) return;
  const perSecond = (x1 - x0) / (t1 - t0);
  const f0 = Math.max(0, t0 * img.rate + 0.5);
  const f1 = Math.min(img.frames, t1 * img.rate + 0.5);
  for (let k = Math.floor(f0 / TILE); k * TILE < f1; k++) {
    const tile = img.tiles[k];
    if (!tile) break;
    const s0 = Math.max(f0, k * TILE);
    const s1 = Math.min(f1, k * TILE + tile.width);
    if (s1 <= s0) continue;
    const d0 = x0 + ((s0 - 0.5) / img.rate - t0) * perSecond;
    const d1 = x0 + ((s1 - 0.5) / img.rate - t0) * perSecond;
    ctx.drawImage(tile, s0 - k * TILE, 0, s1 - s0, img.bins, d0, y, d1 - d0, h);
  }
}
