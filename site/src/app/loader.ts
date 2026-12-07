// Loads a replay and its map into the player as the bytes arrive. The session starts once the replay info, its tail,
// the played difficulty and READY_AHEAD seconds of frames past the start time are in, then sets up a time slice per
// task; frames keep streaming meanwhile. The rules (what is asked for in which order, how the answers read, the
// failures' texts) are crates/bsr-shell-core's loading: the score prefetch's, which early.ts starts before the engine
// package, through the boot package; the rest (the Loader's, a live stream's next map) through the engine package.

import * as boot from './boot-pkg.ts';
import {fetchOk, fetchRange, fetchRangeBytes, fetchWithLogin, getApiUrl, net, normalizeLink, readChunks, replaceCdnUrl} from './net.ts';
import {collectDirectoryFiles, findInfoFilePath, readMapFile, type CustomLevels, type DirEntry, type MapFiles} from './customlevels.ts';
import {LoadText, beatsaver_hash_url, beatsaver_key_url, leaderboard_url, load_text, lookup_folder, map_by_hash_url, map_sources, no_folder_map, player_score_error, player_score_url, preview_failure, preview_map_failure, read_beatsaver_hash, read_beatsaver_key, read_leaderboard, read_player_score, read_player_score_map, ready_at, replay_failure, replay_head_size, replay_layout, replay_map_failure, watched_url, zip_fallbacks, zip_link_failure, type Player} from './pkg/bsr_web.js';
import {preloadSong} from './song.ts';
import {pickDifficulty, type DifficultySet} from './query.ts';
import type {Tarf} from './tarf-shell.ts';

export const READY_AHEAD = boot.ready_ahead();
const CHIRALITY_MODES = ['VerticalStandard', 'HorizontalStandard', 'InverseStandard', 'InvertedStandard'];
const AAC_SONG = 'song-aac';
const PREFERS_AAC = document.createElement('audio').canPlayType('audio/mp4; codecs="mp4a.40.2"') !== '' && !navigator.userAgent.toLowerCase().includes('firefox');

// with the page's own frame work under a 60 Hz frame
const SETUP_SLICE_MS = parseFloat(new URLSearchParams(location.search).get('setupSlice') ?? '') || 10;

// The next task, through a message: setTimeout's 4 ms nesting clamp would idle the setup between slices, and
// scheduler.yield's continuations outrank rendering (Chrome: no animation frame for 1.5 s of slices).
const yieldChannel = new MessageChannel();
const yieldQueue: (() => void)[] = [];
yieldChannel.port1.onmessage = () => yieldQueue.shift()!();
export function yieldTask(): Promise<void> {
	return new Promise(resolve => {
		yieldQueue.push(resolve);
		yieldChannel.port2.postMessage(0);
	});
}

// BeatLeader's /score answer, as far as the page reads it besides the rules (readScore)
export interface ScoreJson {
	id?: number | string;
	player?: {name?: string};
	song: {name?: string; mapper?: string};
}

// A replay file's sections and the byte ranges a load reads them by: the head to the frame count, the tail from one
// frame early when there is one (its time is the replay's end), the custom data to the end
interface Layout {
	framesAt: number;
	framesEnd: number;
	customDataAt: number | null;
	framesFrom: number;
	tailFrom: number;
	// the last frame's bytes at the tail's start, else 0
	lead: number;
}

// A failed load's text
interface Failed {
	failure: string;
}

// BeatLeader's /score answer as a load reads it
interface ScoreLoad {
	mode: string;
	difficulty: string;
	hash: string;
	mapHash: string;
	// absent: unknown (looked up by the hash); null: none
	mapFolderUrl?: string | null;
	// on this site's CDN host
	replay: string;
	layout: Layout | null;
	// the difficulty's length (s), 0 unknown
	duration: number;
}

function readScore(data: ScoreJson | null): ScoreLoad | Failed {
	return JSON.parse(boot.read_score(JSON.stringify(data), location.host));
}

// A map preview's leaderboard or BeatSaver map
interface PreviewMap {
	hash: string;
	mapFolderUrl?: string | null;
	song?: string;
	mapper?: string;
	sets: DifficultySet[] | null;
}

interface LeaderboardMap extends PreviewMap {
	// the leaderboard's own difficulty
	difficulty: {difficulty?: string; mode?: string} | null;
}

// Where a map's files come from: a 40-character hash's `key` (the mirror, then BeatSaver's zips), else the songs CDN's
// `zip`
interface MapSources {
	key?: string;
	zip?: string;
	coverZips: string[];
}

// an answer's body for the rules: null unless ok
const okText = (r: Response | null): Promise<string> => (r && r.ok ? r.text().catch(() => 'null') : Promise.resolve('null'));

// Player.replay_head / replay_whole's answer
export interface ReplayHeadInfo {
	playerName?: string;
	songName?: string;
	mapper?: string;
	difficulty: string;
	mode: string;
	hash: string;
	framesAt: number;
	framesEnd: number;
	frameCount: number;
	[key: string]: unknown;
}

// Player.map_info's answer
interface MapInfo {
	songName?: string;
	environment?: string;
	songFilename?: string;
	songDuration: number;
	coverImageFilename?: string;
	// [name, path]
	files: [string, string][];
}

// The session's description (Player.setup_step's answer)
export interface LoaderSession {
	environment?: string;
	[key: string]: unknown;
}

