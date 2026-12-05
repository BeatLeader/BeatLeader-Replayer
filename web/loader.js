// Loads a replay and its map into the player as the bytes arrive. The session starts once the replay info, its tail,
// the played difficulty and READY_AHEAD seconds of frames past the start time are in, then sets up a time slice per
// task; frames keep streaming meanwhile.

import {fetchOk, fetchRange, fetchRangeBytes, fetchWithLogin, getApiUrl, net, normalizeLink, readChunks, replaceCdnUrl} from './net.js';
import {collectDirectoryFiles, findInfoFilePath, readMapFile} from './customlevels.js';
import {preloadSong} from './song.js';
import {pickDifficulty, setsFromBeatSaver} from './query.js';

const FRAME_SIZE = 92;
const HEAD_SIZE = 8192;
export const READY_AHEAD = 5;
const CUSTOM_LEVEL_PREFIX = 'custom_level_';
const CHIRALITY_MODES = ['VerticalStandard', 'HorizontalStandard', 'InverseStandard', 'InvertedStandard'];
const MIRROR_CHARACTERISTICS = ['Standard', 'OneSaber', 'NoArrows', '90Degree', '360Degree', 'Lightshow', 'Lawless', 'Legacy'];
const MIRROR_DIFFICULTIES = ['Easy', 'Normal', 'Hard', 'Expert', 'ExpertPlus'];
const AAC_SONG = 'song-aac';
const PREFERS_AAC = document.createElement('audio').canPlayType('audio/mp4; codecs="mp4a.40.2"') !== '' && !navigator.userAgent.toLowerCase().includes('firefox');

// with the page's own frame work under a 60 Hz frame
const SETUP_SLICE_MS = parseFloat(new URLSearchParams(location.search).get('setupSlice')) || 10;

// The next task, through a message: setTimeout's 4 ms nesting clamp would idle the setup between slices, and
// scheduler.yield's continuations outrank rendering (Chrome: no animation frame for 1.5 s of slices).
const yieldChannel = new MessageChannel();
const yieldQueue = [];
yieldChannel.port1.onmessage = () => yieldQueue.shift()();
export function yieldTask() {
	return new Promise(resolve => {
		yieldQueue.push(resolve);
		yieldChannel.port2.postMessage(0);
	});
}

function difficultyFromId(id) {
	return {1: 'Easy', 3: 'Normal', 5: 'Hard', 7: 'Expert', 9: 'ExpertPlus'}[id];
}

// The score's section offsets: frames at the frame count, notes / custom data one byte past their section type.
function layoutFromOffsets(offsets) {
	if (!offsets || !(offsets.frames > 0) || !(offsets.notes > offsets.frames)) {
		return null;
	}
	const customDataAt = offsets.customData > offsets.notes ? offsets.customData - 1 : null;
	return {framesAt: offsets.frames, framesEnd: offsets.notes - 1, customDataAt};
}

function mirrorName(names, name) {
	return names.find(n => n.toLowerCase() === (name || '').toLowerCase()) || name;
}

function mapFolderDifficultyPath(mode, difficulty) {
	const characteristic = CHIRALITY_MODES.includes(mode) ? 'Standard' : mode;
	return `${mirrorName(MIRROR_CHARACTERISTICS, characteristic)}/${mirrorName(MIRROR_DIFFICULTIES, difficulty)}.dat`;
}

function lookupMapFolderUrl(hash) {
	return fetch(net(`${getApiUrl()}/map/hash/${hash}`), {signal: AbortSignal.timeout ? AbortSignal.timeout(3000) : null})
		.then(res => (res.ok ? res.json() : null))
		.then(song => (song && song.mapFolderUrl) || '')
		.catch(() => '');
}

// The AAC copy of the song, probed with a 1-byte range request once per folder.
const MAX_SONG_PROBES = 50;
const songProbes = new Map();

function mirrorSongPath(folderUrl) {
	if (!PREFERS_AAC) return Promise.resolve('song');
	if (!songProbes.has(folderUrl)) {
		const probe = fetch(net(folderUrl + AAC_SONG), {headers: {Range: 'bytes=0-0'}}).then(
			res => (res.ok ? AAC_SONG : 'song'),
			() => 'song'
		);
		songProbes.set(folderUrl, probe);
		if (songProbes.size > MAX_SONG_PROBES) songProbes.delete(songProbes.keys().next().value);
	}
	return songProbes.get(folderUrl);
}

// The likely song preloads at once, the probed path too when it differs.
function preloadMirrorSong(folderUrl, songPath) {
	const likely = PREFERS_AAC ? AAC_SONG : 'song';
	preloadSong(net(folderUrl + likely));
	songPath.then(path => path !== likely && preloadSong(net(folderUrl + path)));
}

function normalizeHash(hash) {
	return (hash || '').toLowerCase().replace(CUSTOM_LEVEL_PREFIX, '');
}

// One file of a zip archive in memory (stored or deflated) by name, case-insensitive as the game's file system reads
// it; null when the archive lacks it.
export async function zipEntry(buffer, name) {
	const v = new DataView(buffer);
	let eocd = -1;
	for (let i = buffer.byteLength - 22; i >= Math.max(0, buffer.byteLength - 65557); i--) {
		if (v.getUint32(i, true) === 0x06054b50) {
			eocd = i;
			break;
		}
	}
	if (eocd < 0) return null;
	const want = name.toLowerCase();
	const decoder = new TextDecoder();
	let p = v.getUint32(eocd + 16, true);
	for (let n = v.getUint16(eocd + 10, true); n > 0 && v.getUint32(p, true) === 0x02014b50; n--) {
		const nameLength = v.getUint16(p + 28, true);
		const entryName = decoder.decode(new Uint8Array(buffer, p + 46, nameLength)).toLowerCase();
		if (entryName === want) {
			const method = v.getUint16(p + 10, true);
			const local = v.getUint32(p + 42, true);
			const data = new Uint8Array(buffer, local + 30 + v.getUint16(local + 26, true) + v.getUint16(local + 28, true), v.getUint32(p + 20, true));
			if (method === 0) return data.slice();
			if (method !== 8) return null;
			return new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer());
		}
		p += 46 + nameLength + v.getUint16(p + 30, true) + v.getUint16(p + 32, true);
	}
	return null;
}

// score requests made ahead (a playlist's next entry)
const PREFETCH_MAX_AGE = 10 * 60 * 1000;
const MAX_PREFETCHED = 3;
const prefetchedScores = new Map();

