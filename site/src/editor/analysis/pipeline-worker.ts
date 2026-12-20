import * as ort from "onnxruntime-web/webgpu";
import init, { Editor } from "../pkg-editor/bsr_editor_web.js";
import { fetchModel } from "./fetch-model.ts";
import type { ModelFile } from "./models.ts";
import { setupOrt } from "./ort.ts";
import { ADTOF_RATE, adtofSpectrogram } from "./adtof/features.ts";
import { ADTOF_CLASSES, adtofActivations, adtofHits } from "./adtof/model.ts";
import { BEAT_RATE, MELS, logMelSpect } from "./beatthis/features.ts";
import { beatLogits, beatsFromLogits } from "./beatthis/model.ts";
import { resampleSinc, soxrHalf } from "./beatthis/resample.ts";

export type ModelBackend = "webgpu" | "wasm";

export type PipelineRequest = { id: number } & (
  | {
      kind: "drums";
      samples: Float32Array;
      rate: number;
      model: ModelFile;
      rnn?: ModelFile;
      backend: ModelBackend | "auto";
    }
  | {
      kind: "beats";
      samples: Float32Array;
      rate: number;
      model: ModelFile;
      backend: ModelBackend | "auto";
    }
  | { kind: "onsets"; samples: Float32Array; rate: number }
  | { kind: "half"; samples: Float32Array; rate: number }
);

export interface DrumHits {
  // per ADTOF class: hit times (s) and activations
  times: Record<string, Float32Array>;
  activations: Record<string, Float32Array>;
}

export interface ModelTiming {
  backend: ModelBackend;
  rnnBackend?: ModelBackend;
  // seconds
  download: number;
  load: number;
  features: number;
  run: number;
  cached: boolean;
}

export type PipelineResult =
  | { kind: "drums"; hits: DrumHits; timing: ModelTiming }
  | {
      kind: "beats";
      beats: Float32Array;
      downbeats: Float32Array;
      timing: ModelTiming;
    }
  | { kind: "onsets"; times: Float32Array; strengths: Float32Array }
  | { kind: "half"; samples: Float32Array; rate: number };

export type PipelineAnswer = { id: number } & (
  | { progress: { stage: string; done: number } }
  | { result: PipelineResult }
  | { error: string }
);

let current = 0;
const post = (answer: PipelineAnswer, transfer: Transferable[] = []) =>
  (self as unknown as Worker).postMessage(answer, transfer);
const progress = (stage: string, done: number) =>
  post({ id: current, progress: { stage, done } });

async function hasWebgpu(): Promise<boolean> {
  const gpu = (
    navigator as unknown as {
      gpu?: { requestAdapter(o: object): Promise<unknown> };
    }
  ).gpu;
  return !!(await gpu
    ?.requestAdapter({ powerPreference: "high-performance" })
    .catch(() => null));
}

interface Loaded {
  session: ort.InferenceSession;
  backend: ModelBackend;
  download: number;
  load: number;
  cached: boolean;
}

const sessions = new Map<string, Promise<Loaded>>();

function session(
  model: ModelFile,
  wanted: ModelBackend | "auto",
  label: string,
): Promise<Loaded> {
  const key = `${model.key} ${wanted}`;
  let s = sessions.get(key);
  if (!s) {
    s = (async () => {
      await setupOrt();
      let t = performance.now();
      const stage = `Downloading the ${label} model`;
      progress(stage, 0);
      const { bytes, cached } = await fetchModel(model, (done) =>
        progress(stage, done),
      );
      const download = cached ? 0 : (performance.now() - t) / 1000;
      t = performance.now();
      progress(`Loading the ${label} model`, 0);
      let backend: ModelBackend =
        wanted === "wasm" || !(await hasWebgpu()) ? "wasm" : "webgpu";
      if (wanted === "webgpu" && backend !== "webgpu")
        throw new Error("no WebGPU adapter");
      const create = (ep: ModelBackend) =>
        ort.InferenceSession.create(bytes, {
          executionProviders: [ep],
          graphOptimizationLevel: "all",
        });
      let created: ort.InferenceSession;
      try {
        created = await create(backend);
      } catch (error) {
        if (backend !== "webgpu" || wanted === "webgpu") throw error;
        console.warn(`${label}: WebGPU failed, using wasm`, error);
        backend = "wasm";
        created = await create(backend);
      }
      return {
        session: created,
        backend,
        download,
        load: (performance.now() - t) / 1000,
        cached,
      };
    })();
    sessions.set(key, s);
    s.catch(() => sessions.delete(key));
  }
  return s;
}

function toRate(samples: Float32Array, rate: number, to: number) {
  if (rate === to) return samples;
  if (rate === 2 * to) return soxrHalf(samples);
  return resampleSinc(samples, rate, to);
}

