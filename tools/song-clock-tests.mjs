// Tests of site/src/app/audio/song.ts's clock against its <audio> element on a manual clock, with a fake AudioContext and a
// fake <audio> whose events follow Chrome's and Firefox's recorded order. Each case starts a song at T and reads the
// clock every frame as the page does; the clock must follow the start and the element, and must not take a position the
// element reports while it is not trustworthy.
//   node tools/song-clock-tests.mjs [path to a song.ts] [--reference <a song.js or song.ts>]   (default site/src/app/audio/song.ts)
// A song.ts runs on the engine package beside it (its pkg must be built).
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {appFolderOf, bootFrom} from './boot-pkg.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2);
const refAt = argv.indexOf('--reference');
// --reference: the cases where the element behaves (4.) must give the same clock reads, read for read
const REFERENCE = refAt >= 0 ? path.resolve(argv.splice(refAt, 2)[1]) : null;
const SONG = path.resolve(argv[0] || path.join(HERE, '..', 'site', 'src', 'app', 'audio', 'song.ts'));
bootFrom(appFolderOf(SONG));
for (const file of [SONG, REFERENCE]) {
	const pkg = file && path.join(appFolderOf(file), 'pkg');
	if (pkg && file.endsWith('.ts')) {
		const glue = await import(pathToFileURL(path.join(pkg, 'bsr_web.js')).href);
		glue.initSync({module: fs.readFileSync(path.join(pkg, 'bsr_web_bg.wasm'))});
	}
}
// the song's warnings (an element sent where the song is) are counted, not printed
const warnings = [];
console.warn = (...a) => warnings.push(a.join(' '));
let passed = 0;
let failed = 0;
function check(name, ok, detail = '') {
	if (ok) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}${detail ? ': ' + detail : ''}`);
	}
}

// ms of performance.now; tasks (the element's events, its async steps) run in time order
let now = 0;
let seq = 0;
let tasks = [];
const later = (ms, fn) => tasks.push({at: now + ms, seq: seq++, fn});
const flush = () => new Promise(r => setImmediate(r));
Object.defineProperty(globalThis, 'performance', {value: {now: () => now}, configurable: true, writable: true});

globalThis.window = globalThis;
const docListeners = [];
globalThis.HTMLMediaElement = {HAVE_NOTHING: 0, HAVE_METADATA: 1, HAVE_CURRENT_DATA: 2, HAVE_FUTURE_DATA: 3, HAVE_ENOUGH_DATA: 4};
globalThis.AudioBufferSourceNode = class {};
// the decoded copy never arrives (the element is the voice in every case)
globalThis.fetch = () => new Promise(() => {});
let makeAudio = null;
globalThis.document = {
	addEventListener: (type, fn) => docListeners.push({type, fn}),
	createElement: tag => (tag === 'audio' ? makeAudio() : {}),
	head: {appendChild() {}},
};
const setUa = ua => Object.defineProperty(globalThis, 'navigator', {value: {userAgent: ua}, configurable: true, writable: true});

// the AudioContext's clock moves in render quanta (128 frames at 48 kHz) while it runs
class FakeContext {
	constructor() {
		this.sampleRate = 48000;
		this.state = 'running';
		this.t = 0;
		this.at = now;
		this.destination = {};
	}
	sync() {
		if (this.state === 'running') this.t += (now - this.at) / 1000;
		this.at = now;
	}
	get currentTime() {
		this.sync();
		return (Math.floor((this.t * this.sampleRate) / 128) * 128) / this.sampleRate;
	}
	suspend() {
		this.sync();
		this.state = 'suspended';
		return Promise.resolve();
	}
	resume() {
		this.sync();
		this.state = 'running';
		return Promise.resolve();
	}
	createGain() {
		return {gain: {value: 1, cancelScheduledValues() {}}, connect() {}, disconnect() {}};
	}
	createMediaElementSource(audio) {
		return {audio, connect() {}, disconnect() {}};
	}
	addEventListener() {}
}

// The <audio> element. `flavor`: 'chrome' (a seek drops readyState to HAVE_METADATA at once, as Chrome 158 does) or
// 'firefox' (readyState stays until the seek's first step runs). `opts`: metaMs (metadata after the src is set), seekMs
// (a seek's duration), preloaded (readyState 4 at the metadata, as the page's elements are), and the case's hooks:
// onSeek(el, t) -> true when the case handles the seek itself; read(el, t) -> the position the element reports.
function audioFactory(flavor, opts) {
	return () => {
		const el = {
			flavor,
			attrs: {},
			listeners: {},
			paused: true,
			ended: false,
			readyState: 0,
			networkState: 0,
			seeking: false,
			duration: NaN,
			pos: 0,
			defaultStart: 0,
			seekTarget: 0,
			seekId: 0,
			playbackRate: 1,
			volume: 1,
			played: {length: 0},
			crossOrigin: null,
			preload: '',
			last: now,
			seeks: [],
			events: [],
			setAttribute(name, value) {
				this.attrs[name] = String(value);
				if (name === 'src') this.loadResource();
			},
			getAttribute(name) {
				return name in this.attrs ? this.attrs[name] : null;
			},
			removeAttribute(name) {
				delete this.attrs[name];
			},
			addEventListener(type, fn, o) {
				(this.listeners[type] || (this.listeners[type] = [])).push({fn, once: !!(o && o.once)});
			},
			removeEventListener(type, fn) {
				this.listeners[type] = (this.listeners[type] || []).filter(l => l.fn !== fn);
			},
			fire(type) {
				this.events.push([now, type]);
				const list = this.listeners[type] || [];
				this.listeners[type] = list.filter(l => !l.once);
				list.forEach(l => l.fn({type, target: this}));
			},
			advance() {
				const dt = (now - this.last) / 1000;
				this.last = now;
				if (!this.paused && !this.seeking && !this.ended && this.readyState >= 3) {
					this.pos += dt * this.playbackRate;
					if (!this.played.length) this.played = {length: 1};
					if (this.pos >= this.duration) {
						this.pos = this.duration;
						this.ended = true;
						this.paused = true;
						later(0, () => (this.fire('pause'), this.fire('ended')));
					}
				}
			},
			loadResource() {
				this.readyState = 0;
				this.networkState = 2;
				later(opts.metaMs || 40, () => {
					this.duration = opts.duration || 148;
					this.readyState = opts.preloaded ? 4 : 1;
					this.networkState = 1;
					this.last = now;
					this.fire('durationchange');
					this.fire('loadedmetadata');
					if (opts.preloaded) ['loadeddata', 'canplay', 'canplaythrough'].forEach(t => this.fire(t));
					if (this.defaultStart) {
						const t = this.defaultStart;
						this.defaultStart = 0;
						this.seekTo(t);
					}
				});
			},
			load() {
				this.advance();
				this.pos = 0;
				this.seeking = false;
				this.paused = true;
				this.ended = false;
				this.played = {length: 0};
				this.fire('emptied');
				if (this.attrs.src) this.loadResource();
			},
			get currentTime() {
				this.advance();
				let t = this.readyState === 0 ? this.defaultStart : this.seeking ? this.seekTarget : this.pos;
				if (opts.read) t = opts.read(this, t);
				return t;
			},
			set currentTime(t) {
				this.advance();
				this.seeks.push([now, t]);
				if (this.readyState === 0) {
					this.defaultStart = t;
					return;
				}
				if (opts.onSeek && opts.onSeek(this, t)) return;
				this.seekTo(t);
			},
			seekTo(t) {
				const id = ++this.seekId;
				this.seeking = true;
				this.seekTarget = t;
				this.ended = false;
				const begin = () => {
					if (id !== this.seekId) return;
					this.readyState = Math.min(this.readyState, 1);
					this.fire('seeking');
					if (!this.paused) this.fire('waiting');
				};
				if (this.flavor === 'chrome') {
					this.readyState = Math.min(this.readyState, 1);
					later(0, () => id === this.seekId && (this.fire('seeking'), !this.paused && this.fire('waiting')));
				} else later(1, begin);
				later(opts.seekMs || 50, () => {
					if (id !== this.seekId) return;
					this.pos = t;
					this.last = now;
					this.seeking = false;
					this.readyState = 4;
					this.fire('seeked');
					if (!this.paused) this.fire('playing');
				});
			},
			play() {
				this.advance();
				if (this.ended) {
					this.ended = false;
					this.seekTo(0);
				}
				const wasPaused = this.paused;
				this.paused = false;
				this.last = now;
				if (wasPaused) later(0, () => this.fire('play'));
				return new Promise(resolve => {
					if (this.readyState >= 3 && !this.seeking) later(0, () => (this.fire('playing'), resolve()));
					else this.addEventListener('playing', () => resolve(), {once: true});
				});
			},
			pause() {
				this.advance();
				if (this.paused) return;
				this.paused = true;
				later(0, () => this.fire('pause'));
			},
			get buffered() {
				return {length: 0};
			},
			get seekable() {
				return {length: 0};
			},
		};
		return el;
	};
}

// the song module reads the user agent once, at its load: a module per browser and file
const songModules = {};
async function songModule(ua, file) {
	const key = ua + ' ' + file;
	if (!songModules[key]) {
		setUa(ua === 'firefox' ? 'Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:160.0) Gecko/20100101 Firefox/160.0' : 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36');
		songModules[key] = await import(pathToFileURL(file).href + '?' + ua);
	}
	return songModules[key];
}

const FRAME_MS = 1000 / 60;

// One case: the song loaded, started at `T` once the element has its metadata, then `ms` of frames (each reads
// song.currentTime(), as main.js's loop) with `steps` [{at: ms after the start, run(song, el)}] in between.
// Returns {song, el, reads: [[ms after the start, clock, element position]]}.
async function runCase({flavor, opts = {}, T, ms = 6000, steps = [], beforeStart = null, file = SONG}) {
	now = 1000;
	seq = 0;
	tasks = [];
	makeAudio = audioFactory(flavor, opts);
	const {Song} = await songModule(flavor, file);
	const context = new FakeContext();
	const song = new Song(context);
	// no worklet here: checkMedia's lead corrections stay out of the clock
	song.captureMedia = () => Promise.resolve(null);
	const ready = song.load('https://cdn.example/song', {duration: 148});
	const el = song.media.audio;
	let ok = false;
	ready.then(() => (ok = true));
	await advance(200, null);
	if (!ok) throw new Error('the song did not load');
	if (beforeStart) beforeStart(song, el);
	const t0 = now;
	song.start(T);
	const reads = [];
	const pending = steps.slice().sort((a, b) => a.at - b.at);
	await advance(ms, () => {
		while (pending.length && pending[0].at <= now - t0) pending.shift().run(song, el);
		const t = song.currentTime();
		reads.push([Math.round(now - t0), t, el.currentTime]);
	});
	return {song, el, reads};
}

// Runs tasks and frames up to `ms` from now (frames every FRAME_MS when `frame` is given), flushing promises between.
async function advance(ms, frame) {
	const end = now + ms;
	let nextFrame = now + FRAME_MS;
	for (;;) {
		tasks.sort((a, b) => a.at - b.at || a.seq - b.seq);
		const task = tasks.length && tasks[0].at <= end ? tasks[0] : null;
		const frameAt = frame && nextFrame <= end ? nextFrame : Infinity;
		if (!task && frameAt === Infinity) break;
		if (task && task.at <= frameAt) {
			tasks.shift();
			now = Math.max(now, task.at);
			task.fn();
		} else {
			now = frameAt;
			nextFrame += FRAME_MS;
			frame();
		}
		await flush();
	}
	now = end;
	await flush();
}

// The worst error of the reads from `from` ms against T + the time since the start: a read may lag by up to `hold` ms
// (the start's hold) but never lead.
function clockError(reads, T, {from = 0, hold = 300} = {}) {
	let worst = 0;
	let at = null;
	for (const [ms, t] of reads) {
		if (ms < from) continue;
		const e = ms / 1000;
		const err = t > T + e ? t - (T + e) : t < T + e - hold / 1000 ? t - (T + e - hold / 1000) : 0;
		if (Math.abs(err) > Math.abs(worst)) [worst, at] = [err, ms];
	}
	return {worst: +worst.toFixed(3), at};
}

function describe(r) {
	const pick = r.reads.filter((x, i) => i < 3 || i % 60 === 0).map(([ms, t, et]) => `${ms}:${t.toFixed(3)}/${et.toFixed(3)}`);
	return pick.join(' ');
}

// 1. A start at T on a preloaded element: the clock holds at T while the element seeks, then runs with it.
for (const flavor of ['chrome', 'firefox']) {
	const r = await runCase({flavor, opts: {preloaded: true}, T: 41});
	const e = clockError(r.reads, 41);
	check(`${flavor}: a start at 41 s follows the start`, Math.abs(e.worst) < 0.03, `worst ${e.worst} at ${e.at} ms; ${describe(r)}`);
	const last = r.reads[r.reads.length - 1];
	check(`${flavor}: the element and the clock agree after the start`, Math.abs(last[1] - last[2]) < 0.03, describe(r));
}

// 2. A clock read in the middle of start() (at seekAudio's entry): the element has not been sent to T yet.
for (const flavor of ['chrome', 'firefox']) {
	const r = await runCase({
		flavor,
		opts: {preloaded: true, seekMs: 8},
		T: 41,
		beforeStart: song => {
			const seekAudio = song.seekAudio;
			song.seekAudio = function (...a) {
				song.currentTime();
				return seekAudio.apply(this, a);
			};
		},
	});
	const e = clockError(r.reads, 41);
	check(`${flavor}: a clock read inside start() does not move the start`, Math.abs(e.worst) < 0.03, `worst ${e.worst} at ${e.at} ms; ${describe(r)}`);
}

// 3. The element reports a far position while it is held, without a seek of ours (seen in Chrome): the clock ignores it.
for (const flavor of ['chrome', 'firefox']) {
	let far = null;
	const r = await runCase({
		flavor,
		opts: {
			preloaded: true,
			// three frames' worth of a wrong position while the element waits for data
			read: (el, t) => (far !== null && now < far + 50 ? 142.26 : t),
		},
		T: 10,
		steps: [
			{
				at: 3000,
				run: (song, el) => {
					far = now;
					el.readyState = 2;
					later(50, () => (el.readyState = 4));
				},
			},
		],
	});
	const e = clockError(r.reads, 10);
	check(`${flavor}: a far element position while held does not move the clock`, Math.abs(e.worst) < 0.4, `worst ${e.worst} at ${e.at} ms; ${describe(r)}`);
	const last = r.reads[r.reads.length - 1];
	check(`${flavor}: the element is back with the clock`, Math.abs(last[1] - last[2]) < 0.05 && Math.abs(last[1] - (10 + last[0] / 1000)) < 0.4, describe(r));
}

// 3b. The element moves far while it plays, without a seek of ours: the clock is not slewed toward it; the element
// comes back.
for (const flavor of ['chrome', 'firefox']) {
	const r = await runCase({flavor, opts: {preloaded: true}, T: 10, ms: 8000, steps: [{at: 3000, run: (song, el) => (el.advance(), (el.pos = 142.26))}]});
	const e = clockError(r.reads, 10);
	const last = r.reads[r.reads.length - 1];
	check(`${flavor}: an element moved far while playing does not move the clock`, Math.abs(e.worst) < 0.4, `worst ${e.worst} at ${e.at} ms; ${describe(r)}`);
	check(`${flavor}: the moved element is back with the clock`, Math.abs(last[1] - last[2]) < 0.05, describe(r));
}

// 4. A well-behaved element: a stall, a seek while playing, pause / resume, a speed change.
const at = (ms, run) => ({at: ms, run});
const behaving = [
	{
		name: 'a stall while playing holds the clock where the element waits',
		T: 30,
		steps: [at(2000, (s, el) => ((el.readyState = 2), later(500, () => (el.readyState = 4)))), at(2250, () => {})],
		expect: r => {
			const end = r.reads[r.reads.length - 1];
			const stall = r.reads.filter(([ms]) => ms > 2050 && ms < 2480);
			// the element starts a seek's 50 ms after the start, then stalls 0.5 s
			return Math.abs(end[1] - end[2]) < 0.03 && Math.abs(end[1] - (30 + end[0] / 1000 - 0.55)) < 0.03 && stall.every(([, t, et]) => Math.abs(t - et) < 0.02);
		},
	},
	{
		name: 'a seek while playing (the Ogg reload) holds at its target, then runs',
		T: 30,
		steps: [at(2000, s => s.seek(90))],
		expect: r => {
			const after = r.reads.filter(([ms]) => ms > 2000);
			const end = r.reads[r.reads.length - 1];
			return after.every(([ms, t]) => t >= 90 - 0.001 && t <= 90 + (ms - 2000) / 1000 + 0.02) && Math.abs(end[1] - end[2]) < 0.03 && end[1] > 93.5;
		},
	},
	{
		name: 'pause holds the clock, resume runs it on',
		T: 30,
		steps: [at(2000, s => s.pause()), at(3000, s => s.resume())],
		expect: r => {
			const paused = r.reads.filter(([ms]) => ms > 2000 && ms < 3000);
			const end = r.reads[r.reads.length - 1];
			return paused.every(([, t]) => Math.abs(t - paused[0][1]) < 0.001) && Math.abs(end[1] - (30 + end[0] / 1000 - 1)) < 0.06 && Math.abs(end[1] - end[2]) < 0.06;
		},
	},
	{
		name: 'a speed change runs the clock at the speed',
		T: 30,
		steps: [at(2000, s => s.setSpeed(1.5))],
		expect: r => {
			const end = r.reads[r.reads.length - 1];
			return Math.abs(end[1] - (32 + ((end[0] - 2000) / 1000) * 1.5)) < 0.06 && Math.abs(end[1] - end[2]) < 0.06;
		},
	},
];
for (const flavor of ['chrome', 'firefox']) {
	for (const c of behaving) {
		const warned = warnings.length;
		const r = await runCase({flavor, opts: {preloaded: true}, T: c.T, steps: c.steps});
		check(`${flavor}: ${c.name}`, c.expect(r) && warnings.length === warned, describe(r) + (warnings.length > warned ? ' warned: ' + warnings.slice(warned).join(' | ') : ''));
		if (REFERENCE) {
			const ref = await runCase({flavor, opts: {preloaded: true}, T: c.T, steps: c.steps, file: REFERENCE});
			const diff = r.reads.findIndex((x, i) => !ref.reads[i] || x[0] !== ref.reads[i][0] || Math.abs(x[1] - ref.reads[i][1]) > 1e-9);
			check(`${flavor}: ${c.name}: the reference's reads`, diff < 0 && r.reads.length === ref.reads.length, diff < 0 ? '' : `read ${diff}: ${JSON.stringify(r.reads[diff])} vs ${JSON.stringify(ref.reads[diff])}`);
		}
	}
}