function requestScore(scoreId, signal) {
	return fetch(net(`${getApiUrl()}/score/${scoreId}?fallbackToRedirect=true`), {signal}).then(r => (r.status == 200 ? r.json() : null));
}

// The watch counts for the logged-in viewer. Never from an automated page (navigator.webdriver; main.js passes
// countWatch false for ?t=, ?bench): test runs would inflate BeatLeader's view counts.
function reportWatch(scoreId) {
	if (navigator.webdriver) return;
	fetchWithLogin(`${getApiUrl()}/watched/${scoreId}`).catch(() => {});
}

// BeatLeader's other replays of a player download whole with the login cookie, never by ranges.
function isOtherReplay(url) {
	return url.includes('/otherreplays/');
}

// A prefetched replay's head, tail and first frames are the requests streamReplay makes, so it continues from them;
// the page's first load (`stream`) requests every frame as one streamed response instead.
const PREFETCH_FRAMES = 1500;
const MAX_PREFETCHED_FILES = 12;
const prefetchedReplays = new Map();
const prefetchedFiles = new Map();
// a map view leaderboard row's prefetch: its frames up to the song time ahead
const MAX_HOVER_FRAME_BYTES = 512 * 1024;

// `frameBytes`: bytes of frames from the first (whole records)
function prefetchBSOR(url, offsets, {stream = false, frameBytes = PREFETCH_FRAMES * FRAME_SIZE} = {}) {
	const layout = layoutFromOffsets(offsets);
	if (!layout || prefetchedReplays.has(url) || isOtherReplay(url)) return;
	const framesFrom = layout.framesAt + 4;
	const lastFrame = layout.framesEnd - FRAME_SIZE >= framesFrom;
	const head = fetchRangeBytes(url, 0, framesFrom);
	const tail = fetchRangeBytes(url, lastFrame ? layout.framesEnd - FRAME_SIZE : layout.framesEnd, layout.customDataAt);
	let frames;
	if (framesFrom >= layout.framesEnd) frames = Promise.resolve(stream ? null : new ArrayBuffer(0));
	else if (stream) frames = fetchRange(url, framesFrom, layout.framesEnd);
	else frames = fetchRangeBytes(url, framesFrom, Math.min(framesFrom + Math.max(FRAME_SIZE, frameBytes - (frameBytes % FRAME_SIZE)), layout.framesEnd));
	const parts = Promise.all([head, tail, frames]).then(([head, tail, frames]) => (stream ? {head, tail, framesResponse: frames, frames: null, lastFrame} : {head, tail, frames, lastFrame}));
	parts.catch(() => {});
	prefetchedReplays.set(url, parts);
	if (prefetchedReplays.size > MAX_PREFETCHED) prefetchedReplays.delete(prefetchedReplays.keys().next().value);
}

function takePrefetchedBSOR(url) {
	const parts = prefetchedReplays.get(url);
	prefetchedReplays.delete(url);
	return parts ? parts.catch(() => null) : Promise.resolve(null);
}

function prefetchFile(url) {
	if (prefetchedFiles.has(url)) return prefetchedFiles.get(url);
	const request = fetchOk(url).then(r => r.arrayBuffer());
	request.catch(() => {});
	prefetchedFiles.set(url, request);
	if (prefetchedFiles.size > MAX_PREFETCHED_FILES) prefetchedFiles.delete(prefetchedFiles.keys().next().value);
	return request;
}

// null when none or it failed: the caller requests it
function takePrefetchedFile(url) {
	const request = prefetchedFiles.get(url);
	prefetchedFiles.delete(url);
	return request ? request.catch(() => null) : null;
}

// The requests fetchFolder makes: info.dat and the played difficulty, then the v4 lightshow and audio data.
// `onInfo(info.dat bytes, mode, difficulty)` once the info is in.
function prefetchFolder(folderUrl, mode, difficulty, {song = false, onInfo = null} = {}) {
	if (!folderUrl) return;
	const base = mapFolderDifficultyPath(mode, difficulty).replace(/\.dat$/, '');
	if (difficulty) prefetchFile(folderUrl + base + '.dat');
	if (song) preloadMirrorSong(folderUrl, mirrorSongPath(folderUrl));
	prefetchFile(folderUrl + 'info.dat')
		.then(bytes => {
			if (onInfo) onInfo(bytes, mode, difficulty);
			// trim drops a byte order mark too
			const info = JSON.parse(new TextDecoder().decode(bytes).trim());
			if (String(info.version || '').startsWith('4')) {
				const characteristic = CHIRALITY_MODES.includes(mode) ? 'Standard' : mode;
				const diff = (info.difficultyBeatmaps || []).find(d => (d.characteristic || '').toLowerCase() === (characteristic || '').toLowerCase() && (d.difficulty || '').toLowerCase() === (difficulty || '').toLowerCase());
				if (diff && diff.lightshowDataFilename) prefetchFile(folderUrl + base + '.lightshow.dat');
				if (info.audio && info.audio.audioDataFilename) prefetchFile(folderUrl + 'audiodata.dat');
			}
		})
		.catch(() => {});
}

// The score, then (unless the files download whole first) its replay's first parts and its map folder's files.
// `first`: the page's own first load (every frame as one streamed response). `until` (s): the frames up to that song
// time only (a map view leaderboard row under the pointer).
export function prefetchScore(scoreId, {whole = false, first = false, song = false, mirror = true, onFolderInfo = null, until = null} = {}) {
	scoreId = String(scoreId);
	if (prefetchedScores.has(scoreId)) return;
	const request = requestScore(scoreId);
	request.catch(() => {});
	prefetchedScores.set(scoreId, {request, at: Date.now()});
	if (prefetchedScores.size > MAX_PREFETCHED) prefetchedScores.delete(prefetchedScores.keys().next().value);
	request.then(
		data => {
			if (!data || !data.playerId || !data.replay) return;
			if (!whole) prefetchBSOR(replaceCdnUrl(data.replay), data.offsets, {stream: first, frameBytes: until !== null ? framesUntil(data, until) : undefined});
			const difficulty = data.difficulty || {};
			if (mirror) prefetchFolder(data.song && data.song.mapFolderUrl, difficulty.modeName, difficulty.difficultyName || difficultyFromId(difficulty.value), {song: song && !whole, onInfo: onFolderInfo});
		},
		() => {}
	);
}

