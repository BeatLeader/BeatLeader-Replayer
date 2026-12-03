// The start page's "My maps": the viewer's CustomLevels / CustomWIPLevels listed and opened in the map preview, which
// reloads a map when the mapper saves it (LocalWatch). Folder handles (Chromium) share customlevels.js's IndexedDB store;
// Firefox and Safari have none: a one-time pick (<input webkitdirectory>, no reload on save).

import {dbGet, dbPut, CUSTOM_LEVELS_DB_NAME, CUSTOM_LEVELS_DB_VERSION, CUSTOM_LEVELS_STORE_NAME} from './customlevels.js';

export const HANDLE_KEYS = {root: 'beatSaberDirectory', wip: 'customWipLevelsDirectory'};

// 'map': an Info.dat in it; 'game': Beat Saber_Data in it; 'data': the levels folders in it; 'wip': CustomWIPLevels
// itself; 'levels': a folder of maps.
export function classifyFolder(name, childNames) {
	const lower = new Set(childNames.map(n => n.toLowerCase()));
	if (lower.has('info.dat')) return 'map';
	if (lower.has('beat saber_data')) return 'game';
	if (lower.has('customlevels') || lower.has('customwiplevels')) return 'data';
	if (name.toLowerCase() === 'customwiplevels') return 'wip';
	return 'levels';
}

function jsonClean(text) {
	text = String(text).trim().replace(/\u0000/g, '');
	if (text[0] !== '{') text = text.substring(text.indexOf('{'));
	return JSON.parse(text);
}

const DIFF_ORDER = ['Easy', 'Normal', 'Hard', 'Expert', 'ExpertPlus'];

// An Info.dat's card fields (v2 / v4); null when it is no map info.
export function parseInfo(text) {
	let j;
	try {
		j = jsonClean(text);
	} catch (e) {
		return null;
	}
	if (!j || typeof j !== 'object') return null;
	if (Array.isArray(j.difficultyBeatmaps)) {
		const song = j.song || {};
		const sets = new Map();
		const mappers = new Set();
		for (const d of j.difficultyBeatmaps) {
			const c = d.characteristic || 'Standard';
			if (!sets.has(c)) sets.set(c, []);
			sets.get(c).push({difficulty: d.difficulty, label: (d.customData && d.customData.difficultyLabel) || null});
			for (const m of (d.beatmapAuthors && d.beatmapAuthors.mappers) || []) mappers.add(m);
		}
		return {song: song.title || '', sub: song.subTitle || '', artist: song.author || '', mapper: [...mappers].join(', '), bpm: (j.audio && j.audio.bpm) || 0, cover: j.coverImageFilename || '', songFile: (j.audio && j.audio.songFilename) || '', environment: (j.environmentNames || [])[0] || '', sets: [...sets].map(([characteristic, difficulties]) => ({characteristic, difficulties}))};
	}
	if (Array.isArray(j._difficultyBeatmapSets)) {
		return {
			song: j._songName || '',
			sub: j._songSubName || '',
			artist: j._songAuthorName || '',
			mapper: j._levelAuthorName || '',
			bpm: j._beatsPerMinute || 0,
			cover: j._coverImageFilename || '',
			songFile: j._songFilename || '',
			environment: j._environmentName || '',
			sets: j._difficultyBeatmapSets.map(s => ({characteristic: s._beatmapCharacteristicName || 'Standard', difficulties: (s._difficultyBeatmaps || []).map(d => ({difficulty: d._difficulty, label: (d._customData && d._customData._difficultyLabel) || null}))})),
		};
	}
	return null;
}

// The Standard set's (else the first set's) difficulties in the game's order, and how many other sets there are.
export function badges(info) {
	const sets = info.sets || [];
	const set = sets.find(s => s.characteristic === 'Standard') || sets[0];
	const list = set ? set.difficulties.map(d => d.difficulty).sort((a, b) => DIFF_ORDER.indexOf(a) - DIFF_ORDER.indexOf(b)) : [];
	return {characteristic: set ? set.characteristic : '', list, others: Math.max(0, sets.length - 1)};
}

export function matchesFilter(item, query) {
	const words = String(query || '')
		.toLowerCase()
		.split(/\s+/)
		.filter(Boolean);
	if (!words.length) return true;
	const hay = [item.folder, item.info && item.info.song, item.info && item.info.sub, item.info && item.info.artist, item.info && item.info.mapper].join(' ').toLowerCase();
	return words.every(w => hay.includes(w));
}

