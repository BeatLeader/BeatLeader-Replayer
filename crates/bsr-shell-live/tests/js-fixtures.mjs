// What the page's live modules compute (web/live-protocol.js, web/live-socket.js, web/live-chat.js), written to
// tests/fixtures/js-live.json for bsr-shell-live's tests to match.
//   node crates/bsr-shell-live/tests/js-fixtures.mjs            (writes the fixture)
//   node crates/bsr-shell-live/tests/js-fixtures.mjs --check    (exit 1 when it differs from what the JS computes now)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.join(HERE, '..', '..', '..', 'web');
const OUT = path.join(HERE, 'fixtures', 'js-live.json');
const P = await import(pathToFileURL(path.join(WEB, 'live-protocol.js')).href);
const {LiveSocket} = await import(pathToFileURL(path.join(WEB, 'live-socket.js')).href);
const C = await import(pathToFileURL(path.join(WEB, 'live-chat.js')).href);

// live.js's view methods run on stand-in elements (its imports touch the DOM as they load)
const el = () => {
	const e = {style: {}, dataset: {}, hidden: false, innerHTML: '', textContent: '', title: ''};
	e.classList = {add() {}, remove() {}, toggle() {}, contains: () => false};
	for (const f of ['append', 'appendChild', 'insertBefore', 'addEventListener', 'removeEventListener', 'setAttribute', 'replaceChildren', 'remove', 'focus']) e[f] = () => {};
	e.canPlayType = () => '';
	e.getContext = () => null;
	e.querySelector = () => el();
	e.querySelectorAll = () => [];
	return e;
};
globalThis.window = globalThis;
globalThis.document = {createElement: el, getElementById: () => null, documentElement: el(), body: el(), addEventListener() {}, querySelector: () => null};
globalThis.localStorage = {getItem: () => null, setItem() {}};
globalThis.location = {hostname: 'replayx.beatleader.com', host: 'replayx.beatleader.com', href: 'https://replayx.beatleader.com/', origin: 'https://replayx.beatleader.com', search: '', pathname: '/'};
const {LiveView} = await import(pathToFileURL(path.join(WEB, 'live.js')).href);

const hex = b => Buffer.from(b.buffer, b.byteOffset, b.byteLength).toString('hex');
const unhex = h => new Uint8Array(Buffer.from(h, 'hex'));
const flush = () => new Promise(r => setImmediate(r));

// the protocol's layouts
const enc = new TextEncoder();
function bytesOf(...parts) {
	const n = parts.reduce((s, p) => s + p.byteLength, 0);
	const out = new Uint8Array(n);
	let at = 0;
	for (const p of parts) {
		out.set(p, at);
		at += p.byteLength;
	}
	return out;
}
const u8 = x => Uint8Array.of(x);
const i32 = x => {
	const b = new Uint8Array(4);
	new DataView(b.buffer).setInt32(0, x, true);
	return b;
};
const u32 = x => {
	const b = new Uint8Array(4);
	new DataView(b.buffer).setUint32(0, x, true);
	return b;
};
const f32 = x => {
	const b = new Uint8Array(4);
	new DataView(b.buffer).setFloat32(0, x, true);
	return b;
};
const i64 = x => {
	const b = new Uint8Array(8);
	new DataView(b.buffer).setBigInt64(0, BigInt(x), true);
	return b;
};
const str = s => {
	const b = typeof s === 'string' ? enc.encode(s) : s;
	return bytesOf(i32(b.byteLength), b);
};
const INFO = {version: '0.9.42', gameVersion: '1.40.8', timestamp: '1764199965', playerID: '1001', playerName: 'MockStreamer', platform: 'steam', trackingSystem: 'Oculus', hmd: 'Quest3', controller: 'Touch', hash: 'E0DED3EDC57A9281E224295BA8BAC61FFA71F966', songName: 'Animosity', mapper: 'x', difficulty: 'Expert', score: 0, mode: 'Standard', environment: 'The First', modifiers: 'DA', jumpDistance: 18.25, leftHanded: false, height: 1.75, startTime: 0, failTime: 0, speed: 0};
function infoStruct(i, nameBytes = null) {
	return bytesOf(str(i.version), str(i.gameVersion), str(i.timestamp), str(i.playerID), nameBytes || str(i.playerName), str(i.platform), str(i.trackingSystem), str(i.hmd), str(i.controller), str(i.hash), str(i.songName), str(i.mapper), str(i.difficulty), i32(i.score), str(i.mode), str(i.environment), str(i.modifiers), f32(i.jumpDistance), u8(i.leftHanded ? 1 : 0), f32(i.height), f32(i.startTime), f32(i.failTime), f32(i.speed));
}
const frame = t => bytesOf(f32(t), i32(90), new Uint8Array(84).map((_, k) => k));
const framesSection = times => bytesOf(u8(1), u32(times.length), ...times.map(frame));
const cutInfo = new Uint8Array(72).fill(7);
const note = (id, t, type) => bytesOf(i32(id), f32(t), f32(t), i32(type), type === 0 || type === 1 ? cutInfo : new Uint8Array(0));
const notesSection = list => bytesOf(u8(2), u32(list.length), ...list.map(n => note(...n)));
const wallsSection = times => bytesOf(u8(3), u32(times.length), ...times.map(t => bytesOf(i32(1), f32(0.5), f32(t), f32(t))));
const heightsSection = times => bytesOf(u8(4), u32(times.length), ...times.map(t => bytesOf(f32(1.7), f32(t))));
const pausesSection = list => bytesOf(u8(5), u32(list.length), ...list.map(([d, t]) => bytesOf(i64(d), f32(t))));
const infoSection = i => bytesOf(u8(0), infoStruct(i));
const endSection = (i, endType, failTime) => bytesOf(u8(99), infoStruct(i), i32(endType), f32(failTime), u8(endType === 1 ? 1 : 0));
const menuMessage = times => bytesOf(u8(100), u32(times.length), ...times.map(frame));