// A live stream's next map. Resolves with the map folder URL ('' when BeatLeader has no mirror of the map).
export async function prefetchMap({hash, mode, difficulty, song = true, onInfo = null}) {
	const key = normalizeHash(hash).slice(0, 40);
	if (key.length < 40) return '';
	const folder = await lookupMapFolderUrl(key);
	if (folder) prefetchFolder(folder, mode, difficulty, {song, onInfo});
	return folder;
}

// The bytes of a score's frames up to song time `until` (+1 s), estimated from the frame count over the difficulty's
// length (120 frames a second without it).
export function framesUntil(data, until) {
	const layout = layoutFromOffsets(data && data.offsets);
	if (!layout) return PREFETCH_FRAMES * FRAME_SIZE;
	const count = Math.max(0, Math.floor((layout.framesEnd - layout.framesAt - 4) / FRAME_SIZE));
	const duration = (data.difficulty && data.difficulty.duration) || 0;
	const perSecond = duration > 0 && count > 0 ? count / duration : 120;
	const frames = Math.ceil(Math.max(0, until + 1) * perSecond);
	return Math.min(MAX_HOVER_FRAME_BYTES - (MAX_HOVER_FRAME_BYTES % FRAME_SIZE), Math.max(1, frames) * FRAME_SIZE);
}

function fetchScore(scoreId, signal) {
	const prefetched = prefetchedScores.get(String(scoreId));
	prefetchedScores.delete(String(scoreId));
	if (prefetched && Date.now() - prefetched.at < PREFETCH_MAX_AGE) return prefetched.request.catch(() => requestScore(scoreId, signal));
	return requestScore(scoreId, signal);
}

export class Loader {
	// `hooks`: {status(text), timing(name), info(json), environment(scene), song: {url(url, duration), pushed(duration),
	// push(bytes), end(), restart(), whole(bytes)}, ready(), failed(message), ...}
	// `song` false: the page plays no audio. `keepSong`: a local map reloaded in place keeps its song playing.
	// `keepMap`: the previous loader whose map the player keeps for a switch (only the replay is fetched).
	constructor(player, hooks, {startTime = 0, whole = false, mirror = true, customLevels = null, song = true, keepSong = false, keepMap = null, resources = null} = {}) {
		this.player = player;
		this.resources = resources;
		this.hooks = hooks;
		this.startTime = startTime;
		this.whole = whole;
		this.song = song;
		this.keepSong = keepSong;
		// false: the zip fallbacks only
		this.mirror = mirror;
		this.customLevels = customLevels;
		this.controller = new AbortController();
		this.signal = this.controller.signal;
		this.replayReady = false;
		this.mapReady = false;
		this.started = false;
		this.mapRequested = false;
		this.environment = null;
		// {passThrough, zen, mode, difficulty, chosen, sets, hash}; null for a replay
		this.preview = null;
		this.keepMap = keepMap;
		this.mapHash = null;
		this.meta = {};
		// the replay was swapped in on the kept map
		this.swapped = false;
		// every map file is in
		this.mapComplete = new Promise(resolve => (this.resolveMapComplete = resolve));
	}

	abort() {
		this.controller.abort();
	}

	mark(name) {
		this.hooks.timing(name);
	}

	fail(message) {
		if (!this.signal.aborted) this.hooks.failed(message);
	}

	// The player keeps the previous loader's map when it is the same map and difficulty; true when it did.
	keepOrReset(mode, difficulty) {
		const kept = !!this.keepMap && this.keepMap.mapHash === this.mapHash && this.player.swap_replay(mode, difficulty);
		if (this.keepMap && !kept) this.unswap();
		if (!kept) this.player.reset(mode, difficulty);
		return kept;
	}

	// `countWatch` false: an automatic next replay (a playlist's, the random replay's) or an automated page.
	async loadScore(scoreId, {countWatch = true} = {}) {
		this.hooks.status(`score ${scoreId}`);
		const data = await fetchScore(scoreId, this.signal);
		if (this.signal.aborted) return;
		this.mark('score');
		if (!data || !data.playerId) {
			this.fail(data == null ? 'This score was improved.' : data.errorMessage || 'Score not found');
			return;
		}
		this.score = data;
		const mode = data.difficulty.modeName;
		const difficulty = data.difficulty.difficultyName || difficultyFromId(data.difficulty.value);
		this.mapHash = normalizeHash(data.song.hash);
		this.meta = {song: data.song.name, mapper: data.song.mapper};
		const kept = this.keepOrReset(mode, difficulty);
		this.hooks.info({player: data.player && data.player.name, song: data.song && data.song.name, mapper: data.song && data.song.mapper, difficulty, mode});
		if (this.hooks.score) this.hooks.score(data);
		if (kept) this.adoptMap(this.keepMap);
		else this.loadMap({hash: data.song.hash, mapFolderUrl: data.song.mapFolderUrl, mode, difficulty});
		this.streamReplay(replaceCdnUrl(data.replay), data.offsets);
		if (countWatch) reportWatch(data.id);
	}

	// The old JS player's ?id= / ?hash= + playerID links (a key goes through BeatSaver), then the score as by id.
	async loadPlayerScore({id, hash, playerID, difficulty, mode, context}, options = {}) {
		this.hooks.status('score');
		try {
			if (!hash) {
				const r = await fetch(net(`https://api.beatsaver.com/maps/id/${encodeURIComponent(id)}`), {signal: this.signal});
				const d = r.ok ? await r.json() : null;
				hash = d && d.versions && d.versions[0] && d.versions[0].hash;
				if (!hash) return this.fail(`No BeatSaver map with the key ${id}.`);
			}
			const path = [context, playerID, hash, difficulty, mode].map(encodeURIComponent).join('/');
			const r = await fetch(net(`${getApiUrl()}/score/${path}`), {signal: this.signal});
			const data = r.ok ? await r.json().catch(() => null) : null;
			if (this.signal.aborted) return;
			if (!data || !data.id) return this.fail(`No ${difficulty} ${mode} score of player ${playerID} on this map.`);
			return this.loadScore(String(data.id), options);
		} catch (e) {
			if (!this.signal.aborted) this.fail(`score: ${e.message || e}`);
		}
	}

