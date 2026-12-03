// A map asked for by its hash is looked up in the Beat Saber CustomLevels folder the viewer picked (File System Access
// API: Chromium browsers) before it is downloaded: folder names with the hash first, then every folder's SongCore hash,
// cached per folder name in IndexedDB.

const CUSTOM_LEVELS_DB_NAME = 'beatleader-web-replays';
const CUSTOM_LEVELS_DB_VERSION = 1;
const CUSTOM_LEVELS_STORE_NAME = 'fileSystemHandles';
const CUSTOM_LEVELS_HANDLE_KEY = 'customLevelsDirectory';
const LOCAL_HASH_CACHE_DB_NAME = 'beatleader-web-replays-local-map-cache';
const LOCAL_HASH_CACHE_DB_VERSION = 1;
const LOCAL_HASH_CACHE_STORE_NAME = 'hashCache';
const CUSTOM_LEVEL_PREFIX = 'custom_level_';
const INFO_DAT_FILE_NAME = 'info.dat';

const $ = id => document.getElementById(id);

export function supportsCustomLevelsLookup() {
	return typeof window.showDirectoryPicker === 'function' && typeof window.indexedDB !== 'undefined';
}

function getDirectoryHandlePath(handle) {
	if (!handle) return '';
	for (const value of [handle.path, handle.fullPath, handle._path]) {
		if (typeof value === 'string' && value.length) return value;
	}
	return '';
}

function openDb(name, version, store) {
	return new Promise((resolve, reject) => {
		if (typeof window.indexedDB === 'undefined') {
			resolve(null);
			return;
		}
		const request = window.indexedDB.open(name, version);
		request.onupgradeneeded = event => {
			const db = event.target.result;
			if (!db.objectStoreNames.contains(store)) db.createObjectStore(store);
		};
		request.onsuccess = event => resolve(event.target.result);
		request.onerror = () => reject(request.error);
	});
}

async function dbGet(name, version, store, key) {
	const db = await openDb(name, version, store);
	if (!db) return null;
	try {
		return await new Promise((resolve, reject) => {
			const request = db.transaction(store, 'readonly').objectStore(store).get(key);
			request.onsuccess = () => resolve(request.result || null);
			request.onerror = () => reject(request.error);
		});
	} finally {
		db.close();
	}
}

async function dbPut(name, version, store, key, value) {
	const db = await openDb(name, version, store);
	if (!db) return;
	try {
		await new Promise((resolve, reject) => {
			const transaction = db.transaction(store, 'readwrite');
			const s = transaction.objectStore(store);
			if (value) s.put(value, key);
			else s.delete(key);
			transaction.oncomplete = () => resolve();
			transaction.onerror = () => reject(transaction.error);
			transaction.onabort = () => reject(transaction.error);
		});
	} finally {
		db.close();
	}
}

export function normalizeReplayHash(hash) {
	if (!hash || typeof hash !== 'string') return '';
	const normalized = hash.toLowerCase().replace(CUSTOM_LEVEL_PREFIX, '');
	return normalized.length >= 40 ? normalized.substring(0, 40) : '';
}

function normalizeFilePath(path) {
	if (!path || typeof path !== 'string') return '';
	return path.replace(/\\/g, '/').replace(/^\/+/, '').toLowerCase();
}

function arrayBufferToHex(buffer) {
	return [...new Uint8Array(buffer)].map(b => b.toString(16).padStart(2, '0')).join('');
}

function findInfoFilePath(fileHandles) {
	let preferred = '';
	for (const path of Object.keys(fileHandles)) {
		if (normalizeFilePath(path).split('/').pop() !== INFO_DAT_FILE_NAME) continue;
		if (path.indexOf('/') === -1) return path;
		if (!preferred || preferred.split('/').length > path.split('/').length) preferred = path;
	}
	return preferred;
}

// BeatSaver JSON sometimes has stray characters before the object
function jsonParseClean(str) {
	try {
		str = str.trim().replace(/\u0000/g, '');
		if (str[0] !== '{') str = str.substring(str.indexOf('{'));
		return JSON.parse(str);
	} catch (e) {
		return null;
	}
}