// ---- sections
function sectionJson(s) {
	const o = {type: s.type, start: s.start, end: s.end, body: s.body};
	for (const k of ['info', 'infoEnd', 'endType', 'failTime', 'shouldUpload', 'count', 'records', 'firstTime', 'lastTime']) if (s[k] !== undefined) o[k] = s[k];
	return o;
}
function callJson(c) {
	const o = {kind: c.kind, hex: hex(c.bytes)};
	for (const k of ['info', 'count', 'lastTime', 'type', 'endType', 'failTime', 'shouldUpload']) if (c[k] !== undefined) o[k] = c[k];
	return o;
}
function walkCase(name, bytes, from = 0) {
	try {
		const w = P.walkSections(bytes, from);
		return {name, hex: hex(bytes), from, walk: {sections: w.sections.map(sectionJson), used: w.used}, calls: P.playerCalls(bytes, w.sections).map(callJson)};
	} catch (e) {
		return {name, hex: hex(bytes), from, error: String(e.message)};
	}
}
const all = bytesOf(infoSection(INFO), framesSection([0.1, 0.2]), notesSection([[1, 0.15, 0], [2, 0.18, 2], [3, 0.19, 1]]), wallsSection([0.3]), heightsSection([0.31]), pausesSection([[0, 0.4], [1500, 0.4]]), framesSection([0.5]), notesSection([[4, 0.55, 3]]), framesSection([]), endSection({...INFO, score: 1234}, 4, 0.75));
const name = enc.encode('NÃ¤me');
const sections = [
	walkCase('every kind', all),
	...[1, 3, 10, 100, 400, all.byteLength - 1].map(cut => walkCase(`cut ${cut}`, all.subarray(0, all.byteLength - cut))),
	walkCase('from the middle', all, P.walkSections(all).sections[3].start),
	walkCase('not at a section start', all, 287),
	walkCase('an unknown type', bytesOf(framesSection([1]), u8(42), u32(0))),
	walkCase('menu movement', menuMessage([5, 5.033, 5.066])),
	walkCase('short name length', bytesOf(u8(0), infoStruct(INFO, bytesOf(i32(name.byteLength - 1), name)))),
	walkCase('a length over 300', bytesOf(u8(0), str('a'), u8(0xff), infoStruct({...INFO, version: 'b'}))),
	walkCase('a negative name length', bytesOf(u8(0), infoStruct(INFO, bytesOf(i32(-2), enc.encode('xy'))))),
	walkCase('a BOM and broken UTF-8', bytesOf(u8(0), infoStruct({...INFO, songName: '﻿Song'}, bytesOf(i32(4), Uint8Array.of(0xc3, 0x28, 0xe2, 0x82))))),
	walkCase('a cut note without its cut info', bytesOf(u8(2), u32(1), i32(1), f32(1), f32(1), i32(0), new Uint8Array(40))),
	walkCase('a huge count', bytesOf(u8(1), u32(0xffffffff), frame(1))),
	walkCase('many sections', bytesOf(...Array.from({length: 40}, (_, k) => framesSection([1 + k / 90])), ...Array.from({length: 7}, (_, k) => notesSection([[k, 1 + k / 10, 2]])), wallsSection([2]), framesSection([3]))),
	walkCase('two recordings', bytesOf(infoSection(INFO), framesSection([1]), endSection(INFO, 2, 0.5), infoSection({...INFO, songName: 'Next'}), framesSection([0.1]))),
	walkCase('empty', new Uint8Array(0)),
];

const readInfo = [
	[bytesOf(str('a'), u8(0xff), infoStruct({...INFO, version: 'b'})), 0],
	[bytesOf(u8(9), u8(9), infoStruct(INFO)), 2],
	[infoStruct(INFO, bytesOf(i32(name.byteLength - 1), name)), 0],
	[infoStruct(INFO).subarray(0, 60), 0],
	[infoStruct(INFO, bytesOf(i32(-4), enc.encode('ab'))), 0],
	[bytesOf(i32(400), i32(500), i32(2), enc.encode('ok'), infoStruct(INFO).subarray(12)), 0],
].map(([b, at]) => {
	const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
	try {
		const [info, end] = P.readInfo(v, at);
		return {hex: hex(b), at, info, end};
	} catch (e) {
		return {hex: hex(b), at, incomplete: e instanceof P.Incomplete};
	}
});

// ---- mirror
function mirrorSnap(m) {
	const r = m.rec;
	return {rec: r && {id: r.id, length: r.length, taken: r.taken, finished: r.finished}, awaiting: m.awaiting, dump: m.dumpAt !== null, generation: m.generation};
}
function mirrorCase(name, steps) {
	const m = new P.RecordingMirror();
	const trace = [];
	for (const s of steps) {
		let out = null;
		if (s.op === 'started') m.started(s.summary);
		else if (s.op === 'ended') m.ended(s.summary);
		else if (s.op === 'joined') m.joined(s.summary, !!s.fresh);
		else if (s.op === 'reset') m.reset();
		else if (s.op === 'resume') out = m.resumeRequest();
		else if (s.op === 'header') m.header(s.msg);
		else if (s.op === 'binary') out = m.binary(unhex(s.hex));
		else if (s.op === 'take') {
			const t = m.take();
			out = t && {generation: t.generation, id: t.id, from: t.from, hex: hex(t.bytes)};
		} else if (s.op === 'all') out = hex(m.all());
		else if (s.op === 'rewind') m.rewind();
		trace.push([out, mirrorSnap(m)]);
	}
	return {name, steps, trace};
}
const H = a => hex(Uint8Array.from(a));
const mirror = [
	mirrorCase('a mid-map join, resumes, a new recording, a fresh epoch', [
		{op: 'joined', summary: {id: 7, bytes: 5}},
		{op: 'resume'},
		{op: 'binary', hex: H([4, 5])},
		{op: 'take'},
		{op: 'header', msg: {available: true, recording: {id: 7}, offset: 0, length: 5}},
		{op: 'binary', hex: H([1, 2, 3, 4, 5])},
		{op: 'take'},
		{op: 'binary', hex: H([6])},
		{op: 'take'},
		{op: 'joined', summary: {id: 7, bytes: 9}},
		{op: 'resume'},
		{op: 'binary', hex: H([9, 9])},
		{op: 'header', msg: {available: true, recording: {id: 7}, offset: 6, length: 3}},
		{op: 'binary', hex: H([7, 8, 9])},
		{op: 'take'},
		{op: 'joined', summary: {id: 7, bytes: 10}},
		{op: 'resume'},
		{op: 'header', msg: {available: true, recording: {id: 7}, offset: 0, length: 10}},
		{op: 'binary', hex: H([1, 2, 3, 4, 5, 6, 7, 8, 9, 10])},
		{op: 'take'},
		{op: 'resume'},
		{op: 'header', msg: {available: true, recording: {id: 7}, offset: 10, length: 0}},
		{op: 'binary', hex: H([6])},
		{op: 'take'},
		{op: 'all'},
		{op: 'rewind'},
		{op: 'take'},
		{op: 'started', summary: {id: 8}},
		{op: 'binary', hex: H([1, 2, 3])},
		{op: 'take'},
		{op: 'ended', summary: {id: 9, finished: true}},
		{op: 'ended', summary: {id: 8, finished: true}},
		{op: 'joined', summary: {id: 8, bytes: 3}, fresh: true},
		{op: 'resume'},
		{op: 'ended', summary: null},
	]),
	mirrorCase('the header names another recording', [
		{op: 'joined', summary: {id: 3, bytes: 2}},
		{op: 'resume'},
		{op: 'binary', hex: H([1, 2, 3])},
		{op: 'started', summary: {id: 4}},
		{op: 'binary', hex: H([4, 5])},
		{op: 'header', msg: {available: true, recording: {id: 4, finished: true}, offset: 0, length: 2}},
		{op: 'binary', hex: H([4, 5])},
		{op: 'take'},
	]),
	mirrorCase('none', [
		{op: 'joined', summary: null},
		{op: 'resume'},
		{op: 'resume'},
		{op: 'header', msg: {available: false, recording: null, offset: 0, length: 0}},
		{op: 'binary', hex: H([1])},
		{op: 'header', msg: {available: false, recording: null, offset: 0, length: 0}},
		{op: 'binary', hex: H([1])},
		{op: 'joined', summary: null, fresh: true},
		{op: 'reset'},
	]),
	mirrorCase('a cut back past what was taken', [
		{op: 'started', summary: {id: 1}},
		{op: 'binary', hex: H([1, 2, 3, 4, 5, 6])},
		{op: 'take'},
		{op: 'resume'},
		{op: 'header', msg: {available: true, recording: {id: 1}, offset: 2, length: 3}},
		{op: 'take'},
		{op: 'binary', hex: H([3, 4, 5])},
		{op: 'take'},
		{op: 'binary', hex: H([6, 7])},
		{op: 'take'},
	]),
];