	// A map preview without a replay. `source`: {key} (BeatSaver), {hash}, {zip} (URL), {file} (a zip from disk),
	// {local} (a folder) or {leaderboard} (BeatLeader's: its hash, difficulty and characteristic). The session starts
	// once the played difficulty's files are in.
	async loadPreview(source, {mode = null, difficulty = null, passThrough = false, zen = false} = {}) {
		// back from a replay in the map view: the kept map
		const prev = this.keepMap;
		if (prev && this.player.swap_replay(mode || prev.mode || '', difficulty || prev.difficulty || '')) {
			this.preview = {passThrough, zen, mode: mode || prev.mode, difficulty: difficulty || prev.difficulty, chosen: null, sets: null, hash: prev.mapHash || ''};
			this.replayReady = true;
			this.meta = prev.meta;
			try {
				this.choose((prev.preview && prev.preview.sets) || JSON.parse(this.player.map_difficulties()));
			} catch (e) {
				return this.fail(String(e.message || e));
			}
			this.hooks.info({...this.meta, difficulty: this.difficulty, mode: this.mode, preview: true, hash: this.preview.hash});
			this.adoptMap(prev);
			return;
		}
		if (prev) this.unswap();
		this.player.reset('', '');
		this.preview = {passThrough, zen, mode, difficulty, chosen: null, sets: null, hash: null};
		this.replayReady = true;
		try {
			if (source.file) {
				this.hooks.info({song: source.file.name.replace(/\.zip$/i, ''), preview: true});
				this.mapRequested = true;
				await this.pushZipStream(source.file.stream(), source.file.size);
				return;
			}
			if (source.zip) {
				this.hooks.info({song: '', preview: true});
				this.mapRequested = true;
				await this.fetchPreviewZip(normalizeLink(source.zip));
				return;
			}
			if (source.local) {
				this.mapRequested = true;
				await this.loadLocal(source.local);
				return;
			}
			let hash = source.hash || null;
			let folder;
			let sets = null;
			let meta = {};
			if (source.leaderboard) {
				this.hooks.status('leaderboard');
				const r = await fetch(net(`${getApiUrl()}/leaderboard/${encodeURIComponent(source.leaderboard)}?page=1&count=1`), {signal: this.signal});
				const lb = r.ok ? await r.json().catch(() => null) : null;
				if (!lb || !lb.song) return this.fail(r.status === 404 || !lb ? `No BeatLeader leaderboard ${source.leaderboard}.` : 'The leaderboard did not load.');
				hash = lb.song.hash;
				folder = lb.song.mapFolderUrl;
				meta = {song: lb.song.name, mapper: lb.song.mapper};
				if (!this.preview.difficulty && lb.difficulty) {
					this.preview.difficulty = lb.difficulty.difficultyName;
					this.preview.mode = lb.difficulty.modeName;
				}
				if (lb.song.difficulties) sets = setsFromBeatSaver(lb.song.difficulties.map(d => ({characteristic: d.modeName, difficulty: d.difficultyName})));
			}
			if (source.key) {
				this.hooks.status('BeatSaver');
				const r = await fetch(net(`https://api.beatsaver.com/maps/id/${encodeURIComponent(source.key)}`), {signal: this.signal});
				const d = r.ok ? await r.json().catch(() => null) : null;
				const v = d && d.versions && d.versions[0];
				if (!v) return this.fail(r.status === 404 ? `No BeatSaver map with the key ${source.key}.` : `BeatSaver did not answer for the key ${source.key} (${r.status}).`);
				hash = v.hash;
				sets = setsFromBeatSaver(v.diffs);
				meta = {song: d.metadata && d.metadata.songName, mapper: d.metadata && d.metadata.levelAuthorName};
			} else if (hash && !sets) {
				// the picker's list before the files (an unpublished hash: the info's, once it is in)
				const r = await fetch(net(`https://api.beatsaver.com/maps/hash/${hash}`), {signal: this.signal}).catch(() => null);
				const d = r && r.ok ? await r.json().catch(() => null) : null;
				const v = d && (d.versions || []).find(x => x.hash.toLowerCase() === hash.toLowerCase());
				if (v) {
					sets = setsFromBeatSaver(v.diffs);
					meta = {song: d.metadata && d.metadata.songName, mapper: d.metadata && d.metadata.levelAuthorName};
				}
			}
			if (this.signal.aborted) return;
			this.preview.hash = (hash || '').toLowerCase();
			this.mapHash = this.preview.hash || null;
			this.meta = meta;
			if (sets) this.choose(sets);
			// the page's URL becomes the shareable ?hash= form
			if (source.leaderboard && this.hooks.previewResolved) this.hooks.previewResolved({hash: this.preview.hash, difficulty: this.difficulty, mode: this.mode});
			this.hooks.info({...meta, difficulty: this.difficulty, mode: this.mode, preview: true, hash: this.preview.hash});
			await this.loadMap({hash, mapFolderUrl: folder, mode: this.mode || '', difficulty: this.difficulty || ''});
		} catch (e) {
			// the engine's own words end without a full stop
			const message = e.message || String(e);
			if (!this.signal.aborted) this.fail(/[.!?]$/.test(message) ? message : `This map does not play: ${message}.`);
		}
	}

	// The viewer's own map folder (a directory handle, or a one-time pick's tree). `localWatch` names the files a hot
	// reload watches.
	async loadLocal({dir, folder}) {
		this.hooks.status('local map');
		const files = await collectDirectoryFiles(dir);
		const infoPath = findInfoFilePath(files);
		const infoBytes = infoPath ? await readMapFile(files, infoPath) : null;
		if (!infoBytes) throw new Error(`The folder ${folder} holds no map (no Info.dat).`);
		this.player.map_file('Info.dat', infoBytes);
		this.chooseFromInfo();
		const info = JSON.parse(this.player.map_info(infoBytes));
		this.mark('mapInfo');
		this.hooks.info({song: info.songName || folder, difficulty: this.difficulty, mode: this.mode, preview: true});
		this.setEnvironment(info.environment);
		await this.feedLocalFiles(files, info);
		this.localWatch = {dir, folder, infoName: infoPath, files: info.files};
		if (!this.keepSong) {
			const song = info.songFilename ? await readMapFile(files, info.songFilename) : null;
			if (this.signal.aborted) return;
			if (song) this.hooks.song.whole(song);
		}
		this.localMap = true;
		this.localFiles = files;
		this.mapDone();
		this.resolveMapComplete();
	}

