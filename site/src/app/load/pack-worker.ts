// Gzip downloads inflated off the main thread (Chrome runs a DecompressionStream on the thread that reads it).
const CHUNK = 1 << 20;
const PROGRESS_BYTES = 1 << 18;

export interface PackRequest {
  id: number;
  url: string;
}

export type PackMessage =
  | { id: number; chunk: ArrayBuffer }
  | { id: number; received: number; total: number }
  | { id: number; done: true }
  | { id: number; error: string };

const post = (message: PackMessage, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

self.onmessage = async (event: MessageEvent<PackRequest>) => {
  const { id, url } = event.data;
  try {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
    // the compressed bytes, as the loading text's progress: a server that gzips the pack again sends no usable length
    const total = response.headers.get("content-encoding")
      ? 0
      : Number(response.headers.get("content-length")) || 0;
    let received = 0;
    let reported = 0;
    const counted = new TransformStream<
      Uint8Array<ArrayBuffer>,
      Uint8Array<ArrayBuffer>
    >({
      transform(chunk, controller) {
        received += chunk.length;
        if (received - reported >= PROGRESS_BYTES) {
          reported = received;
          post({ id, received, total });
        }
        controller.enqueue(chunk);
      },
    });
    const reader = response
      .body!.pipeThrough(counted)
      .pipeThrough(new DecompressionStream("gzip"))
      .getReader();
    let parts: Uint8Array<ArrayBuffer>[] = [];
    let size = 0;
    const flush = () => {
      if (!size) return;
      let out: Uint8Array<ArrayBuffer>;
      if (
        parts.length === 1 &&
        parts[0].byteOffset === 0 &&
        parts[0].byteLength === parts[0].buffer.byteLength
      ) {
        out = parts[0];
      } else {
        out = new Uint8Array(size);
        let at = 0;
        for (const p of parts) {
          out.set(p, at);
          at += p.length;
        }
      }
      post({ id, chunk: out.buffer }, [out.buffer]);
      parts = [];
      size = 0;
    };
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      parts.push(value);
      size += value.length;
      if (size >= CHUNK) flush();
    }
    flush();
    post({ id, done: true });
  } catch (err) {
    post({ id, error: String((err as Error)?.message || err) });
  }
};
