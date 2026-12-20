// htdemucs' spectrogram outside the ONNX graph (Demucs, MIT: htdemucs.py _spec / _ispec, torch.stft / istft)

export const RATE = 44100;
// int(7.8 * 44100), the model's training length
export const SEGMENT = 343980;
export const NFFT = 4096;
export const HOP = 1024;
// _spec drops the Nyquist bin
export const BINS = NFFT / 2;
export const FRAMES = Math.ceil(SEGMENT / HOP);
// the kept frame t starts at t * HOP - LEAD: pad1d's 3/4 hop of reflection, then torch.stft's centring, minus 2 frames
const LEAD = (HOP / 2) * 3;

const WINDOW = Float64Array.from(
  { length: NFFT },
  (_, n) => 0.5 - 0.5 * Math.cos((2 * Math.PI * n) / NFFT),
);

// 1 / torch.istft's window envelope over the segment; _ispec's 2 zero frames on each side count too
const INV_ENVELOPE = (() => {
  const env = new Float64Array(SEGMENT);
  for (let k = -2; k < FRAMES + 2; k++) {
    const start = k * HOP - LEAD;
    for (let n = Math.max(0, -start); n < NFFT && start + n < SEGMENT; n++)
      env[start + n] += WINDOW[n] * WINDOW[n];
  }
  for (let i = 0; i < SEGMENT; i++) env[i] = 1 / env[i];
  return env;
})();

class ComplexFft {
  readonly n: number;
  private readonly swaps: Uint32Array;
  private readonly cos: Float64Array;
  private readonly sin: Float64Array;

  constructor(n: number) {
    this.n = n;
    const bits = Math.log2(n);
    const swaps: number[] = [];
    for (let i = 0; i < n; i++) {
      let r = 0;
      for (let b = 0; b < bits; b++) r |= ((i >> b) & 1) << (bits - 1 - b);
      if (r > i) swaps.push(i, r);
    }
    this.swaps = Uint32Array.from(swaps);
    this.cos = new Float64Array(n / 2);
    this.sin = new Float64Array(n / 2);
    for (let k = 0; k < n / 2; k++) {
      this.cos[k] = Math.cos((2 * Math.PI * k) / n);
      this.sin[k] = -Math.sin((2 * Math.PI * k) / n);
    }
  }

  transform(re: Float64Array, im: Float64Array): void {
    const { n, swaps, cos, sin } = this;
    for (let p = 0; p < swaps.length; p += 2) {
      const i = swaps[p];
      const j = swaps[p + 1];
      const r = re[i];
      re[i] = re[j];
      re[j] = r;
      const m = im[i];
      im[i] = im[j];
      im[j] = m;
    }
    let s = 1;
    if (Math.log2(n) % 2 === 1) {
      for (let i = 0; i < n; i += 2) {
        const r = re[i + 1];
        const m = im[i + 1];
        re[i + 1] = re[i] - r;
        im[i + 1] = im[i] - m;
        re[i] += r;
        im[i] += m;
      }
      s = 2;
    }
    for (; s < n; s <<= 2) {
      const step = n / (4 * s);
      for (let k = 0; k < s; k++) {
        const w1r = cos[k * step];
        const w1i = sin[k * step];
        const w2r = cos[2 * k * step];
        const w2i = sin[2 * k * step];
        for (let a = k; a < n; a += 4 * s) {
          const b = a + s;
          const c = b + s;
          const d = c + s;
          let tr = re[b] * w2r - im[b] * w2i;
          let ti = re[b] * w2i + im[b] * w2r;
          const y0r = re[a] + tr;
          const y0i = im[a] + ti;
          const y1r = re[a] - tr;
          const y1i = im[a] - ti;
          tr = re[d] * w2r - im[d] * w2i;
          ti = re[d] * w2i + im[d] * w2r;
          const y2r = re[c] + tr;
          const y2i = im[c] + ti;
          const y3r = re[c] - tr;
          const y3i = im[c] - ti;
          const ur = y2r * w1r - y2i * w1i;
          const ui = y2r * w1i + y2i * w1r;
          const vr = y3r * w1i + y3i * w1r;
          const vi = -(y3r * w1r - y3i * w1i);
          re[a] = y0r + ur;
          im[a] = y0i + ui;
          re[c] = y0r - ur;
          im[c] = y0i - ui;
          re[b] = y1r + vr;
          im[b] = y1i + vi;
          re[d] = y1r - vr;
          im[d] = y1i - vi;
        }
      }
    }
  }
}