// Newest Info.dat first, then by folder name.
export function sortItems(items) {
	return items.sort((a, b) => b.modified - a.modified || a.folder.localeCompare(b.folder));
}

// The info and the played difficulty's files (Player.map_info's list), lower case.
export function watchNames(infoName, files) {
	return [infoName, ...files.map(f => f[0])].filter(Boolean).map(n => n.replace(/\\/g, '/').toLowerCase());
}

export function ago(ms, now = Date.now()) {
	const s = Math.max(0, (now - ms) / 1000);
	if (s < 60) return 'just now';
	if (s < 3600) return `${Math.floor(s / 60)} min ago`;
	if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
	if (s < 86400 * 60) return `${Math.floor(s / 86400)} d ago`;
	return new Date(ms).toISOString().slice(0, 10);
}

// A one-time pick's files (webkitRelativePath) in the shape of the directory / file handles the listing and the loader
// read, rooted at the picked folder.
export function virtualTree(files) {
	const dir = name => ({kind: 'directory', name, children: new Map(), async *entries() {
		for (const [, c] of this.children) yield [c.name, c];
	}, async getDirectoryHandle(n) {
		const c = this.children.get(n.toLowerCase());
		if (!c || c.kind !== 'directory') throw new DOMException(n, 'NotFoundError');
		return c;
	}, async getFileHandle(n) {
		const c = this.children.get(n.toLowerCase());
		if (!c || c.kind !== 'file') throw new DOMException(n, 'NotFoundError');
		return c;
	}});
	let root = null;
	for (const f of files) {
		const parts = (f.webkitRelativePath || f.name).split('/').filter(Boolean);
		if (!root) root = dir(parts.length > 1 ? parts[0] : '');
		let node = root;
		for (let i = 1; i < parts.length - 1; i++) {
			const key = parts[i].toLowerCase();
			if (!node.children.has(key)) node.children.set(key, dir(parts[i]));
			node = node.children.get(key);
		}
		const name = parts[parts.length - 1];
		node.children.set(name.toLowerCase(), {kind: 'file', name, getFile: async () => f});
	}
	return root || dir('');
}

async function childNames(dir) {
	const names = [];
	for await (const [name] of dir.entries()) names.push(name);
	return names;
}

async function child(dir, name) {
	for await (const [n, h] of dir.entries()) if (n.toLowerCase() === name.toLowerCase() && h.kind === 'directory') return h;
	return null;
}

async function infoHandle(dir) {
	for await (const [n, h] of dir.entries()) if (h.kind === 'file' && n.toLowerCase() === 'info.dat') return h;
	return null;
}

function esc(s) {
	return String(s === undefined || s === null ? '' : s).replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]);
}

const DIFF_SHORT = {Easy: 'E', Normal: 'N', Hard: 'H', Expert: 'Ex', ExpertPlus: 'E+'};
const SHOWN = 120;

export class MapsFolder {
	// actions: {open({dir, folder, kind, watch}), notify(text)}
	constructor(customLevels, el, actions) {
		this.customLevels = customLevels;
		this.el = el;
		this.actions = actions;
		this.supported = typeof window.showDirectoryPicker === 'function';
		this.handles = {levels: null, wip: null, root: null};
		this.virtual = null;
		this.kind = 'levels';
		try {
			this.kind = localStorage.getItem('bsr.mapsKind') === 'wip' ? 'wip' : 'levels';
		} catch (e) {}
		this.items = {levels: null, wip: null};
		this.filter = '';
		this.limit = SHOWN;
		this.scan = 0;
		this.covers = [];
		this.$ = s => el.querySelector(s);
		this.list = this.$('.localItems');
		this.status = this.$('.localStatus');
		this.loading = this.loadHandles();
		this.$('.localPick').addEventListener('click', () => this.pick());
		this.$('.localGrant').addEventListener('click', () => this.grant());
		this.$('.localRefresh').addEventListener('click', () => this.refresh());
		const wip = this.$('.localWip');
		wip.checked = this.kind === 'wip';
		wip.addEventListener('change', () => this.setKind(wip.checked ? 'wip' : 'levels'));
		this.$('.localFilter').addEventListener('input', e => {
			this.filter = e.target.value;
			this.limit = SHOWN;
			this.render();
		});
		const input = this.$('.localInput');
		input.addEventListener('change', () => {
			const files = [...input.files];
			input.value = '';
			if (files.length) this.picked(virtualTree(files), true);
		});
		this.list.addEventListener('click', e => {
			const more = e.target.closest('.localMore');
			if (more) {
				this.limit += SHOWN;
				this.render();
				return;
			}
			const a = e.target.closest('[data-i]');
			if (!a) return;
			e.preventDefault();
			const item = this.shown[+a.dataset.i];
			if (item) this.open(item);
		});
		this.observer = typeof IntersectionObserver === 'function' ? new IntersectionObserver(entries => entries.forEach(e => e.isIntersecting && this.cover(e.target)), {root: null, rootMargin: '200px'}) : null;
	}

