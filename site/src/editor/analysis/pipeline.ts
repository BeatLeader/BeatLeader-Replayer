import {
  PIPELINE_VERSIONS,
  analysisKey,
  loadAnalysis,
  monoMix,
  saveAnalysis,
  type SongSamples,
} from "./cache.ts";
import { drumChannels, normalized } from "./drums.ts";
import { AnalysisWorker } from "./pipeline-client.ts";
import { separate, type Stems } from "./separate.ts";
import type {
  AnalysisProgress,
  Channel,
  SongAnalysis,
  Stem,
  StemId,
} from "./types.ts";

const STEMS: { id: StemId; label: string }[] = [
  { id: "drums", label: "Drums" },
  { id: "bass", label: "Bass" },
  { id: "vocals", label: "Vocals" },
  { id: "other", label: "Other" },
];

export interface AnalyzeOptions {
  cache?: boolean;
  // same rate and length as the song
  stems?: Stems;
  worker?: AnalysisWorker;
}

export async function analyzeSong(
  samples: SongSamples,
  sampleRate: number,
  onProgress?: (p: AnalysisProgress) => void,
  signal?: AbortSignal,
  options: AnalyzeOptions = {},
): Promise<SongAnalysis> {
  const [left, right] = Array.isArray(samples) ? samples : [samples, samples];
  if (left.length !== right.length)
    throw new Error("analyzeSong: channels differ in length");
  const report = (stage: string, done: number) => onProgress?.({ stage, done });
  const useCache =
    options.cache !== false &&
    !options.stems &&
    typeof indexedDB !== "undefined";
  let key = "";
  if (useCache) {
    report("Checking the cache", 0);
    key = await analysisKey(samples, sampleRate);
    const hit = await loadAnalysis(key).catch(() => null);
    if (hit) return hit;
  }
  signal?.throwIfAborted();

  const stems =
    options.stems ??
    (await separate(left, right, sampleRate, (p) => onProgress?.(p), signal));
  signal?.throwIfAborted();

  const worker = options.worker ?? new AnalysisWorker();
  try {
    const monos = Object.fromEntries(
      STEMS.map(({ id }) => [id, monoMix([stems[id].left, stems[id].right])]),
    ) as Record<StemId, Float32Array>;
    const drums = await worker.drums(
      monos.drums,
      sampleRate,
      onProgress,
      signal,
    );
    const beats = await worker.beats(
      monoMix(samples),
      sampleRate,
      onProgress,
      signal,
    );
    const onsetChannels: Channel[] = [];
    const stemList: Stem[] = [];
    for (const [i, { id, label }] of STEMS.entries()) {
      report("Finding onsets", i / STEMS.length);
      const o = await worker.onsets(monos[id], sampleRate, signal);
      onsetChannels.push({
        id,
        label,
        times: o.times,
        strengths: normalized(o.strengths),
      });
      // a mono stem given by the caller stays theirs
      const own = stems[id].left !== stems[id].right;
      const h = await worker.half(monos[id], sampleRate, signal, own);
      stemList.push({ id, samples: h.samples, rate: h.rate });
    }
    report("Finding onsets", 1);
    const analysis: SongAnalysis = {
      version: 1,
      duration: left.length / sampleRate,
      models: {
        ...PIPELINE_VERSIONS,
        ...(options.stems ? { separation: "given stems" } : {}),
      },
      channels: [...drumChannels(drums.hits), ...onsetChannels],
      stems: stemList,
      beats: beats.beats,
      downbeats: beats.downbeats,
    };
    if (useCache)
      await saveAnalysis(key, analysis).catch((error: unknown) =>
        console.warn("analysis cache:", error),
      );
    return analysis;
  } finally {
    if (!options.worker) worker.close();
  }
}