// ---- small rules
const url = [
	['', null],
	['ws://127.0.0.1:3243', '2003'],
	['ws://localhost:5481/stream/player/listen', null],
	['ws://LOCALHOST:5481/x?y=1&as=1&as=2&z=3', 'abc'],
	['ws://[::1]:5481', null],
	['wss://evil.example.com/stream/player/listen', '9999'],
	['ws://127.0.0.1.evil.com:80', null],
	['http://127.0.0.1:3243', null],
	['not a url', null],
	['ws://127.0.0.1:1', 'a b'],
	['ws://127.0.0.1:80/', 'x'],
	[null, '9999'],
].map(([liveSocket, as]) => {
	const p = new URLSearchParams();
	if (liveSocket !== null) p.set('liveSocket', liveSocket);
	if (as !== null) p.set('as', as);
	return {liveSocket, as, result: P.liveSocketUrl(p)};
});
const playerIds = ['76561198059961776', ' 1001 ', 'a/b', '', 'x'.repeat(33), 'x'.repeat(32), 'nsgolova', 'a-b_c', '　id﻿'].map(v => [v, P.livePlayerId(v)]);
const backoff = [];
for (const n of [0, 1, 2, 3, 4, 5, 9]) for (const r of [0, 0.5, 0.999, 0.123456]) backoff.push([n, r, P.backoffMs(n, r)]);
const clockOffset = (() => {
	const c = new P.ClockOffset(3);
	const samples = [[1000, 1100, 5050], [2000, 2020, 6015], [3000, 3400, 9000], [4000, 4000, 9000], [5000, 4900, 1], [6000, 6020, 7], [7000, 7300, 8.5]];
	return samples.map(s => (c.add(...s), {sample: s, best: c.best, offset: c.offset}));
})();
const budget = (() => {
	const b = new P.CommandBudget(3, 1000);
	const ops = [['use', 0], ['use', 100], ['wait', 150], ['use', 200], ['wait', 250], ['wait', 999], ['wait', 1000], ['use', 1000], ['wait', 1050], ['wait', 1101]];
	return ops.map(([op, t]) => [op, t, op === 'use' ? (b.use(t), null) : b.wait(t)]);
})();
const liveStep = [];
for (const edge of [null, 12, 13, 13.9, 30]) for (const t of [0, 5, 10, 11.8, 12]) for (const finished of [false, true]) for (const following of [true, false]) for (const holding of [false, true]) {
	const input = {t, edge, finished, following, holding, delay: 2, low: 0.25, catchUp: 4};
	liveStep.push({input, output: P.liveStep(input)});
}
const encodeInfo = [INFO, {...INFO, score: -7, leftHanded: true, jumpDistance: 0.1, playerName: 'Ünïcode 😀', height: 1.7}].map(i => ({info: i, hex: hex(P.encodeInfo(i))}));
const td = new TextDecoder();
const menuMap = [['WeaveEnvironment', {id: '1001', name: 'MockStreamer'}], ['', {}]].map(([env, player]) => {
	const m = P.menuMap(env, player);
	return {environment: env, player: {id: player.id || '', name: player.name || ''}, info: td.decode(m.info), difficulty: td.decode(m.difficulty), infoHex: hex(m.infoBytes)};
});
const rebase = (() => {
	const records = bytesOf(menuMessage([100, 100.5, 1e6 + 0.3])).subarray(5);
	return [[100, records], [99.75, records], [1e6, records.subarray(0, 92 * 2 + 50)]].map(([t0, r]) => ({hex: hex(r), t0, out: hex(P.rebaseFrames(r, t0))}));
})();
const summaries = [null, {}, {info: null}, {info: {}}, {info: INFO}, {info: {...INFO, timestamp: '2'}}, {info: {...INFO, difficulty: 'Hard'}}, {info: {hash: 'ABC', mode: '', difficulty: '', jumpDistance: 0}}, {info: {...INFO, hash: INFO.hash + '_dup', mode: 'Lawless'}}, {info: {...INFO, hash: INFO.hash.toLowerCase() + 'xyz'}}];
const recordingMap = {summaries, maps: summaries.map(s => P.recordingMap(s)), same: summaries.map(a => summaries.map(b => P.sameRecordingMap(a, b)))};
const ups = [null, {}, {hash: INFO.hash}, {hash: INFO.hash.toLowerCase(), mode: 'Standard', difficulty: 'Expert'}, {hash: INFO.hash, difficulty: 'Hard'}, {hash: INFO.hash + 'x', mode: 'Lawless'}, {hash: 'abc', mode: '', difficulty: ''}];
const upNext = {ups, keys: ups.map(u => P.upNextKey(u)), matches: ups.map(u => summaries.map(s => P.upNextMatches(u, s)))};
const countdown = [[null, 0], [NaN, 0], [Infinity, 0], [1000, 1000], [1001, 1000], [61000, 0], [60000, 0], [3600000, 0], [-5, 0], [12500, 1000]].map(([s, n]) => [Number.isFinite(s) || s === null ? s : String(s), n, P.countdownText(s, n)]);

