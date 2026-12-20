import type { ModelFile } from "./models.ts";

const CACHE = "bsr-models";

export async function fetchModel(
  model: ModelFile,
  onProgress: (done: number) => void,
): Promise<{ bytes: Uint8Array; cached: boolean }> {
  const cache = typeof caches === "undefined" ? null : await caches.open(CACHE);
  const hit = await cache?.match(model.key);
  if (hit)
    return { bytes: new Uint8Array(await hit.arrayBuffer()), cached: true };

  const packed = new Uint8Array(
    model.parts.reduce((sum, part) => sum + part.size, 0),
  );
  let received = 0;
  let at = 0;
  await Promise.all(
    model.parts.map(async (part) => {
      const start = at;
      at += part.size;
      const response = await fetch(part.url);
      if (!response.ok || !response.body)
        throw new Error(`${part.url}: HTTP ${response.status}`);
      let offset = start;
      const reader = response.body.getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (offset + value.length > start + part.size)
          throw new Error(`${part.url}: larger than ${part.size} bytes`);
        packed.set(value, offset);
        offset += value.length;
        received += value.length;
        onProgress(received / packed.length);
      }
      if (offset !== start + part.size)
        throw new Error(`${part.url}: ${offset - start} of ${part.size} bytes`);
    }),
  );

  const bytes = await gunzip(packed);
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const hex = Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join(
    "",
  );
  if (bytes.length !== model.size || hex !== model.sha256)
    throw new Error(`${model.id}: its parts do not make the listed file`);
  await cache
    ?.put(
      model.key,
      new Response(bytes, {
        headers: { "content-type": "application/octet-stream" },
      }),
    )
    .catch(() => {});
  return { bytes, cached: false };
}

// built gzipped (vite.client.ts gzipAssets); the dev server serves it plain
export async function fetchGzipped(url: string): Promise<Uint8Array> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  return bytes[0] === 0x1f && bytes[1] === 0x8b ? gunzip(bytes) : bytes;
}

async function gunzip(bytes: Uint8Array): Promise<Uint8Array<ArrayBuffer>> {
  const stream = new Blob([bytes as BlobPart])
    .stream()
    .pipeThrough(new DecompressionStream("gzip"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}
