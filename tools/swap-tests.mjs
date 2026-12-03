// Tests of the map view's replay swap: web/loader.js's Loader with `keepMap` (the previous load, whose map the player
// keeps: Player.swap_replay) against a recording stand-in Player and fetch, web/stage.js's staged switch, and
// web/vivify-keep.js (whether kept Vivify content serves the next replay).
//   node tools/swap-tests.mjs [web dir]   (default web/)
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(process.argv[2] || path.join(HERE, '..', 'web'));

globalThis.location = {hostname: 'replayx.beatleader.com', host: 'replayx.beatleader.com', href: 'https://replayx.beatleader.com/', origin: 'https://replayx.beatleader.com', search: '', pathname: '/'};
globalThis.document = {createElement: () => ({canPlayType: () => ''}), addEventListener: () => {}};

// fetch: the score API and the replay's byte ranges; anything else 404 (a map file asked for is a test failure)
const FRAME = 92;
const FRAMES_AT = 300;
const FRAME_COUNT = 9000;
const FRAMES_END = FRAMES_AT + 4 + FRAME_COUNT * FRAME;
const FILE_END = FRAMES_END + 20000;
let requests = [];
let lastFetch = 0;
let slowChunks = 0;
let scoreHash = 'ABCDEF0123456789ABCDEF0123456789ABCDEF01';
globalThis.fetch = async (url, opts = {}) => {
	const range = opts.headers && opts.headers.Range;
	requests.push({url: String(url), range: range || null});
	lastFetch = Date.now();
	if (/\/score\/\d+/.test(url)) {
		const id = String(url).match(/\/score\/(\d+)/)[1];
		return new Response(
			JSON.stringify({
				id: +id,
				playerId: '7',
				player: {name: 'P' + id},
				replay: `https://cdn.replays.beatleader.com/${id}.bsor`,
				offsets: {frames: FRAMES_AT, notes: FRAMES_END + 1, customData: FILE_END - 100 + 1},
				difficulty: {modeName: 'Standard', difficultyName: 'ExpertPlus', value: 9},
				song: {hash: scoreHash, mapFolderUrl: 'https://cdn.maps.beatleader.com/folder/', name: 'Song', mapper: 'Mapper'},
			}),
			{status: 200}
		);
	}
	if (/\.bsor$/.test(url) && range) {
		const [, from, to] = range.match(/bytes=(\d+)-(\d*)/);
		const end = to === '' ? FILE_END : +to + 1;
		// `slowChunks`: a frames range streams in parts of that many bytes, 3 ms apart
		if (slowChunks && end - +from > slowChunks) {
			let left = end - +from;
			const body = new ReadableStream({
				async pull(c) {
					await new Promise(r => setTimeout(r, 3));
					const n = Math.min(slowChunks, left);
					left -= n;
					c.enqueue(new Uint8Array(n));
					if (left <= 0) c.close();
				},
			});
			return new Response(body, {status: 206});
		}
		return new Response(new Uint8Array(end - +from), {status: 206});
	}
	return new Response('', {status: 404});
};

const {Loader, READY_AHEAD, prefetchScore, framesUntil} = await import(pathToFileURL(path.join(WEB, 'loader.js')).href);
const keep = await import(pathToFileURL(path.join(WEB, 'vivify-keep.js')).href);