// ---- the socket client against a scripted WebSocket and timers
async function socketCase(name, playerId, steps) {
	let clock = 1000;
	let timers = [];
	const cleared = new Set();
	let nextTimer = 1;
	const T = {
		setTimeout: (f, ms) => (timers.push({id: nextTimer, at: clock + (ms || 0), f}), nextTimer++),
		clearTimeout: id => ((timers = timers.filter(t => t.id !== id)), cleared.add(id)),
		setInterval: (f, ms) => {
			const id = nextTimer++;
			const rearm = () => !cleared.has(id) && timers.push({id, at: clock + ms, f: () => (f(), rearm())});
			rearm();
			return id;
		},
		clearInterval: id => ((timers = timers.filter(t => t.id !== id)), cleared.add(id)),
	};
	const trace = [];
	const sockets = [];
	class FakeWS {
		constructor(url) {
			this.index = sockets.length;
			this.sent = [];
			sockets.push(this);
			trace.push(['connect', this.index, url]);
		}
		send(text) {
			this.sent.push(JSON.parse(text));
			trace.push(['send', this.index, text]);
		}
		close(code, reason) {
			trace.push(['closeSocket', this.index, code, reason]);
		}
	}
	const s = new LiveSocket({url: 'ws://127.0.0.1:3243/stream/player/listen?as=2003', playerId, WebSocketImpl: FakeWS, now: () => clock, timers: T, random: () => 0.25});
	const send = s.send.bind(s);
	s.send = (fields, kind = fields.action) => {
		const p = send(fields, kind);
		p.requestId = `${kind}-${s.nextId}`;
		return p;
	};
	const emit = s.emit.bind(s);
	s.emit = (type, ...args) => {
		let a = args;
		if (type === 'close') a = [{code: args[0].code ?? null, reason: args[0].reason ?? null, wasOpen: args[0].wasOpen, retry: args[0].retry, inMs: args[0].inMs}];
		else if (type === 'menu') a = [hex(args[0])];
		trace.push(['emit', type, ...a]);
		emit(type, ...args);
	};
	const snap = () => {
		const r = s.mirror.rec;
		const best = s.clock.best;
		return {open: s.open, joined: s.joined, playerId: s.playerId, epoch: s.epoch, lastSeq: s.lastSeq, lastChatSeq: s.lastChatSeq, refusal: s.final ? s.final.code : null, mirror: {rec: r && {id: r.id, length: r.length, taken: r.taken, finished: r.finished}, awaiting: s.mirror.awaiting, dump: s.mirror.dumpAt !== null, generation: s.mirror.generation}, offset: s.clock.offset, rtt: best ? best.rtt : null, stats: {...s.stats}, queue: s.queue.length, pending: s.pending.size};
	};
	const run = async ms => {
		const until = clock + ms;
		for (;;) {
			timers.sort((a, b) => a.at - b.at);
			const t = timers[0];
			if (!t || t.at > until) break;
			timers.shift();
			clock = t.at;
			t.f();
			await flush();
		}
		clock = until;
	};
	for (const step of steps) {
		const ws = sockets[step.socket !== undefined ? step.socket : sockets.length - 1];
		if (step.op === 'start') s.start();
		else if (step.op === 'stop') s.stop();
		else if (step.op === 'open') ws.onopen();
		else if (step.op === 'json') {
			const msg = {ts: clock, ...step.msg};
			if (step.reply) {
				const asked = [...ws.sent].reverse().find(m => m.action === step.reply);
				if (!asked) throw new Error(`${name}: no ${step.reply} sent before ${JSON.stringify(step)}`);
				msg.requestId = asked.requestId;
			}
			ws.onmessage({data: JSON.stringify(msg)});
		} else if (step.op === 'text') ws.onmessage({data: step.text});
		else if (step.op === 'bin') {
			const b = unhex(step.hex);
			ws.onmessage({data: b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength)});
		} else if (step.op === 'drop') ws.onclose({code: step.code, reason: step.reason || ''});
		else if (step.op === 'run') await run(step.ms);
		else if (step.op === 'command') {
			const p = s.command(step.action, step.fields || {});
			const id = p.requestId || null;
			p.then(
				m => trace.push(['reply', id, 'ok', m]),
				e => trace.push(['reply', id, 'err', e])
			);
		} else if (step.op === 'fetchRecording') s.fetchRecording();
		else if (step.op === 'ping') s.ping();
		else if (step.op === 'take') {
			const t = s.mirror.take();
			trace.push(['take', t && {generation: t.generation, id: t.id, from: t.from, hex: hex(t.bytes)}]);
		} else throw new Error(`no op ${step.op}`);
		await flush();
		trace.push(['snap', snap()]);
	}
	return {name, playerId, steps, trace};
}
const rec7 = {id: 7, bytes: 20, finished: false, info: INFO};
const dump = bytesOf(infoSection(INFO), framesSection([0.5, 1.0]), notesSection([[1, 0.9, 0]]), framesSection([5.0]));
const socket = [
	await socketCase('a mid-map join, a drop and a resume, a server restart, commands, the budget', '1001', [
		{op: 'start'},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'state', seq: 41, epoch: 111, protocol: 2, channel: {activity: 'map', recording: rec7}, chat: {}, you: {role: 'viewer'}}},
		{op: 'bin', hex: hex(framesSection([5.0]))},
		{op: 'json', reply: 'getReplay', msg: {type: 'replay', seq: 42, available: true, recording: rec7, offset: 0, length: 0}},
		{op: 'fetchRecording'},
		{op: 'json', reply: 'getReplay', msg: {type: 'replay', seq: 43, available: true, recording: {...rec7, bytes: dump.byteLength}, offset: 0, length: dump.byteLength}},
		{op: 'bin', hex: hex(dump)},
		{op: 'take'},
		{op: 'bin', hex: hex(framesSection([5.011]))},
		{op: 'take'},
		{op: 'json', msg: {type: 'chat', seq: 44, message: {id: 'm1', seq: 44, text: 'hi'}}},
		{op: 'json', msg: {type: 'viewers', seq: 45, count: 12}},
		{op: 'run', ms: 15000},
		{op: 'ping'},
		{op: 'run', ms: 40},
		{op: 'json', reply: 'ping', msg: {type: 'pong', ts: 16040 + 20 + 500000}},
		{op: 'drop', code: 1006},
		{op: 'run', ms: 999},
		{op: 'run', ms: 400},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'state', seq: 50, epoch: 111, channel: {activity: 'map', recording: {...rec7, bytes: 9999}}, chat: {}, you: {}}},
		{op: 'json', reply: 'getReplay', msg: {type: 'replay', available: true, recording: rec7, offset: dump.byteLength + 97, length: 97}},
		{op: 'bin', hex: hex(framesSection([5.022]))},
		{op: 'take'},
		{op: 'json', socket: 0, msg: {type: 'viewers', count: 99}},
		{op: 'drop', socket: 0, code: 1006},
		{op: 'drop', code: 1001, reason: 'going away'},
		{op: 'run', ms: 1300},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'state', seq: 3, epoch: 222, channel: {activity: 'map', recording: {...rec7, bytes: 100}}, chat: {}, you: {}}},
		{op: 'json', msg: {type: 'recording', event: 'started', seq: 4, recording: {id: 8, info: INFO}}},
		{op: 'bin', hex: hex(menuMessage([1, 2]))},
		{op: 'bin', hex: hex(infoSection(INFO))},
		{op: 'json', msg: {type: 'recording', event: 'ended', seq: 5, recording: {id: 8, finished: true, endType: 'Quit'}}},
		{op: 'command', action: 'chat', fields: {text: 'hi'}},
		{op: 'json', reply: 'chat', msg: {type: 'error', code: 'login_required', error: 'Log in to do that', action: 'chat'}},
		{op: 'command', action: 'chatHistory', fields: {limit: 50}},
		{op: 'json', reply: 'chatHistory', msg: {type: 'chatHistory', messages: [], hasMore: false, seq: 6}},
		{op: 'json', msg: {type: 'error', code: 'rate_limited', error: 'Slow down', retryAfter: 2}},
		{op: 'text', text: 'not json'},
		{op: 'text', text: '[1, 2]'},
		{op: 'text', text: '"text"'},
		{op: 'json', msg: {seq: 9, note: 'no type'}},
		...Array.from({length: 30}, (_, k) => ({op: 'command', action: 'chatters', fields: {query: 'a' + k}})),
		{op: 'run', ms: 10001},
		{op: 'run', ms: 15000},
		{op: 'stop'},
		{op: 'run', ms: 60000},
		{op: 'command', action: 'chat', fields: {text: 'late'}},
	]),
	await socketCase('a refused join', '1003', [
		{op: 'start'},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'error', code: 'forbidden', error: 'Streaming is set to private', action: 'join', playerId: '1003'}},
		{op: 'drop', code: 1000},
		{op: 'run', ms: 60000},
	]),
	await socketCase('a silent socket and a dead connect', '1001', [
		{op: 'start'},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'state', seq: 1, epoch: 1, channel: {activity: 'offline', recording: null}, chat: {}, you: {}}},
		{op: 'run', ms: 31000},
		{op: 'run', ms: 2000},
		{op: 'drop', code: 1006},
		{op: 'run', ms: 2600},
		{op: 'drop', code: 1006},
		{op: 'run', ms: 5000},
		{op: 'open'},
		{op: 'run', ms: 21000},
		{op: 'json', reply: 'join', msg: {type: 'state', seq: 2, epoch: 1, channel: {activity: 'menu', recording: {id: 3, finished: true}}, chat: {}, you: {}}},
		{op: 'stop'},
	]),
	await socketCase('an alias resolved', 'mockstreamer', [
		{op: 'start'},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'state', playerId: '1001', seq: 1, epoch: 5, channel: {activity: 'offline', recording: null}, chat: {}, you: {}}},
		{op: 'drop', code: 1006},
		{op: 'run', ms: 1300},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'state', playerId: '1001', seq: 2, epoch: 5, channel: {activity: 'offline', recording: null}, chat: {}, you: {}}},
		{op: 'json', msg: {type: 'state', playerId: 'a b/c', seq: 3, epoch: null, channel: null}},
		{op: 'json', msg: {type: 'state', playerId: 1001001, seq: 4}},
		{op: 'stop'},
	]),
	await socketCase('a refusal naming the main id, a rate-limited dump', '1001001', [
		{op: 'start'},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'state', seq: 1, epoch: 9, channel: {activity: 'map', recording: rec7}, chat: {}, you: {}}},
		{op: 'json', reply: 'getReplay', msg: {type: 'error', code: 'rate_limited', error: 'Too many dumps', action: 'getReplay', retryAfter: 0.4}},
		{op: 'run', ms: 999},
		{op: 'run', ms: 2},
		{op: 'json', reply: 'getReplay', msg: {type: 'error', code: 'not_found', error: 'gone', action: 'getReplay'}},
		{op: 'fetchRecording'},
		{op: 'command', action: 'channelInfo'},
		{op: 'run', ms: 19000},
		{op: 'json', msg: {type: 'viewers', count: 3}},
		{op: 'run', ms: 1500},
		{op: 'drop', code: 1006},
		{op: 'run', ms: 1300},
		{op: 'open'},
		{op: 'json', reply: 'join', msg: {type: 'error', code: 'forbidden', error: 'Only friends can view this stream', action: 'join', playerId: '1001'}},
		{op: 'run', ms: 60000},
	]),
];