	// the played difficulty for the preview
	choose(sets) {
		const p = this.preview;
		const pick = pickDifficulty(sets, p.mode, p.difficulty);
		if (!pick) throw new Error('This map has no playable difficulty.');
		p.chosen = pick;
		p.sets = sets;
		this.mode = pick.characteristic;
		this.difficulty = pick.difficulty;
		this.player.set_played(this.mode, this.difficulty);
		if (this.hooks.difficulties) this.hooks.difficulties(sets, pick);
	}

	// from the map's own Info.dat when no list came first
	chooseFromInfo() {
		if (!this.preview || this.preview.chosen) return;
		const sets = JSON.parse(this.player.map_difficulties());
		if (!sets) return;
		this.choose(sets);
	}

	// a failure says why in the page's words
	async fetchPreviewZip(url) {
		this.hooks.status('map zip');
		let response;
		try {
			response = await fetch(net(url), {signal: this.signal});
		} catch (e) {
			if (this.signal.aborted) return;
			let host = url;
			try {
				host = new URL(url).host;
			} catch (e2) {}
			throw new Error(`The browser could not download the zip from ${host}: its server does not let other sites download it (CORS), or it is unreachable. Download the zip and drop it here.`);
		}
		if (!response.ok) throw new Error(`The zip link answered ${response.status}${response.status === 404 ? ' (not found)' : ''}.`);
		this.zipUrl = url;
		if (this.hooks.mapSource) this.hooks.mapSource(url);
		await this.pushZipStream(response.body, +response.headers.get('content-length') || 0);
	}

