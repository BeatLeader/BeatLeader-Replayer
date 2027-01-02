// BeatKhana moment compilations (.bkmc): a JSON manifest of clips and, for each, a TARF recording cut down to it
// (docs/bkmc.md).
import type { Values } from "../settings/settings.ts";

export const MAGIC = [0x42, 0x4b, 0x4d, 0x43]; // "BKMC"
export const MAJOR = 1;
const HEADER = 12;
export const MAX_BYTES = 256 * 1024 * 1024;
const MAX_MANIFEST = 4 * 1024 * 1024;
export const MAX_CLIPS = 512;

export interface ClipPlayer {
  id?: string;
  name?: string;
}

export interface ClipMap {
  hash?: string;
  characteristic?: string;
  difficulty?: string;
  name?: string;
}

// What a clip says about itself; everything but `replay` and `settings` goes back to the embedder as it was written.
export interface ClipInfo {
  id: string;
  kind: string;
  label?: string;
  // the moment itself, song seconds
  time: number;
  // what plays, song seconds
  start: number;
  end: number;
  player?: ClipPlayer;
  map?: ClipMap;
  [key: string]: unknown;
}

export interface Clip {
  info: ClipInfo;
  // page settings while the clip plays
  settings: Values | null;
  tarf: Uint8Array;
}

export interface Compilation {
  version: { major: number; minor: number };
  title: string | null;
  // the manifest's own fields other than `clips`
  meta: Record<string, unknown>;
  clips: Clip[];
}

export function isCompilation(bytes: Uint8Array): boolean {
  return bytes.length >= 4 && MAGIC.every((b, i) => bytes[i] === b);
}

const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);

const finite = (value: unknown): value is number =>
  typeof value === "number" && Number.isFinite(value);

function text(value: unknown, field: string): string | undefined {
  if (value === undefined) return undefined;
  if (typeof value !== "string") throw new Error(`${field} must be a string`);
  return value;
}

export function parseCompilation(bytes: Uint8Array): Compilation {
  if (!isCompilation(bytes))
    throw new Error("not a moment compilation (.bkmc)");
  if (bytes.length < HEADER) throw new Error("the compilation is cut off");
  if (bytes.length > MAX_BYTES) throw new Error("the compilation is too large");
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const major = view.getUint16(4, true);
  const minor = view.getUint16(6, true);
  if (major !== MAJOR)
    throw new Error(`compilation version ${major} is not supported`);
  const manifestLength = view.getUint32(8, true);
  if (manifestLength > MAX_MANIFEST || HEADER + manifestLength > bytes.length)
    throw new Error("the compilation's manifest is cut off");
  let manifest: unknown;
  try {
    manifest = JSON.parse(
      new TextDecoder("utf-8", { fatal: true }).decode(
        bytes.subarray(HEADER, HEADER + manifestLength),
      ),
    );
  } catch {
    throw new Error("the compilation's manifest is not valid JSON");
  }
  if (!object(manifest) || !Array.isArray(manifest.clips))
    throw new Error("the compilation's manifest has no clips");
  if (!manifest.clips.length) throw new Error("the compilation has no clips");
  if (manifest.clips.length > MAX_CLIPS)
    throw new Error(`a compilation holds at most ${MAX_CLIPS} clips`);
  const data = bytes.subarray(HEADER + manifestLength);
  const ids = new Set<string>();
  const clips = manifest.clips.map((raw, i): Clip => {
    const at = `clip ${i}`;
    if (!object(raw)) throw new Error(`${at} must be an object`);
    const { replay, settings, ...rest } = raw;
    const id = text(rest.id, `${at}.id`) || String(i);
    if (ids.has(id)) throw new Error(`${at} repeats the id ${id}`);
    ids.add(id);
    const kind = text(rest.kind, `${at}.kind`) || "moment";
    for (const key of ["time", "start", "end"])
      if (!finite(rest[key]) || (rest[key] as number) < 0)
        throw new Error(`${at}.${key} must be a song time in seconds`);
    const start = rest.start as number;
    const end = rest.end as number;
    if (end <= start) throw new Error(`${at} ends before it starts`);
    if (!object(replay) || !finite(replay.offset) || !finite(replay.length))
      throw new Error(
        `${at}.replay must give the recording's offset and length`,
      );
    const { offset, length } = replay as { offset: number; length: number };
    if (
      !Number.isInteger(offset) ||
      !Number.isInteger(length) ||
      offset < 0 ||
      length <= 0 ||
      offset + length > data.length
    )
      throw new Error(`${at}'s recording lies outside the file`);
    if (settings !== undefined && settings !== null && !object(settings))
      throw new Error(`${at}.settings must be an object`);
    for (const key of ["player", "map"])
      if (rest[key] !== undefined && !object(rest[key]))
        throw new Error(`${at}.${key} must be an object`);
    return {
      info: { ...rest, id, kind, start, end, time: rest.time as number },
      settings: (settings as Values | undefined) || null,
      tarf: data.subarray(offset, offset + length),
    };
  });
  const { clips: _clips, title, ...meta } = manifest;
  return {
    version: { major, minor },
    title: typeof title === "string" ? title : null,
    meta,
    clips,
  };
}

// The manifest and data section of a compilation, for tests and tools.
export function buildCompilation(
  manifest: Record<string, unknown> & { clips: Record<string, unknown>[] },
  recordings: Uint8Array[],
): Uint8Array {
  let offset = 0;
  const clips = manifest.clips.map((clip, i) => {
    const replay = { offset, length: recordings[i].length };
    offset += recordings[i].length;
    return { ...clip, replay };
  });
  const json = new TextEncoder().encode(JSON.stringify({ ...manifest, clips }));
  const out = new Uint8Array(HEADER + json.length + offset);
  out.set(MAGIC, 0);
  const view = new DataView(out.buffer);
  view.setUint16(4, MAJOR, true);
  view.setUint16(6, 0, true);
  view.setUint32(8, json.length, true);
  out.set(json, HEADER);
  let at = HEADER + json.length;
  for (const recording of recordings) {
    out.set(recording, at);
    at += recording.length;
  }
  return out;
}
