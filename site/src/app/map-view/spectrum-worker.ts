// The map view's song spectrogram: mono PCM to an RGBA picture, a Hann-windowed FFT per column in dB, log-spaced rows.

export interface SpectrumRequest {
  serial: number;
  pcm: Float32Array;
  rate: number;
  columns: number;
  rows: number;
  size: number;
  floorDb: number;
}

export interface SpectrumAnswer {
  serial: number;
  rgba: Uint8ClampedArray<ArrayBuffer>;
  columns: number;
  rows: number;
  ms: number;
}

type Rgba = readonly number[];

const RAMP: [number, Rgba][] = [
  [0.0, [12, 11, 20, 0]],
  [0.3, [64, 34, 120, 150]],
  [0.55, [142, 84, 233, 210]],
  [0.8, [232, 49, 125, 240]],
  [1.0, [255, 214, 232, 255]],
];

function ramp(v: number): Rgba {
  if (v <= 0) return RAMP[0][1];
  for (let i = 1; i < RAMP.length; i++) {
    const [b, cb] = RAMP[i];
    if (v <= b) {
      const [a, ca] = RAMP[i - 1];
      const f = (v - a) / (b - a);
      return ca.map((x, k) => x + (cb[k] - x) * f);
    }
  }
  return RAMP[RAMP.length - 1][1];
}

// In-place radix-2 FFT, length a power of two.
function fft(
  re: Float32Array,
  im: Float32Array,
  cos: Float32Array,
  sin: Float32Array,
) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      let t = re[i];
      re[i] = re[j];
      re[j] = t;
      t = im[i];
      im[i] = im[j];
      im[j] = t;
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const half = len >> 1;
    const step = n / len;
    for (let i = 0; i < n; i += len) {
      for (let k = 0; k < half; k++) {
        const c = cos[k * step];
        const s = sin[k * step];
        const a = i + k;
        const b = a + half;
        const tr = re[b] * c + im[b] * s;
        const ti = im[b] * c - re[b] * s;
        re[b] = re[a] - tr;
        im[b] = im[a] - ti;
        re[a] += tr;
        im[a] += ti;
      }
    }
  }
}

// Pairs averaged (a light low-pass before the decimation) above 32 kHz.
export function halve(
  pcm: Float32Array,
  rate: number,
): { pcm: Float32Array; rate: number } {
  if (rate <= 32000) return { pcm, rate };
  const n = pcm.length >> 1;
  const out = new Float32Array(n);
  for (let i = 0; i < n; i++) out[i] = 0.5 * (pcm[2 * i] + pcm[2 * i + 1]);
  return { pcm: out, rate: rate / 2 };
}

export function spectrogram(
  pcm: Float32Array,
  rate: number,
  columns: number,
  rows: number,
  size = 2048,
  floorDb = 70,
): Uint8ClampedArray<ArrayBuffer> {
  const cos = new Float32Array(size / 2);
  const sin = new Float32Array(size / 2);
  for (let k = 0; k < size / 2; k++) {
    cos[k] = Math.cos((2 * Math.PI * k) / size);
    sin[k] = Math.sin((2 * Math.PI * k) / size);
  }
  const hann = new Float32Array(size);
  for (let i = 0; i < size; i++)
    hann[i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (size - 1));
  const lo = 40;
  const hi = Math.min(11000, rate / 2);
  const binHz = rate / size;
  const edges: number[] = [];
  for (let r = 0; r <= rows; r++)
    edges.push(
      Math.max(
        1,
        Math.min(
          size / 2 - 1,
          Math.round((lo * Math.pow(hi / lo, r / rows)) / binHz),
        ),
      ),
    );
  const re = new Float32Array(size);
  const im = new Float32Array(size);
  const power = new Float32Array(columns * rows);
  let peak = 1e-12;
  const span = pcm.length;
  for (let c = 0; c < columns; c++) {
    const centre = Math.round(((c + 0.5) / columns) * span);
    const start = centre - size / 2;
    for (let i = 0; i < size; i++) {
      const j = start + i;
      re[i] = j >= 0 && j < span ? pcm[j] * hann[i] : 0;
      im[i] = 0;
    }
    fft(re, im, cos, sin);
    for (let r = 0; r < rows; r++) {
      const a = edges[r];
      const b = Math.max(a + 1, edges[r + 1]);
      let sum = 0;
      for (let k = a; k < b; k++) sum += re[k] * re[k] + im[k] * im[k];
      const p = sum / (b - a);
      power[c * rows + r] = p;
      if (p > peak) peak = p;
    }
  }
  const rgba = new Uint8ClampedArray(columns * rows * 4);
  const peakDb = 10 * Math.log10(peak);
  for (let c = 0; c < columns; c++) {
    for (let r = 0; r < rows; r++) {
      const db = 10 * Math.log10(power[c * rows + r] + 1e-20) - peakDb;
      const v = Math.max(0, Math.min(1, 1 + db / floorDb));
      const col = ramp(v);
      const o = ((rows - 1 - r) * columns + c) * 4;
      rgba[o] = col[0];
      rgba[o + 1] = col[1];
      rgba[o + 2] = col[2];
      rgba[o + 3] = col[3];
    }
  }
  return rgba;
}

if (
  typeof self !== "undefined" &&
  typeof self.postMessage === "function" &&
  typeof window === "undefined"
) {
  self.onmessage = (e: MessageEvent<SpectrumRequest>) => {
    const { serial, pcm, rate, columns, rows, size, floorDb } = e.data;
    const t = performance.now();
    const half = halve(pcm, rate);
    const rgba = spectrogram(half.pcm, half.rate, columns, rows, size, floorDb);
    const answer: SpectrumAnswer = {
      serial,
      rgba,
      columns,
      rows,
      ms: performance.now() - t,
    };
    self.postMessage(answer, { transfer: [rgba.buffer] });
  };
}
