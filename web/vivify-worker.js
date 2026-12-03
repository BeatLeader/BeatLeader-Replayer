// Converts a map's Vivify bundles into a pack with the second wasm module, off the main thread (fetched only for maps
// that require Vivify). The Android bundle is asked for only when a pass's Windows program failed (its GLSL stands in).
//   in:  {id, windows: ArrayBuffer, request: JSON string}
//   out: {id, androidWanted: n}                          (n > 0: send {id, android: ArrayBuffer | null} next)
//        {id, pack: ArrayBuffer, initMs, convertMs, finishMs} or {id, error}
import init, {Converter} from './pkg-vivify/bsr_vivify_web.js';

const started = performance.now();
const ready = init();
let initMs = null;
let pending = null;

const finish = (id, android) => {
	const t = performance.now();
	const pack = pending.converter.finish(android ? new Uint8Array(android) : undefined);
	const finishMs = performance.now() - t;
	const convertMs = pending.convertMs + finishMs;
	pending = null;
	self.postMessage({id, pack: pack.buffer, initMs, convertMs, finishMs}, [pack.buffer]);
};

self.onmessage = async e => {
	const {id, windows, android, request} = e.data;
	try {
		await ready;
		if (initMs === null) initMs = performance.now() - started;
		if (windows) {
			const t = performance.now();
			const converter = new Converter(new Uint8Array(windows), request);
			pending = {converter, convertMs: performance.now() - t};
			const wanted = converter.androidWanted();
			if (wanted > 0) self.postMessage({id, androidWanted: wanted});
			else finish(id, null);
		} else if (pending) {
			finish(id, android);
		}
	} catch (err) {
		pending = null;
		self.postMessage({id, error: String((err && err.message) || err)});
	}
};