// the mirror's path of a difficulty's file (mode / difficulty as a template string writes them)
function mapFolderDifficultyPath(mode: string | null | undefined, difficulty: string | null | undefined): string {
	return boot.map_folder_difficulty_path(String(mode), String(difficulty));
}

// '' when the mirror has none
function lookupMapFolderUrl(key: string): Promise<string> {
	return fetch(net(map_by_hash_url(getApiUrl(), key)), {signal: AbortSignal.timeout ? AbortSignal.timeout(3000) : null})
		.then(okText)
		.then(answer => lookup_folder(answer) ?? '')
		.catch(() => '');
}

// The AAC copy of the song, probed with a 1-byte range request once per folder.
const MAX_SONG_PROBES = 50;
const songProbes = new Map<string, Promise<string>>();

function mirrorSongPath(folderUrl: string): Promise<string> {
	if (!PREFERS_AAC) return Promise.resolve('song');
	let probe = songProbes.get(folderUrl);
	if (!probe) {
		probe = fetch(net(folderUrl + AAC_SONG), {headers: {Range: 'bytes=0-0'}}).then(
			res => (res.ok ? AAC_SONG : 'song'),
			() => 'song',
		);
		songProbes.set(folderUrl, probe);
		if (songProbes.size > MAX_SONG_PROBES) songProbes.delete(songProbes.keys().next().value!);
	}
	return probe;
}

// The likely song preloads at once, the probed path too when it differs.
function preloadMirrorSong(folderUrl: string, songPath: Promise<string>) {
	const likely = PREFERS_AAC ? AAC_SONG : 'song';
	preloadSong(net(folderUrl + likely));
	songPath.then(path => path !== likely && preloadSong(net(folderUrl + path)));
}

function normalizeHash(hash: string | null | undefined): string {
	return boot.normalize_hash(hash || '');
}