// ---- the chat
const msg = (id, seq, user = 'u1', extra = {}) => ({id: 'm' + id, seq, ts: seq * 1000, songTime: null, recordingId: null, user: {id: user, name: 'User ' + user, role: 'viewer', badges: []}, text: 'hi ' + id, replyTo: null, ...extra});
const emotes = {globalEmotes: [{id: 'g1', code: 'blHeart', url: 'https://cdn.assets.beatleader.com/stream-emotes/global/g1.png', animated: false, owner: 'global'}, {id: 'g2', code: 'blWave', url: 'https://cdn.assets.beatleader.com/g2.gif', animated: true, owner: 'global'}], emotes: [{id: 'e1', code: 'blWave', url: 'https://cdn.assets.beatleader.com/e1.png', animated: false, owner: 'channel'}, {id: 'e2', code: 'mockHype', url: 'https://cdn.assets.beatleader.com/e2.png', animated: false, owner: 'channel'}]};
const partJson = p => (p.mention ? ['mention', p.mention.userId, p.mention.name, p.me] : p.emote ? ['emote', p.emote.code, p.emote.url] : ['text', p.text]);
const partCases = [
	[{text: 'hello @Cyber Ramen blHype', mentions: [{userId: '165749', name: 'Cyber Ramen', start: 6, end: 18}], emotes: [{id: 'e4', code: 'blHype', start: 19, end: 25}]}, {youId: '165749'}],
	[{text: 'mockHype x blWave blHeart', mentions: [], emotes: [{id: 'e2', code: 'mockHype', start: 0, end: 8}, {id: 'g2', code: 'blWave', start: 11, end: 17}, {id: 'zz', code: 'blHeart', start: 18, end: 25}]}, {}],
	[{text: '😀 @Ann 😀 mockHype', mentions: [{userId: 'a', start: 3, end: 7}], emotes: [{id: 'e2', code: 'mockHype', start: 11, end: 19}]}, {youId: 'b'}],
	[{text: 'overlap @Bo', mentions: [{userId: 'b', start: 8, end: 11}, {userId: 'c', start: 9, end: 11}, {userId: 'd', start: 2, end: 2}, {userId: 'e', start: 5, end: 40}, {userId: 'f', start: 1.5, end: 3}], emotes: []}, {youId: 'b'}],
	[{text: 'v2 hi @viewer_val! and @Other, @, @@x mail@x.y'}, {youName: 'Viewer Val'}],
	[{text: 'v2 @viewerval: hi'}, {youName: 'Viewer Val'}],
	[{text: '@' + 'n'.repeat(45) + ' end'}, {}],
	[{text: ''}, {}],
	[{text: 'tabs\t@a　@b c'}, {youName: 'b c'}],
];
const parts = partCases.map(([m, o]) => ({message: m, options: o, parts: C.messageParts(m, {...o, emotes: C.emoteIndex(emotes)}).map(partJson)}));
const links = ['see https://beatleader.com/u/1. and http://x.y/z), ok', 'https://a.b/c?d=e&f=g#h!', 'no links', 'https:// and http://a', 'HTTPS://upper.case', 'xhttps://a.b "https://q.r/s" <http://t.u>', 'https://ä.example/päth.', 'https://a.b/😀) end'].map(t => [t, C.linkParts(t).map(p => (p.link ? ['link', p.link] : ['text', p.text]))]);
const textParts = ['@bob!! hi', 'x@y', '@a@b', '@' + 'z'.repeat(40) + 'tail', '@!!', 'trail @x.', '@Me'].map(t => [t, C.textParts(t, 'me').map(p => (p.mention ? ['mention', null, p.mention, p.me] : ['text', p.text]))]);
const highlights = [
	[{text: 'hey @Viewer Val', mentions: [{userId: 'me', start: 4, end: 15}]}, {id: 'me', name: 'Viewer Val'}],
	[{text: 'hey @viewerval'}, {id: 'me', name: 'Viewer Val'}],
	[{text: 'answer', replyTo: {id: 'm1', userId: 'me', userName: 'Viewer Val', text: '!bsr 25f'}}, {id: 'me', name: 'Viewer Val'}],
	[{text: 'hey @x', mentions: []}, {id: 'me', name: 'x'}],
	[{text: 'hey @x'}, null],
	[{text: 'hey @x'}, {name: 'x'}],
].map(([m, you]) => [m, you, C.mentionsYou(m, you), C.repliesToYou(m, you)]);

