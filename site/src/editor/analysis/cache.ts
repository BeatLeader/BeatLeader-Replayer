import type { SongAnalysis, Stem } from "./types.ts";

export const PIPELINE_VERSIONS: Record<string, string> = {
  separation: "htdemucs (onnxruntime-web)",
  drums: "adtof Frame_RNN_adtofAll_0 (onnx v1)",
  beats: "beat_this final0 minimal (onnx v1)",
  onsets: "bsr-timing analyzeSong",
};

export type SongSamples =
  Float32Array | [left: Float32Array, right: Float32Array];

const DB = "bsr-editor-analysis";
const STORE = "analyses";
const KEEP = 4;

interface StoredStem {
  id: Stem["id"];
  rate: number;
  pcm: Int16Array;
}

interface Stored {
  key: string;
  saved: number;
  analysis: Omit<SongAnalysis, "stems"> & { stems: StoredStem[] };
}

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () =>
      r.result
        .createObjectStore(STORE, { keyPath: "key" })
        .createIndex("saved", "saved");
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

function done<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

async function digest(data: ArrayBufferView<ArrayBuffer>): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", data));
}

// as audio.ts mixes it (float32 (l + r) / 2): stereo and mono callers share the key
export function monoMix(samples: SongSamples): Float32Array {
  if (!Array.isArray(samples)) return samples;
  const [left, right] = samples;
  if (left === right) return left;
  const out = new Float32Array(left.length);
  for (let i = 0; i < out.length; i++) out[i] = 0.5 * (left[i] + right[i]);
  return out;
}

export async function analysisKey(
  samples: SongSamples,
  sampleRate: number,
): Promise<string> {
  const mix = await digest(monoMix(samples) as Float32Array<ArrayBuffer>);
  const tail = new TextEncoder().encode(
    ` ${sampleRate} ${JSON.stringify(PIPELINE_VERSIONS)}`,
  );
  const all = new Uint8Array(mix.length + tail.length);
  all.set(mix);
  all.set(tail, mix.length);
  return Array.from(await digest(all), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}

// downloads and initialises nothing
export async function cachedAnalysis(
  samples: SongSamples,
  sampleRate: number,
): Promise<SongAnalysis | null> {
  if (typeof indexedDB === "undefined") return null;
  try {
    return await loadAnalysis(await analysisKey(samples, sampleRate));
  } catch {
    return null;
  }
}

export async function loadAnalysis(key: string): Promise<SongAnalysis | null> {
  const db = await open();
  try {
    const stored = await done<Stored | undefined>(
      db.transaction(STORE).objectStore(STORE).get(key),
    );
    if (!stored) return null;
    const { stems, ...rest } = stored.analysis;
    const tx = db.transaction(STORE, "readwrite");
    tx.objectStore(STORE).put({ ...stored, saved: Date.now() });
    return {
      ...rest,
      stems: stems.map((s) => ({
        id: s.id,
        rate: s.rate,
        samples: Float32Array.from(s.pcm, (v) => v / 32768),
      })),
    };
  } finally {
    db.close();
  }
}

export async function saveAnalysis(
  key: string,
  analysis: SongAnalysis,
): Promise<void> {
  const stems: StoredStem[] = analysis.stems.map((s) => ({
    id: s.id,
    rate: s.rate,
    pcm: Int16Array.from(s.samples, (v) =>
      Math.max(-32768, Math.min(32767, Math.round(v * 32768))),
    ),
  }));
  const stored: Stored = {
    key,
    saved: Date.now(),
    analysis: { ...analysis, stems },
  };
  const db = await open();
  try {
    const store = db.transaction(STORE, "readwrite").objectStore(STORE);
    await done(store.put(stored));
    let extra = (await done(store.count())) - KEEP;
    if (extra <= 0) return;
    const cursor = store.index("saved").openKeyCursor();
    await new Promise<void>((resolve, reject) => {
      cursor.onsuccess = () => {
        const c = cursor.result;
        if (!c || extra-- <= 0) return resolve();
        store.delete(c.primaryKey);
        c.continue();
      };
      cursor.onerror = () => reject(cursor.error);
    });
  } finally {
    db.close();
  }
}
