import {
  CustomModelError,
  custom_model_error,
  custom_model_fetches,
  custom_model_max_bytes,
} from "../pkg/bsr_web.js";

const shared = new Map<string, { pack: Promise<ArrayBuffer>; users: number }>();

export function acquire(
  key: string,
  make: () => Promise<ArrayBuffer>,
): Promise<ArrayBuffer> {
  let entry = shared.get(key);
  if (!entry) {
    const pack = make();
    entry = { pack, users: 0 };
    shared.set(key, entry);
    pack.catch(() => shared.get(key)?.pack === pack && shared.delete(key));
  }
  entry.users++;
  return entry.pack;
}

export function release(key: string) {
  const entry = shared.get(key);
  if (entry && --entry.users <= 0) shared.delete(key);
}

export const messageOf = (error: unknown) =>
  String((error as Error)?.message || error);

export const failure = (
  kind: string,
  error: CustomModelError,
  status?: number,
) => new Error(custom_model_error(kind, error, status));

export function convert(
  kind: string,
  bytes: ArrayBuffer,
): Promise<ArrayBuffer> {
  if (!bytes.byteLength || bytes.byteLength > custom_model_max_bytes())
    return Promise.reject(failure(kind, CustomModelError.Unconvertible));
  return new Promise((resolve, reject) => {
    const worker = new Worker(
      new URL("./custom-model-worker.ts", import.meta.url),
      { type: "module" },
    );
    const finish = (error: string | null, pack?: ArrayBuffer) => {
      clearTimeout(timer);
      worker.terminate();
      if (error) reject(new Error(error));
      else resolve(pack!);
    };
    const timer = setTimeout(
      () =>
        finish(custom_model_error(kind, CustomModelError.ConversionTimeout)),
      90000,
    );
    worker.onerror = (event) =>
      finish(
        event.message ||
          custom_model_error(kind, CustomModelError.ConverterFailed),
      );
    worker.onmessage = ({ data }) => finish(data.error, data.pack);
    worker.postMessage({ kind, bytes }, [bytes]);
  });
}

export async function modelBody(
  response: Response,
): Promise<ArrayBuffer | null> {
  const max = custom_model_max_bytes();
  if (Number(response.headers.get("content-length")) > max) {
    await response.body?.cancel().catch(() => {});
    return null;
  }
  const reader = response.body?.getReader();
  if (!reader) return response.arrayBuffer();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > max) {
      await reader.cancel().catch(() => {});
      return null;
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(total);
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.byteLength;
  }
  return bytes.buffer;
}

export async function fetchUrl(
  kind: string,
  source: string,
): Promise<ArrayBuffer> {
  const url = new URL(source, location.href);
  if (!custom_model_fetches(url.protocol))
    throw failure(kind, CustomModelError.Scheme);
  const response = await fetch(url, { signal: AbortSignal.timeout(60000) });
  if (!response.ok)
    throw failure(kind, CustomModelError.Download, response.status);
  const bytes = await modelBody(response);
  if (!bytes) throw failure(kind, CustomModelError.TooBig);
  return bytes;
}
