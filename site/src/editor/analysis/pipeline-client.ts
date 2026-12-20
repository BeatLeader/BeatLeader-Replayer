import type {
  ModelBackend,
  PipelineAnswer,
  PipelineRequest,
  PipelineResult,
} from "./pipeline-worker.ts";
import { modelFile } from "./models.ts";
import type { AnalysisProgress } from "./types.ts";

export type { ModelBackend };

export const analysisModels = {
  // onnxruntime-web's WebGPU GRU runs one dispatch per step: the GRUs on the wasm EP
  adtof: "adtof-cnn-adtofall0-v1" as string,
  adtofRnn: "adtof-rnn-adtofall0-v1" as string | null,
  beatThis: "beat-this-final0-v1",
  adtofBackend: "auto" as ModelBackend | "auto",
  beatThisBackend: "auto" as ModelBackend | "auto",
};

type Request = PipelineRequest extends infer R
  ? R extends { id: number }
    ? Omit<R, "id">
    : never
  : never;

export class AnalysisWorker {
  private worker: Worker | null = null;
  private next = 1;
  private pending = new Map<
    number,
    {
      resolve: (r: PipelineResult) => void;
      reject: (e: unknown) => void;
      onProgress?: (p: AnalysisProgress) => void;
    }
  >();

  private start(): Worker {
    if (this.worker) return this.worker;
    const worker = new Worker(
      new URL("./pipeline-worker.ts", import.meta.url),
      { type: "module" },
    );
    worker.onmessage = (event: MessageEvent<PipelineAnswer>) => {
      const answer = event.data;
      const p = this.pending.get(answer.id);
      if (!p) return;
      if ("progress" in answer) return p.onProgress?.(answer.progress);
      this.pending.delete(answer.id);
      if ("error" in answer) p.reject(new Error(answer.error));
      else p.resolve(answer.result);
    };
    worker.onerror = (event) => {
      this.fail(new Error(event.message || "the analysis worker did not load"));
    };
    return (this.worker = worker);
  }

  private fail(error: unknown) {
    for (const p of this.pending.values()) p.reject(error);
    this.pending.clear();
    this.worker?.terminate();
    this.worker = null;
  }

  request<K extends PipelineResult["kind"]>(
    request: Request & { kind: K },
    onProgress?: (p: AnalysisProgress) => void,
    signal?: AbortSignal,
    transfer: Transferable[] = [],
  ): Promise<Extract<PipelineResult, { kind: K }>> {
    if (signal?.aborted) return Promise.reject(signal.reason);
    const worker = this.start();
    const id = this.next++;
    return new Promise((resolve, reject) => {
      const abort = () => this.fail(signal!.reason);
      signal?.addEventListener("abort", abort, { once: true });
      this.pending.set(id, {
        resolve: (r) => {
          signal?.removeEventListener("abort", abort);
          resolve(r as Extract<PipelineResult, { kind: K }>);
        },
        reject: (e) => {
          signal?.removeEventListener("abort", abort);
          reject(e);
        },
        onProgress,
      });
      worker.postMessage({ ...request, id } as PipelineRequest, transfer);
    });
  }

  drums(
    samples: Float32Array,
    rate: number,
    onProgress?: (p: AnalysisProgress) => void,
    signal?: AbortSignal,
  ) {
    return this.request(
      {
        kind: "drums",
        samples,
        rate,
        model: modelFile(analysisModels.adtof),
        rnn: analysisModels.adtofRnn
          ? modelFile(analysisModels.adtofRnn)
          : undefined,
        backend: analysisModels.adtofBackend,
      },
      onProgress,
      signal,
    );
  }

  beats(
    samples: Float32Array,
    rate: number,
    onProgress?: (p: AnalysisProgress) => void,
    signal?: AbortSignal,
  ) {
    return this.request(
      {
        kind: "beats",
        samples,
        rate,
        model: modelFile(analysisModels.beatThis),
        backend: analysisModels.beatThisBackend,
      },
      onProgress,
      signal,
    );
  }

  onsets(samples: Float32Array, rate: number, signal?: AbortSignal) {
    return this.request({ kind: "onsets", samples, rate }, undefined, signal);
  }

  // the caller's array is detached
  half(
    samples: Float32Array,
    rate: number,
    signal?: AbortSignal,
    transfer = false,
  ) {
    return this.request(
      { kind: "half", samples, rate },
      undefined,
      signal,
      transfer ? [samples.buffer] : [],
    );
  }

  close() {
    this.fail(new Error("the analysis worker was closed"));
  }
}
