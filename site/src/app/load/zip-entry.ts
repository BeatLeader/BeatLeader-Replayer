// One file of a zip in memory by name, case-insensitive as the game's file system reads it.
export async function zipEntry(
  buffer: ArrayBuffer,
  name: string,
): Promise<Uint8Array | null> {
  const view = new DataView(buffer);
  let eocd = -1;
  for (
    let i = buffer.byteLength - 22;
    i >= Math.max(0, buffer.byteLength - 65557);
    i--
  ) {
    if (view.getUint32(i, true) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) return null;
  const want = name.toLowerCase();
  const decoder = new TextDecoder();
  let at = view.getUint32(eocd + 16, true);
  for (
    let n = view.getUint16(eocd + 10, true);
    n > 0 && view.getUint32(at, true) === 0x02014b50;
    n--
  ) {
    const nameLength = view.getUint16(at + 28, true);
    const entryName = decoder
      .decode(new Uint8Array(buffer, at + 46, nameLength))
      .toLowerCase();
    if (entryName === want) {
      const method = view.getUint16(at + 10, true);
      const local = view.getUint32(at + 42, true);
      const data = new Uint8Array(
        buffer,
        local +
          30 +
          view.getUint16(local + 26, true) +
          view.getUint16(local + 28, true),
        view.getUint32(at + 20, true),
      );
      if (method === 0) return data.slice();
      if (method !== 8) return null;
      return new Uint8Array(
        await new Response(
          new Blob([data])
            .stream()
            .pipeThrough(new DecompressionStream("deflate-raw")),
        ).arrayBuffer(),
      );
    }
    at +=
      46 +
      nameLength +
      view.getUint16(at + 30, true) +
      view.getUint16(at + 32, true);
  }
  return null;
}