export class RealFft {
  private readonly fft = new ComplexFft(NFFT / 2);
  private readonly zr = new Float64Array(NFFT / 2);
  private readonly zi = new Float64Array(NFFT / 2);
  private readonly wr = new Float64Array(NFFT / 2);
  private readonly wi = new Float64Array(NFFT / 2);

  constructor() {
    for (let k = 0; k < NFFT / 2; k++) {
      this.wr[k] = Math.cos((2 * Math.PI * k) / NFFT);
      this.wi[k] = -Math.sin((2 * Math.PI * k) / NFFT);
    }
  }

  forward(x: Float64Array, re: Float64Array, im: Float64Array): void {
    const m = NFFT / 2;
    const { zr, zi, wr, wi } = this;
    for (let i = 0; i < m; i++) {
      zr[i] = x[2 * i];
      zi[i] = x[2 * i + 1];
    }
    this.fft.transform(zr, zi);
    re[0] = zr[0] + zi[0];
    im[0] = 0;
    re[m] = zr[0] - zi[0];
    im[m] = 0;
    for (let k = 1; k < m; k++) {
      const ar = zr[k];
      const ai = zi[k];
      const br = zr[m - k];
      const bi = -zi[m - k];
      const er = 0.5 * (ar + br);
      const ei = 0.5 * (ai + bi);
      const or = 0.5 * (ai - bi);
      const oi = -0.5 * (ar - br);
      re[k] = er + wr[k] * or - wi[k] * oi;
      im[k] = ei + wr[k] * oi + wi[k] * or;
    }
  }

  // like irfft: the imaginary parts of bins 0 and NFFT / 2 are ignored
  inverse(re: Float64Array, im: Float64Array, x: Float64Array): void {
    const m = NFFT / 2;
    const { zr, zi, wr, wi } = this;
    for (let k = 0; k < m; k++) {
      const ar = re[k];
      const ai = k === 0 ? 0 : im[k];
      const br = re[m - k];
      const bi = k === 0 ? 0 : -im[m - k];
      const er = 0.5 * (ar + br);
      const ei = 0.5 * (ai + bi);
      const dr = 0.5 * (ar - br);
      const di = 0.5 * (ai - bi);
      const or = dr * wr[k] + di * wi[k];
      const oi = di * wr[k] - dr * wi[k];
      zr[k] = er - oi;
      zi[k] = -(ei + or);
    }
    this.fft.transform(zr, zi);
    const scale = 1 / m;
    for (let i = 0; i < m; i++) {
      x[2 * i] = zr[i] * scale;
      x[2 * i + 1] = -zi[i] * scale;
    }
  }
}

export class Spectrogram {
  private readonly fft = new RealFft();
  private readonly frame = new Float64Array(NFFT);
  private readonly re = new Float64Array(BINS + 1);
  private readonly im = new Float64Array(BINS + 1);
  private readonly sum = new Float64Array(SEGMENT);

  // out[((channel * 2 + part) * FRAMES + t) * BINS + f], part 0 = real, 1 = imaginary
  forward(channels: Float32Array[], out: Float32Array): void {
    const { fft, frame, re, im } = this;
    const scale = 1 / Math.sqrt(NFFT);
    for (let c = 0; c < channels.length; c++) {
      const x = channels[c];
      for (let t = 0; t < FRAMES; t++) {
        const start = t * HOP - LEAD;
        if (start >= 0 && start + NFFT <= SEGMENT) {
          for (let n = 0; n < NFFT; n++) frame[n] = x[start + n] * WINDOW[n];
        } else {
          for (let n = 0; n < NFFT; n++) {
            let s = start + n;
            if (s < 0) s = -s;
            if (s >= SEGMENT) s = 2 * SEGMENT - 2 - s;
            frame[n] = x[s] * WINDOW[n];
          }
        }
        fft.forward(frame, re, im);
        const r = (c * 2 * FRAMES + t) * BINS;
        const i = ((c * 2 + 1) * FRAMES + t) * BINS;
        for (let f = 0; f < BINS; f++) {
          out[r + f] = re[f] * scale;
          out[i + f] = im[f] * scale;
        }
      }
    }
  }

