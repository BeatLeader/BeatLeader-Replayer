// Gzip downloads inflated in pack-worker.ts, off the main thread. Environment packs can start before the player exists
// (startPack) and are taken by the environment load (takePack).

import {dataUrl} from './net.ts';
import type {PackRequest, PackMessage} from './pack-worker.ts';
import DATA from '../../../shared/data.json' with {type: 'json'};

let worker: Worker | null = null;
let nextId = 1;
const streams = new Map<number, InflateStream>();

function ensureWorker(): Worker {
	if (worker) return worker;
	worker = new Worker(new URL('./pack-worker.ts', import.meta.url), {type: 'module'});
	worker.onmessage = (e: MessageEvent<PackMessage>) => {
		const d = e.data;
		const s = streams.get(d.id);
		if (!s) return;
		if ('chunk' in d) {
			s.push(new Uint8Array(d.chunk));
		} else {
			streams.delete(d.id);
			if ('done' in d) s.end();
			else s.fail(new Error(d.error));
		}
	};
	return worker;
}

export class InflateStream {
	url: string;
	queue: Uint8Array[] = [];
	waiting: {resolve: (chunk: Uint8Array | null) => void; reject: (error: Error) => void} | null = null;
	done = false;
	error: Error | null = null;
	bytes = 0;
	// load diagnostics
	startedAt = performance.now();
	endedAt: number | null = null;

	constructor(url: string) {
		this.url = url;
	}

	push(chunk: Uint8Array) {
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

	fail(error: Error) {
		this.error = error;
		if (this.waiting) this.waiting.reject(error);
		this.waiting = null;
	}

	// null after the last chunk
	next(): Promise<Uint8Array | null> {
		if (this.queue.length) return Promise.resolve(this.queue.shift()!);
		if (this.error) return Promise.reject(this.error);
		if (this.done) return Promise.resolve(null);
		return new Promise((resolve, reject) => (this.waiting = {resolve, reject}));
	}
}

export function inflate(url: string): InflateStream {
	const href = new URL(url, location.href).href;
	const id = nextId++;
	const stream = new InflateStream(href);
	streams.set(id, stream);
	ensureWorker().postMessage({id, url: href} satisfies PackRequest);
	return stream;
}

export async function inflateAll(url: string): Promise<Uint8Array> {
	const stream = inflate(url);
	const parts: Uint8Array[] = [];
	for (let c: Uint8Array | null; (c = await stream.next()); ) parts.push(c);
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
const packs = new Map<string, InflateStream>();

// the classic stage is not game-derived: it ships with the page
export function packUrl(env: string): string {
	if (env === 'classic') return 'assets/classic.bsenv.gz';
	const name = (DATA.packs as Record<string, string | undefined>)[env];
	if (!name) throw new Error(`no environment pack "${env}"`);
	return dataUrl(name);
}

export function startPack(env: string): InflateStream {
	let stream = packs.get(env);
	if (!stream) packs.set(env, (stream = inflate(packUrl(env))));
	return stream;
}

// A pack started ahead that will not be taken: its chunks go once the worker's stream ends.
export function dropPack(env: string) {
	packs.delete(env);
}

export function takePack(env: string): InflateStream {
	const stream = packs.get(env) || inflate(packUrl(env));
	packs.delete(env);
	return stream;
}