	// the CustomLevels handle is customlevels.js's own
	async loadHandles() {
		if (!this.supported) return;
		try {
			this.handles.root = await dbGet(CUSTOM_LEVELS_DB_NAME, CUSTOM_LEVELS_DB_VERSION, CUSTOM_LEVELS_STORE_NAME, HANDLE_KEYS.root);
			this.handles.wip = await dbGet(CUSTOM_LEVELS_DB_NAME, CUSTOM_LEVELS_DB_VERSION, CUSTOM_LEVELS_STORE_NAME, HANDLE_KEYS.wip);
			if (this.customLevels.loading) await this.customLevels.loading;
			this.handles.levels = this.customLevels.handle;
		} catch (e) {
			console.warn('maps folders', e);
		}
	}

	async store(key, handle) {
		try {
			await dbPut(CUSTOM_LEVELS_DB_NAME, CUSTOM_LEVELS_DB_VERSION, CUSTOM_LEVELS_STORE_NAME, key, handle);
		} catch (e) {
			console.warn('maps folders', e);
		}
	}

	// CustomLevels is read once per page view, WIP every time.
	async show() {
		await this.loading;
		this.renderBar();
		if (!this.items[this.kind] || this.kind === 'wip') this.refresh();
		else this.render();
	}

	setKind(kind) {
		this.kind = kind;
		try {
			localStorage.setItem('bsr.mapsKind', kind);
		} catch (e) {}
		this.limit = SHOWN;
		this.show();
	}

	// {dir} when readable now, else {need: 'pick' | 'grant' | 'missing'}
	async folder(kind, request = false) {
		if (this.virtual) {
			const dir = this.virtual[kind];
			return dir ? {dir} : {need: 'pick'};
		}
		if (!this.supported) return {need: 'pick'};
		const h = this.handles;
		const base = h.root || (kind === 'wip' ? h.wip : h.levels);
		if (!base) return {need: 'pick'};
		let perm = 'prompt';
		try {
			perm = await base.queryPermission({mode: 'read'});
			if (perm !== 'granted' && request) perm = await base.requestPermission({mode: 'read'});
		} catch (e) {
			return {need: 'pick'};
		}
		if (perm !== 'granted') return {need: 'grant', name: base.name};
		if (!h.root) return {dir: base};
		try {
			const data = await child(h.root, 'Beat Saber_Data');
			const dir = data && (await child(data, kind === 'wip' ? 'CustomWIPLevels' : 'CustomLevels'));
			return dir ? {dir} : {need: 'missing', name: kind === 'wip' ? 'CustomWIPLevels' : 'CustomLevels'};
		} catch (e) {
			return {need: 'pick'};
		}
	}

	async pick() {
		if (!this.supported) {
			this.$('.localInput').click();
			return;
		}
		let handle;
		try {
			handle = await window.showDirectoryPicker({id: 'bsr-maps', mode: 'read'});
		} catch (e) {
			if (e && e.name !== 'AbortError') this.setStatus(`The folder could not be opened: ${e.message || e}`);
			return;
		}
		await this.picked(handle, false);
	}

