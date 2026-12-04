// Gzip downloads inflated in pack-worker.js, off the main thread. Environment packs can start before the player exists
// (startPack) and are taken by the environment load (takePack).

import {dataUrl} from './net.js';
import {DATA} from './data.js';

let worker = null;
let nextId = 1;
const streams = new Map();

function ensureWorker() {
	if (worker) return worker;
	worker = new Worker(new URL('./pack-worker.js', import.meta.url));
	worker.onmessage = e => {
		const s = streams.get(e.data.id);
		if (!s) return;
		if (e.data.chunk) {
			s.push(new Uint8Array(e.data.chunk));
		} else {
			streams.delete(e.data.id);
			if (e.data.done) s.end();
			else s.fail(new Error(e.data.error));
		}
	};
	return worker;
}

class InflateStream {
	constructor(url) {
		this.url = url;
		this.queue = [];
		this.waiting = null;
		this.done = false;
		this.error = null;
		this.bytes = 0;
		// load diagnostics
		this.startedAt = performance.now();
		this.endedAt = null;
	}

	push(chunk) {
		this.bytes += chunk.length;
		if (this.waiting) {
			const w = this.waiting;
			this.waiting = null;
			w.resolve(chunk);
		} else {
			this.queue.push(chunk);
		}
	}

	end() {
		this.done = true;
		this.endedAt = performance.now();
		if (this.waiting) this.waiting.resolve(null);
		this.waiting = null;
	}

	fail(error) {
		this.error = error;
		if (this.waiting) this.waiting.reject(error);
		this.waiting = null;
	}

	// null after the last chunk
	next() {
		if (this.queue.length) return Promise.resolve(this.queue.shift());
		if (this.error) return Promise.reject(this.error);
		if (this.done) return Promise.resolve(null);
		return new Promise((resolve, reject) => (this.waiting = {resolve, reject}));
	}
}

export function inflate(url) {
	const href = new URL(url, location.href).href;
	const id = nextId++;
	const stream = new InflateStream(href);
	streams.set(id, stream);
	ensureWorker().postMessage({id, url: href});
	return stream;
}

export async function inflateAll(url) {
	const stream = inflate(url);
	const parts = [];
	for (let c; (c = await stream.next()); ) parts.push(c);
	if (parts.length === 1) return parts[0];
	const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
	let at = 0;
	for (const p of parts) {
		out.set(p, at);
		at += p.length;
	}
	return out;
}

// started ahead, by pack name
const packs = new Map();

// the classic stage is not game-derived: it ships with the page
export function packUrl(env) {
	if (env === 'classic') return 'assets/classic.bsenv.gz';
	const name = DATA.packs[env];
	if (!name) throw new Error(`no environment pack "${env}"`);
	return dataUrl(name);
}

export function startPack(env) {
	if (!packs.has(env)) packs.set(env, inflate(packUrl(env)));
	return packs.get(env);
}

// A pack started ahead that will not be taken: its chunks go once the worker's stream ends.
export function dropPack(env) {
	packs.delete(env);
}

export function takePack(env) {
	const stream = packs.get(env) || inflate(packUrl(env));
	packs.delete(env);
	return stream;
}
