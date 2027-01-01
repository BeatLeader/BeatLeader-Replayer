// TournamentAssistant's recordings and live streams (crates/bsr-format's ta) as the lazy wasm package ./pkg-tarf.
import init, {
  decodeTaPacket,
  maxTarfBytes,
  parseTarf as parse,
} from "../pkg-tarf/bsr_tarf_web.js";
import type { Progress } from "../load/progress.ts";
import type { RecordedModel } from "../custom-models/custom-models.svelte.ts";

await init();

export { decodeTaPacket };
export type { RecordedModel };
export type {
  TaChunk,
  TaEnd,
  TaPacket,
  TaStart,
} from "../pkg-tarf/bsr_tarf_web.js";

const MAX_BYTES = maxTarfBytes();

export interface Recorded {
  colors?: unknown;
  hsv?: { json: string };
  effects?: number;
  saber?: RecordedModel;
}

export interface Tarf {
  bsor: Uint8Array;
  frames: number;
  events: number;
  interrupted: boolean;
  mode: string;
  difficulty: string;
  recorded: Recorded;
  mapFiles: Map<string, Uint8Array> | null;
}

export function parseTarf(bytes: Uint8Array): Tarf {
  const tarf = parse(bytes);
  try {
    const names = tarf.mapFileNames;
    const { colors, hsv, effects, saber } = tarf;
    return {
      bsor: tarf.bsor(),
      frames: tarf.frames,
      events: tarf.events,
      interrupted: tarf.interrupted,
      mode: tarf.mode,
      difficulty: tarf.difficulty,
      recorded: {
        colors: colors === undefined ? undefined : JSON.parse(colors),
        hsv: hsv === undefined ? undefined : { json: hsv },
        ...(effects === undefined ? {} : { effects }),
        ...(saber === undefined ? {} : { saber: JSON.parse(saber) }),
      },
      mapFiles: names
        ? new Map(names.map((name, i) => [name, tarf.mapFile(i)!]))
        : null,
    };
  } finally {
    tarf.free();
  }
}

export async function downloadTarf(
  response: Response,
  progress?: Progress,
): Promise<Uint8Array> {
  const length = Number(response.headers.get("content-length")) || 0;
  if (length > MAX_BYTES) throw new Error("TARF file is too large");
  if (progress) progress.total = length;
  const reader = response.body!.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) {
      const out = new Uint8Array(total);
      let at = 0;
      for (const chunk of chunks) {
        out.set(chunk, at);
        at += chunk.length;
      }
      return out;
    }
    total += value.byteLength;
    if (progress) progress.received = total;
    if (total > MAX_BYTES) {
      reader.cancel().catch(() => {});
      throw new Error("TARF file is too large");
    }
    chunks.push(value);
  }
}