// 5. site/src/app/load/map-files.ts (in the song module's tree): a map folder's song URL reaches the page before the map
// counts as complete, even when the AAC probe answers after the map's files (else main.js starts it as a map without a
// song).
{
	globalThis.location = {hostname: 'replayer.beatleader.com', host: 'replayer.beatleader.com', href: 'https://replayer.beatleader.com/', origin: 'https://replayer.beatleader.com', search: '', pathname: '/'};
	makeAudio = () => ({canPlayType: () => 'probably'});
	setUa('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36');
	// real timers here: the map's files answer in 5-10 ms, the AAC probe (a 1-byte range request) in 60 ms
	const wait = ms => new Promise(r => setTimeout(r, ms));
	globalThis.fetch = async (url, opts = {}) => {
		const u = String(url);
		const range = opts.headers && opts.headers.Range;
		if (/song-aac-v2$/.test(u) && range) return wait(60).then(() => new Response(new Uint8Array(1), {status: 206}));
		if (/info\.dat$/.test(u)) return wait(5).then(() => new Response(new Uint8Array(8), {status: 200}));
		if (/\.dat$/.test(u)) return wait(10).then(() => new Response(new Uint8Array(8), {status: 200}));
		return new Response('', {status: 404});
	};
	const {Loader} = await import(pathToFileURL(path.join(appFolderOf(SONG), 'load', 'loader.ts')).href);
	const {fetchFolder} = await import(pathToFileURL(path.join(appFolderOf(SONG), 'load', 'map-files.ts')).href);
	const order = [];
	const player = new Proxy(
		{
			map_info: () => JSON.stringify({environment: 'BigMirrorEnvironment', songDuration: 150, files: [['ExpertPlusStandard.dat', 'ExpertPlusStandard.dat']]}),
		},
		{get: (t, name) => (name in t ? t[name] : () => {})}
	);
	const hooks = {status() {}, timing() {}, environment() {}, ready() {}, failed: m => order.push('failed ' + m), song: {url: u => order.push('song.url ' + u.split('/').pop()), whole() {}, pushed() {}}};
	const l = new Loader(player, hooks, {song: false});
	l.mapComplete.then(() => order.push('mapComplete'));
	const ok = await fetchFolder(l, 'https://cdn.maps.beatleader.com/folder/');
	await wait(100);
	check('loader: the folder song URL before the map is complete', ok === true && order.join(', ') === 'song.url song-aac-v2, mapComplete', order.join(', '));
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