let passed = 0;
let failed = 0;
function eq(name, got, want) {
	const a = JSON.stringify(got);
	const b = JSON.stringify(want);
	if (a === b) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}\n  got  ${a}\n  want ${b}`);
	}
}

// A stand-in Player: records its calls; the map's files are "in" for (Standard, ExpertPlus) only.
class FakePlayer {
	constructor({swaps = true} = {}) {
		this.calls = [];
		this.swaps = swaps;
		this.received = 0;
		this.setupDone = false;
	}
	log(name, ...args) {
		this.calls.push([name, ...args]);
	}
	names() {
		return this.calls.map(c => c[0]);
	}
	reset(mode, difficulty) {
		this.log('reset', mode, difficulty);
	}
	swap_replay(mode, difficulty) {
		this.log('swap_replay', mode, difficulty);
		return this.swaps && mode === 'Standard' && difficulty === 'ExpertPlus';
	}
	replay_head(bytes) {
		this.log('replay_head', bytes.length);
		return JSON.stringify({playerName: 'P', songName: 'Song', mapper: 'Mapper', difficulty: 'ExpertPlus', mode: 'Standard', hash: scoreHash, framesAt: FRAMES_AT, framesEnd: FRAMES_END, frameCount: FRAME_COUNT, gameVersion: '1.40.8_7379'});
	}
	replay_last_frame(bytes) {
		this.log('replay_last_frame', bytes.length);
	}
	replay_tail(bytes) {
		this.log('replay_tail', bytes.length);
	}
	replay_frames(bytes) {
		this.received += bytes.length;
		// 90 frames a second from 0
		return Math.floor(this.received / FRAME) / 90;
	}
	replay_frames_done() {
		this.log('replay_frames_done');
	}
	replay_custom_data(bytes) {
		this.log('replay_custom_data', bytes.length);
	}
	environment() {
		return 'BigMirrorEnvironment';
	}
	start() {
		this.log('start');
		return true;
	}
	start_preview(passThrough) {
		this.log('start_preview', passThrough);
		return true;
	}
	start_preview_zen(walls) {
		this.log('start_preview_zen', walls);
		return true;
	}
	setup_step() {
		this.log('setup_step');
		return JSON.stringify({environment: 'BigMirrorEnvironment', streaming: true});
	}
	map_difficulties() {
		return JSON.stringify([{characteristic: 'Standard', difficulties: [{difficulty: 'Expert', rank: 7}, {difficulty: 'ExpertPlus', rank: 9}]}]);
	}
	set_played(mode, difficulty) {
		this.log('set_played', mode, difficulty);
	}
	map_info() {
		this.log('map_info');
		throw new Error('no map files in these tests');
	}
	map_file() {
		this.log('map_file');
	}
	map_reset() {
		this.log('map_reset');
	}
}

function makeHooks() {
	const h = {events: [], session: null};
	const ev = (name, v) => h.events.push(v === undefined ? name : [name, v]);
	Object.assign(h, {
		status: () => {},
		timing: () => {},
		info: i => ev('info', i),
		score: () => ev('score'),
		mapSource: () => ev('mapSource'),
		environment: e => ev('environment', e),
		difficulties: (sets, pick) => ev('difficulties', pick && pick.difficulty),
		previewResolved: () => ev('previewResolved'),
		customData: () => ev('customData'),
		ready: s => {
			h.session = s;
			ev('ready');
		},
		failed: m => ev('failed', m),
		unswap: () => ev('unswap'),
		song: {url: u => ev('song.url', u), pushed: () => ev('song.pushed'), push: () => {}, end: () => {}, restart: () => {}, whole: () => ev('song.whole')},
	});
	return h;
}

// The previous load: a replay of the map in the map view, its map fetched from the mirror.
function previousLoader(player, {preview = false} = {}) {
	const prev = new Loader(player, makeHooks());
	prev.mapHash = scoreHash.toLowerCase();
	prev.mode = 'Standard';
	prev.difficulty = 'ExpertPlus';
	prev.folderUrl = 'https://cdn.maps.beatleader.com/folder/';
	prev.coverZips = ['https://r2cdn.beatsaver.com/x.zip'];
	prev.meta = {song: 'Song', mapper: 'Mapper'};
	prev.mapReady = true;
	if (preview) prev.preview = {passThrough: false, mode: 'Standard', difficulty: 'ExpertPlus', chosen: null, sets: [{characteristic: 'Standard', difficulties: [{difficulty: 'ExpertPlus', rank: 9}]}], hash: prev.mapHash};
	return prev;
}

const until = async (cond, ms = 3000) => {
	const end = Date.now() + ms;
	while (!cond() && Date.now() < end) await new Promise(r => setTimeout(r, 5));
	return cond();
};
// the previous case's loads in flight finish their requests before the next case counts its own
const quiet = () => until(() => Date.now() - lastFetch > 150);
const mapRequests = () => requests.filter(r => /cdn\.maps\.beatleader\.com|beatsaver|info\.dat|\.dat$|song/.test(r.url) && !/\/score\//.test(r.url)).map(r => r.url);

// a score swapped in on the kept map
{
	await quiet();
	requests = [];
	const player = new FakePlayer();
	const prev = previousLoader(player, {preview: true});
	const hooks = makeHooks();
	const l = new Loader(player, hooks, {keepMap: prev, startTime: 30});
	await l.loadScore('111');
	eq('swap: ready', await until(() => !!hooks.session), true);
	const names = player.names();
	eq('swap: swap_replay, no reset', [names.includes('swap_replay'), names.includes('reset')], [true, false]);
	eq('swap: no map file read', [names.includes('map_info'), names.includes('map_file')], [false, false]);
	eq('swap: nothing of the map fetched', mapRequests(), []);
	eq('swap: no song hook', hooks.events.filter(e => Array.isArray(e) ? /^song/.test(e[0]) : /^song/.test(e)).length, 0);
	eq('swap: the environment hook', hooks.events.filter(e => Array.isArray(e) && e[0] === 'environment').length >= 1, true);
	eq('swap: the map state adopted', [l.swapped, l.mapReady, l.folderUrl, l.coverZips, l.mapHash, l.mode, l.difficulty], [true, true, prev.folderUrl, prev.coverZips, prev.mapHash, 'Standard', 'ExpertPlus']);
	eq('swap: mapComplete resolved', await Promise.race([l.mapComplete.then(() => true), new Promise(r => setTimeout(() => r(false), 200))]), true);
	eq('swap: started after the frames to the start + READY_AHEAD', names.indexOf('start') > names.indexOf('replay_tail'), true);
	eq('swap: the replay requested', requests.filter(r => /\.bsor$/.test(r.url)).length >= 3, true);
	eq('swap: no unswap', hooks.events.includes('unswap'), false);
	await until(() => player.names().includes('replay_frames_done'));
	eq('swap: frames to the end', player.received, FRAME_COUNT * FRAME);
}

// a score of another map: the load goes on as a fresh one
{
	await quiet();
	requests = [];
	const player = new FakePlayer();
	const prev = previousLoader(player);
	prev.mapHash = 'ffffffffffffffffffffffffffffffffffffffff';
	const hooks = makeHooks();
	// song: false: no <audio> preload, which needs the page's DOM
	const l = new Loader(player, hooks, {keepMap: prev, song: false});
	await l.loadScore('222');
	const names = player.names();
	eq('other map: unswap, reset, no swap_replay', [hooks.events.includes('unswap'), names.includes('reset'), names.includes('swap_replay')], [true, true, false]);
	eq('other map: the map requested', mapRequests().some(u => /info\.dat/.test(u)), true);
	eq('other map: not swapped', l.swapped, false);
}

// the player refuses (another difficulty than its own): fresh
{
	await quiet();
	requests = [];
	const player = new FakePlayer({swaps: false});
	const hooks = makeHooks();
	const l = new Loader(player, hooks, {keepMap: previousLoader(player)});
	await l.loadScore('333');
	const names = player.names();
	eq('refused: swap asked, then unswap + reset', [names.includes('swap_replay'), hooks.events.includes('unswap'), names.includes('reset')], [true, true, true]);
}

// back to the preview on the kept map: its list from the map's Info.dat, nothing fetched
{
	await quiet();
	requests = [];
	const player = new FakePlayer();
	const hooks = makeHooks();
	const l = new Loader(player, hooks, {keepMap: previousLoader(player)});
	await l.loadPreview({hash: scoreHash.toLowerCase()}, {mode: 'Standard', difficulty: 'ExpertPlus', passThrough: true});
	eq('preview: ready', await until(() => !!hooks.session), true);
	const names = player.names();
	eq('preview: swap_replay, set_played, start_preview(passThrough)', [names.includes('swap_replay'), names.includes('reset'), player.calls.find(c => c[0] === 'set_played'), player.calls.find(c => c[0] === 'start_preview')], [true, false, ['set_played', 'Standard', 'ExpertPlus'], ['start_preview', true]]);
	eq('preview: set_played before the start', names.indexOf('set_played') < names.indexOf('start_preview'), true);
	eq('preview: no request at all', requests.length, 0);
	const info = hooks.events.find(e => Array.isArray(e) && e[0] === 'info');
	eq('preview: its card', info && [info[1].preview, info[1].song, info[1].mapper, info[1].hash, info[1].difficulty], [true, 'Song', 'Mapper', scoreHash.toLowerCase(), 'ExpertPlus']);
	eq('preview: the picker', hooks.events.find(e => Array.isArray(e) && e[0] === 'difficulties'), ['difficulties', 'ExpertPlus']);
	eq('preview: replayReady', l.replayReady, true);
}

// the preview's Zen Mode on the kept map: the session starts in Zen with the walls the hook says
for (const walls of [0, 1, 2]) {
	await quiet();
	requests = [];
	const player = new FakePlayer();
	const hooks = makeHooks();
	hooks.zenWalls = () => walls;
	const l = new Loader(player, hooks, {keepMap: previousLoader(player, {preview: true})});
	await l.loadPreview({hash: scoreHash.toLowerCase()}, {mode: 'Standard', difficulty: 'ExpertPlus', passThrough: true, zen: true});
	eq(`zen (walls ${walls}): ready`, await until(() => !!hooks.session), true);
	const names = player.names();
	eq(`zen (walls ${walls}): swapped, start_preview_zen, not start_preview`, [names.includes('swap_replay'), player.calls.find(c => c[0] === 'start_preview_zen'), names.includes('start_preview')], [true, ['start_preview_zen', walls], false]);
	eq(`zen (walls ${walls}): no request`, requests.length, 0);
	eq(`zen (walls ${walls}): the preview's state`, [l.preview.zen, l.preview.passThrough], [true, true]);
}
{
	await quiet();
	const player = new FakePlayer();
	const hooks = makeHooks();
	const l = new Loader(player, hooks, {keepMap: previousLoader(player, {preview: true})});
	await l.loadPreview({hash: scoreHash.toLowerCase()}, {mode: 'Standard', difficulty: 'ExpertPlus', zen: true});
	await until(() => !!hooks.session);
	eq('zen without the hook: no walls', player.calls.find(c => c[0] === 'start_preview_zen'), ['start_preview_zen', 0]);
}