  // spec: the model's (sources, 4, FRAMES, BINS) output, de-normalised here by value * std + mean
  inverse(
    spec: Float32Array,
    source: number,
    channel: number,
    mean: number,
    std: number,
    out: Float64Array,
  ): void {
    const { fft, frame, re, im, sum } = this;
    const scale = Math.sqrt(NFFT);
    const r0 = (source * 4 + channel * 2) * FRAMES * BINS;
    const i0 = (source * 4 + channel * 2 + 1) * FRAMES * BINS;
    sum.fill(0);
    re[BINS] = 0;
    im[BINS] = 0;
    for (let t = 0; t < FRAMES; t++) {
      const r = r0 + t * BINS;
      const i = i0 + t * BINS;
      for (let f = 0; f < BINS; f++) {
        re[f] = (spec[r + f] * std + mean) * scale;
        im[f] = (spec[i + f] * std + mean) * scale;
      }
      fft.inverse(re, im, frame);
      const start = t * HOP - LEAD;
      const lo = Math.max(0, -start);
      const hi = Math.min(NFFT, SEGMENT - start);
      for (let n = lo; n < hi; n++) sum[start + n] += frame[n] * WINDOW[n];
    }
    for (let j = 0; j < SEGMENT; j++) out[j] = sum[j] * INV_ENVELOPE[j];
  }
}

// In place to (x - mean) / (1e-5 + std), std unbiased like torch.std; returns them
export function normalise(x: Float32Array): { mean: number; std: number } {
  let sum = 0;
  for (let i = 0; i < x.length; i++) sum += x[i];
  const mean = sum / x.length;
  let sq = 0;
  for (let i = 0; i < x.length; i++) sq += (x[i] - mean) * (x[i] - mean);
  const std = Math.sqrt(sq / (x.length - 1));
  const scale = 1 / (1e-5 + std);
  for (let i = 0; i < x.length; i++) x[i] = (x[i] - mean) * scale;
  return { mean, std };
}

// Blackman-windowed sinc (32 zero crossings a side) for songs not at 44.1 kHz
export function resample(
  x: Float32Array,
  from: number,
  to: number,
): Float32Array {
  if (from === to) return x;
  const ratio = to / from;
  const length = Math.round(x.length * ratio);
  const out = new Float32Array(length);
  const cutoff = 0.97 * Math.min(1, ratio);
  const zeros = 32;
  const phases = 512;
  const reach = Math.ceil(zeros / cutoff);
  const taps = 2 * reach + 1;
  const table = new Float32Array((phases + 1) * taps);
  for (let p = 0; p <= phases; p++) {
    const frac = p / phases;
    for (let k = 0; k < taps; k++) {
      const d = k - reach - frac;
      const u = d * cutoff;
      const w = Math.abs(d) / (reach + 1);
      const window =
        w >= 1
          ? 0
          : 0.42 +
            0.5 * Math.cos(Math.PI * w) +
            0.08 * Math.cos(2 * Math.PI * w);
      const sinc = u === 0 ? 1 : Math.sin(Math.PI * u) / (Math.PI * u);
      table[p * taps + k] = cutoff * sinc * window;
    }
  }
  for (let j = 0; j < length; j++) {
    const pos = j / ratio;
    const base = Math.floor(pos);
    const phase = (pos - base) * phases;
    const p = Math.floor(phase);
    const t = phase - p;
    const a = p * taps;
    const b = a + taps;
    let acc = 0;
    for (let k = 0; k < taps; k++) {
      const s = base - reach + k;
      if (s < 0 || s >= x.length) continue;
      acc += x[s] * (table[a + k] + t * (table[b + k] - table[a + k]));
    }
    out[j] = acc;
  }
  return out;
}
