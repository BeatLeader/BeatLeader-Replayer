import type {
  Backend,
  DemucsAnswer,
  DemucsInfo,
  DemucsRequest,
  DemucsStage,
} from "./demucs/worker.ts";
import { modelFile } from "./models.ts";
import type { AnalysisProgress, StemId } from "./types.ts";

export type { Backend, DemucsInfo };

export type Stems = Record<StemId, { left: Float32Array; right: Float32Array }>;

export const demucsModels = {
  fp32: "htdemucs-955717e8",
  // fp16 but for Conv / ConvTranspose: onnxruntime's WebGPU fp16 convolutions wreck the stems
  fp16: "htdemucs-955717e8.fp16-conv32",
  pre: "htdemucs-pre",
  post: "htdemucs-post",
};

export interface SeparateOptions {
  backend?: Backend | "auto";
  // fp16 on adapters with shader-f16: 34-56 dB from PyTorch (fp32 40-62); the wasm EP always runs fp32
  f16?: boolean;
  shift?: number;
  gpuSpectrogram?: boolean;
  fp32Accumulation?: boolean;
  onInfo?: (info: DemucsInfo) => void;
}

const STAGES: Record<DemucsStage, string> = {
  download: "Downloading the separation model",
  load: "Loading the separation model",
  separate: "Separating stems",
};

export function separate(
  left: Float32Array,
  right: Float32Array,
  rate: number,
  onProgress: (p: AnalysisProgress) => void,
  signal?: AbortSignal,
): Promise<Stems> {
  return separateWith(left, right, rate, onProgress, signal);
}

export function separateWith(
  left: Float32Array,
  right: Float32Array,
  rate: number,
  onProgress: (p: AnalysisProgress) => void,
  signal?: AbortSignal,
  options: SeparateOptions = {},
): Promise<Stems> {
  if (left.length !== right.length)
    return Promise.reject(new Error("separate: channels differ in length"));
  if (left.length < 2) {
    const silent = () => ({
      left: new Float32Array(left.length),
      right: new Float32Array(left.length),
    });
    return Promise.resolve({
      drums: silent(),
      bass: silent(),
      other: silent(),
      vocals: silent(),
    });
  }
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(signal.reason);
    const worker = new Worker(new URL("./demucs/worker.ts", import.meta.url), {
      type: "module",
    });
    const abort = () => {
      worker.terminate();
      reject(signal!.reason);
    };
    signal?.addEventListener("abort", abort, { once: true });
    const end = () => {
      worker.terminate();
      signal?.removeEventListener("abort", abort);
    };
    worker.onmessage = (event: MessageEvent<DemucsAnswer>) => {
      const answer = event.data;
      if ("progress" in answer) {
        const { stage, done } = answer.progress;
        onProgress({ stage: STAGES[stage], done });
        return;
      }
      end();
      if ("error" in answer) return reject(new Error(answer.error));
      options.onInfo?.(answer.info);
      const stem = (id: StemId) => ({
        left: answer.stems[id][0],
        right: answer.stems[id][1],
      });
      resolve({
        drums: stem("drums"),
        bass: stem("bass"),
        other: stem("other"),
        vocals: stem("vocals"),
      });
    };
    worker.onerror = (event) => {
      end();
      reject(new Error(event.message || "the Demucs worker did not load"));
    };
    worker.postMessage({
      left,
      right,
      rate,
      model: modelFile(demucsModels.fp32),
      modelF16: options.f16 === true ? modelFile(demucsModels.fp16) : null,
      pre:
        options.gpuSpectrogram === false ? null : modelFile(demucsModels.pre),
      post:
        options.gpuSpectrogram === false ? null : modelFile(demucsModels.post),
      backend: options.backend ?? "auto",
      shift: Math.max(0, Math.min(22050, Math.round(options.shift ?? 0))),
      fp32Accumulation: options.fp32Accumulation ?? false,
    } satisfies DemucsRequest);
  });
}
