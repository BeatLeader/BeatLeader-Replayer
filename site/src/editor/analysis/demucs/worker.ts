import * as ort from "onnxruntime-web/webgpu";
import {
  SOURCES,
  applyModel,
  exclusive,
  withSpectrogram,
  type RunSegment,
} from "./apply.ts";
import { fetchModel } from "../fetch-model.ts";
import type { ModelFile } from "../models.ts";
import { setupOrt } from "../ort.ts";
import { BINS, FRAMES, NFFT, RATE, SEGMENT, resample } from "./dsp.ts";

export type Backend = "webgpu" | "wasm";

export interface DemucsRequest {
  left: Float32Array;
  right: Float32Array;
  rate: number;
  model: ModelFile;
  modelF16: ModelFile | null;
  pre: ModelFile | null;
  post: ModelFile | null;
  backend: Backend | "auto";
  shift: number;
  fp32Accumulation: boolean;
}

export interface DemucsInfo {
  backend: Backend;
  model: string;
  gpuSpectrogram: boolean;
  threads: number;
  download: number;
  load: number;
  separate: number;
  segments: number;
  cached: boolean;
}

export type DemucsStage = "download" | "load" | "separate";

export type DemucsAnswer =
  | { progress: { stage: DemucsStage; done: number } }
  | {
      stems: Record<string, [Float32Array, Float32Array]>;
      info: DemucsInfo;
    }
  | { error: string };

const post = (answer: DemucsAnswer, transfer: Transferable[] = []) =>
  (self as unknown as Worker).postMessage(answer, transfer);
const progress = (stage: DemucsStage, done: number) =>
  post({ progress: { stage, done } });

interface Gpu {
  requestAdapter(options: {
    powerPreference: string;
  }): Promise<{ features: Set<string> } | null>;
}

async function webgpuF16(): Promise<boolean | null> {
  const gpu = (navigator as unknown as { gpu?: Gpu }).gpu;
  const adapter = await gpu
    ?.requestAdapter({ powerPreference: "high-performance" })
    .catch(() => null);
  return adapter ? adapter.features.has("shader-f16") : null;
}

function fit(x: Float32Array, length: number): Float32Array {
  if (x.length === length) return x;
  const out = new Float32Array(length);
  out.set(x.subarray(0, length));
  return out;
}