async function readJsonTextWithEncodingFallback(fileHandle) {
	const buffer = await (await fileHandle.getFile()).arrayBuffer();
	const utf8 = new TextDecoder().decode(buffer);
	if (jsonParseClean(utf8)) return utf8;
	const utf16 = new TextDecoder('UTF-16LE').decode(buffer);
	if (jsonParseClean(utf16)) return utf16;
	return '';
}

// SongCore's hash: SHA-1 of info.dat and these files (v4: the audio data and each difficulty's beatmap + lightshow,
// else every _beatmapFilename).
function getHashInputFiles(info) {
	if (!info) return [];
	if (info.version && info.version.startsWith('4')) {
		const files = [];
		if (info.audio && info.audio.audioDataFilename) files.push(info.audio.audioDataFilename);
		for (const d of info.difficultyBeatmaps || []) {
			if (d.beatmapDataFilename) files.push(d.beatmapDataFilename);
			if (d.lightshowDataFilename) files.push(d.lightshowDataFilename);
		}
		return files;
	}
	return (info._difficultyBeatmapSets || [])
		.reduce((all, set) => all.concat(set._difficultyBeatmaps || []), [])
		.map(d => d._beatmapFilename)
		.filter(Boolean);
}

async function collectDirectoryFiles(directoryHandle) {
	const files = {};
	const walk = async (dir, relative) => {
		for await (const [name, handle] of dir.entries()) {
			const path = relative ? `${relative}/${name}` : name;
			if (handle.kind === 'file') files[path] = handle;
			else if (handle.kind === 'directory') await walk(handle, path);
		}
	};
	await walk(directoryHandle, '');
	return files;
}

async function computeCustomLevelHash(fileHandles) {
	const infoPath = findInfoFilePath(fileHandles);
	if (!infoPath) return '';
	const infoText = await readJsonTextWithEncodingFallback(fileHandles[infoPath]);
	const info = infoText && jsonParseClean(infoText);
	if (!info) return '';
	const lookup = {};
	Object.keys(fileHandles).forEach(path => (lookup[normalizeFilePath(path)] = path));
	const chunks = [new TextEncoder().encode(infoText)];
	for (const name of getHashInputFiles(info)) {
		const actual = lookup[normalizeFilePath(name)];
		if (actual) chunks.push(new Uint8Array(await (await fileHandles[actual].getFile()).arrayBuffer()));
	}
	const combined = new Uint8Array(chunks.reduce((n, c) => n + c.length, 0));
	let offset = 0;
	for (const c of chunks) {
		combined.set(c, offset);
		offset += c.length;
	}
	return arrayBufferToHex(await window.crypto.subtle.digest('SHA-1', combined.buffer)).toLowerCase();
}

export class CustomLevels {
	constructor(settings) {
		this.settings = settings;
		this.handle = null;
		this.localHashCache = {};
		this.rootName = '';
		this.persistent = null;
		this.loading = this.loadHandle();
		this.setupUi();
	}

	async loadHandle() {
		if (!supportsCustomLevelsLookup()) return null;
		try {
			this.handle = await dbGet(CUSTOM_LEVELS_DB_NAME, CUSTOM_LEVELS_DB_VERSION, CUSTOM_LEVELS_STORE_NAME, CUSTOM_LEVELS_HANDLE_KEY);
			const name = this.handle && this.handle.name ? this.handle.name : '';
			const path = getDirectoryHandlePath(this.handle);
			if (this.settings.get('customLevelsFolderName') !== name || this.settings.get('customLevelsFolderPath') !== path) {
				this.settings.settings.customLevelsFolderName = name;
				this.settings.settings.customLevelsFolderPath = path;
				this.settings.sync('customLevelsFolderName');
			}
		} catch (e) {
			console.warn('Could not load saved CustomLevels directory handle', e);
			this.handle = null;
		}
		return this.handle;
	}

