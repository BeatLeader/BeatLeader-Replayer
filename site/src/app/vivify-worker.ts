// Converts a map's Vivify bundles into a pack with the second wasm module, off the main thread (fetched only for maps
// that require Vivify). The Android bundle is asked for only when a pass's Windows program failed (its GLSL stands in).
//   in:  {id, windows: ArrayBuffer, request: JSON string}
//   out: {id, androidWanted: n}                          (n > 0: send {id, android: ArrayBuffer | null} next)
//        {id, pack: ArrayBuffer, hasText, initMs, convertMs, finishMs} or {id, error}
import init, {Converter} from './pkg-vivify/bsr_vivify_web.js';

export type VivifyRequest = {id: number; windows: ArrayBuffer; request: string; android?: undefined} | {id: number; android: ArrayBuffer | null; windows?: undefined; request?: undefined};

export type VivifyAnswer =
	| {id: number; androidWanted: number}
	| {id: number; pack: ArrayBuffer; hasText: boolean; initMs: number; convertMs: number; finishMs: number}
	| {id: number; error: string};

const post = (message: VivifyAnswer, transfer: Transferable[] = []) => self.postMessage(message, {transfer});

const started = performance.now();
const ready = init();
let initMs: number | null = null;
let pending: {converter: Converter; convertMs: number} | null = null;

const finish = (id: number, android: ArrayBuffer | null | undefined) => {
	const t = performance.now();
	const pack = pending!.converter.finish(android ? new Uint8Array(android) : undefined);
	const finishMs = performance.now() - t;
	const convertMs = pending!.convertMs + finishMs;
	const hasText = pending!.converter.hasText;
	pending = null;
	post({id, pack: pack.buffer as ArrayBuffer, hasText, initMs: initMs!, convertMs, finishMs}, [pack.buffer]);
};

self.onmessage = async (e: MessageEvent<VivifyRequest>) => {
	const {id, windows, android, request} = e.data;
	try {
		await ready;
		if (initMs === null) initMs = performance.now() - started;
		if (windows) {
			const t = performance.now();
			const converter = new Converter(new Uint8Array(windows), request!);
			pending = {converter, convertMs: performance.now() - t};
			const wanted = converter.androidWanted();
			if (wanted > 0) post({id, androidWanted: wanted});
			else finish(id, null);
		} else if (pending) {
			finish(id, android);
		}
	} catch (err) {
		pending = null;
		post({id, error: String((err as Error)?.message || err)});
	}
};
