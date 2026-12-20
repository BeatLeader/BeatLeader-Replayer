// beat_this LogMelSpect (MIT): n_fft 1024, hop 441, |STFT| / sqrt(1024), 128 slaney mels 30 Hz..11 kHz, log1p(1000 x)
import { RealFft } from "../adtof/fft.ts";

export const BEAT_RATE = 22050;
export const BEAT_FPS = 50;
export const MELS = 128;
const NFFT = 1024;
const HOP = 441;
const FREQS = NFFT / 2 + 1;

const F_SP = 200 / 3;
const MIN_LOG_HZ = 1000;
const MIN_LOG_MEL = MIN_LOG_HZ / F_SP;
const LOGSTEP = Math.log(6.4) / 27;

function hzToMel(f: number): number {
  return f >= MIN_LOG_HZ
    ? MIN_LOG_MEL + Math.log(f / MIN_LOG_HZ) / LOGSTEP
    : f / F_SP;
}

function melToHz(m: number): number {
  return m >= MIN_LOG_MEL
    ? MIN_LOG_HZ * Math.exp(LOGSTEP * (m - MIN_LOG_MEL))
    : F_SP * m;
}

// torchaudio.functional.melscale_fbanks(513, 30, 11000, 128, 22050, None, "slaney"), float32: [freq][mel]
export function melFilterbank(): Float32Array {
  const fb = new Float32Array(FREQS * MELS);
  const all = Float32Array.from(
    { length: FREQS },
    (_, i) => (i * Math.floor(BEAT_RATE / 2)) / (FREQS - 1),
  );
  const mMin = Math.fround(hzToMel(30));
  const mMax = Math.fround(hzToMel(11000));
  const pts = new Float32Array(MELS + 2);
  for (let i = 0; i < MELS + 2; i++)
    pts[i] = melToHz(Math.fround(mMin + ((mMax - mMin) * i) / (MELS + 1)));
  for (let f = 0; f < FREQS; f++)
    for (let m = 0; m < MELS; m++) {
      const down = Math.fround(
        -Math.fround(pts[m] - all[f]) / Math.fround(pts[m + 1] - pts[m]),
      );
      const up = Math.fround(
        Math.fround(pts[m + 2] - all[f]) / Math.fround(pts[m + 2] - pts[m + 1]),
      );
      fb[f * MELS + m] = Math.max(0, Math.min(down, up));
    }
  return fb;
}

let cached: { start: Int32Array; weights: Float32Array[] } | null = null;

function sparseFilterbank() {
  if (cached) return cached;
  const fb = melFilterbank();
  const start = new Int32Array(MELS);
  const weights: Float32Array[] = [];
  for (let m = 0; m < MELS; m++) {
    let lo = FREQS;
    let hi = -1;
    for (let f = 0; f < FREQS; f++)
      if (fb[f * MELS + m] > 0) {
        lo = Math.min(lo, f);
        hi = f;
      }
    if (hi < lo) {
      start[m] = 0;
      weights.push(new Float32Array(0));
      continue;
    }
    start[m] = lo;
    weights.push(
      Float32Array.from(
        { length: hi - lo + 1 },
        (_, j) => fb[(lo + j) * MELS + m],
      ),
    );
  }
  return (cached = { start, weights });
}

// [frames x 128], frame-major; 1 + floor(len / 441) frames
export function logMelSpect(x: Float32Array): {
  data: Float32Array;
  frames: number;
} {
  const { start, weights } = sparseFilterbank();
  const n = x.length;
  const frames = 1 + Math.floor(n / HOP);
  const window = Float64Array.from(
    { length: NFFT },
    (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / NFFT),
  );
  const pad = NFFT >> 1;
  const reflect = (i: number) => {
    if (n === 1) return 0;
    const period = 2 * (n - 1);
    i = Math.abs(i) % period;
    return i < n ? i : period - i;
  };
  const fft = new RealFft(NFFT);
  const frame = new Float64Array(NFFT);
  const mag = new Float64Array(FREQS);
  const data = new Float32Array(frames * MELS);
  const norm = 1 / Math.sqrt(NFFT);
  for (let t = 0; t < frames; t++) {
    const first = t * HOP - pad;
    for (let j = 0; j < NFFT; j++) {
      const s = first + j;
      frame[j] = (s >= 0 && s < n ? x[s] : x[reflect(s)]) * window[j];
    }
    fft.magnitudes(frame, mag);
    for (let m = 0; m < MELS; m++) {
      const w = weights[m];
      const at = start[m];
      let e = 0;
      for (let j = 0; j < w.length; j++) e += w[j] * mag[at + j];
      data[t * MELS + m] = Math.log1p(1000 * e * norm);
    }
  }
  return { data, frames };
}
