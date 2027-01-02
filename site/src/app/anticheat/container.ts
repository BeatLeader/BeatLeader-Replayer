// BeatKhana's anticheat files: a replay with its report (.bkacr) and several recordings compared (.bkaccmp), records of
// JSON and TARF under a magic of their own; a flagged cut (.bkacf) is a plain TARF clip (docs/anticheat.md).

export const MAX_BYTES = 256 * 1024 * 1024;
const MAJOR = 1;
const FILE_HEADER = 8;
const RECORD_HEADER = 16;
const MAX_JSON = 64 * 1024 * 1024;
const MAX_RECORDINGS = 8;

const REPORT = 1;
const RECORDING = 2;
const STORED = 0;
const DEFLATED = 1;

export type AnticheatFileKind = "report" | "comparison" | "cut";

const KINDS: Record<string, AnticheatFileKind> = {
  BKAC: "report",
  BKCM: "comparison",
  TARF: "cut",
};

export interface AnticheatFile {
  kind: AnticheatFileKind;
  // the report or the comparison as it was written; null for a cut
  json: Record<string, unknown> | null;
  // TARF files, a comparison's in the order of its players
  recordings: Uint8Array[];
}

const CRC_TABLE = Uint32Array.from({ length: 256 }, (_, i) => {
  let c = i;
  for (let k = 0; k < 8; k++) c = c & 1 ? (c >>> 1) ^ 0xedb88320 : c >>> 1;
  return c >>> 0;
});

export function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (const byte of bytes) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

export function anticheatKind(bytes: Uint8Array): AnticheatFileKind | null {
  return KINDS[String.fromCharCode(...bytes.subarray(0, 4))] ?? null;
}

// Stops at the length the record promises: a small file can't unpack into gigabytes.
async function inflate(bytes: Uint8Array, length: number): Promise<Uint8Array> {
  const stream = new Blob([bytes as Uint8Array<ArrayBuffer>])
    .stream()
    .pipeThrough(new DecompressionStream("deflate-raw"));
  const reader = stream.getReader();
  const out = new Uint8Array(length);
  let at = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (at + value.length > length) {
      reader.cancel().catch(() => {});
      throw new Error("a record is longer than it says");
    }
    out.set(value, at);
    at += value.length;
  }
  if (at !== length) throw new Error("a record is shorter than it says");
  return out;
}

export async function readAnticheatFile(
  bytes: Uint8Array,
): Promise<AnticheatFile> {
  const kind = anticheatKind(bytes);
  if (!kind) throw new Error("not a BeatKhana anticheat file");
  if (kind === "cut") return { kind, json: null, recordings: [bytes] };
  if (bytes.length > MAX_BYTES) throw new Error("the file is too large");
  if (bytes.length < FILE_HEADER) throw new Error("the file is cut off");
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const major = view.getUint16(4, true);
  if (major !== MAJOR) throw new Error(`version ${major} is not supported`);
  let json: Record<string, unknown> | null = null;
  const recordings: Uint8Array[] = [];
  let at = FILE_HEADER;
  while (at < bytes.length) {
    if (at + RECORD_HEADER > bytes.length)
      throw new Error("the file is cut off");
    const type = view.getUint8(at);
    const codec = view.getUint8(at + 1);
    const stored = view.getUint32(at + 4, true);
    const length = view.getUint32(at + 8, true);
    const crc = view.getUint32(at + 12, true);
    at += RECORD_HEADER;
    if (at + stored > bytes.length) throw new Error("the file is cut off");
    const payload = bytes.subarray(at, at + stored);
    at += stored;
    if (type !== REPORT && type !== RECORDING) continue;
    if (length > (type === REPORT ? MAX_JSON : MAX_BYTES))
      throw new Error("a record is too large");
    if (codec !== STORED && codec !== DEFLATED)
      throw new Error(`a record is packed in an unknown way (${codec})`);
    const decoded =
      codec === DEFLATED ? await inflate(payload, length) : payload;
    if (decoded.length !== length || crc32(decoded) !== crc)
      throw new Error("the file is damaged");
    if (type === RECORDING) {
      if (recordings.length >= MAX_RECORDINGS)
        throw new Error(`more than ${MAX_RECORDINGS} recordings`);
      recordings.push(decoded);
    } else if (!json) {
      const value: unknown = JSON.parse(new TextDecoder().decode(decoded));
      if (value === null || typeof value !== "object" || Array.isArray(value))
        throw new Error("the report is not an object");
      json = value as Record<string, unknown>;
    }
  }
  if (!json) throw new Error("the file has no report");
  if (!recordings.length) throw new Error("the file has no replay");
  return { kind, json, recordings };
}