async function drums(
  samples: Float32Array,
  rate: number,
  model: ModelFile,
  rnnModel: ModelFile | undefined,
  backend: ModelBackend | "auto",
): Promise<PipelineResult> {
  const s = await session(model, backend, "drum transcription");
  const rnn = rnnModel
    ? await session(rnnModel, "wasm", "drum transcription")
    : null;
  progress("Transcribing drums", 0);
  let t = performance.now();
  const spec = adtofSpectrogram(toRate(samples, rate, ADTOF_RATE));
  const features = (performance.now() - t) / 1000;
  t = performance.now();
  const act = await adtofActivations(
    spec.data,
    spec.frames,
    spec.bands,
    async (chunk, frames) => {
      const out = await s.session.run({
        spec: new ort.Tensor("float32", chunk, [1, frames, spec.bands]),
      });
      if (!rnn) return out.act.data as Float32Array;
      const feat = out.feat.data as Float32Array;
      const act = await rnn.session.run({
        feat: new ort.Tensor("float32", feat, [
          1,
          frames,
          feat.length / frames,
        ]),
      });
      return act.act.data as Float32Array;
    },
  );
  const run = (performance.now() - t) / 1000;
  const hits = adtofHits(act);
  const result: DrumHits = { times: {}, activations: {} };
  for (const { id } of ADTOF_CLASSES) {
    result.times[id] = Float32Array.from(hits[id], (h) => h.time);
    result.activations[id] = Float32Array.from(hits[id], (h) => h.activation);
  }
  progress("Transcribing drums", 1);
  return {
    kind: "drums",
    hits: result,
    timing: {
      ...timing(s),
      ...(rnn && {
        rnnBackend: rnn.backend,
        download: s.download + rnn.download,
        load: s.load + rnn.load,
        cached: s.cached && rnn.cached,
      }),
      features,
      run,
    },
  };
}

function timing(s: Loaded) {
  return {
    backend: s.backend,
    download: s.download,
    load: s.load,
    cached: s.cached,
  };
}

async function beats(
  samples: Float32Array,
  rate: number,
  model: ModelFile,
  backend: ModelBackend | "auto",
): Promise<PipelineResult> {
  const s = await session(model, backend, "beat tracking");
  progress("Tracking beats", 0);
  let t = performance.now();
  const spect = logMelSpect(toRate(samples, rate, BEAT_RATE));
  const features = (performance.now() - t) / 1000;
  t = performance.now();
  const logits = await beatLogits(
    spect.data,
    spect.frames,
    async (chunk, frames) => {
      const out = await s.session.run({
        spect: new ort.Tensor("float32", chunk, [1, frames, MELS]),
      });
      return {
        beat: out.beat.data as Float32Array,
        downbeat: out.downbeat.data as Float32Array,
      };
    },
    (done, total) => progress("Tracking beats", done / total),
  );
  const run = (performance.now() - t) / 1000;
  const b = beatsFromLogits(logits.beat, logits.downbeat);
  return {
    kind: "beats",
    beats: Float32Array.from(b.beats),
    downbeats: Float32Array.from(b.downbeats),
    timing: { ...timing(s), features, run },
  };
}

let editorReady: Promise<unknown> | null = null;

async function onsets(
  samples: Float32Array,
  rate: number,
): Promise<PipelineResult> {
  await (editorReady ??= init());
  const a = JSON.parse(Editor.analyzeSong(samples, rate)) as {
    onsets: [number, number, number][];
  };
  return {
    kind: "onsets",
    times: Float32Array.from(a.onsets, (o) => o[0]),
    strengths: Float32Array.from(a.onsets, (o) => o[1]),
  };
}

// a 2:1 decimator: Kaiser-windowed half-band, 48 taps a side
const HALF_TAPS = (() => {
  const K = 48;
  const bessel = (v: number) => {
    let sum = 1;
    let term = 1;
    for (let k = 1; k < 50; k++) {
      term *= (v / (2 * k)) ** 2;
      sum += term;
    }
    return sum;
  };
  const h = new Float64Array(K + 1);
  for (let k = 0; k <= K; k++) {
    const a = (Math.PI * k) / 2;
    const sinc = k === 0 ? 1 : Math.sin(a) / a;
    const u = k / (K + 1);
    h[k] = 0.5 * sinc * (bessel(8 * Math.sqrt(1 - u * u)) / bessel(8));
  }
  return h;
})();

function half(samples: Float32Array, rate: number): PipelineResult {
  if (rate !== 2 * 22050)
    return {
      kind: "half",
      samples: resampleSinc(samples, rate, 22050),
      rate: 22050,
    };
  const n = samples.length;
  const out = new Float32Array(Math.ceil(n / 2));
  const K = HALF_TAPS.length - 1;
  for (let i = 0; i < out.length; i++) {
    const c = 2 * i;
    let acc = HALF_TAPS[0] * samples[c];
    for (let k = 1; k <= K; k += 2) {
      const a = c - k;
      const b = c + k;
      acc +=
        HALF_TAPS[k] * ((a >= 0 ? samples[a] : 0) + (b < n ? samples[b] : 0));
    }
    out[i] = acc;
  }
  return { kind: "half", samples: out, rate: 22050 };
}

async function handle(request: PipelineRequest): Promise<PipelineResult> {
  switch (request.kind) {
    case "drums":
      return drums(
        request.samples,
        request.rate,
        request.model,
        request.rnn,
        request.backend,
      );
    case "beats":
      return beats(
        request.samples,
        request.rate,
        request.model,
        request.backend,
      );
    case "onsets":
      return onsets(request.samples, request.rate);
    case "half":
      return half(request.samples, request.rate);
  }
}

function transfers(result: PipelineResult): Transferable[] {
  switch (result.kind) {
    case "drums":
      return [
        ...Object.values(result.hits.times),
        ...Object.values(result.hits.activations),
      ].map((a) => a.buffer);
    case "beats":
      return [result.beats.buffer, result.downbeats.buffer];
    case "onsets":
      return [result.times.buffer, result.strengths.buffer];
    case "half":
      return [result.samples.buffer];
  }
}

let queue: Promise<void> = Promise.resolve();

self.onmessage = (event: MessageEvent<PipelineRequest>) => {
  const request = event.data;
  queue = queue.then(async () => {
    current = request.id;
    try {
      const result = await handle(request);
      post({ id: request.id, result }, transfers(result));
    } catch (error) {
      post({
        id: request.id,
        error: error instanceof Error ? error.message : String(error),
      });
    }
  });
};
