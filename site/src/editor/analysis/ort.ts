// onnxruntime-web without its wasm: the build's gzipped copy (27 MiB is over Cloudflare's 25 MiB a file)
import * as ort from "onnxruntime-web/webgpu";
import mjsUrl from "onnxruntime-web/ort-wasm-simd-threaded.asyncify.mjs?url";
import wasmUrl from "onnxruntime-web/ort-wasm-simd-threaded.asyncify.wasm?gzip";
import { fetchGzipped } from "./fetch-model.ts";

let ready: Promise<void> | null = null;

export function setupOrt(): Promise<void> {
  ready ??= (async () => {
    ort.env.wasm.wasmBinary = await fetchGzipped(wasmUrl);
    ort.env.wasm.wasmPaths = { mjs: mjsUrl };
    ort.env.wasm.proxy = false;
    // threads need SharedArrayBuffer: a cross-origin isolated page
    ort.env.wasm.numThreads = self.crossOriginIsolated
      ? Math.min(16, navigator.hardwareConcurrency || 4)
      : 1;
    ort.env.webgpu.powerPreference = "high-performance";
  })().catch((e) => {
    ready = null;
    throw e;
  });
  return ready;
}