	// with `requestPermission` the browser may ask (needs a user gesture)
	async getHandle(requestPermission = false) {
		if (!supportsCustomLevelsLookup()) return null;
		if (this.loading) {
			await this.loading;
			this.loading = null;
		}
		if (!this.handle) return null;
		let permission = 'prompt';
		try {
			permission = await this.handle.queryPermission({mode: 'read'});
			if (permission !== 'granted' && requestPermission) permission = await this.handle.requestPermission({mode: 'read'});
		} catch (e) {
			return null;
		}
		return permission === 'granted' ? this.handle : null;
	}

	async setHandle(handle) {
		this.handle = handle || null;
		this.settings.settings.customLevelsFolderName = handle && handle.name ? handle.name : '';
		this.settings.settings.customLevelsFolderPath = getDirectoryHandlePath(handle);
		this.settings.sync('customLevelsFolderName');
		if (!supportsCustomLevelsLookup()) return;
		try {
			await dbPut(CUSTOM_LEVELS_DB_NAME, CUSTOM_LEVELS_DB_VERSION, CUSTOM_LEVELS_STORE_NAME, CUSTOM_LEVELS_HANDLE_KEY, this.handle);
		} catch (e) {
			console.warn('Could not save CustomLevels directory handle', e);
		}
		if (this.updateStatus) await this.updateStatus();
	}

	setupUi() {
		const select = $('selectCustomLevelsFolder');
		const clear = $('clearCustomLevelsFolder');
		const status = $('customLevelsFolderStatus');
		const update = async () => {
			if (!supportsCustomLevelsLookup()) {
				select.disabled = clear.disabled = true;
				status.textContent = 'CustomLevels scan is not supported in this browser.';
				status.title = '';
				return;
			}
			select.disabled = false;
			if (this.loading) await this.loading;
			const handle = this.handle;
			const savedName = this.settings.get('customLevelsFolderName');
			const savedPath = this.settings.get('customLevelsFolderPath');
			let granted = false;
			try {
				granted = !!handle && (await handle.queryPermission({mode: 'read'})) === 'granted';
			} catch (e) {}
			if (handle && granted) {
				const full = getDirectoryHandlePath(handle) || savedPath;
				status.textContent = full && full !== handle.name ? `Using: ${full}` : `Using: ${savedName || handle.name} (full path unavailable in browser)`;
				status.title = full || savedName || handle.name;
				clear.disabled = false;
			} else if (savedName) {
				const label = savedPath || savedName;
				status.textContent = `Saved: ${label} (reselect to re-authorize)`;
				status.title = label;
				clear.disabled = false;
			} else {
				status.textContent = 'No CustomLevels folder selected.';
				status.title = '';
				clear.disabled = true;
			}
		};
		this.updateStatus = update;
		select.addEventListener('click', async () => {
			try {
				await this.setHandle(await window.showDirectoryPicker());
			} catch (e) {
				if (e && e.name === 'AbortError') return;
				console.warn('Could not select CustomLevels directory', e);
				alert('Could not read the selected CustomLevels directory.');
			}
		});
		clear.addEventListener('click', () => this.setHandle(null));
		update();
	}

	// folder name -> hash and back, per root folder name
	async persistentCache(root) {
		const key = root && root.name ? root.name.toLowerCase() : '';
		if (this.persistent && this.persistent.key === key) return this.persistent;
		this.persistent = {key, folderHashes: {}, hashFolders: {}, dirty: false};
		if (!key) return this.persistent;
		try {
			const cached = await dbGet(LOCAL_HASH_CACHE_DB_NAME, LOCAL_HASH_CACHE_DB_VERSION, LOCAL_HASH_CACHE_STORE_NAME, key);
			if (cached && cached.folderHashes && cached.hashFolders) Object.assign(this.persistent, {folderHashes: cached.folderHashes, hashFolders: cached.hashFolders});
		} catch (e) {
			console.warn('Could not load persisted local hash cache', e);
		}
		return this.persistent;
	}

