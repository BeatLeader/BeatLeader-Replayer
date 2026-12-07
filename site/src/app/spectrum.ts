// The map view's song spectrogram in the timeline: computed once per song in a worker from the song's channel 0 (the
// whole decode, or the streamed copy's chunks once they cover its whole file), halved to about 22 kHz on the way (the
// picture shows up to 11 kHz).
import type {SpectrumAnswer, SpectrumRequest} from './spectrum-worker.ts';

// Parts [[from, Float32Array], ...] cover their samples from 0 without a gap (overlaps allowed).
export function gapless(parts: [number, Float32Array][]): boolean {
	let end = 0;
	for (const [from, p] of parts.slice().sort((a, b) => a[0] - b[0])) {
		if (from > end) return false;
		end = Math.max(end, from + p.length);
	}
	return end > 0;
}

const COLUMNS = 2048;
const ROWS = 128;
const FFT_SIZE = 1024;
const FLOOR_DB = 60;
// samples of the halved copy per main-thread slice
const SLICE = 1 << 18;

// a picture's costs (load diagnostics)
export interface SpectrumStats {
	mainMs: number;
	sliceMaxMs: number;
	workerMs: number;
	totalMs: number;
	columns: number;
	rows: number;
	pcmBytes: number;
	imageBytes: number;
}

export class SongSpectrum {
	onReady: (canvas: HTMLCanvasElement) => void;
	stats: ((stats: SpectrumStats) => void) | null;
	worker: Worker | null = null;
	serial = 0;
	key: string | null = null;
	done = false;
	chunks: {rate: number; parts: [number, Float32Array][]; end: number} | null = null;
	canvas: HTMLCanvasElement | null = null;
	pending?: {serial: number; started: number; mainMs: number; sliceMax: number; pcmBytes: number};

	constructor(onReady: (canvas: HTMLCanvasElement) => void, stats: ((stats: SpectrumStats) => void) | null = null) {
		this.onReady = onReady;
		this.stats = stats;
		this.reset();
	}

	// A new load drops a running computation. `key` (the map's hash) the same as the pictured song's: the picture is
	// kept and true returned.
	reset(key: string | null = null): boolean {
		this.serial++;
		if (key && key === this.key && this.canvas) return true;
		this.key = key;
		this.done = false;
		this.chunks = null;
		this.canvas = null;
		return false;
	}

	setKey(key: string | null | undefined) {
		this.key = key || null;
	}

	worker_(): Worker {
		if (!this.worker) {
			this.worker = new Worker(new URL('./spectrum-worker.ts', import.meta.url), {type: 'module'});
			this.worker.onmessage = (e: MessageEvent<SpectrumAnswer>) => this.result(e.data);
			this.worker.onerror = e => console.warn('spectrum worker', e.message || e);
		}
		return this.worker;
	}

	// The whole song's channel 0, once per load. The halved copy for the worker is made in slices between the page's
	// tasks: a structured clone of a 6-minute song took up to 139 ms in one go.
	async song(pcm: Float32Array | null | undefined, rate: number) {
		if (this.done || !pcm || !pcm.length || !(rate > 0)) return;
		this.done = true;
		this.chunks = null;
		const serial = this.serial;
		const t = performance.now();
		const half = rate > 32000;
		const out = new Float32Array(half ? pcm.length >> 1 : pcm.length);
		let mainMs = 0;
		let sliceMax = 0;
		for (let i = 0; i < out.length; i += SLICE) {
			const a = performance.now();
			const end = Math.min(out.length, i + SLICE);
			if (half) for (let k = i; k < end; k++) out[k] = 0.5 * (pcm[2 * k] + pcm[2 * k + 1]);
			else out.set(pcm.subarray(i, end), i);
			const ms = performance.now() - a;
			mainMs += ms;
			sliceMax = Math.max(sliceMax, ms);
			await new Promise(r => setTimeout(r, 0));
			if (serial !== this.serial) return;
		}
		this.pending = {serial, started: t, mainMs, sliceMax, pcmBytes: out.byteLength};
		const request: SpectrumRequest = {serial, pcm: out, rate: half ? rate / 2 : rate, columns: COLUMNS, rows: ROWS, size: FFT_SIZE, floorDb: FLOOR_DB};
		this.worker_().postMessage(request, [out.buffer]);
	}

	// A chunk of the streamed copy's channel 0 at sample `from`. Once `complete` (the copy's whole file is decoded) and
	// the chunks cover the song from its start without a gap, they make the picture; else the whole decode's song() does.
	// Only the copy's own end tells: a pushed song has no length known ahead.
	append(pcm: Float32Array, rate: number, from: number, complete = false) {
		if (this.done || !(rate > 0)) return;
		// a part from the start again: the copy restarted on other bytes
		if (from === 0 && pcm.length && this.chunks) this.chunks = null;
		const c = this.chunks || (this.chunks = {rate, parts: [], end: 0});
		if (c.rate !== rate) return;
		if (pcm.length) {
			c.parts.push([from, pcm.slice()]);
			c.end = Math.max(c.end, from + pcm.length);
		}
		if (!complete || !gapless(c.parts)) return;
		const all = new Float32Array(c.end);
		for (const [at, p] of c.parts) all.set(p, at);
		this.song(all, rate);
	}

	result(data: SpectrumAnswer) {
		const p = this.pending;
		if (!p || data.serial !== p.serial || p.serial !== this.serial) return;
		const canvas = document.createElement('canvas');
		canvas.width = data.columns;
		canvas.height = data.rows;
		canvas.getContext('2d')!.putImageData(new ImageData(data.rgba, data.columns, data.rows), 0, 0);
		const totalMs = performance.now() - p.started;
		if (this.stats) this.stats({mainMs: +p.mainMs.toFixed(1), sliceMaxMs: +p.sliceMax.toFixed(1), workerMs: +data.ms.toFixed(1), totalMs: +totalMs.toFixed(1), columns: data.columns, rows: data.rows, pcmBytes: p.pcmBytes, imageBytes: data.rgba.byteLength});
		this.canvas = canvas;
		this.onReady(canvas);
	}
}
