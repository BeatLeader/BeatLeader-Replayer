import {fetchOk} from './net.js';
import {inflateAll} from './pack.js';
import {downloadTarf, parseTarf} from './tarf.js';

export class CompositorAssets {
	constructor(limit = 128 * 1024 * 1024) {
		this.limit = limit;
		this.entries = new Map();
		this.size = 0;
		this.hits = 0;
		this.misses = 0;
		this.controller = new AbortController();
	}

	get(key, read, size = (value) => value.byteLength || 0) {
		if (this.entries.has(key)) {
			const entry = this.entries.get(key);
			this.entries.delete(key);
			this.entries.set(key, entry);
			this.hits++;
			return entry.promise;
		}
		this.misses++;
		const entry = {size: 0};
		entry.promise = Promise.resolve()
			.then(read)
			.then(
				(value) => {
					if (this.entries.get(key) !== entry) return value;
					entry.size = size(value);
					this.size += entry.size;
					for (const [oldKey, old] of this.entries) {
						if (this.size <= this.limit) break;
						if (!old.size) continue;
						this.entries.delete(oldKey);
						this.size -= old.size;
					}
					return value;
				},
				(error) => {
					if (this.entries.get(key) === entry) this.entries.delete(key);
					throw error;
				}
			);
		this.entries.set(key, entry);
		return entry.promise;
	}

	bytes(url) {
		return this.get(`bytes:${url}`, () => fetchOk(url, {signal: this.controller.signal}).then((r) => r.arrayBuffer()));
	}
	pack(url) {
		return this.get(`pack:${url}`, () => inflateAll(url));
	}
	tarf(url) {
		return this.get(
			`tarf:${url}`,
			async () => parseTarf(await downloadTarf(await fetchOk(url, {signal: this.controller.signal}))),
			(replay) => replay.bsor.byteLength + [...(replay.mapFiles || [])].reduce((n, [, b]) => n + b.byteLength, 0)
		);
	}
	clear() {
		this.controller.abort();
		this.entries.clear();
		this.size = 0;
	}
	stats() {
		return {entries: this.entries.size, bytes: this.size, hits: this.hits, misses: this.misses};
	}
}
