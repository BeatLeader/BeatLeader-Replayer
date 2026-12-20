// Beat This! final0 (MIT, github.com/CPJKU/beat_this) in ONNX: spect [1, T, 128] -> beat, downbeat logits [1, T]
import { BEAT_FPS, MELS } from "./features.ts";

const CHUNK = 1500;
const BORDER = 6;

// split_piece(avoid_short_end=True): chunk starts, the first one at -BORDER
export function chunkStarts(frames: number): number[] {
  const starts: number[] = [];
  for (let s = -BORDER; s < frames - BORDER; s += CHUNK - 2 * BORDER)
    starts.push(s);
  if (frames > CHUNK - 2 * BORDER)
    starts[starts.length - 1] = frames - (CHUNK - BORDER);
  return starts;
}

// split, run, keep_first aggregation; logits for every frame (-1000 where no chunk reached)
export async function beatLogits(
  spect: Float32Array,
  frames: number,
  run: (
    chunk: Float32Array,
    frames: number,
  ) => Promise<{ beat: Float32Array; downbeat: Float32Array }>,
  onChunk?: (done: number, total: number) => void,
): Promise<{ beat: Float32Array; downbeat: Float32Array }> {
  const starts = chunkStarts(frames);
  const beat = new Float32Array(frames).fill(-1000);
  const downbeat = new Float32Array(frames).fill(-1000);
  for (let c = starts.length - 1, done = 0; c >= 0; c--, done++) {
    const start = starts[c];
    const from = Math.max(start, 0);
    const to = Math.min(start + CHUNK, frames);
    const left = Math.max(0, -start);
    const right = Math.max(0, Math.min(BORDER, start + CHUNK - frames));
    const length = left + (to - from) + right;
    const chunk = new Float32Array(length * MELS);
    chunk.set(spect.subarray(from * MELS, to * MELS), left * MELS);
    const out = await run(chunk, length);
    const end = Math.min(start + CHUNK - BORDER, frames);
    for (
      let i = start + BORDER, j = BORDER;
      i < end && j < length - BORDER;
      i++, j++
    ) {
      beat[i] = out.beat[j];
      downbeat[i] = out.downbeat[j];
    }
    onChunk?.(done + 1, starts.length);
  }
  return { beat, downbeat };
}

// maxima within +-3 frames (max_pool1d(7, 1, 3)) with logit > 0
function peakFrames(logits: Float32Array): number[] {
  const out: number[] = [];
  const n = logits.length;
  for (let i = 0; i < n; i++) {
    const v = logits[i];
    if (!(v > 0)) continue;
    let max = -Infinity;
    for (let k = Math.max(0, i - 3); k <= Math.min(n - 1, i + 3); k++)
      if (logits[k] > max) max = logits[k];
    if (v === max) out.push(i);
  }
  return out;
}

// deduplicate_peaks(width=1): runs of adjacent frames become their running mean
function deduplicate(peaks: number[]): number[] {
  const result: number[] = [];
  if (peaks.length === 0) return result;
  let p = peaks[0];
  let c = 1;
  for (let i = 1; i < peaks.length; i++) {
    const p2 = peaks[i];
    if (p2 - p <= 1) {
      c += 1;
      p += (p2 - p) / c;
    } else {
      result.push(p);
      p = p2;
      c = 1;
    }
  }
  result.push(p);
  return result;
}

export function beatsFromLogits(
  beat: Float32Array,
  downbeat: Float32Array,
): { beats: Float64Array; downbeats: Float64Array } {
  const beats = Float64Array.from(
    deduplicate(peakFrames(beat)),
    (f) => f / BEAT_FPS,
  );
  const snapped = deduplicate(peakFrames(downbeat)).map((f) => {
    const d = f / BEAT_FPS;
    if (beats.length === 0) return d;
    let best = 0;
    for (let i = 1; i < beats.length; i++)
      if (Math.abs(beats[i] - d) < Math.abs(beats[best] - d)) best = i;
    return beats[best];
  });
  const downbeats = Float64Array.from(new Set(snapped)).sort();
  return { beats, downbeats };
}