	// `dir`: a handle, or a one-time pick's tree
	async picked(dir, virtual) {
		const kind = classifyFolder(dir.name, await childNames(dir));
		if (kind === 'map') {
			this.open({dir, folder: dir.name, kind: 'map', virtual});
			return;
		}
		let levels = null;
		let wip = null;
		if (kind === 'game' || kind === 'data') {
			const data = kind === 'game' ? await child(dir, 'Beat Saber_Data') : dir;
			levels = data && (await child(data, 'CustomLevels'));
			wip = data && (await child(data, 'CustomWIPLevels'));
		} else if (kind === 'wip') wip = dir;
		else levels = dir;
		if (virtual) {
			this.virtual = {levels: levels || (this.virtual && this.virtual.levels), wip: wip || (this.virtual && this.virtual.wip)};
		} else if (kind === 'game' || kind === 'data') {
			this.handles.root = dir;
			await this.store(HANDLE_KEYS.root, dir);
			// the replays' local lookup reads the same CustomLevels
			if (levels) await this.customLevels.setHandle(levels);
			this.handles.levels = levels;
			this.handles.wip = wip;
			await this.store(HANDLE_KEYS.wip, wip);
		} else {
			this.handles.root = null;
			await this.store(HANDLE_KEYS.root, null);
			if (kind === 'wip') {
				this.handles.wip = dir;
				await this.store(HANDLE_KEYS.wip, dir);
			} else {
				this.handles.levels = dir;
				await this.customLevels.setHandle(dir);
			}
		}
		this.items = {levels: null, wip: null};
		const k = kind === 'wip' || (!levels && wip) ? 'wip' : this.kind;
		this.$('.localWip').checked = k === 'wip';
		this.kind = k;
		this.show();
	}

	async grant() {
		const f = await this.folder(this.kind, true);
		if (f.dir) this.refresh();
		else this.renderBar(f);
	}

	setStatus(text) {
		this.status.textContent = text;
	}

	renderBar(state) {
		const h = this.handles;
		const where = this.virtual ? 'a one-time pick' : h.root ? h.root.name : this.kind === 'wip' ? (h.wip && h.wip.name) || '' : (h.levels && h.levels.name) || '';
		this.$('.localWhere').textContent = where ? `Folder: ${where}` : '';
		this.$('.localGrant').hidden = !(state && state.need === 'grant');
		if (!this.supported) this.$('.localNote').hidden = false;
	}

	// Reads every map's Info.dat again, shown as they come.
	async refresh() {
		const kind = this.kind;
		const scan = ++this.scan;
		const f = await this.folder(kind);
		this.renderBar(f);
		if (!f.dir) {
			this.items[kind] = null;
			this.shown = [];
			this.list.innerHTML = '';
			this.setStatus(
				f.need === 'grant'
					? `Allow the page to read ${f.name} again (the browser asks once per visit).`
					: f.need === 'missing'
					? `This Beat Saber folder has no ${f.name}.`
					: this.supported
					? `Choose your Beat Saber folder (or CustomLevels / CustomWIPLevels itself, or one map's folder).`
					: `Choose your Beat Saber folder, CustomLevels or CustomWIPLevels, or one map's folder.`
			);
			return;
		}
		const items = [];
		this.items[kind] = items;
		this.setStatus('Reading the maps…');
		let n = 0;
		let last = performance.now();
		try {
			for await (const [name, h] of f.dir.entries()) {
				if (scan !== this.scan) return;
				if (h.kind !== 'directory') continue;
				n++;
				try {
					const ih = await infoHandle(h);
					if (!ih) continue;
					const file = await ih.getFile();
					const info = parseInfo(await file.text());
					if (!info) continue;
					items.push({folder: name, dir: h, info, modified: file.lastModified, kind});
				} catch (e) {}
				if (performance.now() - last > 300) {
					last = performance.now();
					this.setStatus(`Reading the maps… ${items.length}`);
					this.render();
				}
			}
		} catch (e) {
			this.setStatus(`The folder could not be read: ${e.message || e}`);
		}
		if (scan !== this.scan) return;
		this.render();
	}