	// ?link=: a BSOR or TARF URL; the map comes by the replay's hash.
	loadLink(link) {
		if (/\.tarf(?:[?#]|$)/i.test(link)) return this.loadTarfUrl(link);
		this.player.reset('', '');
		this.streamReplay(normalizeLink(replaceCdnUrl(link)), null, info => this.loadMap({hash: info.hash, mode: info.mode, difficulty: info.difficulty}));
	}

	// ?map=&bsor=: a zip URL and a BSOR URL.
	loadUrls(mapUrl, bsorUrl) {
		this.player.reset('', '');
		this.streamReplay(bsorUrl, null);
		this.mapRequested = true;
		this.fetchZip(mapUrl, []).catch(e => this.fail(String(e)));
	}

	// Local files (drag and drop / file input): a .bsor and optionally the map's .zip, else the map by hash.
	async loadFiles(bsorFile, zipFile) {
		const bytes = new Uint8Array(await bsorFile.arrayBuffer());
		if (bytes[0] === 84 && bytes[1] === 65 && bytes[2] === 82 && bytes[3] === 70) return this.loadTarf(bytes, zipFile);
		this.player.reset('', '');
		const info = JSON.parse(this.player.replay_whole(bytes));
		this.mark('replayHead');
		this.hooks.info({player: info.playerName, song: info.songName, mapper: info.mapper, difficulty: info.difficulty, mode: info.mode, replay: info});
		this.replayDone();
		if (zipFile) {
			this.mapRequested = true;
			await this.pushZipStream(zipFile.stream(), zipFile.size);
		} else {
			this.loadMap({hash: info.hash, mode: info.mode, difficulty: info.difficulty});
		}
	}

	// TARF is decoded once, then fed through the Rust player's existing replay path. Embedded files take precedence
	// over the network map; an explicitly supplied zip takes precedence over embedded files.
	async loadTarfUrl(url, mapUrl = null) {
		try {
			this.hooks.status('TARF replay');
			if (this.resources) await this.loadTarf(null, null, mapUrl, await this.resources.tarf(url));
			else {
				const {downloadTarf} = await import('./tarf.js');
				await this.loadTarf(await downloadTarf(await fetchOk(url, {signal: this.signal})), null, mapUrl);
			}
		} catch (e) {
			this.fail(`TARF replay: ${e.message || e}`);
		}
	}

	async loadTarf(bytes, zipFile = null, mapUrl = null, parsed = null) {
		const {parseTarf} = await import('./tarf.js');
		const replay = parsed || await parseTarf(bytes);
		if (this.signal.aborted) return;
		if (!replay.frames.length) throw new Error('TARF recording has no complete motion frames');
		this.tarf = replay;
		this.player.reset(replay.info.mode, replay.info.difficulty);
		const info = JSON.parse(this.player.replay_whole(replay.bsor));
		this.mapHash = normalizeHash(info.hash);
		this.mark('replayHead');
		this.hooks.info({player: info.playerName, song: info.songName, mapper: info.mapper, difficulty: info.difficulty, mode: info.mode, replay: info});
		if (this.hooks.recorded) this.hooks.recorded(replay.header);
		this.replayDone();
		if (zipFile || mapUrl) {
			this.mapRequested = true;
			if (zipFile) await this.pushZipStream(zipFile.stream(), zipFile.size);
			else await this.fetchZip(mapUrl, []);
		} else if (replay.mapFiles) {
			this.mapRequested = true;
			const files = replay.mapFiles;
			const find = name => [...files].find(([key]) => key.toLowerCase() === name.toLowerCase())?.[1];
			const infoBytes = [...files].find(([key]) => /(^|\/)info\.dat$/i.test(key))?.[1];
			if (!infoBytes) throw new Error('embedded TARF map has no Info.dat');
			const map = JSON.parse(this.player.map_info(infoBytes));
			this.setEnvironment(map.environment);
			for (const [name, data] of files) this.player.map_file(name, data);
			this.player.map_files_done();
			this.mark('mapFiles');
			const song = map.songFilename && find(map.songFilename);
			if (song && this.song) this.hooks.song.whole(song);
			this.mapDone();
			this.resolveMapComplete();
		} else {
			await this.loadMap({hash: info.hash, mode: info.mode, difficulty: info.difficulty});
		}
	}

	// A channel's live recording: `summary` the protocol's recording ({id, info: the BSOR ReplayInfo, ...}), `map` its
	// leaderboard when known, `folder` the map folder the next map's prefetch found. live.js feeds the recording's
	// sections to the player and calls liveReady / liveEnd.
	loadLive(summary, map = null, folder = undefined) {
		const i = (summary && summary.info) || {};
		const mode = i.mode || 'Standard';
		const difficulty = i.difficulty || 'ExpertPlus';
		this.mapHash = normalizeHash(i.hash || '');
		this.meta = {song: i.songName, mapper: i.mapper};
		this.live = {recordingId: summary ? summary.id : null};
		const kept = this.keepOrReset(mode, difficulty);
		this.hooks.status('live');
		// the info card reads the player info JSON's names (playerId)
		this.hooks.info({player: i.playerName, song: i.songName, mapper: i.mapper, difficulty, mode, replay: {...i, playerId: i.playerID}, live: true});
		if (kept) this.adoptMap(this.keepMap);
		else this.loadMap({hash: i.hash || '', mapFolderUrl: map && map.song && map.song.mapFolderUrl ? map.song.mapFolderUrl : folder || undefined, mode, difficulty});
	}

	// The live menu's stand-in map (an Info.dat naming the environment, one empty difficulty): the streamer's head and
	// hands play on it as a replay's frames.
	loadMenu(files) {
		this.player.reset('Standard', 'ExpertPlus');
		this.mapHash = 'menu';
		this.meta = {song: 'Menu'};
		this.live = {menu: true};
		this.hooks.status('live');
		this.mapRequested = true;
		const info = JSON.parse(this.player.map_info(files.info));
		this.player.map_file(files.difficultyName, files.difficulty);
		this.player.map_files_done();
		this.player.live_info(files.infoBytes);
		this.setEnvironment(info.environment);
		this.mapDone();
		this.resolveMapComplete();
	}

	liveInfo() {
		this.mark('replayHead');
	}

	// the live delay's worth of frames is in
	liveReady() {
		if (this.replayReady) return;
		this.mark('replayReady');
		this.replayDone();
	}

	liveEnd() {
		this.player.replay_frames_done();
		this.mark('framesDone');
		if (this.live) this.live.ended = true;
		this.liveReady();
	}

	async downloadReplay(url) {
		const response = await fetchOk(url, {signal: this.signal, credentials: isOtherReplay(url) ? 'include' : 'same-origin'});
		const bytes = new Uint8Array(await response.arrayBuffer());
		const info = JSON.parse(this.player.replay_whole(bytes));
		this.mark('replayHead');
		this.replayDone();
		return info;
	}

	// Range requests: head -> info, tail -> notes, walls, heights, pauses (the custom data after playback starts), the
	// frames streamed. Anything that fails before the replay is ready downloads it whole.
	async streamReplay(url, offsets, onInfo) {
		let ready = false;
		const gotInfo = info => {
			this.hooks.info({player: info.playerName, song: info.songName, mapper: info.mapper, difficulty: info.difficulty, mode: info.mode, replay: info});
			if (onInfo) onInfo(info);
			// a zip that arrived before the replay named the played difficulty
			if (this.mapRequested) this.environmentFromZip();
		};
		if (this.whole || isOtherReplay(url)) {
			try {
				gotInfo(await this.downloadReplay(url));
			} catch (e) {
				this.fail(`replay: ${e}`);
			}
			return;
		}
		try {
			this.hooks.status('replay');
			const known = layoutFromOffsets(offsets);
			const prefetched = known ? await takePrefetchedBSOR(url) : null;
			if (prefetched) this.mark('replayPrefetched');
			const head = prefetched ? Promise.resolve(prefetched.head) : fetchRangeBytes(url, 0, known ? known.framesAt + 4 : HEAD_SIZE, this.signal);
			const requested = known && this.requestTailAndFrames(url, known, prefetched);
			const info = JSON.parse(this.player.replay_head(new Uint8Array(await head)) || 'null');
			if (!info) throw new Error('the replay info does not fit the head request');
			this.mark('replayHead');
			const layout = {framesAt: info.framesAt, framesEnd: info.framesEnd, frameCount: info.frameCount, customDataAt: known && known.customDataAt};
			if (known && (layout.framesAt != known.framesAt || layout.framesEnd != known.framesEnd)) {
				throw new Error('Replay offsets do not match the file');
			}
			gotInfo(info);
			const parts = requested || this.requestTailAndFrames(url, layout);
			const tail = new Uint8Array(await parts.tail);
			// The tail request starts one frame early: the last frame's time is the replay's end.
			const lead = parts.lastFrame ? FRAME_SIZE : 0;
			if (lead) this.player.replay_last_frame(tail.subarray(0, lead));
			this.player.replay_tail(tail.subarray(lead));
			this.mark('replayTail');

			const start = () => {
				ready = true;
				this.mark('replayReady');
				this.replayDone();
				if (layout.customDataAt) {
					fetchRangeBytes(url, layout.customDataAt, null, this.signal).then(
						bytes => {
							this.player.replay_custom_data(new Uint8Array(bytes));
							if (this.hooks.customData) this.hooks.customData();
						},
						e => !this.signal.aborted && console.warn('Could not load the replay custom data', e)
					);
				}
			};
			const progress = (this.frames = {received: 0, total: layout.framesEnd - layout.framesAt - 4, since: performance.now()});
			if (parts.prefix && parts.prefix.byteLength) {
				progress.received += parts.prefix.byteLength;
				const last = this.player.replay_frames(new Uint8Array(parts.prefix));
				if (!ready && last >= this.readyAt()) start();
			}
			const frames = await parts.frames;
			if (frames) {
				await readChunks(
					frames,
					value => {
						progress.received += value.length;
						const last = this.player.replay_frames(value);
						if (!ready && last >= this.readyAt()) start();
					},
					this.signal
				);
			}
			this.player.replay_frames_done();
			this.mark('framesDone');
			if (!ready) start();
		} catch (e) {
			if (this.signal.aborted) return;
			if (ready) {
				console.warn('Replay frames stopped loading', e);
				this.player.replay_frames_done();
				return;
			}
			console.warn('Could not stream the replay, downloading it whole', e);
			try {
				gotInfo(await this.downloadReplay(url));
			} catch (e2) {
				this.fail(`replay: ${e2}`);
			}
		}
	}

	// The tail (from one frame early: the replay's end) and the frames past a prefetch's prefix.
	requestTailAndFrames(url, layout, prefetched = null) {
		if (prefetched && prefetched.framesResponse !== undefined) return {tail: Promise.resolve(prefetched.tail), frames: Promise.resolve(prefetched.framesResponse), lastFrame: prefetched.lastFrame, prefix: null};
		const prefix = prefetched ? prefetched.frames : null;
		const framesFrom = layout.framesAt + 4 + (prefix ? prefix.byteLength : 0);
		const frames = framesFrom < layout.framesEnd ? fetchRange(url, framesFrom, layout.framesEnd, this.signal) : Promise.resolve(null);
		frames.catch(() => {});
		if (prefetched) return {tail: Promise.resolve(prefetched.tail), frames, lastFrame: prefetched.lastFrame, prefix};
		const lastFrame = layout.framesEnd - FRAME_SIZE >= layout.framesAt + 4;
		return {tail: fetchRangeBytes(url, lastFrame ? layout.framesEnd - FRAME_SIZE : layout.framesEnd, layout.customDataAt, this.signal), frames, lastFrame, prefix: null};
	}

	replayDone() {
		this.replayReady = true;
		this.tryStart();
	}

	// The song time the received frames reach when the replay is ready (a switch staged while the song plays on: past
	// the song's time then).
	readyAt() {
		return (this.hooks.now ? Math.max(this.startTime, this.hooks.now()) : this.startTime) + READY_AHEAD;
	}

	// A 40-character hash plays from the map folder mirror, falling back to BeatSaver's zips; other hashes from
	// cdn.songs.beatleader.xyz.
	async loadMap({hash, mapFolderUrl, mode, difficulty}) {
		if (this.mapRequested) return;
		this.mapRequested = true;
		this.mode = mode;
		this.difficulty = difficulty;
		const id = normalizeHash(hash);
		// the CustomLevels folder first, when its read permission is already granted
		if (this.customLevels && id.length >= 40 && (await this.tryCustomLevels(id, false))) return;
		try {
			if (id.length >= 40) {
				const key = id.substring(0, 40);
				const zips = ['r2cdn', 'cdn'].map(prefix => `https://${prefix}.beatsaver.com/${key}.zip`);
				this.coverZips = zips;
				const folder = mapFolderUrl !== undefined ? mapFolderUrl : await lookupMapFolderUrl(key);
				if (folder && this.mirror && (await this.fetchFolder(folder))) return;
				// the current version's download URL first when it is this hash
				const fallbacks = [...zips];
				try {
					const data = await (await fetchOk(`https://api.beatsaver.com/maps/hash/${key}`, {signal: AbortSignal.timeout ? AbortSignal.timeout(5000) : null})).json();
					const current = data.versions && data.versions[0];
					if (current && current.hash.toLowerCase() == key) fallbacks.unshift(current.downloadURL);
					else if (current) fallbacks.push(current.downloadURL);
				} catch (e) {}
				await this.fetchZip(fallbacks.shift(), fallbacks);
			} else {
				const zip = `https://cdn.songs.beatleader.xyz/${hash}.zip`;
				this.coverZips = [zip];
				if (mapFolderUrl && this.mirror && (await this.fetchFolder(mapFolderUrl))) return;
				await this.fetchZip(zip, []);
			}
		} catch (e) {
			// not found online: the CustomLevels folder once more, asking for its permission
			if (this.customLevels && id.length >= 40 && !this.signal.aborted) {
				const found = await this.tryCustomLevels(id, true);
				if (found) return;
				if (found === false) {
					this.fail('Map was not found in saved CustomLevels folder. Drop the replay with its map zip');
					return;
				}
			}
			// a map preview: in the page's words
			if (this.preview) {
				const m = e.message || String(e);
				this.fail(/not found/i.test(m) ? `No map with the hash ${id} on BeatLeader or BeatSaver.` : /[.!?]$/.test(m) ? m : `This map does not play: ${m}.`);
				return;
			}
			this.fail(`map: ${e}`);
		}
	}

	// True when loaded, false when a folder was searched in vain, null when there is no folder to search.
	async tryCustomLevels(hash, requestPermission) {
		const {files, attempted} = await this.customLevels.find(hash, {requestPermission});
		if (this.signal.aborted) return true;
		if (!files) return attempted ? false : null;
		try {
			this.hooks.status('local map');
			const info = JSON.parse(this.player.map_info(await readMapFile(files, findInfoFilePath(files))));
			this.mark('mapInfo');
			this.setEnvironment(info.environment);
			await this.feedLocalFiles(files, info);
			const song = info.songFilename ? await readMapFile(files, info.songFilename) : null;
			if (this.signal.aborted) return true;
			if (song) this.hooks.song.whole(song);
			this.localMap = true;
			// Cinema reads its config and the downloaded video there
			this.localFiles = files;
			this.mapDone();
			this.resolveMapComplete();
			return true;
		} catch (e) {
			console.warn('Could not load the map from the CustomLevels folder', e);
			this.player.map_reset();
			this.environment = null;
			return false;
		}
	}

	// The played difficulty's files and the cover from a local folder.
	async feedLocalFiles(files, info) {
		for (const [name] of info.files) {
			const bytes = await readMapFile(files, name);
			if (bytes) this.player.map_file(name, bytes);
		}
		if (info.coverImageFilename) {
			const cover = await readMapFile(files, info.coverImageFilename);
			if (cover) this.player.map_file(info.coverImageFilename, cover);
		}
		this.player.map_files_done();
		this.mark('mapFiles');
	}

	// BeatLeader's map folder mirror; false when it lacks a file (the zip fallback).
	async fetchFolder(folderUrl) {
		this.hooks.status('map folder');
		this.folderUrl = folderUrl;
		const requests = {};
		const request = path => {
			if (!requests[path]) {
				const prefetched = takePrefetchedFile(folderUrl + path);
				const fresh = () => this.resources ? this.resources.bytes(folderUrl + path) : fetchOk(folderUrl + path, {signal: this.signal}).then(r => r.arrayBuffer());
				requests[path] = prefetched ? prefetched.then(bytes => bytes || fresh()) : fresh();
				requests[path].catch(() => {});
			}
			return requests[path];
		};
		// a preview without its difficulty yet: requested once the info named it
		if (this.mode) request(mapFolderDifficultyPath(this.mode, this.difficulty));
		const songPath = this.whole ? Promise.resolve('song') : mirrorSongPath(folderUrl);
		if (this.whole) request('song');
		else if (this.song) preloadMirrorSong(folderUrl, songPath);
		let info;
		try {
			const infoBytes = new Uint8Array(await request('info.dat'));
			if (this.preview && !this.preview.chosen) {
				this.player.map_file('Info.dat', infoBytes);
				this.chooseFromInfo();
			}
			info = JSON.parse(this.player.map_info(infoBytes));
			this.mark('mapInfo');
			this.setEnvironment(info.environment);
			if (!this.whole) {
				songPath.then(path => {
					if (!this.signal.aborted) this.hooks.song.url(folderUrl + path, info.songDuration);
				});
			}
			await Promise.all(
				info.files.map(async ([name, path]) => {
					this.player.map_file(name, new Uint8Array(await request(path)));
				})
			);
		} catch (e) {
			if (this.signal.aborted) return true;
			console.warn('Could not load the mirrored map, falling back to the zip', e);
			this.player.map_reset();
			this.environment = null;
			this.folderUrl = null;
			return false;
		}
		this.player.map_files_done();
		this.mark('mapFiles');
		if (this.whole) {
			this.hooks.song.whole(new Uint8Array(await request(await songPath)));
		}
		this.mapDone();
		// complete once the song's URL is handed too (after the AAC probe): else the page takes the map for one without a
		// song and starts silently
		if (!this.whole) await songPath;
		this.resolveMapComplete();
		return true;
	}

	async fetchZip(zipUrl, fallbacks) {
		this.hooks.status('map zip');
		let response;
		try {
			response = this.resources ? new Response(await this.resources.bytes(zipUrl)) : await fetchOk(zipUrl, {signal: this.signal});
		} catch (e) {
			if (this.signal.aborted) return;
			if (fallbacks.length) return this.fetchZip(fallbacks.shift(), fallbacks);
			throw new Error('Map was not found');
		}
		this.zipUrl = zipUrl;
		if (this.hooks.mapSource) this.hooks.mapSource(zipUrl);
		await this.pushZipStream(response.body, +response.headers.get('content-length') || 0);
	}

	// The zip inflates entry by entry as it downloads; the song entry streams into the song while it inflates.
	async pushZipStream(stream, total) {
		const player = this.player;
		let songStarted = false;
		const feedSong = () => {
			if (this.whole) return;
			if (player.song_restart() && songStarted) this.hooks.song.restart();
			const bytes = player.song_bytes();
			if (bytes) {
				if (!songStarted) {
					songStarted = true;
					this.hooks.song.pushed(0);
				}
				this.hooks.song.push(bytes);
			}
			if (songStarted && player.song_done()) this.hooks.song.end();
		};
		const reader = stream.getReader();
		while (true) {
			const {done, value} = await reader.read();
			if (done) break;
			player.map_zip_push(value);
			this.chooseFromInfo();
			feedSong();
			this.environmentFromZip();
			if (!this.mapReady && player.map_ready()) {
				this.mark('mapFiles');
				this.mapDone();
			}
		}
		player.map_zip_end();
		this.chooseFromInfo();
		if (this.preview && !this.preview.chosen) throw new Error('This zip holds no map (no Info.dat).');
		feedSong();
		this.environmentFromZip();
		if (!this.mapReady) {
			// throws when the archive lacks the played difficulty
			player.map_ready();
			this.mark('mapFiles');
			this.mapDone();
		}
		// not streamed: the page decodes the song whole
		this.songStreamed = songStarted;
		this.resolveMapComplete();
	}

	// The map's cover image: the zip's or local folder's entry, else from the map folder, else (the mirror may hold no
	// images) the map's zip downloaded whole (BeatSaver's CDNs ignore ranges). Null when there is none.
	async coverBytes() {
		const bytes = this.player.map_cover();
		if (bytes) return bytes;
		const name = this.player.map_cover_name();
		if (!name || !this.folderUrl) return null;
		let fetched = null;
		try {
			fetched = new Uint8Array(await (await fetchOk(this.folderUrl + name, {signal: this.signal})).arrayBuffer());
		} catch (e) {
			for (const url of this.coverZips || []) {
				if (this.signal.aborted) break;
				try {
					fetched = await zipEntry(await (await fetchOk(url, {signal: this.signal})).arrayBuffer(), name);
				} catch (e) {}
				if (fetched) break;
			}
		}
		if (this.signal.aborted) return null;
		if (!fetched) {
			console.warn('Could not load the map cover', name);
			return null;
		}
		this.player.map_file(name, fetched);
		return fetched;
	}

	environmentFromZip() {
		if (this.environment !== null) return true;
		const env = this.player.environment();
		if (env === undefined) return false;
		this.setEnvironment(env);
		return true;
	}

	setEnvironment(scene) {
		if (this.environment !== null) return;
		this.environment = scene || '';
		this.hooks.environment(this.environment);
	}

	mapDone() {
		this.mapReady = true;
		this.tryStart();
	}

	// The map the player kept for this load: the previous loader's map state taken over, nothing fetched.
	adoptMap(prev) {
		this.swapped = true;
		this.mapRequested = true;
		this.mode = this.mode || prev.mode;
		this.difficulty = this.difficulty || prev.difficulty;
		this.mapHash = this.mapHash || prev.mapHash;
		this.meta = Object.keys(this.meta).length ? this.meta : prev.meta;
		for (const k of ['folderUrl', 'coverZips', 'zipUrl', 'localMap', 'localFiles', 'localWatch', 'songStreamed']) this[k] = prev[k];
		this.resolveMapComplete();
		this.mapDone();
	}

	// The player cannot keep the map for this load: it goes on as a fresh one.
	unswap() {
		this.keepMap = null;
		if (this.hooks.unswap) this.hooks.unswap();
	}

	tryStart() {
		if (this.started || !this.replayReady || !this.mapReady || this.signal.aborted) return;
		const setupAt = performance.now();
		try {
			// a map preview: the stand-in player's session; Zen Mode keeps the walls the settings name now
			const p = this.preview;
			const zenWalls = () => (this.hooks.zenWalls && this.hooks.zenWalls()) || 0;
			if (!(p ? (p.zen ? this.player.start_preview_zen(zenWalls()) : this.player.start_preview(p.passThrough)) : this.player.start())) return;
		} catch (e) {
			this.fail(String(e));
			return;
		}
		this.started = true;
		this.runSetup(setupAt).catch(e => !this.signal.aborted && this.fail(String(e)));
	}

	// Slices with the page's tasks between them: fetches keep feeding the player and frames keep rendering meanwhile.
	async runSetup(setupAt) {
		let result;
		// [start (ms since setupAt), ms] per slice (load diagnostics)
		this.setupSlices = [];
		for (;;) {
			const t = performance.now();
			result = this.player.setup_step(SETUP_SLICE_MS);
			this.setupSlices.push([Math.round(t - setupAt), +(performance.now() - t).toFixed(1)]);
			if (result) break;
			await yieldTask();
			if (this.signal.aborted) return;
		}
		this.hooks.timing('setup', setupAt);
		this.mark('session');
		this.session = JSON.parse(result);
		this.setEnvironment(this.session.environment);
		this.hooks.ready(this.session);
	}
}