// One file of a zip archive in memory (stored or deflated) by name, case-insensitive as the game's file system reads
// it; null when the archive lacks it.
export async function zipEntry(buffer: ArrayBuffer, name: string): Promise<Uint8Array | null> {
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
const prefetchedScores = new Map<string, {request: Promise<ScoreJson | null>; at: number}>();

function requestScore(scoreId: string, signal?: AbortSignal): Promise<ScoreJson | null> {
	return fetch(net(boot.score_url(getApiUrl(), scoreId)), {signal}).then(r => (r.status == 200 ? r.json() : null));
}

// The watch counts for the logged-in viewer. Never from an automated page (navigator.webdriver; main.ts passes
// countWatch false for ?t=, ?bench): test runs would inflate BeatLeader's view counts.
function reportWatch(scoreId: number | string | undefined) {
	if (navigator.webdriver) return;
	fetchWithLogin(watched_url(getApiUrl(), String(scoreId))).catch(() => {});
}

// A prefetched replay's head, tail and first frames are the requests streamReplay makes, so it continues from them;
// the page's first load (`stream`) requests every frame as one streamed response instead.
const MAX_PREFETCHED_FILES = 12;

// `frames` the first frames' bytes; a streamed prefetch has `framesResponse` (every frame) instead
interface PrefetchedReplay {
	head: ArrayBuffer;
	tail: ArrayBuffer;
	frames: ArrayBuffer | null;
	framesResponse?: Response | null;
	lead: number;
}

const prefetchedReplays = new Map<string, Promise<PrefetchedReplay>>();
const prefetchedFiles = new Map<string, Promise<ArrayBuffer>>();

// `frameBytes`: bytes of frames from the first (whole records; none: the rules' prefetch)
function prefetchBSOR(url: string, layout: Layout | null, {stream = false, frameBytes}: {stream?: boolean; frameBytes?: number} = {}) {
	if (!layout || prefetchedReplays.has(url) || boot.is_other_replay(url)) return;
	const {framesFrom, framesEnd, lead} = layout;
	const head = fetchRangeBytes(url, 0, framesFrom);
	const tail = fetchRangeBytes(url, layout.tailFrom, layout.customDataAt);
	let parts: Promise<PrefetchedReplay>;
	if (stream) {
		const frames = framesFrom >= framesEnd ? Promise.resolve(null) : fetchRange(url, framesFrom, framesEnd);
		parts = Promise.all([head, tail, frames]).then(([head, tail, frames]) => ({head, tail, framesResponse: frames, frames: null, lead}));
	} else {
		const frames = framesFrom >= framesEnd ? Promise.resolve(new ArrayBuffer(0)) : fetchRangeBytes(url, framesFrom, boot.prefetch_frames_end(layout.framesAt, framesEnd, frameBytes));
		parts = Promise.all([head, tail, frames]).then(([head, tail, frames]) => ({head, tail, frames, lead}));
	}
	parts.catch(() => {});
	prefetchedReplays.set(url, parts);
	if (prefetchedReplays.size > MAX_PREFETCHED) prefetchedReplays.delete(prefetchedReplays.keys().next().value!);
}

function takePrefetchedBSOR(url: string): Promise<PrefetchedReplay | null> {
	const parts = prefetchedReplays.get(url);
	prefetchedReplays.delete(url);
	return parts ? parts.catch(() => null) : Promise.resolve(null);
}

function prefetchFile(url: string): Promise<ArrayBuffer> {
	const known = prefetchedFiles.get(url);
	if (known) return known;
	const request = fetchOk(url).then(r => r.arrayBuffer());
	request.catch(() => {});
	prefetchedFiles.set(url, request);
	if (prefetchedFiles.size > MAX_PREFETCHED_FILES) prefetchedFiles.delete(prefetchedFiles.keys().next().value!);
	return request;
}

// null when none or it failed: the caller requests it
function takePrefetchedFile(url: string): Promise<ArrayBuffer | null> | null {
	const request = prefetchedFiles.get(url);
	prefetchedFiles.delete(url);
	return request ? request.catch(() => null) : null;
}

// An info.dat's bytes, handed on as they arrive
export type InfoHandler = (bytes: ArrayBuffer | Uint8Array, mode: string, difficulty: string) => unknown;

// The requests fetchFolder makes: info.dat and the played difficulty, then the v4 lightshow and audio data.
// `onInfo(info.dat bytes, mode, difficulty)` once the info is in.
function prefetchFolder(folderUrl: string | null | undefined, mode: string, difficulty: string, {song = false, onInfo = null}: {song?: boolean; onInfo?: InfoHandler | null} = {}) {
	if (!folderUrl) return;
	const base = mapFolderDifficultyPath(mode, difficulty).replace(/\.dat$/, '');
	if (difficulty) prefetchFile(folderUrl + base + '.dat');
	if (song) preloadMirrorSong(folderUrl, mirrorSongPath(folderUrl));
	prefetchFile(folderUrl + 'info.dat')
		.then(bytes => {
			if (onInfo) onInfo(bytes, mode, difficulty);
			// trim drops a byte order mark too
			const info: {version?: string; difficultyBeatmaps?: {characteristic?: string; difficulty?: string; lightshowDataFilename?: string}[]; audio?: {audioDataFilename?: string}} = JSON.parse(new TextDecoder().decode(bytes).trim());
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
export function prefetchScore(scoreId: string | number, {whole = false, first = false, song = false, mirror = true, onFolderInfo = null, until = null}: {whole?: boolean; first?: boolean; song?: boolean; mirror?: boolean; onFolderInfo?: InfoHandler | null; until?: number | null} = {}) {
	const id = String(scoreId);
	if (prefetchedScores.has(id)) return;
	const request = requestScore(id);
	request.catch(() => {});
	prefetchedScores.set(id, {request, at: Date.now()});
	if (prefetchedScores.size > MAX_PREFETCHED) prefetchedScores.delete(prefetchedScores.keys().next().value!);
	request.then(
		data => {
			const score = readScore(data);
			if ('failure' in score || !score.replay) return;
			const {layout} = score;
			if (!whole) prefetchBSOR(score.replay, layout, {stream: first, frameBytes: until !== null && layout ? boot.frames_until(layout.framesAt, layout.framesEnd, score.duration, until) : undefined});
			if (mirror) prefetchFolder(score.mapFolderUrl, score.mode, score.difficulty, {song: song && !whole, onInfo: onFolderInfo});
		},
		() => {},
	);
}

// A live stream's next map. Resolves with the map folder URL ('' when BeatLeader has no mirror of the map).
export async function prefetchMap({hash, mode, difficulty, song = true, onInfo = null}: {hash: string; mode?: string; difficulty?: string; song?: boolean; onInfo?: InfoHandler | null}): Promise<string> {
	const {key}: MapSources = JSON.parse(map_sources(hash || ''));
	if (!key) return '';
	const folder = await lookupMapFolderUrl(key);
	if (folder) prefetchFolder(folder, mode!, difficulty!, {song, onInfo});
	return folder;
}

function fetchScore(scoreId: string, signal: AbortSignal): Promise<ScoreJson | null> {
	const prefetched = prefetchedScores.get(String(scoreId));
	prefetchedScores.delete(String(scoreId));
	if (prefetched && Date.now() - prefetched.at < PREFETCH_MAX_AGE) return prefetched.request.catch(() => requestScore(scoreId, signal));
	return requestScore(scoreId, signal);
}

// What a load hands the page while it runs (main.ts's hooks, the compositor's).
export interface LoaderHooks {
	status(text: string): void;
	timing(name: string, at?: number): void;
	now?: (() => number) | null;
	zenWalls(): number;
	info(info: unknown): void;
	recorded?(header: {colors?: unknown; hsv?: {json: unknown} | null}): void;
	score?(data: unknown): void;
	mapSource?(url: string): void;
	difficulties?(sets: DifficultySet[], pick: {characteristic: string; difficulty: string; requested?: boolean}): void;
	previewResolved?(source: {hash?: string; difficulty?: string; mode?: string}): void;
	customData?(): void;
	environment(scene: string): void;
	unswap?(): void;
	song: {
		url(url: string, duration: number): void;
		pushed(duration: number): void;
		push(bytes: Uint8Array): void;
		end(): void;
		restart(): void;
		whole(bytes: Uint8Array): void;
	};
	ready(session: unknown): void;
	failed(message: string): void;
}

// The compositor's shared downloads (compositor-assets.ts)
export interface LoaderResources {
	bytes(url: string): Promise<ArrayBuffer>;
	tarf(url: string): Promise<Tarf>;
}

export interface LoaderOptions {
	startTime?: number;
	whole?: boolean;
	mirror?: boolean;
	customLevels?: CustomLevels | null;
	song?: boolean;
	keepSong?: boolean;
	keepMap?: Loader | null;
	resources?: LoaderResources | null;
}

// A local map folder the editor saves into: the page reloads it on each save.
export interface LocalWatchTarget {
	dir: DirEntry;
	folder: string;
	infoName: string;
	files: [string, ...unknown[]][];
}

export interface PreviewState {
	passThrough: boolean;
	zen: boolean;
	mode: string | null;
	difficulty: string | null;
	chosen: {characteristic: string; difficulty: string; requested: boolean} | null;
	sets: DifficultySet[] | null;
	hash: string | null;
}

// A map preview's source: {key} (BeatSaver), {hash}, {zip} (URL), {file} (a zip from disk), {local} (a folder) or
// {leaderboard} (BeatLeader's: its hash, difficulty and characteristic)
export interface PreviewRequest {
	key?: string;
	hash?: string | null;
	zip?: string;
	file?: File;
	local?: {dir: DirEntry; folder: string};
	leaderboard?: string;
}

// A live recording's summary (live.ts, ta-live.ts): its id and its BSOR ReplayInfo
export interface LiveSummary {
	id?: unknown;
	info?: {mode?: string; difficulty?: string; hash?: string; songName?: string; mapper?: string; playerName?: string; playerID?: string} | null;
}

// The live menu's stand-in map
export interface MenuFiles {
	info: Uint8Array;
	difficulty: Uint8Array;
	difficultyName: string;
	infoBytes: Uint8Array;
}

interface ReplayParts {
	tail: Promise<ArrayBuffer>;
	frames: Promise<Response | null>;
	// the last frame's bytes at the tail's start
	lead: number;
	prefix: ArrayBuffer | null;
}

export class Loader {
	player: Player;
	resources: LoaderResources | null;
	hooks: LoaderHooks;
	startTime: number;
	whole: boolean;
	song: boolean;
	keepSong: boolean;
	// false: the zip fallbacks only
	mirror: boolean;
	customLevels: CustomLevels | null;
	controller = new AbortController();
	signal = this.controller.signal;
	replayReady = false;
	mapReady = false;
	started = false;
	mapRequested = false;
	environment: string | null = null;
	// null for a replay
	preview: PreviewState | null = null;
	keepMap: Loader | null;
	mapHash: string | null = null;
	meta: {song?: string; mapper?: string} = {};
	// the replay was swapped in on the kept map
	swapped = false;
	// every map file is in
	mapComplete: Promise<void>;
	resolveMapComplete!: () => void;
	mode?: string;
	difficulty?: string;
	score?: ScoreJson;
	tarf?: Tarf;
	live?: {recordingId?: unknown; menu?: boolean; ended?: boolean};
	localWatch?: LocalWatchTarget;
	localMap?: boolean;
	localFiles?: MapFiles;
	folderUrl?: string | null;
	coverZips?: string[];
	zipUrl?: string;
	songStreamed?: boolean;
	// the replay's frames: bytes received of the total (load diagnostics)
	frames?: {received: number; total: number; since: number};
	// [start (ms since the setup began), ms] per slice (load diagnostics)
	setupSlices?: [number, number][];
	session?: LoaderSession;

	// `song` false: the page plays no audio. `keepSong`: a local map reloaded in place keeps its song playing.
	// `keepMap`: the previous loader whose map the player keeps for a switch (only the replay is fetched).
	constructor(player: Player, hooks: LoaderHooks, {startTime = 0, whole = false, mirror = true, customLevels = null, song = true, keepSong = false, keepMap = null, resources = null}: LoaderOptions = {}) {
		this.player = player;
		this.resources = resources;
		this.hooks = hooks;
		this.startTime = startTime;
		this.whole = whole;
		this.song = song;
		this.keepSong = keepSong;
		this.mirror = mirror;
		this.customLevels = customLevels;
		this.keepMap = keepMap;
		this.mapComplete = new Promise(resolve => (this.resolveMapComplete = resolve));
	}

	abort() {
		this.controller.abort();
	}

	mark(name: string) {
		this.hooks.timing(name);
	}

	fail(message: string) {
		if (!this.signal.aborted) this.hooks.failed(message);
	}

	// The player keeps the previous loader's map when it is the same map and difficulty; true when it did.
	keepOrReset(mode: string, difficulty: string): boolean {
		const kept = !!this.keepMap && this.keepMap.mapHash === this.mapHash && this.player.swap_replay(mode, difficulty);
		if (this.keepMap && !kept) this.unswap();
		if (!kept) this.player.reset(mode, difficulty);
		return kept;
	}

	// `countWatch` false: an automatic next replay (a playlist's, the random replay's) or an automated page.
	async loadScore(scoreId: string, {countWatch = true}: {countWatch?: boolean} = {}): Promise<void> {
		this.hooks.status(`score ${scoreId}`);
		const data = await fetchScore(scoreId, this.signal);
		if (this.signal.aborted) return;
		this.mark('score');
		const score = readScore(data);
		if ('failure' in score) {
			this.fail(score.failure);
			return;
		}
		this.score = data!;
		const {mode, difficulty} = score;
		this.mapHash = score.mapHash;
		this.meta = {song: data!.song.name, mapper: data!.song.mapper};
		const kept = this.keepOrReset(mode, difficulty);
		this.hooks.info({player: data!.player && data!.player.name, song: data!.song && data!.song.name, mapper: data!.song && data!.song.mapper, difficulty, mode});
		if (this.hooks.score) this.hooks.score(data);
		if (kept) this.adoptMap(this.keepMap!);
		else this.loadMap({hash: score.hash, mapFolderUrl: score.mapFolderUrl, mode, difficulty});
		this.streamReplay(score.replay, score.layout);
		if (countWatch) reportWatch(data!.id);
	}

	// The old JS player's ?id= / ?hash= + playerID links (a key goes through BeatSaver), then the score as by id.
	async loadPlayerScore({id, hash, playerID, difficulty, mode, context}: {id: string | null; hash: string | null; playerID: string; difficulty: string; mode: string; context: string}, options: {countWatch?: boolean} = {}): Promise<void> {
		this.hooks.status('score');
		try {
			if (!hash) {
				const r = await fetch(net(beatsaver_key_url(String(id))), {signal: this.signal});
				const map: {hash: string} | Failed = JSON.parse(read_player_score_map(String(id), JSON.stringify(r.ok ? await r.json() : null)));
				if ('failure' in map) return this.fail(map.failure);
				hash = map.hash;
			}
			const r = await fetch(net(player_score_url(getApiUrl(), context, playerID, hash, difficulty, mode)), {signal: this.signal});
			const answer = await okText(r);
			if (this.signal.aborted) return;
			const score: {id: string} | Failed = JSON.parse(read_player_score(answer, playerID, difficulty, mode));
			if ('failure' in score) return this.fail(score.failure);
			return this.loadScore(score.id, options);
		} catch (e) {
			if (!this.signal.aborted) this.fail(player_score_error(String((e as Error).message || e)));
		}
	}

	// A map preview without a replay. The session starts once the played difficulty's files are in.
	async loadPreview(source: PreviewRequest, {mode = null, difficulty = null, passThrough = false, zen = false}: {mode?: string | null; difficulty?: string | null; passThrough?: boolean; zen?: boolean} = {}): Promise<void> {
		// back from a replay in the map view: the kept map
		const prev = this.keepMap;
		if (prev && this.player.swap_replay(mode || prev.mode || '', difficulty || prev.difficulty || '')) {
			this.preview = {passThrough, zen, mode: mode || prev.mode || null, difficulty: difficulty || prev.difficulty || null, chosen: null, sets: null, hash: prev.mapHash || ''};
			this.replayReady = true;
			this.meta = prev.meta;
			try {
				this.choose((prev.preview && prev.preview.sets) || JSON.parse(this.player.map_difficulties()));
			} catch (e) {
				return this.fail(String((e as Error).message || e));
			}
			this.hooks.info({...this.meta, difficulty: this.difficulty, mode: this.mode, preview: true, hash: this.preview.hash});
			this.adoptMap(prev);
			return;
		}
		if (prev) this.unswap();
		this.player.reset('', '');
		const preview: PreviewState = (this.preview = {passThrough, zen, mode, difficulty, chosen: null, sets: null, hash: null});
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
			let folder: string | null | undefined;
			let sets: DifficultySet[] | null = null;
			let meta: {song?: string; mapper?: string} = {};
			if (source.leaderboard) {
				this.hooks.status('leaderboard');
				const r = await fetch(net(leaderboard_url(getApiUrl(), source.leaderboard)), {signal: this.signal});
				const lb: LeaderboardMap | Failed = JSON.parse(read_leaderboard(source.leaderboard, r.status, await okText(r)));
				if ('failure' in lb) return this.fail(lb.failure);
				hash = lb.hash;
				folder = lb.mapFolderUrl;
				meta = {song: lb.song, mapper: lb.mapper};
				if (!preview.difficulty && lb.difficulty) {
					preview.difficulty = lb.difficulty.difficulty ?? null;
					preview.mode = lb.difficulty.mode ?? null;
				}
				if (lb.sets) sets = lb.sets;
			}
			if (source.key) {
				this.hooks.status('BeatSaver');
				const r = await fetch(net(beatsaver_key_url(source.key)), {signal: this.signal});
				const map: PreviewMap | Failed = JSON.parse(read_beatsaver_key(source.key, r.status, await okText(r)));
				if ('failure' in map) return this.fail(map.failure);
				hash = map.hash;
				sets = map.sets;
				meta = {song: map.song, mapper: map.mapper};
			} else if (hash && !sets) {
				// the picker's list before the files (an unpublished hash: the info's, once it is in)
				const r = await fetch(net(beatsaver_hash_url(hash)), {signal: this.signal}).catch(() => null);
				const map: PreviewMap | null = JSON.parse(read_beatsaver_hash(hash, await okText(r)));
				if (map) {
					sets = map.sets;
					meta = {song: map.song, mapper: map.mapper};
				}
			}
			if (this.signal.aborted) return;
			preview.hash = (hash || '').toLowerCase();
			this.mapHash = preview.hash || null;
			this.meta = meta;
			if (sets) this.choose(sets);
			// the page's URL becomes the shareable ?hash= form
			if (source.leaderboard && this.hooks.previewResolved) this.hooks.previewResolved({hash: preview.hash, difficulty: this.difficulty, mode: this.mode});
			this.hooks.info({...meta, difficulty: this.difficulty, mode: this.mode, preview: true, hash: preview.hash});
			await this.loadMap({hash, mapFolderUrl: folder, mode: this.mode || '', difficulty: this.difficulty || ''});
		} catch (e) {
			if (!this.signal.aborted) this.fail(preview_failure((e as Error).message || String(e)));
		}
	}

	// The viewer's own map folder (a directory handle, or a one-time pick's tree). `localWatch` names the files a hot
	// reload watches.
	async loadLocal({dir, folder}: {dir: DirEntry; folder: string}) {
		this.hooks.status('local map');
		const files = await collectDirectoryFiles(dir);
		const infoPath = findInfoFilePath(files);
		const infoBytes = infoPath ? await readMapFile(files, infoPath) : null;
		if (!infoBytes) throw new Error(no_folder_map(folder));
		this.player.map_file('Info.dat', infoBytes);
		this.chooseFromInfo();
		const info: MapInfo = JSON.parse(this.player.map_info(infoBytes));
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
	choose(sets: DifficultySet[]) {
		const p = this.preview!;
		const pick = pickDifficulty(sets, p.mode, p.difficulty);
		if (!pick) throw new Error(load_text(LoadText.NoPlayableDifficulty));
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
		const sets: DifficultySet[] | null = JSON.parse(this.player.map_difficulties());
		if (!sets) return;
		this.choose(sets);
	}

	// a failure says why in the page's words
	async fetchPreviewZip(url: string) {
		this.hooks.status('map zip');
		let response: Response;
		try {
			response = await fetch(net(url), {signal: this.signal});
		} catch {
			if (this.signal.aborted) return;
			let host = url;
			try {
				host = new URL(url).host;
			} catch {}
			throw new Error(zip_link_failure(undefined, host));
		}
		if (!response.ok) throw new Error(zip_link_failure(response.status, url));
		this.zipUrl = url;
		if (this.hooks.mapSource) this.hooks.mapSource(url);
		await this.pushZipStream(response.body!, +response.headers.get('content-length')! || 0);
	}

	// ?link=: a BSOR or TARF URL; the map comes by the replay's hash.
	loadLink(link: string): Promise<void> | void {
		if (/\.tarf(?:[?#]|$)/i.test(link)) return this.loadTarfUrl(link);
		this.player.reset('', '');
		this.streamReplay(normalizeLink(replaceCdnUrl(link)), null, info => this.loadMap({hash: info.hash, mode: info.mode, difficulty: info.difficulty}));
	}

	// ?map=&bsor=: a zip URL and a BSOR URL.
	loadUrls(mapUrl: string, bsorUrl: string) {
		this.player.reset('', '');
		this.streamReplay(bsorUrl, null);
		this.mapRequested = true;
		this.fetchZip(mapUrl, []).catch(e => this.fail(String(e)));
	}

	// Local files (drag and drop / file input): a .bsor and optionally the map's .zip, else the map by hash.
	async loadFiles(bsorFile: File, zipFile?: File | null): Promise<void> {
		const bytes = new Uint8Array(await bsorFile.arrayBuffer());
		if (bytes[0] === 84 && bytes[1] === 65 && bytes[2] === 82 && bytes[3] === 70) return this.loadTarf(bytes, zipFile);
		this.player.reset('', '');
		const info: ReplayHeadInfo = JSON.parse(this.player.replay_whole(bytes));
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
	async loadTarfUrl(url: string, mapUrl: string | null = null): Promise<void> {
		try {
			this.hooks.status('TARF replay');
			if (this.resources) await this.loadTarf(null, null, mapUrl, await this.resources.tarf(url));
			else {
				const {downloadTarf} = await import('./tarf-shell.ts');
				await this.loadTarf(await downloadTarf(await fetchOk(url, {signal: this.signal})), null, mapUrl);
			}
		} catch (e) {
			this.fail(`TARF replay: ${(e as Error).message || e}`);
		}
	}

	async loadTarf(bytes: Uint8Array | null, zipFile: File | null = null, mapUrl: string | null = null, parsed: Tarf | null = null): Promise<void> {
		const {parseTarf} = await import('./tarf-shell.ts');
		const replay = parsed || parseTarf(bytes!);
		if (this.signal.aborted) return;
		if (!replay.frames) throw new Error('TARF recording has no complete motion frames');
		this.tarf = replay;
		this.player.reset(replay.mode, replay.difficulty);
		const info: ReplayHeadInfo = JSON.parse(this.player.replay_whole(replay.bsor));
		this.mapHash = normalizeHash(info.hash);
		this.mark('replayHead');
		this.hooks.info({player: info.playerName, song: info.songName, mapper: info.mapper, difficulty: info.difficulty, mode: info.mode, replay: info});
		if (this.hooks.recorded) this.hooks.recorded(replay.recorded);
		this.replayDone();
		if (zipFile || mapUrl) {
			this.mapRequested = true;
			if (zipFile) await this.pushZipStream(zipFile.stream(), zipFile.size);
			else await this.fetchZip(mapUrl!, []);
		} else if (replay.mapFiles) {
			this.mapRequested = true;
			const files = replay.mapFiles;
			const find = (name: string) => [...files].find(([key]) => key.toLowerCase() === name.toLowerCase())?.[1];
			const infoBytes = [...files].find(([key]) => /(^|\/)info\.dat$/i.test(key))?.[1];
			if (!infoBytes) throw new Error('embedded TARF map has no Info.dat');
			const map: MapInfo = JSON.parse(this.player.map_info(infoBytes));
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
	// leaderboard when known, `folder` the map folder the next map's prefetch found. live.ts feeds the recording's
	// sections to the player and calls liveReady / liveEnd.
	loadLive(summary: LiveSummary | null | undefined, map: {song?: {mapFolderUrl?: string | null} | null} | null = null, folder: string | undefined = undefined) {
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
		if (kept) this.adoptMap(this.keepMap!);
		else this.loadMap({hash: i.hash || '', mapFolderUrl: map && map.song && map.song.mapFolderUrl ? map.song.mapFolderUrl : folder || undefined, mode, difficulty});
	}

	// The live menu's stand-in map (an Info.dat naming the environment, one empty difficulty): the streamer's head and
	// hands play on it as a replay's frames.
	loadMenu(files: MenuFiles) {
		this.player.reset('Standard', 'ExpertPlus');
		this.mapHash = 'menu';
		this.meta = {song: 'Menu'};
		this.live = {menu: true};
		this.hooks.status('live');
		this.mapRequested = true;
		const info: MapInfo = JSON.parse(this.player.map_info(files.info));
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

	async downloadReplay(url: string): Promise<ReplayHeadInfo> {
		const response = await fetchOk(url, {signal: this.signal, credentials: boot.is_other_replay(url) ? 'include' : 'same-origin'});
		const bytes = new Uint8Array(await response.arrayBuffer());
		const info: ReplayHeadInfo = JSON.parse(this.player.replay_whole(bytes));
		this.mark('replayHead');
		this.replayDone();
		return info;
	}

	// Range requests: head -> info, tail -> notes, walls, heights, pauses (the custom data after playback starts), the
	// frames streamed. Anything that fails before the replay is ready downloads it whole.
	// `known`: the score's offsets' layout, else the head request reads the file's.
	async streamReplay(url: string, known: Layout | null, onInfo?: (info: ReplayHeadInfo) => void) {
		let ready = false;
		const gotInfo = (info: ReplayHeadInfo) => {
			this.hooks.info({player: info.playerName, song: info.songName, mapper: info.mapper, difficulty: info.difficulty, mode: info.mode, replay: info});
			if (onInfo) onInfo(info);
			// a zip that arrived before the replay named the played difficulty
			if (this.mapRequested) this.environmentFromZip();
		};
		if (this.whole || boot.is_other_replay(url)) {
			try {
				gotInfo(await this.downloadReplay(url));
			} catch (e) {
				this.fail(replay_failure(String(e)));
			}
			return;
		}
		try {
			this.hooks.status('replay');
			const prefetched = known ? await takePrefetchedBSOR(url) : null;
			if (prefetched) this.mark('replayPrefetched');
			const head = prefetched ? Promise.resolve(prefetched.head) : fetchRangeBytes(url, 0, known ? known.framesFrom : replay_head_size(), this.signal);
			const requested = known && this.requestTailAndFrames(url, known, prefetched);
			const info: ReplayHeadInfo | null = JSON.parse(this.player.replay_head(new Uint8Array(await head)) || 'null');
			if (!info) throw new Error('the replay info does not fit the head request');
			this.mark('replayHead');
			if (known && (info.framesAt != known.framesAt || info.framesEnd != known.framesEnd)) {
				throw new Error('Replay offsets do not match the file');
			}
			const layout: Layout = known || JSON.parse(replay_layout(info.framesAt, info.framesEnd));
			gotInfo(info);
			const parts = requested || this.requestTailAndFrames(url, layout);
			const tail = new Uint8Array(await parts.tail);
			if (parts.lead) this.player.replay_last_frame(tail.subarray(0, parts.lead));
			this.player.replay_tail(tail.subarray(parts.lead));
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
						e => !this.signal.aborted && console.warn('Could not load the replay custom data', e),
					);
				}
			};
			const progress = (this.frames = {received: 0, total: layout.framesEnd - layout.framesFrom, since: performance.now()});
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
					this.signal,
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
				this.fail(replay_failure(String(e2)));
			}
		}
	}

	// The tail (from one frame early: the replay's end) and the frames past a prefetch's prefix.
	requestTailAndFrames(url: string, layout: Layout, prefetched: PrefetchedReplay | null = null): ReplayParts {
		if (prefetched && prefetched.framesResponse !== undefined) return {tail: Promise.resolve(prefetched.tail), frames: Promise.resolve(prefetched.framesResponse), lead: prefetched.lead, prefix: null};
		const prefix = prefetched ? prefetched.frames : null;
		const framesFrom = layout.framesFrom + (prefix ? prefix.byteLength : 0);
		const frames = framesFrom < layout.framesEnd ? fetchRange(url, framesFrom, layout.framesEnd, this.signal) : Promise.resolve(null);
		frames.catch(() => {});
		if (prefetched) return {tail: Promise.resolve(prefetched.tail), frames, lead: prefetched.lead, prefix};
		return {tail: fetchRangeBytes(url, layout.tailFrom, layout.customDataAt, this.signal), frames, lead: layout.lead, prefix: null};
	}

	replayDone() {
		this.replayReady = true;
		this.tryStart();
	}

	// The song time the received frames reach when the replay is ready (a switch staged while the song plays on: past
	// the song's time then).
	readyAt(): number {
		return ready_at(this.startTime, this.hooks.now ? this.hooks.now() : undefined);
	}

	// A 40-character hash plays from the map folder mirror, falling back to BeatSaver's zips; other hashes from
	// cdn.songs.beatleader.xyz.
	async loadMap({hash, mapFolderUrl, mode, difficulty}: {hash: string | null; mapFolderUrl?: string | null; mode: string; difficulty: string}) {
		if (this.mapRequested) return;
		this.mapRequested = true;
		this.mode = mode;
		this.difficulty = difficulty;
		const id = normalizeHash(hash);
		const sources: MapSources = JSON.parse(map_sources(String(hash)));
		const {key} = sources;
		// the CustomLevels folder first, when its read permission is already granted
		if (this.customLevels && key && (await this.tryCustomLevels(id, false))) return;
		try {
			this.coverZips = sources.coverZips;
			if (key) {
				const folder = mapFolderUrl !== undefined ? mapFolderUrl : await lookupMapFolderUrl(key);
				if (folder && this.mirror && (await this.fetchFolder(folder))) return;
				const versions = await fetchOk(beatsaver_hash_url(key), {signal: AbortSignal.timeout ? AbortSignal.timeout(5000) : null})
					.then(r => r.text())
					.catch(() => 'null');
				const fallbacks = zip_fallbacks(key, versions);
				await this.fetchZip(fallbacks.shift()!, fallbacks);
			} else {
				if (mapFolderUrl && this.mirror && (await this.fetchFolder(mapFolderUrl))) return;
				await this.fetchZip(sources.zip!, []);
			}
		} catch (e) {
			// not found online: the CustomLevels folder once more, asking for its permission
			if (this.customLevels && key && !this.signal.aborted) {
				const found = await this.tryCustomLevels(id, true);
				if (found) return;
				if (found === false) {
					this.fail(load_text(LoadText.NotInCustomLevels));
					return;
				}
			}
			this.fail(this.preview ? preview_map_failure(id, (e as Error).message || String(e)) : replay_map_failure(String(e)));
		}
	}

	// True when loaded, false when a folder was searched in vain, null when there is no folder to search.
	async tryCustomLevels(hash: string, requestPermission: boolean): Promise<boolean | null> {
		const {files, attempted} = await this.customLevels!.find(hash, {requestPermission});
		if (this.signal.aborted) return true;
		if (!files) return attempted ? false : null;
		try {
			this.hooks.status('local map');
			const info: MapInfo = JSON.parse(this.player.map_info((await readMapFile(files, findInfoFilePath(files)))!));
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
	async feedLocalFiles(files: MapFiles, info: MapInfo) {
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
	async fetchFolder(folderUrl: string): Promise<boolean> {
		this.hooks.status('map folder');
		this.folderUrl = folderUrl;
		const requests: Record<string, Promise<ArrayBuffer>> = {};
		const request = (path: string) => {
			if (!requests[path]) {
				const prefetched = takePrefetchedFile(folderUrl + path);
				const fresh = () => (this.resources ? this.resources.bytes(folderUrl + path) : fetchOk(folderUrl + path, {signal: this.signal}).then(r => r.arrayBuffer()));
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
		let info: MapInfo;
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
				}),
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

	async fetchZip(zipUrl: string, fallbacks: string[]): Promise<void> {
		this.hooks.status('map zip');
		let response: Response;
		try {
			response = this.resources ? new Response(await this.resources.bytes(zipUrl)) : await fetchOk(zipUrl, {signal: this.signal});
		} catch {
			if (this.signal.aborted) return;
			if (fallbacks.length) return this.fetchZip(fallbacks.shift()!, fallbacks);
			throw new Error(load_text(LoadText.MapNotFound));
		}
		this.zipUrl = zipUrl;
		if (this.hooks.mapSource) this.hooks.mapSource(zipUrl);
		await this.pushZipStream(response.body!, +response.headers.get('content-length')! || 0);
	}

	// The zip inflates entry by entry as it downloads; the song entry streams into the song while it inflates.
	async pushZipStream(stream: ReadableStream<Uint8Array>, total: number) {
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
		if (this.preview && !this.preview.chosen) throw new Error(load_text(LoadText.NoZipMap));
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
	async coverBytes(): Promise<Uint8Array | null> {
		const bytes = this.player.map_cover();
		if (bytes) return bytes;
		const name = this.player.map_cover_name();
		if (!name || !this.folderUrl) return null;
		let fetched: Uint8Array | null = null;
		try {
			fetched = new Uint8Array(await (await fetchOk(this.folderUrl + name, {signal: this.signal})).arrayBuffer());
		} catch {
			for (const url of this.coverZips || []) {
				if (this.signal.aborted) break;
				try {
					fetched = await zipEntry(await (await fetchOk(url, {signal: this.signal})).arrayBuffer(), name);
				} catch {}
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

	environmentFromZip(): boolean {
		if (this.environment !== null) return true;
		const env = this.player.environment();
		if (env === undefined) return false;
		this.setEnvironment(env);
		return true;
	}

	setEnvironment(scene: string | null | undefined) {
		if (this.environment !== null) return;
		this.environment = scene || '';
		this.hooks.environment(this.environment);
	}

	mapDone() {
		this.mapReady = true;
		this.tryStart();
	}

	// The map the player kept for this load: the previous loader's map state taken over, nothing fetched.
	adoptMap(prev: Loader) {
		this.swapped = true;
		this.mapRequested = true;
		this.mode = this.mode || prev.mode;
		this.difficulty = this.difficulty || prev.difficulty;
		this.mapHash = this.mapHash || prev.mapHash;
		this.meta = Object.keys(this.meta).length ? this.meta : prev.meta;
		this.folderUrl = prev.folderUrl;
		this.coverZips = prev.coverZips;
		this.zipUrl = prev.zipUrl;
		this.localMap = prev.localMap;
		this.localFiles = prev.localFiles;
		this.localWatch = prev.localWatch;
		this.songStreamed = prev.songStreamed;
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
	async runSetup(setupAt: number) {
		let result: string | undefined;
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
		const session: LoaderSession = (this.session = JSON.parse(result));
		this.setEnvironment(session.environment);
		this.hooks.ready(session);
	}
}