	render() {
		const all = this.items[this.kind];
		if (!all) return;
		sortItems(all);
		const matched = all.filter(i => matchesFilter(i, this.filter));
		this.shown = matched.slice(0, this.limit);
		this.covers.forEach(u => URL.revokeObjectURL(u));
		this.covers = [];
		const kind = this.kind === 'wip' ? 'WIP map' : 'map';
		this.setStatus(`${all.length} ${kind}${all.length === 1 ? '' : 's'}${this.filter ? `, ${matched.length} matching` : ''}${this.supported && !this.virtual ? ' · reloaded in the preview when you save' : this.virtual ? ' · a one-time pick: no reload on save' : ''}`);
		this.list.innerHTML =
			this.shown
				.map((m, i) => {
					const b = badges(m.info);
					const diffs = b.list.map(d => `<span class="diffBadge" data-diff="${esc(d)}" title="${esc(d)}">${esc(DIFF_SHORT[d] || d)}</span>`).join('');
					return `<a class="startItem localItem" role="listitem" href="#" data-i="${i}" title="${esc(m.folder)}"><span class="startCover" data-cover="${i}"></span><span class="startText"><span class="startSong">${esc(m.info.song || m.folder)}${m.info.sub ? ` <small>${esc(m.info.sub)}</small>` : ''}</span><span class="startSub">${esc([m.info.artist, m.info.mapper].filter(Boolean).join(' · '))}</span><span class="startSub localDiffs">${diffs}${b.others ? `<span class="startMode">+${b.others}</span>` : ''}<span class="localAgo">${esc(ago(m.modified))}</span></span></span></a>`;
				})
				.join('') + (matched.length > this.shown.length ? `<button type="button" class="settingButton localMore">Show more (${matched.length - this.shown.length})</button>` : '');
		if (this.observer) this.list.querySelectorAll('[data-cover]').forEach(c => this.observer.observe(c));
		else this.list.querySelectorAll('[data-cover]').forEach(c => this.cover(c));
	}

	// read when the card scrolls into view
	async cover(el) {
		if (this.observer) this.observer.unobserve(el);
		const m = this.shown && this.shown[+el.dataset.cover];
		if (!m || !m.info.cover) return;
		try {
			const name = m.info.cover.toLowerCase();
			let fh = null;
			for await (const [n, h] of m.dir.entries()) if (h.kind === 'file' && n.toLowerCase() === name) fh = h;
			if (!fh) return;
			const url = URL.createObjectURL(await fh.getFile());
			this.covers.push(url);
			const img = document.createElement('img');
			img.className = 'startCover';
			img.alt = '';
			img.decoding = 'async';
			img.src = url;
			el.replaceWith(img);
		} catch (e) {}
	}

	open(item) {
		this.actions.open({dir: item.dir, folder: item.folder, kind: item.kind, watch: this.supported && !item.virtual && !this.virtual});
	}
}

// Watches an open local map's files (`names`, lower case) for the editor's saves: FileSystemObserver where the browser
// has it, else polling lastModified / size. onChange runs once the files have been quiet for QUIET_MS (an editor writes
// several files in one save).
const POLL_MS = 1000;
const QUIET_MS = 400;

export class LocalWatch {
	constructor(dir, names, onChange, {poll = false} = {}) {
		this.dir = dir;
		this.names = new Set(names);
		this.onChange = onChange;
		this.stopped = false;
		this.mode = !poll && typeof window.FileSystemObserver === 'function' ? 'observer' : 'poll';
		this.stamps = null;
		this.start();
	}

	async files() {
		const out = [];
		for await (const [n, h] of this.dir.entries()) if (h.kind === 'file' && this.names.has(n.toLowerCase())) out.push(h);
		return out;
	}

	async stampAll() {
		const out = {};
		for (const h of await this.files()) {
			try {
				const f = await h.getFile();
				out[h.name.toLowerCase()] = `${f.lastModified}:${f.size}`;
			} catch (e) {
				out[h.name.toLowerCase()] = 'gone';
			}
		}
		return out;
	}

	async start() {
		this.stamps = await this.stampAll();
		if (this.stopped) return;
		if (this.mode === 'observer') {
			try {
				this.observer = new window.FileSystemObserver(records => {
					if (records.some(r => r.relativePathComponents && this.names.has(String(r.relativePathComponents[r.relativePathComponents.length - 1] || '').toLowerCase()))) this.changed();
				});
				await this.observer.observe(this.dir);
				return;
			} catch (e) {
				console.warn('FileSystemObserver: polling instead', e);
				this.mode = 'poll';
			}
		}
		const tick = async () => {
			if (this.stopped) return;
			const now = await this.stampAll();
			if (this.stopped) return;
			const keys = Object.keys(now);
			if (keys.length !== Object.keys(this.stamps).length || keys.some(k => now[k] !== this.stamps[k])) {
				this.stamps = now;
				this.changed();
			}
			this.timer = setTimeout(tick, POLL_MS);
		};
		this.timer = setTimeout(tick, POLL_MS);
	}

	changed() {
		clearTimeout(this.quiet);
		this.quiet = setTimeout(() => !this.stopped && this.onChange(), QUIET_MS);
	}

	stop() {
		this.stopped = true;
		clearTimeout(this.timer);
		clearTimeout(this.quiet);
		if (this.observer) this.observer.disconnect();
	}
}