// a preview swap the player refuses: a fresh preview load
{
	await quiet();
	requests = [];
	const player = new FakePlayer({swaps: false});
	const hooks = makeHooks();
	const l = new Loader(player, hooks, {keepMap: previousLoader(player)});
	await l.loadPreview({hash: scoreHash.toLowerCase()}, {mode: 'Standard', difficulty: 'Expert'});
	eq('preview refused: unswap, reset, BeatSaver asked', [hooks.events.includes('unswap'), player.names().includes('reset'), requests.some(r => /beatsaver/.test(r.url))], [true, true, true]);
}

{
	await quiet();
	requests = [];
	const player = new FakePlayer();
	const hooks = makeHooks();
	const l = new Loader(player, hooks, {song: false});
	await l.loadScore('444');
	eq('fresh: reset, no swap', [player.names().includes('reset'), player.names().includes('swap_replay'), hooks.events.includes('unswap')], [true, false, false]);
	eq('fresh: map requested', mapRequests().some(u => /info\.dat/.test(u)), true);
}

// a leaderboard row's prefetch: the score, the head, the tail and the frames to the time ahead; the swap takes them and
// fetches only the rest of the frames
{
	await quiet();
	requests = [];
	const data = {offsets: {frames: FRAMES_AT, notes: FRAMES_END + 1}, difficulty: {duration: 100}};
	// 9000 frames over 100 s: 90 a second; to 20 s (+1): 1890 frames
	eq('framesUntil', framesUntil(data, 20), 1890 * FRAME);
	eq('framesUntil capped', framesUntil(data, 90), Math.floor((512 * 1024) / FRAME) * FRAME);
	eq('framesUntil no length: 120 a second', framesUntil({offsets: data.offsets}, 9), 1200 * FRAME);
	eq('framesUntil no offsets', framesUntil({}, 9), 1500 * FRAME);
	prefetchScore('555', {mirror: false, until: 2});
	await until(() => requests.filter(r => /555\.bsor$/.test(r.url)).length >= 3);
	await quiet();
	const ranges = requests.filter(r => /555\.bsor$/.test(r.url)).map(r => r.range);
	eq('prefetch: head, tail and the frames to the time (3 s at 120 a second, no length in the score)', ranges.sort(), [`bytes=0-${FRAMES_AT + 3}`, `bytes=${FRAMES_AT + 4}-${FRAMES_AT + 4 + 360 * FRAME - 1}`, `bytes=${FRAMES_END - FRAME}-${FILE_END - 100 - 1}`].sort());
	eq('prefetch: no map request', mapRequests(), []);
	requests = [];
	const player = new FakePlayer();
	const hooks = makeHooks();
	const l = new Loader(player, hooks, {keepMap: previousLoader(player), startTime: 1});
	await l.loadScore('555');
	eq('prefetched swap: ready', await until(() => !!hooks.session), true);
	await until(() => player.names().includes('replay_frames_done'));
	// the watch report (/watched/<id>) aside, as every load sends it
	const after = requests.filter(r => !/\/watched\//.test(r.url)).map(r => [r.url.replace(/^.*\//, ''), r.range]);
	eq('prefetched swap: no score request; the frames after the prefix, then the custom data', after, [
		['555.bsor', `bytes=${FRAMES_AT + 4 + 360 * FRAME}-${FRAMES_END - 1}`],
		['555.bsor', `bytes=${FILE_END - 100}-`],
	]);
	eq('prefetched swap: every frame', player.received, FRAME_COUNT * FRAME);
}

// stage.js. A stand-in for Player's staging: each call records whether it ran focused, so the tests see which calls
// reached the staged switch and which the playing session.
class StagingPlayer extends FakePlayer {
	constructor(opts = {}) {
		super(opts);
		this.staged = false;
		this.focused = false;
		this.stages = opts.stages !== false;
		this.lastAtStart = null;
	}
	log(name, ...args) {
		this.calls.push([name, ...args, this.focused ? 'focused' : 'live']);
	}
	stage_replay(mode, difficulty) {
		this.log('stage_replay', mode, difficulty);
		this.staged = this.stages && mode === 'Standard' && difficulty === 'ExpertPlus';
		return this.staged;
	}
	stage_focus(on) {
		if (!this.staged || on === this.focused) return false;
		this.focused = on;
		return true;
	}
	stage_cancel() {
		this.log('stage_cancel');
		this.staged = false;
	}
	replay_frames(bytes) {
		const t = super.replay_frames(bytes);
		this.lastFrame = t;
		if (!this.focused) this.log('replay_frames');
		return t;
	}
	start() {
		this.lastAtStart = this.lastFrame;
		return super.start();
	}
}
const {stagedPlayer, framesCover, commitWait, SWAP_LEAD} = await import(pathToFileURL(path.join(WEB, 'stage.js')).href);
const focusOf = (p, name) => p.calls.filter(c => c[0] === name).map(c => c[c.length - 1]);
{
	const p = new StagingPlayer();
	const l = {stage: 'pending'};
	const sp = stagedPlayer(p, l);
	eq('stagedPlayer: a call before the stage is dropped', [sp.replay_tail(new Uint8Array(3)), focusOf(p, 'replay_tail')], [undefined, []]);
	eq('stagedPlayer: swap_replay stages (unfocused)', [sp.swap_replay('Standard', 'ExpertPlus'), focusOf(p, 'stage_replay'), p.names().includes('swap_replay')], [true, ['live'], false]);
	sp.replay_tail(new Uint8Array(3));
	sp.start();
	eq('stagedPlayer: pending calls run focused, then unfocused again', [focusOf(p, 'replay_tail'), focusOf(p, 'start'), p.focused], [['focused'], ['focused'], false]);
	eq('stagedPlayer: a throwing call leaves it unfocused', (() => {
		try {
			sp.map_info();
		} catch (e) {}
		return [focusOf(p, 'map_info'), p.focused];
	})(), [['focused'], false]);
	l.stage = 'committed';
	sp.replay_frames_done();
	eq('stagedPlayer: committed calls reach the player itself', focusOf(p, 'replay_frames_done'), ['live']);
	l.stage = 'cancelled';
	eq('stagedPlayer: cancelled calls reach nothing', [sp.replay_head(new Uint8Array(1)), focusOf(p, 'replay_head')], [undefined, []]);
	l.stage = 'promoted';
	sp.reset('Standard', 'ExpertPlus');
	eq('stagedPlayer: promoted calls reach the player itself', focusOf(p, 'reset'), ['live']);
	eq('stagedPlayer: properties pass', sp.swaps, true);
}
eq('framesCover', [framesCover(null, 1), framesCover({framesComplete: true, lastFrameTime: 0}, 100), framesCover({framesComplete: false, lastFrameTime: 12}, 10), framesCover({framesComplete: false, lastFrameTime: 11.99}, 10), framesCover({framesComplete: false, lastFrameTime: null}, 0), framesCover({framesComplete: false}, 0)], [false, true, true, false, false, false]);
eq('SWAP_LEAD', SWAP_LEAD, 2);
{
	const ready = {stage: 'pending', stagedSession: {}, envDone: true};
	const frames = {framesComplete: false, lastFrameTime: 50};
	eq('commitWait', [commitWait(null, frames, 10, true), commitWait({...ready, stage: 'committed'}, frames, 10, true), commitWait({...ready, stagedSession: null}, frames, 10, true), commitWait({...ready, envDone: false}, frames, 10, true), commitWait(ready, frames, 10, false), commitWait(ready, frames, 48.5, true), commitWait(ready, frames, 48, true), commitWait(ready, {framesComplete: true, lastFrameTime: 5}, 200, true)], ['not staged', 'not staged', 'setup', 'environment', 'objects', 'frames', null, null]);
}
// a staged score switch through the loader: ready READY_AHEAD past the song's time as it moves (hooks.now)
{
	await quiet();
	requests = [];
	const player = new StagingPlayer();
	const prev = previousLoader(player, {preview: true});
	const hooks = makeHooks();
	let song = 30;
	hooks.now = () => song;
	const l = {stage: 'pending'};
	// parts of 100 frames: 1.11 s of song each
	slowChunks = 100 * FRAME;
	const loader = new Loader(stagedPlayer(player, l), hooks, {keepMap: prev, startTime: 30});
	// the song plays on while the replay comes
	song = 40;
	await loader.loadScore('666');
	eq('staged: ready', await until(() => !!hooks.session), true);
	l.stage = 'committed';
	eq('staged: stage_replay, no swap_replay, no reset', [player.names().includes('stage_replay'), player.names().includes('swap_replay'), player.names().includes('reset')], [true, false, false]);
	eq('staged: head, tail, start, setup focused', ['replay_head', 'replay_tail', 'replay_last_frame', 'start', 'setup_step'].map(n => focusOf(player, n).every(f => f === 'focused') && focusOf(player, n).length > 0), [true, true, true, true, true]);
	eq('staged: frames to the song time + READY_AHEAD before the start (not the start time)', [player.lastAtStart >= song + READY_AHEAD, player.lastAtStart < song + READY_AHEAD + 1.2], [true, true]);
	eq('staged: nothing of the map fetched', mapRequests(), []);
	await until(() => player.names().includes('replay_frames_done'));
	eq('staged: frames before the switch focused, after it on the player itself', [player.calls.filter(c => c[0] === 'replay_frames').length > 0, focusOf(player, 'replay_frames_done')], [true, ['live']]);
	eq('staged: every frame', player.received, FRAME_COUNT * FRAME);
	slowChunks = 0;
}
// without hooks.now (a load that holds the song): READY_AHEAD past the start time
{
	await quiet();
	const player = new StagingPlayer();
	const hooks = makeHooks();
	slowChunks = 100 * FRAME;
	const loader = new Loader(player, hooks, {keepMap: previousLoader(player), startTime: 30});
	await loader.loadScore('667');
	await until(() => !!hooks.session);
	eq('held swap: ready READY_AHEAD past the start time', [player.lastAtStart >= 30 + READY_AHEAD, player.lastAtStart < 30 + READY_AHEAD + 1.2], [true, true]);
	await until(() => player.names().includes('replay_frames_done'));
	slowChunks = 0;
}
// a staged switch the player cannot stage (another difficulty): unswap first, then the reset reaches the player itself
{
	await quiet();
	requests = [];
	const player = new StagingPlayer({stages: false});
	const hooks = makeHooks();
	const l = {stage: 'pending'};
	// main.js promotes the load in its unswap hook
	hooks.unswap = () => {
		hooks.events.push('unswap');
		l.stage = 'promoted';
	};
	const loader = new Loader(stagedPlayer(player, l), hooks, {keepMap: previousLoader(player), song: false});
	await loader.loadScore('777');
	eq('staged refused: stage_replay, unswap, reset on the player itself', [player.names().includes('stage_replay'), hooks.events.includes('unswap'), focusOf(player, 'reset')], [true, true, ['live']]);
}
// a staged switch cancelled while its frames stream: its calls stop reaching the player
{
	await quiet();
	const player = new StagingPlayer();
	const hooks = makeHooks();
	const l = {stage: 'pending'};
	slowChunks = 100 * FRAME;
	const loader = new Loader(stagedPlayer(player, l), hooks, {keepMap: previousLoader(player), startTime: 0});
	await loader.loadScore('888');
	await until(() => !!hooks.session);
	l.stage = 'cancelled';
	loader.abort();
	const before = [player.calls.length, player.received];
	await quiet();
	await new Promise(r => setTimeout(r, 100));
	eq('staged cancelled: nothing after the cancel, the stream stopped', [player.calls.slice(before[0]).map(c => c[0]), player.received === before[1], player.received < FRAME_COUNT * FRAME], [[], true, true]);
	slowChunks = 0;
}

// vivify-keep.js: textDrawn must match bsr_vivify::pack::text_drawn
eq('textDrawn', ['1.40.8_7379', '1.29.1_4575554838', '1.42.0', '1.42.1_123', '1.44.1_20239', null, ''].map(keep.textDrawn), [true, true, true, false, false, true, true]);
eq('textDrawn more', ['1.42', '1', '2.0.0', '1.42.1', '1.42.x', '+1.43.0', '1.41.99_1', undefined].map(keep.textDrawn), [true, true, false, false, true, false, true, true]);
// a pack: magic, version, header length, the header JSON, the data area (the prefabs section) at the next 16 bytes
function pack(prefabs) {
	const enc = new TextEncoder();
	const body = enc.encode(JSON.stringify(prefabs));
	const head = enc.encode(JSON.stringify({version: 1, log: [], sections: {prefabs: {offset: 8, len: body.length}}}));
	const dataAt = Math.ceil((16 + head.length) / 16) * 16;
	const out = new Uint8Array(dataAt + 8 + body.length);
	out.set(enc.encode('BSRVIVPK'), 0);
	const v = new DataView(out.buffer);
	v.setUint32(8, 1, true);
	v.setUint32(12, head.length, true);
	out.set(head, 16);
	out.set(body, dataAt + 8);
	return out.buffer;
}
eq('packHasText: text', keep.packHasText(pack({a: [{renderers: [{kind: 'mesh'}, {kind: 'text'}]}]})), true);
eq('packHasText: none', keep.packHasText(pack({a: [{renderers: [{kind: 'mesh'}, {kind: 'skinned'}]}], text: 'kind text'})), false);
eq('packHasText: unreadable', keep.packHasText(new Uint8Array(20).buffer), true);
eq('contentFits', [keep.contentFits({hasText: false, textDrawn: true}, '1.44.1'), keep.contentFits({hasText: true, textDrawn: true}, '1.44.1'), keep.contentFits({hasText: true, textDrawn: true}, '1.40.8'), keep.contentFits({hasText: true, textDrawn: false}, '1.42.1'), keep.contentFits({hasText: true, textDrawn: true}, null), keep.contentFits(null, '1.40.8')], [true, false, true, true, true, false]);
eq('READY_AHEAD', READY_AHEAD, 5);

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
