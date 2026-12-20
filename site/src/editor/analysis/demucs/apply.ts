// demucs.apply.apply_model (Demucs, MIT) as the CLI runs htdemucs: shifts=1, overlap 0.25, triangle weights
import { BINS, FRAMES, SEGMENT, Spectrogram, normalise } from "./dsp.ts";

export const SOURCES = ["drums", "bass", "other", "vocals"] as const;
// int(0.5 * samplerate): the CLI's shift is random.randint(0, MAX_SHIFT)
export const MAX_SHIFT = 22050;
const STRIDE = Math.floor(0.75 * SEGMENT);

export type RunSegment = (segment: Float32Array) => Promise<Float32Array>;

export interface CoreOutput {
  // (4 sources, 4, FRAMES, BINS)
  spec: Float32Array;
  // (4 sources, 2, SEGMENT)
  wave: Float32Array;
}

// the ONNX core without its STFT / iSTFT and normalisations
export type RunCore = (
  mix: Float32Array,
  mag: Float32Array,
) => Promise<CoreOutput>;

export function exclusive<T>(): (task: () => Promise<T>) => Promise<T> {
  const queue: (() => void)[] = [];
  let busy = false;
  const pump = () => {
    const next = queue.shift();
    if (next) next();
    else busy = false;
  };
  return (task) =>
    new Promise<T>((resolve, reject) => {
      const go = () =>
        task().then(
          (value) => {
            pump();
            resolve(value);
          },
          (error: unknown) => {
            pump();
            reject(error);
          },
        );
      if (busy) queue.push(go);
      else {
        busy = true;
        go();
      }
    });
}

// lets onnxruntime's pending steps (GPU readbacks, the next dispatch) run between long stretches of work
const channel = new MessageChannel();
const waiting: (() => void)[] = [];
channel.port1.onmessage = () => waiting.shift()?.();
const yieldToEvents = () =>
  new Promise<void>((resolve) => {
    waiting.push(resolve);
    channel.port2.postMessage(null);
  });

export function withSpectrogram(core: RunCore): RunSegment {
  const spectrogram = new Spectrogram();
  const turn = exclusive<CoreOutput>();
  const samples = new Float64Array(SEGMENT);
  return async (segment) => {
    const mix = segment.slice();
    const mag = new Float32Array(4 * FRAMES * BINS);
    spectrogram.forward([mix.subarray(0, SEGMENT), mix.subarray(SEGMENT)], mag);
    const spec = normalise(mag);
    const wave = normalise(mix);
    const output = await turn(() => core(mix, mag));
    const stems = new Float32Array(SOURCES.length * 2 * SEGMENT);
    for (let s = 0; s < SOURCES.length; s++)
      for (let c = 0; c < 2; c++) {
        await yieldToEvents();
        spectrogram.inverse(output.spec, s, c, spec.mean, spec.std, samples);
        const at = (s * 2 + c) * SEGMENT;
        for (let i = 0; i < SEGMENT; i++)
          stems[at + i] =
            samples[i] + output.wave[at + i] * wave.std + wave.mean;
      }
    return stems;
  };
}

export async function applyModel(
  left: Float32Array,
  right: Float32Array,
  run: RunSegment,
  onChunk: (done: number, total: number) => void,
  shift = 0,
): Promise<Float32Array[][]> {
  const length = left.length;
  let sum = 0;
  for (let i = 0; i < length; i++) sum += left[i] + right[i];
  const mean = sum / (2 * length);
  let sq = 0;
  for (let i = 0; i < length; i++) {
    const m = (left[i] + right[i]) / 2 - mean;
    sq += m * m;
  }
  const std = Math.sqrt(sq / (length - 1)) + 1e-8;

  // the shifted song: MAX_SHIFT zeros on both sides, from `shift` on, so sample 0 of it is song sample shift - MAX_SHIFT
  const origin = shift - MAX_SHIFT;
  const total = length + MAX_SHIFT - shift;
  const offsets: number[] = [];
  for (let at = 0; at < total; at += STRIDE) offsets.push(at);

  const half = Math.floor(SEGMENT / 2);
  const weight = new Float32Array(SEGMENT);
  for (let i = 0; i < half; i++) weight[i] = (i + 1) / half;
  for (let i = half; i < SEGMENT; i++) weight[i] = (SEGMENT - i) / half;

  const stems = SOURCES.map(() => [
    new Float32Array(length),
    new Float32Array(length),
  ]);
  const weights = new Float32Array(length);

  const start = (index: number) => {
    const at = offsets[index];
    const kept = Math.min(total - at, SEGMENT);
    // TensorChunk.padded: centred on the chunk, zeros outside the song
    const skip = Math.floor((SEGMENT - kept) / 2);
    const first = origin + at - skip;
    const segment = new Float32Array(2 * SEGMENT);
    const scale = 1 / std;
    [left, right].forEach((x, c) => {
      const from = Math.max(0, -first);
      const to = Math.min(SEGMENT, length - first);
      for (let i = from; i < to; i++)
        segment[c * SEGMENT + i] = (x[first + i] - mean) * scale;
    });
    return { at: origin + at, kept, skip, output: run(segment) };
  };

  const add = (chunk: ReturnType<typeof start>, output: Float32Array) => {
    const from = Math.max(0, -chunk.at);
    const to = Math.min(chunk.kept, length - chunk.at);
    for (let s = 0; s < SOURCES.length; s++)
      for (let c = 0; c < 2; c++) {
        const y = (s * 2 + c) * SEGMENT + chunk.skip;
        const out = stems[s][c];
        for (let i = from; i < to; i++)
          out[chunk.at + i] += weight[i] * output[y + i];
      }
    for (let i = from; i < to; i++) weights[chunk.at + i] += weight[i];
  };

  let current = start(0);
  for (let k = 1; k <= offsets.length; k++) {
    const next = k < offsets.length ? start(k) : null;
    add(current, await current.output);
    onChunk(k, offsets.length);
    if (next) current = next;
  }

  for (let i = 0; i < length; i++) {
    const w = weights[i];
    for (let s = 0; s < SOURCES.length; s++)
      for (let c = 0; c < 2; c++)
        stems[s][c][i] = (stems[s][c][i] / w) * std + mean;
  }
  return stems;
}