async function separate(request: DemucsRequest): Promise<void> {
  await setupOrt();
  const threads = ort.env.wasm.numThreads ?? 1;

  let backend: Backend = request.backend === "wasm" ? "wasm" : "webgpu";
  // wasm stays on fp32: the fp16 model runs at half its speed there
  let f16 = false;
  if (backend === "webgpu") {
    const has = await webgpuF16();
    if (has === null) {
      if (request.backend === "webgpu") throw new Error("no WebGPU adapter");
      backend = "wasm";
    } else f16 = !!request.modelF16 && has;
  }
  const model = f16 ? request.modelF16! : request.model;

  const models = [model];
  if (backend === "webgpu" && request.pre && request.post)
    models.push(request.pre, request.post);
  let t = performance.now();
  progress("download", 0);
  const files = await Promise.all(
    models.map((m) =>
      fetchModel(m, (done) => m === model && progress("download", done)),
    ),
  );
  const cached = files.every((f) => f.cached);
  const download = cached ? 0 : (performance.now() - t) / 1000;

  t = performance.now();
  progress("load", 0);
  const create = (
    bytes: Uint8Array,
    ep: Backend,
    onGpu = false,
  ): Promise<ort.InferenceSession> =>
    ort.InferenceSession.create(bytes, {
      executionProviders: [
        ep === "webgpu" && request.fp32Accumulation
          ? { name: ep, enableMatmulFp32Accumulation: true }
          : ep,
      ],
      graphOptimizationLevel: "all",
      ...(onGpu ? { preferredOutputLocation: "gpu-buffer" as const } : {}),
    });
  const sessions: ort.InferenceSession[] = [];
  let run: RunSegment | null = null;
  if (files.length === 3) {
    try {
      // one at a time: onnxruntime refuses to create WebGPU sessions concurrently
      const core = await create(files[0].bytes, "webgpu", true);
      sessions.push(core);
      const pre = await create(files[1].bytes, "webgpu", true);
      sessions.push(pre);
      const post = await create(files[2].bytes, "webgpu");
      sessions.push(post);
      const turn = exclusive<Float32Array>();
      const index = Float32Array.from({ length: NFFT }, (_, i) => i);
      run = (segment) =>
        turn(async () => {
          const n = new ort.Tensor("float32", index, [NFFT]);
          const a = await pre.run({
            x: new ort.Tensor("float32", segment, [1, 2, SEGMENT]),
            n,
          });
          const b = await core.run({ mix: a.mix, mag: a.mag });
          a.mix.dispose();
          a.mag.dispose();
          const c = await post.run({
            spec: b.spec,
            wave: b.wave,
            stats: a.stats,
            n,
          });
          b.spec.dispose();
          b.wave.dispose();
          a.stats.dispose();
          return c.stems.data as Float32Array;
        });
    } catch (error) {
      console.warn("demucs: no GPU spectrogram graphs", error);
      await Promise.all(sessions.splice(0).map((s) => s.release()));
    }
  }
  if (!run) {
    let core: ort.InferenceSession;
    try {
      core = await create(files[0].bytes, backend);
    } catch (error) {
      if (backend !== "webgpu" || request.backend === "webgpu") throw error;
      console.warn("demucs: WebGPU failed, using wasm", error);
      backend = "wasm";
      core = await create(files[0].bytes, backend);
    }
    sessions.push(core);
    run = withSpectrogram(async (mix, mag) => {
      const out = await core.run({
        mix: new ort.Tensor("float32", mix, [1, 2, SEGMENT]),
        mag: new ort.Tensor("float32", mag, [1, 4, FRAMES, BINS]),
      });
      return {
        spec: out.spec.data as Float32Array,
        wave: out.wave.data as Float32Array,
      };
    });
  }
  const gpuSpectrogram = sessions.length === 3;
  const load = (performance.now() - t) / 1000;
  progress("separate", 0);

  let left = request.left;
  let right = request.right;
  if (request.rate !== RATE) {
    left = resample(left, request.rate, RATE);
    right = resample(right, request.rate, RATE);
  }

  t = performance.now();
  let segments = 0;
  const stems = await applyModel(
    left,
    right,
    run,
    (done, total) => {
      segments = total;
      progress("separate", done / total);
    },
    request.shift,
  );
  const separateSeconds = (performance.now() - t) / 1000;
  await Promise.all(sessions.map((s) => s.release()));
  console.info(
    `demucs: ${backend}${backend === "wasm" ? ` (${threads} thread${threads > 1 ? "s" : ""})` : ""}, ${model.id}, ` +
      `spectrogram on the ${gpuSpectrogram ? "GPU" : "CPU"}, ${segments} segments in ${separateSeconds.toFixed(1)} s`,
  );

  const result: Record<string, [Float32Array, Float32Array]> = {};
  const transfer: Transferable[] = [];
  SOURCES.forEach((name, s) => {
    let [l, r] = stems[s];
    if (request.rate !== RATE) {
      l = fit(resample(l, RATE, request.rate), request.left.length);
      r = fit(resample(r, RATE, request.rate), request.left.length);
    }
    result[name] = [l, r];
    transfer.push(l.buffer, r.buffer);
  });
  post(
    {
      stems: result,
      info: {
        backend,
        model: model.id,
        gpuSpectrogram,
        threads: backend === "wasm" ? threads : 0,
        download,
        load,
        separate: separateSeconds,
        segments,
        cached,
      },
    },
    transfer,
  );
}

self.onmessage = (event: MessageEvent<DemucsRequest>) => {
  separate(event.data).catch((error: unknown) =>
    post({ error: error instanceof Error ? error.message : String(error) }),
  );
};
