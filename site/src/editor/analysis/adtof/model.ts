// ADTOF Frame_RNN_adtofAll_0 (CC BY-NC-SA 4.0, github.com/MZehren/ADTOF) via xavriley/ADTOF-pytorch, in ONNX
import { ADTOF_FPS } from "./features.ts";
import { pickPeaks, type Hit } from "./peaks.ts";

// the model's output order (MIDI 35, 38, 47, 42, 49) and hyperparameters.py's per-class thresholds
export const ADTOF_CLASSES = [
  { id: "kick", threshold: 0.22 },
  { id: "snare", threshold: 0.24 },
  { id: "toms", threshold: 0.32 },
  { id: "hihat", threshold: 0.22 },
  { id: "cymbals", threshold: 0.3 },
] as const;

export type AdtofClass = (typeof ADTOF_CLASSES)[number]["id"];

const WINDOW = 60000;
const WARMUP = 400;

// Model.predict for RNNs: windows of 60000 frames (10 min) overlapping by 2 x 400 frames of warm-up
export async function adtofActivations(
  spec: Float32Array,
  frames: number,
  bands: number,
  run: (chunk: Float32Array, frames: number) => Promise<Float32Array>,
): Promise<Float32Array> {
  const step = WINDOW - 2 * WARMUP;
  const starts: number[] = [];
  for (let s = 0; s < frames - WARMUP; s += step) starts.push(s);
  if (starts.length === 0) starts.push(0);
  const out = new Float32Array(frames * 5);
  let at = 0;
  for (let w = 0; w < starts.length; w++) {
    const s = starts[w];
    const n = Math.min(WINDOW, frames - s);
    const act = await run(spec.subarray(s * bands, (s + n) * bands), n);
    let from = 0;
    let to = n;
    if (starts.length > 1) {
      if (w === 0) to = WINDOW - WARMUP;
      else if (w === starts.length - 1) from = WARMUP;
      else [from, to] = [WARMUP, WARMUP + step];
    }
    to = Math.min(to, n);
    out.set(act.subarray(from * 5, to * 5), at * 5);
    at += to - from;
  }
  return at === frames ? out : out.subarray(0, at * 5);
}

export function adtofHits(act: Float32Array): Record<AdtofClass, Hit[]> {
  const frames = act.length / 5;
  const out = {} as Record<AdtofClass, Hit[]>;
  ADTOF_CLASSES.forEach(({ id, threshold }, c) => {
    const column = new Float32Array(frames);
    for (let i = 0; i < frames; i++) column[i] = act[i * 5 + c];
    out[id] = pickPeaks(column, threshold, ADTOF_FPS);
  });
  return out;
}
