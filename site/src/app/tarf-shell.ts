// TournamentAssistant's recordings and live streams: crates/bsr-format's ta module as the lazy wasm package ./pkg-tarf
// (crates/bsr-tarf-web), loaded with the first TARF recording (loader.ts, compositor-assets.ts) or TA live stream
// (ta-live.ts); no module of the page's startup graph imports it statically. The download stays the page's.
import init, {decodeTaPacket, maxTarfBytes, parseTarf as parse} from './pkg-tarf/bsr_tarf_web.js';

await init();

export {decodeTaPacket};
export type {TaChunk, TaEnd, TaPacket, TaStart} from './pkg-tarf/bsr_tarf_web.js';

const MAX_BYTES = maxTarfBytes();

// The recording's own colors and HitScoreVisualizer config (the loader's `recorded` hook)
export interface Recorded {
	colors?: unknown;
	hsv?: {json: string};
}

// A parsed recording: the BSOR the player reads, the embedded map's files (name -> bytes) when it has them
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

// Throws for a file that is no TARF recording or a corrupt complete record (the reader's text).
export function parseTarf(bytes: Uint8Array): Tarf {
	const tarf = parse(bytes);
	try {
		const names = tarf.mapFileNames;
		const {colors, hsv} = tarf;
		return {
			bsor: tarf.bsor(),
			frames: tarf.frames,
			events: tarf.events,
			interrupted: tarf.interrupted,
			mode: tarf.mode,
			difficulty: tarf.difficulty,
			recorded: {colors: colors === undefined ? undefined : JSON.parse(colors), hsv: hsv === undefined ? undefined : {json: hsv}},
			mapFiles: names ? new Map(names.map((name, i) => [name, tarf.mapFile(i)!])) : null,
		};
	} finally {
		tarf.free();
	}
}

export async function downloadTarf(response: Response): Promise<Uint8Array> {
	if (Number(response.headers.get('content-length')) > MAX_BYTES) throw new Error('TARF file is too large');
	const reader = response.body!.getReader();
	const chunks: Uint8Array[] = [];
	let total = 0;
	for (;;) {
		const {done, value} = await reader.read();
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
		if (total > MAX_BYTES) {
			reader.cancel().catch(() => {});
			throw new Error('TARF file is too large');
		}
		chunks.push(value);
	}
}