function chatCase(name, steps) {
	const m = new C.ChatModel();
	const trace = [];
	for (const s of steps) {
		let out = null;
		if (s.op === 'state') out = m.state(s.msg, !!s.fresh);
		else if (s.op === 'history') m.history(s.msg);
		else if (s.op === 'add') out = m.add(s.message);
		else if (s.op === 'deleted') out = m.deleted(s.id);
		else if (s.op === 'userCleared') out = m.userCleared(s.id);
		else if (s.op === 'cleared') out = m.cleared();
		else if (s.op === 'setPinned') m.setPinned(s.message);
		else if (s.op === 'setSettings') m.setSettings(s.settings);
		else if (s.op === 'setYou') m.setYou(s.you);
		else if (s.op === 'setPoll') m.setPoll(s.poll);
		else if (s.op === 'voted') m.voted(s.pollId, s.option);
		else if (s.op === 'setInfo') m.setInfo(s.info);
		else if (s.op === 'historyRequest') out = m.historyRequest();
		else if (s.op === 'visible') {
			const v = m.visible(s.args);
			out = {ids: v.list.map(x => x.id), later: v.later};
		} else if (s.op === 'marks') out = m.marks(s.recordingId);
		else if (s.op === 'has') out = m.has(s.feature);
		trace.push([out, {ids: m.messages.map(x => x.id), lastSeq: m.lastSeq, hasMore: m.hasMore, pinned: m.pinned && m.pinned.id, poll: m.poll && {id: m.poll.id, myVote: m.poll.myVote}, settings: m.settings, you: m.you && m.you.id, features: m.features, infoVersion: m.infoVersion, version: m.version}]);
	}
	return {name, steps, trace};
}
const chat = [
	chatCase('history, live messages, deletions, the poll, watching back', [
		{op: 'historyRequest'},
		{op: 'state', msg: {features: ['emotes', 'mentions'], channel: {infoVersion: 3}, chat: {settings: {slowMode: 10, emoteOnly: true}, pinned: msg(1, 1), poll: {id: 'p1', status: 'active', options: [], myVote: null}}, you: {id: 'me', name: 'Viewer Val', role: 'viewer', canChat: true}}},
		{op: 'has', feature: 'emotes'},
		{op: 'has', feature: 'quiz'},
		{op: 'history', msg: {messages: [msg(3, 3), msg(2, 2), msg(5, 5, 'u2')], hasMore: true}},
		{op: 'historyRequest'},
		{op: 'add', message: msg(4, 4)},
		{op: 'add', message: msg(4, 4)},
		{op: 'add', message: {seq: 9}},
		{op: 'add', message: msg(7, 7, 'u2', {recordingId: 7, songTime: 12.5})},
		{op: 'add', message: msg(8, 8, 'u1', {recordingId: 7, songTime: 30})},
		{op: 'add', message: msg(9, 9, 'u3', {recordingId: 8, songTime: 1})},
		{op: 'add', message: msg(6, null)},
		{op: 'visible', args: {live: true}},
		{op: 'visible', args: {live: false, recordingId: 7, t: 20}},
		{op: 'visible', args: {live: false, recordingId: 7, t: 40}},
		{op: 'visible', args: {live: false, recordingId: 5, t: 40}},
		{op: 'marks', recordingId: 7},
		{op: 'deleted', id: 'm3'},
		{op: 'deleted', id: 'zz'},
		{op: 'userCleared', id: 'u2'},
		{op: 'setPoll', poll: {id: 'p1', status: 'active', options: [], totalVotes: 3}},
		{op: 'voted', pollId: 'p1', option: 2},
		{op: 'voted', pollId: 'p9', option: 1},
		{op: 'setPoll', poll: {id: 'p1', status: 'ended', options: [], totalVotes: 4, myVote: null}},
		{op: 'setPoll', poll: {id: 'p2', status: 'active', options: []}},
		{op: 'setPoll', poll: null},
		{op: 'setSettings', settings: {slowMode: 0, linksAllowed: true}},
		{op: 'setInfo', info: null},
		{op: 'setInfo', info: {version: 4, ...emotes}},
		{op: 'setYou', you: {id: 'me', name: 'Viewer Val', role: 'moderator'}},
		{op: 'setPinned', message: null},
		{op: 'cleared'},
		{op: 'state', fresh: true, msg: {channel: {infoVersion: 4}, chat: {pinned: null}, you: null}},
		{op: 'state', msg: {channel: {infoVersion: 5}}},
	]),
	chatCase('the cap', [{op: 'history', msg: {messages: Array.from({length: 520}, (_, k) => ({id: k, seq: 600 - k}))}}, {op: 'add', message: {id: 'x', seq: 1}}, {op: 'add', message: {id: 'y', seq: 700}}]),
];

// ---- the view's texts: LiveView.render / holdText / loadingText with a stand-in `this`
const pillCases = [];
const loads = [
	null,
	{menu: true, started: true, keepCanvas: false, finished: false, edge: 30},
	{menu: true, started: false, keepCanvas: true, finished: false, edge: null},
	{menu: false, started: false, keepCanvas: false, finished: false, edge: 4},
	{menu: false, started: true, keepCanvas: false, finished: false, edge: 61.4},
	{menu: false, started: true, keepCanvas: false, finished: true, edge: 180},
	{menu: false, started: true, keepCanvas: false, finished: false, edge: null},
];
for (const load of loads)
	for (const reconnecting of [false, true])
		for (const following of [true, false])
			for (const sinceEnd of [null, 1000, 5000])
				for (const [endType, newer, inMenu, status, viewers, t] of [
					[null, false, false, undefined, undefined, 40],
					['Fail', true, false, 'MainMenu', 12, 10.6],
					['Quit', false, true, 'paused', 0, 59.2],
					['Clear', false, true, 'nonsense', 3, 0],
				]) {
					if (reconnecting && (sinceEnd !== null || !following)) continue;
					pillCases.push({load, reconnecting, following, sinceEnd, endType, newer, inMenu, status: status === undefined ? null : status, viewers: viewers === undefined ? null : viewers, t, delay: 2});
				}
const pillOf = c => {
	const pill = el();
	const l = c.load && {started: c.load.started, keepCanvas: c.load.keepCanvas, finished: c.load.finished, live: {kind: c.load.menu ? 'menu' : 'map', recordingId: 5, generation: 1, feed: c.load.menu ? null : {lastTime: c.load.edge}, menu: c.load.menu ? {lastTime: c.load.edge} : null}};
	const channel = {activity: c.inMenu ? 'menu' : 'map', recording: {id: c.newer ? 9 : 5, finished: false}};
	if (c.status !== null) channel.status = c.status;
	if (c.viewers !== null) channel.viewers = c.viewers;
	const fake = {pill, cardEl: el(), chat: null, upNext: null, card: null, connection: c.reconnecting ? 'reconnecting' : 'joined', following: c.following, delay: c.delay, endType: c.endType, endedAt: c.sinceEnd === null ? null : performance.now() - c.sinceEnd, channel, page: {load: () => l, currentTime: () => c.t}, socket: {mirror: {generation: 1}}, isCurrent: LiveView.prototype.isCurrent};
	LiveView.prototype.render.call(fake);
	return {html: pill.innerHTML, state: pill.dataset.state, title: pill.title};
};
const pills = pillCases.map(c => ({input: c, output: pillOf(c)}));
const cards = [];
for (const kind of ['connecting', 'offline', 'private', 'friends', 'login', 'missing', 'refused'])
	for (const you of [null, {role: 'anonymous'}, {role: 'viewer'}, {}]) {
		const cardEl = el();
		const fake = {pill: el(), cardEl, chat: null, upNext: null, card: {kind, detail: 'Banned <here> & "there"'}, connection: 'joined', following: true, delay: 2, endedAt: null, channel: {activity: 'offline'}, page: {load: () => null, currentTime: () => 0}, socket: {mirror: {generation: 1}}, isCurrent: LiveView.prototype.isCurrent, name: 'Ann & <Bo>', playerId: 'a_b-1', profile: null, you};
		LiveView.prototype.render.call(fake);
		const html = cardEl.innerHTML;
		const pick = cls => {
			const m = new RegExp(`<div class="${cls}">(.*?)</div>`).exec(html);
			return m ? m[1] : '';
		};
		cards.push({kind, you, name: fake.name, playerId: fake.playerId, detail: fake.card.detail, title: pick('liveCardTitle'), text: pick('liveCardText'), login: html.includes('>Log in</a>'), profile: html.includes('>Profile</a>')});
	}
const refusals = ['Only friends can view this stream', 'Streaming is set to private', 'Authentication required', 'Log in to watch', 'Please login', 'Something else', ''].map(error => {
	let kind = null;
	LiveView.prototype.onRefused.call({stats: {}, showCard: k => (kind = k)}, {code: 'forbidden', error});
	return [error, kind];
});
const holds = [];
for (const holding of [false, true])
	for (const userPaused of [false, true])
		for (const reconnecting of [false, true])
			for (const status of ['paused', 'playing'])
				for (const [kind, over] of [['map', false], ['menu', false], ['menu', true]]) {
					const fake = {page: {load: () => ({live: {kind}})}, holding, userPaused, connection: reconnecting ? 'reconnecting' : 'joined', channel: {status}, inter: {over}, name: 'Ann'};
					holds.push({input: {holding, userPaused, reconnecting, status, kind, over}, output: LiveView.prototype.holdText.call(fake)});
				}
const loadings = [];
for (const kind of ['map', 'menu'])
	for (const replayReady of [false, true])
		for (const mapReady of [false, true])
			for (const reconnecting of [false, true])
				loadings.push({input: {kind, replayReady, mapReady, reconnecting}, output: LiveView.prototype.loadingText.call({connection: reconnecting ? 'reconnecting' : 'joined'}, {live: {kind}, loader: {replayReady, mapReady}})});
