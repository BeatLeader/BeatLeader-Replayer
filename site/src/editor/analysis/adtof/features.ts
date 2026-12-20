// ADTOF's input: madmom's LogarithmicFilteredSpectrogram (BSD) of the mono 44.1 kHz signal, frame i at int(i * 441.0)
import { RealFft } from "./fft.ts";

export const ADTOF_RATE = 44100;
export const ADTOF_FPS = 100;
const FRAME = 2048;
const HOP = ADTOF_RATE / ADTOF_FPS;

export interface Filterbank {
  bands: number;
  start: Int32Array;
  weights: Float32Array[];
}

function searchsorted(sorted: ArrayLike<number>, value: number, right = false) {
  let lo = 0;
  let hi = sorted.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (right ? sorted[mid] <= value : sorted[mid] < value) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

export function adtofFilterbank(
  bandsPerOctave = 12,
  fmin = 20,
  fmax = 20000,
  fref = 440,
): Filterbank {
  const n = FRAME >> 1;
  const binHz = 1 / (FRAME * (1 / ADTOF_RATE));
  const binFreqs = Float64Array.from({ length: n }, (_, i) => i * binHz);
  const left = Math.floor(Math.log2(fmin / fref) * bandsPerOctave);
  const right = Math.ceil(Math.log2(fmax / fref) * bandsPerOctave);
  let freqs: number[] = [];
  for (let k = left; k < right; k++)
    freqs.push(fref * 2 ** (k / bandsPerOctave));
  freqs = freqs.slice(searchsorted(freqs, fmin));
  freqs = freqs.slice(0, searchsorted(freqs, fmax, true));
  const bins: number[] = [];
  for (const f of freqs) {
    let i = Math.min(Math.max(searchsorted(binFreqs, f), 1), n - 1);
    if (f - binFreqs[i - 1] < binFreqs[i] - f) i--;
    // ascending frequencies: np.unique keeps the first of each run
    if (bins.length === 0 || bins[bins.length - 1] < i) bins.push(i);
  }
  const bands = bins.length - 2;
  const start = new Int32Array(bands);
  const weights: Float32Array[] = [];
  for (let b = 0; b < bands; b++) {
    let [lo, center, stop] = [bins[b], bins[b + 1], bins[b + 2]];
    if (stop - lo < 2) {
      center = lo;
      stop = lo + 1;
    }
    const c = center - lo;
    const s = stop - lo;
    const w = new Float32Array(s);
    for (let j = 0; j < c; j++) w[j] = j / c;
    for (let j = 0; j < s - c; j++) w[c + j] = 1 - j / (s - c);
    let sum = 0;
    for (const v of w) sum += v;
    for (let j = 0; j < s; j++) w[j] = Math.fround(w[j] / Math.fround(sum));
    start[b] = lo;
    weights.push(w);
  }
  return { bands, start, weights };
}

let cached: Filterbank | null = null;

// [frames x bands], frame-major
export function adtofSpectrogram(mono: Float32Array): {
  data: Float32Array;
  frames: number;
  bands: number;
} {
  const fb = (cached ??= adtofFilterbank());
  const frames = Math.ceil(mono.length / HOP);
  const window = Float64Array.from(
    { length: FRAME },
    (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (FRAME - 1)),
  );
  const fft = new RealFft(FRAME);
  const frame = new Float64Array(FRAME);
  const mag = new Float64Array(FRAME >> 1);
  const data = new Float32Array(frames * fb.bands);
  for (let i = 0; i < frames; i++) {
    const first = Math.floor(i * HOP) - (FRAME >> 1);
    for (let j = 0; j < FRAME; j++) {
      const s = first + j;
      frame[j] = s >= 0 && s < mono.length ? mono[s] * window[j] : 0;
    }
    fft.magnitudes(frame, mag);
    for (let j = 0; j < mag.length; j++) mag[j] = Math.fround(mag[j]);
    const row = i * fb.bands;
    for (let b = 0; b < fb.bands; b++) {
      const w = fb.weights[b];
      const at = fb.start[b];
      let e = 0;
      for (let j = 0; j < w.length; j++) e += w[j] * mag[at + j];
      data[row + b] = Math.log10(1 + Math.fround(e));
    }
  }
  return { data, frames, bands: fb.bands };
}
