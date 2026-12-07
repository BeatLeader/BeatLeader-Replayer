// Tests of the end of a replay in site/src/app/chrome/extras.ts: the Pauser (finish, or loop with seek(0), at the song's end
// or the recorded fail) and the RandomReplay (another random score after a 10 s countdown), on fake timers and a fake
// page. No path restarts the same replay unless Loop is on.
//   node tools/end-tests.mjs [path to an extras.ts]   (default site/src/app/chrome/extras.ts)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {appFolderOf, bootFrom} from './boot-pkg.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
let passed = 0;
let failed = 0;
function check(name, ok, detail = '') {
	if (ok) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}${detail ? ': ' + detail : ''}`);
	}
}

// setInterval / setTimeout on a manual clock; promises flushed between firings
let now = 0;
let nextId = 1;
const timers = new Map();
globalThis.setInterval = (fn, ms) => (timers.set(nextId, {fn, ms, at: now + ms, repeat: true}), nextId++);
globalThis.setTimeout = (fn, ms = 0) => (timers.set(nextId, {fn, ms, at: now + ms, repeat: false}), nextId++);
globalThis.clearInterval = globalThis.clearTimeout = id => timers.delete(id);
const flush = () => new Promise(r => setImmediate(r));
async function advance(ms) {
	const end = now + ms;
	for (;;) {
		let id = null;
		let t = null;
		for (const [k, v] of timers) if (v.at <= end && (!t || v.at < t.at)) [id, t] = [k, v];
		if (!t) break;
		now = t.at;
		if (t.repeat) t.at += t.ms;
		else timers.delete(id);
		t.fn();
		await flush();
	}
	now = end;
	await flush();
}

// fetch: /score/random a fixed score, anything else logged out
const elements = {};
const element = id => ({id, style: {display: id === 'randomReplay' ? 'none' : ''}, textContent: '', value: 'all', disabled: false, href: '', src: '', listeners: {}, addEventListener(type, fn) {
	this.listeners[type] = fn;
}});
const docListeners = {};
globalThis.document = {
	getElementById: id => elements[id] || (elements[id] = element(id)),
	addEventListener: (type, fn) => (docListeners[type] = fn),
	visibilityState: 'visible',
};
globalThis.window = globalThis;
globalThis.location = new URL('http://localhost/?scoreId=35598314');
const RANDOM = {id: 26301222, song: {cover: 'cover.png', name: 'Another song'}, player: {name: 'Another player'}};
let randomRequests = 0;
globalThis.fetch = url => {
	if (/\/score\/random/.test(String(url))) {
		randomRequests++;
		return Promise.resolve({ok: true, json: () => Promise.resolve(RANDOM), text: () => Promise.resolve(JSON.stringify(RANDOM))});
	}
	return Promise.resolve({ok: false, status: 401, json: () => Promise.resolve(null)});
};

const file = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app', 'chrome', 'extras.ts'));
bootFrom(appFolderOf(file));
// the engine package extras.ts runs its rules in, started as early.ts starts it
const pkg = path.join(appFolderOf(file), 'pkg');
const engine = await import(pathToFileURL(path.join(pkg, 'bsr_web.js')).href);
engine.initSync({module: fs.readFileSync(path.join(pkg, 'bsr_web_bg.wasm'))});
const {Pauser, RandomReplay, randomReplayView} = await import(pathToFileURL(file).href);

// the page's defaults: Loop off, random replay at the end on
function settings(values = {}) {
	const s = {loopReplays: false, autoplayRandomScore: true, randomScoreSource: 'all', pauseOnUnfocus: false, ...values};
	return {settings: s, get: k => s[k], set: (k, v) => (s[k] = v), shouldLoopReplays: () => s.loopReplays};
}

function replay(duration, from, {failTime = 0} = {}) {
	const r = {duration, failTime, playing: true, time: from, since: now, calls: []};
	r.currentTime = () => (r.playing ? r.time + (now - r.since) / 1000 : r.time);
	r.stop = () => ((r.time = r.currentTime()), (r.playing = false));
	r.actions = {
		playing: () => r.playing,
		pause: () => (r.calls.push('pause'), r.stop()),
		seek: t => (r.calls.push(`seek ${t}`), (r.time = t), (r.since = now)),
		currentTime: () => r.currentTime(),
		duration: () => r.duration,
		failTime: () => r.failTime,
		finish: () => (r.calls.push('finish'), r.stop(), (r.finished = true)),
	};
	return r;
}

// A fresh page: a Pauser and a RandomReplay on one replay, as main.js wires them.
async function page({values = {}, duration = 157.882, from = 150, failTime = 0, loaded = true} = {}) {
	for (const k of Object.keys(elements)) delete elements[k];
	timers.clear();
	randomRequests = 0;
	const s = settings(values);
	const r = replay(duration, from, {failTime});
	const pauser = new Pauser(s, r.actions);
	const opened = [];
	const view = randomReplayView();
	const random = new RandomReplay(s, {
		openScore: (id, countWatch) => opened.push({id, countWatch, at: now}),
		loaded: () => loaded,
		// main.js currentTime: a finished replay stands at its end
		currentTime: () => (r.finished ? Math.min(r.currentTime(), duration) : r.currentTime()),
		duration: () => duration,
		playlistActive: () => false,
	}, view);
	await flush();
	return {s, r, pauser, random, opened, box: () => (view.shown ? 'flex' : 'none'), next: () => view.countdown};
}

{
	const p = await page();
	await advance(8500);
	check('1 defaults: finished at the end', p.r.finished === true, p.r.calls.join(','));
	check('1 defaults: finish called once, nothing else (no seek: no restart of this replay)', p.r.calls.join(',') === 'finish', p.r.calls.join(','));
	check('1 defaults: stops within 20 ms of the end', p.r.time >= 157.882 && p.r.time < 157.882 + 0.02, String(p.r.time));
}
{
	const p = await page();
	const endAt = now + 7882;
	await advance(7900);
	check('2 random: one /score/random request at the end', randomRequests === 1, String(randomRequests));
	check('2 random: the box shows at the end', p.box() === 'flex', p.box());
	await advance(5000);
	check('2 random: counting down', /^Next in \d+ sec\.\.\.$/.test(p.next()), p.next());
	check('2 random: nothing opened during the countdown', p.opened.length === 0, JSON.stringify(p.opened));
	await advance(7000);
	check('2 random: one score opened', p.opened.length === 1, JSON.stringify(p.opened));
	check('2 random: it is the random score, not this replay', p.opened[0] && p.opened[0].id === '26301222', JSON.stringify(p.opened));
	check('2 random: not counted as a watch', p.opened[0] && p.opened[0].countWatch === false, JSON.stringify(p.opened));
	const after = p.opened[0] ? (p.opened[0].at - endAt) / 1000 : -1;
	check('2 random: about 10 s after the end', after > 9.5 && after < 11.5, after.toFixed(2));
	check('2 random: this replay never sought', !p.r.calls.some(c => c.startsWith('seek')), p.r.calls.join(','));
}
{
	const p = await page({values: {autoplayRandomScore: false}});
	await advance(70000);
	check('3 random off: finished', p.r.finished === true);
	check('3 random off: nothing requested or opened', randomRequests === 0 && p.opened.length === 0, `${randomRequests} / ${p.opened.length}`);
	check('3 random off: no seek, the time at the end', !p.r.calls.some(c => c.startsWith('seek')) && Math.abs(p.r.currentTime() - 157.882) < 0.02, `${p.r.calls.join(',')} t ${p.r.currentTime()}`);
}
{
	const p = await page();
	await advance(9000);
	p.random.cancel();
	await advance(30000);
	check('4 canceled: nothing opened', p.opened.length === 0, JSON.stringify(p.opened));
	check('4 canceled: the box hidden', p.box() === 'none', p.box());
}
{
	// Loop on (the game's Auto restart): the only automatic restart
	const p = await page({values: {loopReplays: true}});
	await advance(8500);
	check('5 loop: seek(0) at the end', p.r.calls[0] === 'seek 0', p.r.calls.join(','));
	check('5 loop: not finished, still playing', !p.r.finished && p.r.playing, `${p.r.finished} ${p.r.playing}`);
	await advance(15000);
	check('5 loop: no random replay', randomRequests === 0 && p.opened.length === 0, `${randomRequests} / ${p.opened.length}`);
}
{
	const p = await page({failTime: 152});
	await advance(2500);
	check('6 fail: finished at the fail time', p.r.finished === true && p.r.time >= 152 && p.r.time < 152.02, `${p.r.finished} ${p.r.time}`);
	check('6 fail: no seek', !p.r.calls.some(c => c.startsWith('seek')), p.r.calls.join(','));
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