const view = {pills, cards, refusals, holds, loadings};

// ---- posting and the v2.1 tools: web/live-chat.js, the panel's pure methods, web/live-chat-tools.js
const {ChatPanel} = await import(pathToFileURL(path.join(WEB, 'live-chat-ui.js')).href);
const {QueueView} = await import(pathToFileURL(path.join(WEB, 'live-queue-ui.js')).href);
const T = await import(pathToFileURL(path.join(WEB, 'live-chat-tools.js')).href);
const compose = [['', 0], ['!', 1], ['!BS', 3], ['!bsr 25f', 8], ['!bsr 25f', 2], ['hi !bsr', 7], ['@', 1], ['hi @Cy', 6], ['hi @Cyber Ramen', 15], ['mail@x', 6], ['é@x', 3], ['😀@x', 4], ['𝐀@x', 4], ['@ x', 3], ['@a\nb', 4], ['@a@b', 4], ['@' + 'n'.repeat(32), 33], ['@' + 'n'.repeat(33), 34], ['hi @ann and', 7], ['_@x', 3], ['5@x', 3], ['٣@x', 3], ['!' + 'a'.repeat(24), 25], ['!' + 'a'.repeat(25), 26], ['!a-b', 4], ['x @😀', 5], [' @x', 3]].map(([t, caret]) => [t, caret, C.composeContext(t, caret)]);
const inserts = [['hi @Cy', 3, 6, '@Cyber Ramen'], ['!b', 0, 2, '!bsr'], ['!b rest', 0, 2, '!bsr'], ['😀 x', 3, 3, 'mockHype'], ['', 0, 0, 'x'], ['a😀b', 1, 3, '@Bo']].map(([t, s, e, i]) => [t, s, e, i, C.insertAt(t, s, e, i)]);
const commands = [
	{name: '!bsr', aliases: ['!sr', '!request'], kind: 'builtin', description: 'Request a map', usage: '!bsr <key> [diff]', minRole: 'viewer'},
	{name: '!discord', aliases: ['!dc'], kind: 'text', description: 'Discord invite', usage: null, minRole: 'viewer'},
	{name: '!beast', aliases: [], kind: 'streamer', description: null, usage: '!beast [on|off]', minRole: 'vip'},
	{name: '!open', aliases: [], kind: 'builtin', description: 'Open the request queue', usage: '!open', minRole: 'moderator'},
	{name: '!secret', kind: 'text', minRole: 'broadcaster'},
	{name: '!bad', kind: 'text', minRole: 'nonsense'},
	{name: '', kind: 'text'},
	null,
];
const yous = [null, {}, {role: 'viewer'}, {id: 'a', role: 'viewer'}, {id: 'a', role: 'vip'}, {id: 'a', role: 'moderator'}, {id: 'a', role: 'broadcaster'}, {id: 'a', role: 'viewer', admin: true}, {id: 'a', role: 'anonymous'}, {id: 'a'}];
const commandMatches = [];
for (const you of yous) for (const prefix of ['!', '!b', '!D', '!dc', '!x', '', null]) commandMatches.push([you, prefix, C.commandMatches(commands, you, prefix).map(c => [c.name, c.alias])]);
const targets = [null, {id: 'b', role: 'viewer'}, {id: 'b', role: 'vip'}, {id: 'b', role: 'moderator'}, {id: 'b', role: 'broadcaster'}, {id: 'b', role: 'viewer', admin: true}, {id: 'b'}];
const ranks = yous.map(you => ({you, youRank: C.youRank(you), mayUse: ['viewer', 'vip', 'moderator', 'broadcaster', null, 'x'].map(r => C.mayUse(you, r)), canModerate: C.canModerate(you), canSetRoles: C.canSetRoles(you), outranks: targets.map(t => C.outranks(you, t))}));
const codes = ['login_required', 'rate_limited', 'slow_mode', 'duplicate', 'banned', 'timeout', 'chat_disabled', 'friends_only', 'supporters_only', 'links_not_allowed', 'too_long', 'not_found', 'not_allowed', 'poll_active', 'already_voted', 'emote_only', 'limit_reached', 'requests_disabled', 'queue_closed', 'queue_full', 'request_limit', 'cooldown', 'already_queued', 'recently_played', 'blocked', 'map_rejected', 'request_banned', 'map_not_found', 'not_joined', 'closed', 'timeout_request', 'bad_request', 'invalid_token', 'something_new', null];
const errors = [];
for (const code of codes)
	for (const [error, retryAfter, action] of [[undefined, undefined, 'chat'], ['Queue is full', 5, 'vote'], ['Banned on BeatLeader. Done!', 75.2, 'request'], ['', 0.4, undefined]]) {
		const e = {code, error, retryAfter, action};
		errors.push([e, C.errorText(e, 'Ann'), C.errorText(e)]);
	}