	async flushCache() {
		const p = this.persistent;
		if (!p || !p.dirty || !p.key) return;
		p.dirty = false;
		try {
			await dbPut(LOCAL_HASH_CACHE_DB_NAME, LOCAL_HASH_CACHE_DB_VERSION, LOCAL_HASH_CACHE_STORE_NAME, p.key, {folderHashes: p.folderHashes, hashFolders: p.hashFolders});
		} catch (e) {
			console.warn('Could not persist local hash cache', e);
		}
	}

	// {files: {path: FileSystemFileHandle} | null, attempted: a folder was searched}
	async find(hash, {requestPermission = false} = {}) {
		const target = normalizeReplayHash(hash);
		if (!target || !supportsCustomLevelsLookup()) return {files: null, attempted: false};
		const root = await this.getHandle(requestPermission);
		if (!root) return {files: null, attempted: false};
		if (this.rootName !== root.name) {
			this.localHashCache = {};
			this.rootName = root.name;
		}
		try {
			return {files: await this.findMap(root, target), attempted: true};
		} catch (e) {
			console.warn('Error while scanning CustomLevels directory', e);
			return {files: null, attempted: true};
		}
	}

	async findMap(root, target) {
		if (this.localHashCache[target]) {
			try {
				return await collectDirectoryFiles(this.localHashCache[target]);
			} catch (e) {
				delete this.localHashCache[target];
			}
		}
		const cache = await this.persistentCache(root);
		const dirs = [];
		const byName = {};
		for await (const [, handle] of root.entries()) {
			if (handle.kind !== 'directory') continue;
			dirs.push(handle);
			byName[handle.name.toLowerCase()] = handle;
		}
		// folders gone since
		for (const name of Object.keys(cache.folderHashes)) {
			if (byName[name]) continue;
			const h = cache.folderHashes[name];
			delete cache.folderHashes[name];
			if (h && cache.hashFolders[h] === name) delete cache.hashFolders[h];
			cache.dirty = true;
		}
		const cachedFolder = cache.hashFolders[target];
		if (cachedFolder && byName[cachedFolder]) {
			const files = await collectDirectoryFiles(byName[cachedFolder]);
			this.localHashCache[target] = byName[cachedFolder];
			await this.flushCache();
			return files;
		}
		const named = name => name.includes(target) || name.includes(CUSTOM_LEVEL_PREFIX + target);
		const ordered = dirs.filter(d => named(d.name.toLowerCase())).concat(dirs.filter(d => !named(d.name.toLowerCase())));
		const canHash = typeof window.crypto !== 'undefined' && window.crypto.subtle;
		for (const dir of ordered) {
			const name = dir.name.toLowerCase();
			const cachedHash = cache.folderHashes[name];
			try {
				if (named(name) || cachedHash === target) {
					const files = await collectDirectoryFiles(dir);
					this.localHashCache[target] = dir;
					await this.flushCache();
					return files;
				}
				if (cachedHash || !canHash) continue;
				const files = await collectDirectoryFiles(dir);
				const computed = await computeCustomLevelHash(files);
				if (!computed) continue;
				// set only when a concurrent lookup hashed this folder during the awaits above
				const previous = cache.folderHashes[name];
				if (previous && cache.hashFolders[previous] === name) delete cache.hashFolders[previous];
				cache.folderHashes[name] = computed;
				cache.hashFolders[computed] = name;
				cache.dirty = true;
				this.localHashCache[computed] = dir;
				if (computed === target) {
					await this.flushCache();
					return files;
				}
			} catch (e) {
				console.warn('Could not read map folder from CustomLevels', e);
			}
		}
		await this.flushCache();
		return null;
	}
}

// By its name in the info (case-insensitive, either slash).
export async function readMapFile(files, name) {
	const want = normalizeFilePath(name);
	const path = Object.keys(files).find(p => normalizeFilePath(p) === want);
	if (!path) return null;
	return new Uint8Array(await (await files[path].getFile()).arrayBuffer());
}

export {findInfoFilePath, collectDirectoryFiles, dbGet, dbPut, CUSTOM_LEVELS_DB_NAME, CUSTOM_LEVELS_DB_VERSION, CUSTOM_LEVELS_STORE_NAME, getDirectoryHandlePath};