errors.push([null, C.errorText(null), C.errorText(null)]);
const NOW = 1764200000000;
const cantChat = [null, {canChat: true}, {canChat: false}, ...['login', 'banned', 'globalBan', 'disabled', 'friendsOnly', 'supportersOnly', 'other'].map(r => ({canChat: false, cantChatReason: r})), ...[null, NOW + 5000, NOW + 4200, NOW + 75000, NOW - 1000].map(u => ({canChat: false, cantChatReason: 'timeout', timeoutUntil: u}))].map(you => [you, C.cantChatText(you, 'Ann', NOW), C.cantChatText(you, undefined, NOW)]);
const keys = ['25f', ' 25F ', 'abcdefg', 'https://beatsaver.com/maps/1a2b3', 'beatsaver://3f2', 'https://bsaber.com/songs/ff/', 'https://BeatSaver.com/beatmap/12345', 'https://beatsaver.com/maps/abc123def', 'see https://beatsaver.com/maps/3f2 now', 'x', '', null, '0'].map(k => [k, C.requestKey(k)]);
const labels = [null, '', 'Easy', 'ExpertPlus', 'Expert'].map(d => [d, C.difficultyLabel(d)]);
const lengths = [0, 59.4, 59.5, 60, 3599.5, 3600, 3725, -5, 'x', null, 214, '90'].map(s => [s, C.lengthText(s)]);
const phases = [null, {kind: 'poll'}, {kind: 'quiz', status: 'active'}, {kind: 'quiz', status: 'closed'}, {kind: 'quiz', status: 'revealed'}, {kind: 'quiz', status: 'cancelled'}, {kind: 'quiz', status: 'weird'}].map(p => [p, C.quizPhase(p)]);
const uploadUrls = [['ws://127.0.0.1:5481/stream/player/listen?as=2001', '1001', 'blHype'], ['wss://sockets.api.beatleader.com/stream/player/listen', 'global', 'a_b'], ['ws://localhost:5481/x?y=1', 'a b/c', 'c&d']].map(([u, o, c]) => [u, o, c, T.emoteUploadUrl(u, o, c)]);
const uploadErrors = [[503, null], [500, {code: 'unavailable'}], [401, {code: 'invalid_token'}], [401, {}], [200, {code: 'login_required'}], [403, {}], [413, {}], [400, {code: 'limit_reached'}], [400, {error: 'That code is taken'}], [400, {error: 'Done.'}], [500, {}], [0, null], [415, {code: 'bad_request', error: 'Use a png'}]].map(([s, b]) => [s, b, T.uploadErrorText(s, b)]);
const commandForms = [
	{name: 'discord', kind: 'text', response: ' Join us ', description: ' Discord invite ', usage: '', minRole: 'viewer', cooldown: '10', aliases: 'dc, !Disc'},
	{name: '!Dc', kind: 'streamer', response: '', description: '', usage: '!dc [x]', minRole: 'vip', cooldown: '12.7', aliases: ''},
	{name: 'a-b', kind: 'text', response: 'x'},
	{name: '!' + 'a'.repeat(25), kind: 'text', response: 'x'},
	{name: 'ok', kind: 'text', response: 'x', aliases: 'a b c d e f'},
	{name: 'ok', kind: 'text', response: 'x', aliases: '!ok, bad-one'},
	{name: 'ok', kind: 'text', response: '   '},
	{name: 'ok', kind: 'text', response: '😀'.repeat(400)},
	{name: 'ok', kind: 'text', response: '😀'.repeat(401)},
	{name: 'ok', kind: 'text', response: 'x', cooldown: '-1'},
	{name: 'ok', kind: 'text', response: 'x', cooldown: '3601'},
	{name: 'ok', kind: 'text', response: 'x', cooldown: 'x'},
	{name: 'ok', kind: 'other', response: 'x', cooldown: '', minRole: ''},
	{},
].map(f => [f, T.commandFields(f)]);
const LOG_NOW = 1764200000000;
const logEntries = ['deleteMessage', 'timeout', 'untimeout', 'ban', 'unban', 'clearChat', 'pin', 'unpin', 'chatSettings', 'setRole', 'createPoll', 'endPoll', 'cancelPoll', 'revealQuiz', 'resetQuizLeaderboard', 'setCommand', 'deleteCommand', 'queueRemove', 'queueMove', 'queueClear', 'queueBlock', 'requestBan', 'songMessage', 'requestSettings', 'somethingNew'].flatMap((action, k) => [
	{action, by: {name: 'ModMia'}, target: {name: 'SpamSam'}, duration: 600, reason: k % 2 ? 'vip' : 'spam', at: LOG_NOW - k * 1000},
	{action, at: LOG_NOW - k * 250000, duration: k % 3 ? 0 : 3725},
	{action, by: {name: 'A'}, target: null, reason: action === 'setRole' ? 'moderator' : null, at: LOG_NOW - k * 9000000},
]);
logEntries.push({action: 'ban', by: null, target: {name: 'X'}, at: LOG_NOW + 5000, reason: 'r'});
const logs = logEntries.map(e => [e, ChatPanel.prototype.logText.call({live: {socket: {serverNow: () => LOG_NOW}}}, e)]);
const rules = [{}, {modes: ['Standard'], maxDuration: 600, minDuration: 30, maxPerUser: 2, cooldown: 5, minRole: 'vip'}, {modes: ['Standard', 'Lawless'], minRole: 'moderator'}, {minRole: 'viewer', maxDuration: 3725}].map(s => [s, QueueView.prototype.rules.call(null, s)]);
const sends = [
	['  hi  ', null, []],
	['', null, []],
	['   ', {id: 'm3'}, []],
	['\u0001x\u0002\u0003y\u007f\nz', {id: 'm3'}, []],
	['hi @Cyber Ramen and @bo', null, [{id: '1', name: 'Cyber Ramen'}, {id: '2', name: 'Bo'}, {id: '3', name: 'Gone'}, {id: '1', name: 'CYBER ramen'}]],
	['@a @b @c @d @e @f @g @h @i @j @k @l', {id: 7}, 'abcdefghijkl'.split('').map(n => ({id: n.toUpperCase(), name: n}))],
].map(([value, replyTo, picked]) => {
	let sent = null;
	const fake = {inputEl: {value}, replyTo, picked, closeDrop() {}, live: {socket: {command: (action, fields) => ((sent = [action, fields]), new Promise(() => {}))}}};
	ChatPanel.prototype.send.call(fake);
	return [value, replyTo, picked, sent];
});
const counts = ['', 'x'.repeat(400), 'x'.repeat(401), '😀'.repeat(401), 'é'.repeat(500)].map(value => {
	const countEl = {textContent: null};
	ChatPanel.prototype.drawCount.call({inputEl: {value}, countEl});
	return [value.length, value.slice(0, 2), countEl.textContent];
});
const toolsModel = (() => {
	const m = new C.ChatModel();
	const snap = () => ({info: m.info, infoVersion: m.infoVersion, queue: m.queue, quizResults: [...m.quizResults.entries()], leaderboard: m.leaderboard, version: m.version});
	const trace = [];
	const steps = [
		{op: 'setInfo', info: {version: 7, about: {description: 'Hi', links: [{title: 'Discord', url: 'https://discord.gg/x'}]}, commands, emotes: emotes.emotes, globalEmotes: emotes.globalEmotes, requests: {enabled: true, open: false, maxQueue: 20}}},
		{op: 'setInfo', info: {}},
		{op: 'setQueue', queue: {enabled: 1, open: 0, current: {id: 'r1'}, items: [{id: 'r2', requestedBy: {id: 'me'}}, {id: 'r3', requestedBy: {id: 'u2'}}, {id: 'r4', requestedBy: null}, {id: 'r5', requestedBy: {id: 'me'}}], history: [{id: 'r0'}], totalDuration: 812}},
		{op: 'myRequests'},
		{op: 'setYou', you: {id: 'me'}},
		{op: 'myRequests'},
		{op: 'setQueue', queue: {}},
		{op: 'setQueue', queue: null},
		{op: 'myRequests'},
		{op: 'quizResult', result: {pollId: 'p1', option: 1, correct: true, points: 3, rank: 2}},
		{op: 'quizResult', result: {option: 1}},
		{op: 'quizResult', result: {pollId: 'p1', option: 0, correct: false, points: 3, rank: 4}},
		{op: 'setLeaderboard', lb: {entries: [{user: {id: 'u1', name: 'A'}, points: 5, answered: 6, correct: 5}], you: {points: 1, answered: 2, correct: 1, rank: 9}}},
		{op: 'setLeaderboard', lb: {}},
		{op: 'setLeaderboard', lb: null},
	];
	for (const s of steps) {
		let out = null;
		if (s.op === 'setInfo') m.setInfo(s.info);
		else if (s.op === 'setQueue') m.setQueue(s.queue);
		else if (s.op === 'setYou') m.setYou(s.you);
		else if (s.op === 'myRequests') out = m.myRequests().map(i => i.id);
		else if (s.op === 'quizResult') m.quizResult(s.result);
		else if (s.op === 'setLeaderboard') m.setLeaderboard(s.lb);
		trace.push([out, snap()]);
	}
	return {steps, trace};
})();
const chatTools = {compose, inserts, commands, commandMatches, ranks, errors, cantChat, now: NOW, keys, labels, lengths, phases, uploadUrls, uploadErrors, commandForms, logs, logNow: LOG_NOW, rules, sends, counts, model: toolsModel};

const out = {sections, readInfo, mirror, url, playerIds, backoff, clockOffset, budget, liveStep, encodeInfo, menuMap, rebase, recordingMap, upNext, countdown, socket, chat: {parts, links, textParts, highlights, models: chat}, chatTools, view};
const text = JSON.stringify(out, null, 1) + '\n';
if (process.argv.includes('--check')) {
	const old = fs.existsSync(OUT) ? fs.readFileSync(OUT, 'utf8') : '';
	if (old !== text) {
		console.log(`${path.relative(process.cwd(), OUT)} differs from what the JS computes now`);
		process.exit(1);
	}
	console.log('js-live.json matches');
} else {
	fs.mkdirSync(path.dirname(OUT), {recursive: true});
	fs.writeFileSync(OUT, text);
	console.log(`wrote ${path.relative(process.cwd(), OUT)} (${text.length} bytes)`);
}
// the page's modules leave timers running
process.exit(0);
