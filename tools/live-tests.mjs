// Tests of the live streaming client: site/src/app/live/shell/index.ts (crates/bsr-shell-live over the wasm package
// site/src/app/pkg-live: the protocol, the chat and the tools' rules, the socket client against a scripted WebSocket and
// timers), site/src/app/load/stage.ts, and the page's startup graph without them.
//   node tools/live-tests.mjs [modules dir]   (default site/src/app/; its pkg-live must be built)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app'));
const load = name => import(pathToFileURL(path.join(WEB, name)).href);
const glue = await load('pkg-live/bsr_live_web.js');
glue.initSync({module: fs.readFileSync(path.join(WEB, 'pkg-live', 'bsr_live_web_bg.wasm'))});
const P = await load('live/shell/index.ts');
const {LiveSocket} = P;
const C = P;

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
function ok(name, v) {
	eq(name, !!v, true);
}
function throws(name, f) {
	try {
		f();
		eq(name, 'no throw', 'throws');
	} catch (e) {
		passed++;
	}
}

// the protocol's layouts, written independently of the module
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
	const b = enc.encode(s);
	return bytesOf(i32(b.byteLength), b);
};
const INFO = {version: '0.9.42', gameVersion: '1.40.8', timestamp: '1764199965', playerID: '1001', playerName: 'MockStreamer', platform: 'steam', trackingSystem: 'Oculus', hmd: 'Quest3', controller: 'Touch', hash: 'E0DED3EDC57A9281E224295BA8BAC61FFA71F966', songName: 'Animosity', mapper: 'x', difficulty: 'Expert', score: 0, mode: 'Standard', environment: 'The First', modifiers: 'DA', jumpDistance: 18.25, leftHanded: false, height: 1.75, startTime: 0, failTime: 0, speed: 0};
function infoStruct(i, nameBytes = null) {
	return bytesOf(str(i.version), str(i.gameVersion), str(i.timestamp), str(i.playerID), nameBytes || str(i.playerName), str(i.platform), str(i.trackingSystem), str(i.hmd), str(i.controller), str(i.hash), str(i.songName), str(i.mapper), str(i.difficulty), i32(i.score), str(i.mode), str(i.environment), str(i.modifiers), f32(i.jumpDistance), u8(i.leftHanded ? 1 : 0), f32(i.height), f32(i.startTime), f32(i.failTime), f32(i.speed));
}
const frame = t => bytesOf(f32(t), i32(90), new Uint8Array(84));
const framesSection = times => bytesOf(u8(1), u32(times.length), ...times.map(frame));
const cutInfo = new Uint8Array(72);
const note = (id, t, type) => bytesOf(i32(id), f32(t), f32(t), i32(type), type === 0 || type === 1 ? cutInfo : new Uint8Array(0));
const notesSection = list => bytesOf(u8(2), u32(list.length), ...list.map(n => note(...n)));
const wallsSection = times => bytesOf(u8(3), u32(times.length), ...times.map(t => bytesOf(i32(1), f32(0.5), f32(t), f32(t))));
const heightsSection = times => bytesOf(u8(4), u32(times.length), ...times.map(t => bytesOf(f32(1.7), f32(t))));
const pausesSection = list => bytesOf(u8(5), u32(list.length), ...list.map(([d, t]) => bytesOf(i64(d), f32(t))));
const infoSection = i => bytesOf(u8(0), infoStruct(i));
const endSection = (i, endType, failTime) => bytesOf(u8(99), infoStruct(i), i32(endType), f32(failTime), u8(endType === 1 ? 1 : 0));
const menuMessage = times => bytesOf(u8(100), u32(times.length), ...times.map(frame));

{
	const all = bytesOf(infoSection(INFO), framesSection([0.1, 0.2]), notesSection([[1, 0.15, 0], [2, 0.18, 2], [3, 0.19, 1]]), wallsSection([0.3]), heightsSection([0.31]), pausesSection([[0, 0.4]]), framesSection([0.5]), endSection({...INFO, score: 1234}, 4, 0));
	const {sections, used} = P.walkSections(all);
	eq('walk: types', sections.map(s => s.type), [0, 1, 2, 3, 4, 5, 1, 99]);
	eq('walk: used all', used, all.byteLength);
	eq('walk: info', sections[0].info, INFO);
	eq('walk: frames', [sections[1].count, sections[1].firstTime.toFixed(2), sections[1].lastTime.toFixed(2)], [2, '0.10', '0.20']);
	eq('walk: notes with and without cut infos', [sections[2].count, sections[2].end - sections[2].start], [3, 5 + 16 * 3 + 72 * 2]);
	eq('walk: end', [sections[7].info.score, sections[7].endType, sections[7].shouldUpload], [1234, 4, false]);
	for (const cut of [1, 3, 10, all.byteLength - 1]) {
		const part = all.subarray(0, all.byteLength - cut);
		const w = P.walkSections(part);
		ok(`walk: cut ${cut} stops at a section start`, w.used <= part.byteLength && w.sections.every(s => s.end <= part.byteLength));
	}
	eq('walk: from the middle', P.walkSections(all, sections[3].start).sections.map(s => s.type), [3, 4, 5, 1, 99]);
	throws('walk: an unknown type throws', () => P.walkSections(bytesOf(framesSection([1]), u8(42), u32(0))));
	const m = P.walkSections(menuMessage([5, 5.033, 5.066])).sections[0];
	eq('walk: menu', [m.type, m.count, m.firstTime, +m.lastTime.toFixed(3)], [100, 3, 5, 5.066]);

	// an early mod wrote the player name's UTF-16 length: the name extends to the platform's length
	const name = enc.encode('Näme');
	const shortName = bytesOf(i32(name.byteLength - 1), name);
	const w2 = P.walkSections(bytesOf(u8(0), infoStruct(INFO, shortName)));
	eq('info: short name length recovered', [w2.sections[0].info.playerName, w2.sections[0].info.platform], ['Näme', 'steam']);
	{
		// a stray byte before the game version's length makes it > 300: readInfo skips a byte
		const [i] = P.readInfo(new DataView(bytesOf(str('a'), u8(0xff), infoStruct({...INFO, version: 'b'})).buffer), 0);
		eq('info: a length over 300 skips a byte', [i.version, i.gameVersion.length > 0], ['a', true]);
	}

	// batching for the player: runs merged per kind, order inside a kind kept, info / end flush
	const calls = P.playerCalls(all, sections);
	eq('calls: kinds', calls.map(c => c.kind + (c.type ? ':' + c.type : '')), ['info', 'frames', 'events:2', 'events:3', 'events:4', 'events:5', 'end']);
	eq('calls: frames merged', [calls[1].count, calls[1].bytes.byteLength, +calls[1].lastTime.toFixed(2)], [3, 3 * 92, 0.5]);
	eq('calls: notes section rebuilt', [calls[2].count, calls[2].bytes[0], new DataView(calls[2].bytes.buffer).getUint32(1, true), calls[2].bytes.byteLength], [3, 2, 3, 5 + 16 * 3 + 72 * 2]);
	eq('calls: info struct', P.readInfo(new DataView(calls[0].bytes.buffer), 0)[1], calls[0].bytes.byteLength);
	eq('calls: end struct is the info only', P.readInfo(new DataView(calls[6].bytes.buffer), 0)[1], calls[6].bytes.byteLength);
	const many = bytesOf(...Array.from({length: 200}, (_, k) => framesSection([1 + k / 90])), ...Array.from({length: 30}, (_, k) => notesSection([[k, 1 + k / 10, 2]])));
	const mc = P.playerCalls(many, P.walkSections(many).sections);
	eq('calls: 230 sections -> 2 calls', mc.map(c => [c.kind, c.count]), [['frames', 200], ['events', 30]]);
}

// the recording mirror's merge / resume rule
{
	const a = new Uint8Array([1, 2, 3]);
	const b = new Uint8Array([4, 5]);
	const c = new Uint8Array([6]);
	const take = m => {
		const t = m.take();
		return t && [t.generation, t.from, [...t.bytes]];
	};
	// a mid-map join: state with recording 7, getReplay asked, live bytes before the header dropped (in the dump)
	let m = new P.RecordingMirror();
	m.joined({id: 7, bytes: 5});
	eq('mirror: whole dump asked', m.resumeRequest(), {});
	eq('mirror: live bytes before the header are pending', m.binary(b), 'pending');
	eq('mirror: nothing to take before the header', m.take(), null);
	m.header({available: true, recording: {id: 7}, offset: 0, length: 5});
	eq('mirror: the dump', m.binary(new Uint8Array([1, 2, 3, 4, 5])), 'dump');
	eq('mirror: copy = the dump', take(m), [1, 0, [1, 2, 3, 4, 5]]);
	eq('mirror: live appends', m.binary(c), 'live');
	eq('mirror: then the live bytes', take(m), [1, 5, [6]]);
	m.joined({id: 7, bytes: 9}, false);
	eq('mirror: resume request', m.resumeRequest(), {recordingId: 7, fromOffset: 6});
	m.binary(new Uint8Array([9, 9]));
	m.header({available: true, recording: {id: 7}, offset: 6, length: 3});
	m.binary(new Uint8Array([7, 8, 9]));
	eq('mirror: resumed tail only', take(m), [1, 6, [7, 8, 9]]);
	eq('mirror: length', m.rec.length, 9);
	// the server could not resume (not a boundary): a whole dump from 0; the consumer goes on where it was
	m.joined({id: 7, bytes: 10}, false);
	m.resumeRequest();
	m.header({available: true, recording: {id: 7}, offset: 0, length: 10});
	m.binary(new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
	eq('mirror: a whole dump again: only the new bytes taken', take(m), [1, 9, [10]]);
	m.resumeRequest();
	m.header({available: true, recording: {id: 7}, offset: 10, length: 0});
	eq('mirror: empty dump: live goes on', m.binary(c), 'live');
	eq('mirror: and is taken', take(m), [1, 10, [6]]);
	m.started({id: 8});
	m.binary(a);
	eq('mirror: a new recording from 0', take(m), [2, 0, [1, 2, 3]]);
	m.ended({id: 8, finished: true});
	ok('mirror: ended', m.rec.finished);
	m.joined({id: 8, bytes: 3}, true);
	eq('mirror: fresh epoch asks a whole dump', [m.rec.length, m.resumeRequest()], [0, {}]);
	// a recording that changed between getReplay and its header: the header's id wins
	m = new P.RecordingMirror();
	m.joined({id: 3, bytes: 2});
	m.resumeRequest();
	m.binary(a);
	m.started({id: 4});
	m.binary(b);
	m.header({available: true, recording: {id: 4}, offset: 0, length: 2});
	m.binary(b);
	eq('mirror: the new recording after the header', [m.rec.id, take(m)], [4, [m.generation, 0, [4, 5]]]);
	m = new P.RecordingMirror();
	m.joined(null);
	m.resumeRequest();
	m.header({available: false, recording: null, offset: 0, length: 0});
	eq('mirror: none: bytes dropped', m.binary(a), 'dropped');
}

{
	const U = s => P.liveSocketUrl(new URLSearchParams(s));
	eq('url: production', U(''), {url: P.LIVE_SOCKET, dev: false, ignored: false});
	eq('url: localhost override with as', U('liveSocket=ws://127.0.0.1:3243&as=2003'), {url: 'ws://127.0.0.1:3243/stream/player/listen?as=2003', dev: true, ignored: false});
	eq('url: localhost name', U('liveSocket=ws://localhost:5481/stream/player/listen').dev, true);
	eq('url: ipv6 loopback', U('liveSocket=ws://[::1]:5481').dev, true);
	eq('url: another host refused', U('liveSocket=wss://evil.example.com/stream/player/listen&as=9999'), {url: P.LIVE_SOCKET, dev: false, ignored: true});
	eq('url: a lookalike refused', U('liveSocket=ws://127.0.0.1.evil.com:80').dev, false);
	eq('url: http scheme refused', U('liveSocket=http://127.0.0.1:3243').dev, false);
	eq('url: as alone ignored on production', U('as=9999').url, P.LIVE_SOCKET);
	eq('url: a bad as dropped', U('liveSocket=ws://127.0.0.1:1&as=a b').url, 'ws://127.0.0.1:1/stream/player/listen');
	eq('player ids', ['76561198059961776', ' 1001 ', 'a/b', '', 'x'.repeat(33)].map(P.livePlayerId), ['76561198059961776', '1001', null, null, null]);
}

{
	eq('backoff', [0, 1, 2, 3, 4, 5, 9].map(n => P.backoffMs(n, 0)), [1000, 2000, 4000, 8000, 16000, 30000, 30000]);
	eq('backoff jitter', P.backoffMs(0, 0.999) <= 1300, true);
	const c = new P.ClockOffset(3);
	c.add(1000, 1100, 5050);
	c.add(2000, 2020, 6015);
	eq('clock: lowest rtt sample', [c.best.rtt, c.offset], [20, 4005]);
	c.add(3000, 3400, 9000);
	c.add(4000, 4300, 9000);
	c.add(5000, 5200, 9000);
	eq('clock: only the last 3 kept', c.best.rtt, 200);
	const b = new P.CommandBudget(3, 1000);
	for (let k = 0; k < 3; k++) b.use(100 * k);
	eq('budget: full', b.wait(250), 750);
	eq('budget: frees with time', b.wait(1001), 0);
}

{
	const S = o => P.liveStep({delay: 2, low: 0.25, catchUp: 4, ...o});
	eq('clock: follows', S({t: 10, edge: 12}), {action: null});
	eq('clock: near the edge holds', S({t: 11.8, edge: 12}), {action: 'hold'});
	eq('clock: holding waits for the delay', S({t: 11.8, edge: 13, holding: true}), {action: null});
	eq('clock: then resumes', S({t: 11.8, edge: 13.9, holding: true}), {action: 'resume'});
	eq('clock: far behind catches up', S({t: 5, edge: 12}), {action: 'seek', to: 10});
	eq('clock: watching back does not catch up', S({t: 5, edge: 12, following: false}), {action: null});
	eq('clock: watching back resumes sooner', S({t: 11.8, edge: 12.4, following: false, holding: true}), {action: 'resume'});
	eq('clock: a finished recording plays to its end', S({t: 11.9, edge: 12, finished: true}), {action: null});
	eq('clock: a finished recording releases a hold', S({t: 11.9, edge: 12, finished: true, holding: true}), {action: 'resume'});
	eq('clock: no frames yet holds', S({t: 0, edge: null}), {action: 'hold'});
}

{
	const m = P.menuMap('WeaveEnvironment', {id: '1001', name: 'MockStreamer'});
	const info = JSON.parse(new TextDecoder().decode(m.info));
	eq('menu: info.dat', [info._environmentName, info._difficultyBeatmapSets[0]._difficultyBeatmaps[0]._beatmapFilename], ['WeaveEnvironment', P.MENU_DIFFICULTY_FILE]);
	eq('menu: empty difficulty', JSON.parse(new TextDecoder().decode(m.difficulty))._notes, []);
	const [back, end] = P.readInfo(new DataView(m.infoBytes.buffer), 0);
	eq('menu: info round trip', [back.playerName, back.hash, back.mode, back.difficulty, back.height.toFixed(2), end], ['MockStreamer', 'menu', 'Standard', 'ExpertPlus', '1.70', m.infoBytes.byteLength]);
	eq('menu: encodeInfo = the protocol struct', [...P.encodeInfo(INFO)], [...infoStruct(INFO)]);
	const records = menuMessage([100, 100.5]).subarray(5);
	const r = P.rebaseFrames(records, 100);
	const v = new DataView(r.buffer);
	eq('menu: rebased times', [v.getFloat32(0, true), v.getFloat32(92, true)], [1, 1.5]);
	eq('menu: a copy', new DataView(records.buffer, records.byteOffset).getFloat32(0, true), 100);
	eq('recording map', P.recordingMap({info: INFO}), {hash: INFO.hash.toLowerCase(), mode: 'Standard', difficulty: 'Expert', jumpDistance: 18.25});
	ok('same map', P.sameRecordingMap({info: INFO}, {info: {...INFO, timestamp: '2'}}));
	ok('another difficulty', !P.sameRecordingMap({info: INFO}, {info: {...INFO, difficulty: 'Hard'}}));
}

// the socket client
{
	// run(ms) advances the clock and fires what is due
	let clock = 1000;
	let timers = [];
	let nextTimer = 1;
	const T = {
		setTimeout: (f, ms) => (timers.push({id: nextTimer, at: clock + (ms || 0), f}), nextTimer++),
		clearTimeout: id => (timers = timers.filter(t => t.id !== id)),
		setInterval: (f, ms) => {
			const id = nextTimer++;
			const rearm = () => timers.push({id, at: clock + ms, f: () => (f(), rearm())});
			rearm();
			return id;
		},
		clearInterval: id => (timers = timers.filter(t => t.id !== id)),
	};
	const run = ms => {
		const until = clock + ms;
		for (;;) {
			timers.sort((a, b) => a.at - b.at);
			const t = timers[0];
			if (!t || t.at > until) break;
			timers.shift();
			clock = t.at;
			t.f();
		}
		clock = until;
	};
	const sockets = [];
	class FakeWS {
		constructor(url) {
			this.url = url;
			this.sent = [];
			this.closedWith = null;
			sockets.push(this);
		}
		send(text) {
			this.sent.push(JSON.parse(text));
		}
		close(code, reason) {
			this.closedWith = [code, reason];
		}
		// the server side
		openIt() {
			this.onopen();
		}
		json(msg) {
			this.onmessage({data: JSON.stringify({ts: clock, ...msg})});
		}
		bin(bytes) {
			this.onmessage({data: bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength)});
		}
		drop(code = 1006) {
			this.onclose({code, reason: ''});
		}
		last(action) {
			return [...this.sent].reverse().find(m => m.action === action);
		}
	}
	const s = new LiveSocket({url: 'ws://127.0.0.1:3243/stream/player/listen?as=2003', playerId: '1001', WebSocketImpl: FakeWS, now: () => clock, timers: T, random: () => 0});
	const seen = [];
	for (const t of ['state', 'status', 'recording', 'close', 'refused', 'menu', 'recordingBytes', 'chat']) s.on(t, (m, x) => seen.push(t + (t === 'state' ? (x.fresh ? ':fresh' : x.reconnect ? ':reconnect' : ':first') : '')));
	s.start();
	const ws = sockets[0];
	ws.openIt();
	const join = ws.last('join');
	eq('socket: join', [join.playerId, join.stream, typeof join.requestId], ['1001', true, 'string']);
	const rec7 = {id: 7, bytes: 20, finished: false, info: INFO};
	ws.json({type: 'state', requestId: join.requestId, seq: 41, epoch: 111, protocol: 2, channel: {activity: 'map', recording: rec7}, chat: {}, you: {role: 'viewer'}});
	ok('socket: joined', s.joined);
	const gr = ws.last('getReplay');
	eq('socket: a whole dump asked on a mid-map join', [gr.recordingId, gr.fromOffset], [undefined, undefined]);
	// a live frame before the header (it's in the dump)
	const live1 = framesSection([5.0]);
	ws.bin(live1);
	ws.json({type: 'replay', requestId: gr.requestId, seq: 42, available: true, recording: rec7, offset: 0, length: 0});
	eq('socket: an empty header keeps nothing', s.mirror.rec.length, 0);
	const dump = bytesOf(infoSection(INFO), framesSection([0.5, 1.0]), notesSection([[1, 0.9, 0]]), framesSection([5.0]));
	s.fetchRecording();
	const gr2 = ws.last('getReplay');
	ws.json({type: 'replay', requestId: gr2.requestId, seq: 43, available: true, recording: {...rec7, bytes: dump.byteLength}, offset: 0, length: dump.byteLength});
	ws.bin(dump);
	const t1 = s.mirror.take();
	eq('socket: the dump taken', [t1.from, t1.bytes.byteLength], [0, dump.byteLength]);
	const more = framesSection([5.011]);
	ws.bin(more);
	eq('socket: live bytes after the dump', s.mirror.take().from, dump.byteLength);
	// pings every 15 s; the clock offset from the pong
	run(15000);
	ok('socket: pinged', ws.last('ping'));
	const sentAt = clock;
	s.ping();
	const ping = ws.last('ping');
	clock += 40;
	ws.json({type: 'pong', requestId: ping.requestId, ts: sentAt + 20 + 500000});
	await Promise.resolve();
	eq('socket: clock offset', s.clock.offset, 500000);
	// a drop: reconnect after 1 s, resume from the bytes held
	ws.drop();
	eq('socket: reconnect scheduled', seen.includes('close'), true);
	run(999);
	eq('socket: not yet', sockets.length, 1);
	run(2);
	eq('socket: reconnected', sockets.length, 2);
	const ws2 = sockets[1];
	ws2.openIt();
	const join2 = ws2.last('join');
	const held = dump.byteLength + more.byteLength;
	ws2.json({type: 'state', requestId: join2.requestId, seq: 50, epoch: 111, channel: {activity: 'map', recording: {...rec7, bytes: held + 92 + 5}}, chat: {}, you: {}});
	const gr3 = ws2.last('getReplay');
	eq('socket: resume asked', [gr3.recordingId, gr3.fromOffset], [7, held]);
	const tail = framesSection([5.022]);
	ws2.json({type: 'replay', requestId: gr3.requestId, available: true, recording: rec7, offset: held, length: tail.byteLength});
	ws2.bin(tail);
	eq('socket: the resumed tail', [s.mirror.take().from, s.mirror.rec.length], [held, held + tail.byteLength]);
	eq('socket: resumes counted', s.stats.resumes, 1);
	// a server restart: another epoch
	ws2.drop();
	run(1300);
	const ws3 = sockets[2];
	ws3.openIt();
	ws3.json({type: 'state', requestId: ws3.last('join').requestId, seq: 3, epoch: 222, channel: {activity: 'map', recording: {...rec7, bytes: 100}}, chat: {}, you: {}});
	const gr4 = ws3.last('getReplay');
	eq('socket: fresh epoch: a whole dump', [gr4.recordingId, gr4.fromOffset, s.lastSeq], [undefined, undefined, 3]);
	eq('socket: states seen', seen.filter(x => x.startsWith('state')), ['state:first', 'state:reconnect', 'state:fresh']);
	ws3.json({type: 'recording', event: 'started', seq: 4, recording: {id: 8, info: INFO}});
	eq('socket: a new recording', s.mirror.rec.id, 8);
	ws3.bin(menuMessage([1, 2]));
	ok('socket: menu movement apart', seen.includes('menu') && s.mirror.rec.length === 0);
	let err = null;
	s.command('chat', {text: 'hi'}).catch(e => (err = e));
	const chat = ws3.last('chat');
	ws3.json({type: 'error', code: 'login_required', error: 'Log in to do that', action: 'chat', requestId: chat.requestId});
	await Promise.resolve();
	eq('socket: command error', err && err.code, 'login_required');
	// 25 commands per 10 s, the rest queued
	const before = ws3.sent.length;
	for (let k = 0; k < 40; k++) s.command('chatters').catch(() => {});
	const sentNow = ws3.sent.length - before;
	ok('socket: budget holds commands back', sentNow < 25);
	run(10001);
	ok('socket: the queue drains with time', ws3.sent.length - before > sentNow);
	s.stop();
	const n3 = sockets.length;
	run(60000);
	eq('socket: stopped', [ws3.closedWith && ws3.closedWith[0], s.open, sockets.length], [1000, false, n3]);
	const r = new LiveSocket({url: 'ws://127.0.0.1:1', playerId: '1003', WebSocketImpl: FakeWS, now: () => clock, timers: T, random: () => 0});
	let refused = null;
	r.on('refused', e => (refused = e));
	r.start();
	const wr = sockets[sockets.length - 1];
	wr.openIt();
	wr.json({type: 'error', code: 'forbidden', error: 'Streaming is set to private', action: 'join', requestId: wr.last('join').requestId});
	await Promise.resolve();
	await Promise.resolve();
	eq('socket: forbidden', refused && refused.code, 'forbidden');
	wr.drop(1000);
	const count = sockets.filter(x => x.url === 'ws://127.0.0.1:1').length;
	run(60000);
	eq('socket: no reconnect after a refusal', sockets.filter(x => x.url === 'ws://127.0.0.1:1').length, count);
	// heartbeat: no message for 25 s reconnects
	const h = new LiveSocket({url: 'ws://127.0.0.1:2', playerId: '1001', WebSocketImpl: FakeWS, now: () => clock, timers: T, random: () => 0});
	h.start();
	const wh = sockets[sockets.length - 1];
	wh.openIt();
	wh.json({type: 'state', requestId: wh.last('join').requestId, seq: 1, epoch: 1, channel: {activity: 'offline', recording: null}, chat: {}, you: {}});
	const n0 = sockets.length;
	run(31000);
	ok('socket: a silent socket is closed', wh.closedWith && wh.closedWith[0] === 4000);
	run(2000);
	eq('socket: and reconnected', sockets.length, n0 + 1);
	h.stop();
	// PROTOCOL.md §1.1: an alias joined: the state names the main id
	const a = new LiveSocket({url: 'ws://127.0.0.1:4', playerId: 'mockstreamer', WebSocketImpl: FakeWS, now: () => clock, timers: T, random: () => 0});
	const order = [];
	a.on('resolved', r => order.push('resolved ' + r.requested + ' -> ' + r.playerId + ' (socket ' + a.playerId + ')'));
	a.on('state', m => order.push('state ' + m.playerId));
	a.start();
	const wa = sockets[sockets.length - 1];
	wa.openIt();
	eq('alias: the first join names it as given', wa.last('join').playerId, 'mockstreamer');
	wa.json({type: 'state', requestId: wa.last('join').requestId, playerId: '1001', seq: 1, epoch: 5, channel: {activity: 'offline', recording: null}, chat: {}, you: {}});
	eq('alias: resolved, then the state', order, ['resolved mockstreamer -> 1001 (socket 1001)', 'state 1001']);
	wa.drop();
	run(1100);
	const wa2 = sockets[sockets.length - 1];
	wa2.openIt();
	eq('alias: the reconnect joins the main id', [wa2 === wa, wa2.last('join').playerId], [false, '1001']);
	wa2.json({type: 'state', requestId: wa2.last('join').requestId, playerId: '1001', seq: 2, epoch: 5, channel: {activity: 'offline', recording: null}, chat: {}, you: {}});
	eq('alias: no second resolve', order.filter(x => x.startsWith('resolved')).length, 1);
	a.stop();
	// a server that does not resolve: state.playerId is the id as given, or none
	for (const [label, pid] of [['echoed', 'nsgolova'], ['absent', undefined], ['numeric', 1001001], ['malformed', 'a b/c']]) {
		const given = label === 'numeric' ? '1001001' : 'nsgolova';
		const u = new LiveSocket({url: 'ws://127.0.0.1:5', playerId: given, WebSocketImpl: FakeWS, now: () => clock, timers: T, random: () => 0});
		let resolved = null;
		u.on('resolved', r => (resolved = r));
		u.start();
		const wu = sockets[sockets.length - 1];
		wu.openIt();
		wu.json({type: 'state', requestId: wu.last('join').requestId, ...(pid === undefined ? {} : {playerId: pid}), seq: 1, epoch: 6, channel: {activity: 'menu', recording: null}, chat: {}, you: {}});
		eq(`alias: state.playerId ${label}: the id as given`, [u.playerId, resolved], [given, null]);
		u.stop();
	}
	// a refused join's error names the main id: the refusal still final
	const f = new LiveSocket({url: 'ws://127.0.0.1:6', playerId: '1001001', WebSocketImpl: FakeWS, now: () => clock, timers: T, random: () => 0});
	let fr = null;
	f.on('refused', e => (fr = e));
	f.start();
	const wf = sockets[sockets.length - 1];
	wf.openIt();
	wf.json({type: 'error', code: 'forbidden', error: 'Streaming is set to private', action: 'join', playerId: '1001', requestId: wf.last('join').requestId});
	await Promise.resolve();
	await Promise.resolve();
	eq('alias: a refusal names the main id', [f.playerId, fr && fr.code], ['1001', 'forbidden']);
	f.stop();
}

// the chat model
{
	const msg = (id, seq, user = 'u1', extra = {}) => ({id: 'm' + id, seq, ts: seq * 1000, songTime: null, recordingId: null, user: {id: user, name: 'User ' + user, role: 'viewer', badges: []}, text: 'hi ' + id, replyTo: null, ...extra});
	const m = new C.ChatModel();
	m.state({chat: {settings: {slowMode: 10}, pinned: msg(1, 1), poll: {id: 'p1', status: 'active', options: [], myVote: null}}, you: {id: 'me', name: 'Viewer Val', role: 'viewer', canChat: true}});
	eq('chat: history request on the first join', m.historyRequest(), {limit: 50});
	m.history({messages: [msg(2, 5), msg(3, 7)], hasMore: true});
	m.add(msg(4, 9));
	m.add(msg(4, 9));
	eq('chat: merge, no duplicates', m.messages.map(x => x.id), ['m2', 'm3', 'm4']);
	eq('chat: catch-up request', m.historyRequest(), {afterSeq: 9, limit: 100});
	m.history({messages: [msg(3, 7), msg(5, 11)], hasMore: false});
	eq('chat: catch-up merged in seq order', m.messages.map(x => x.seq), [5, 7, 9, 11]);
	eq('chat: a deleted message goes', [m.deleted('m3'), m.messages.map(x => x.id)], [1, ['m2', 'm4', 'm5']]);
	m.add(msg(6, 12, 'spam'));
	m.add(msg(7, 13, 'spam'));
	eq('chat: a cleared user goes', [m.userCleared('spam'), m.messages.length], [2, 3]);
	m.setPoll({id: 'p1', status: 'active', options: [{id: 0, votes: 1}], totalVotes: 1});
	m.voted('p1', 0);
	m.setPoll({id: 'p1', status: 'active', options: [{id: 0, votes: 2}], totalVotes: 2});
	eq('chat: my vote kept across poll updates', m.poll.myVote, 0);
	m.setPoll({id: 'p2', status: 'active', options: [], totalVotes: 0});
	eq('chat: a new poll: no vote', m.poll.myVote, null);
	m.cleared();
	eq('chat: cleared', [m.messages.length, m.pinned], [0, null]);
	m.state({chat: {}, you: null}, true);
	eq('chat: a fresh epoch forgets the history', [m.messages.length, m.historyRequest()], [0, {limit: 50}]);
	eq('chat: mentions', C.textParts('hey @Viewer_Val, and @NSGolova!', 'Viewer_Val'), [{text: 'hey '}, {mention: 'Viewer_Val', me: true}, {text: ', and '}, {mention: 'NSGolova', me: false}, {text: '!'}]);
	eq('chat: a spaced name mentioned', C.mentions('gg @ViewerVal', 'Viewer Val'), true);
	eq('chat: slow mode words', C.errorText({code: 'slow_mode', retryAfter: 7}), 'Slow mode: you can send again in 7 s.');
	eq('chat: timeout words', C.errorText({code: 'timeout', retryAfter: 125}), "You're timed out for 2:05.");
	eq('chat: friends-only words', C.errorText({code: 'friends_only'}, 'MockStreamer'), "Only MockStreamer's friends can chat right now.");
	eq('chat: login words', C.cantChatText({canChat: false, cantChatReason: 'login'}), 'Log in on BeatLeader to chat and vote.');
	eq('chat: timeout countdown', C.cantChatText({canChat: false, cantChatReason: 'timeout', timeoutUntil: 70000}, 'x', 10000), "You're timed out for 1:00.");
	eq('chat: ranks', [C.canModerate({role: 'moderator'}), C.canModerate({role: 'vip'}), C.canModerate({role: 'viewer', admin: true}), C.canSetRoles({role: 'moderator'}), C.canSetRoles({role: 'broadcaster'})], [true, false, true, false, true]);
	eq('chat: outranks', [C.outranks({role: 'moderator'}, {role: 'viewer'}), C.outranks({role: 'moderator'}, {role: 'moderator'}), C.outranks({role: 'viewer', admin: true}, {role: 'broadcaster'}), C.outranks({role: 'broadcaster'}, {role: 'viewer', admin: true})], [true, false, true, false]);
	const w = new C.ChatModel();
	w.add(msg(1, 1, 'a', {recordingId: 7, songTime: 10}));
	w.add(msg(2, 2, 'a', {recordingId: 7, songTime: 30}));
	w.add(msg(3, 3, 'a', {recordingId: null, songTime: null}));
	w.add(msg(4, 4, 'a', {recordingId: 8, songTime: 5}));
	const v = w.visible({live: false, recordingId: 7, t: 20});
	eq('chat: watching back: that recording up to t', [v.list.map(x => x.id), v.later], [['m1'], 3]);
	eq('chat: live: every message', w.visible({live: true}).list.length, 4);
	eq('chat: timeline marks', w.marks(7), [10, 30]);
}

// protocol v2.1: chat commands, emotes, mentions, quizzes, requests; Up next; staging
{
	const T = P;
	const S = await load('load/stage.ts');
	const viewer = {id: '2003', name: 'ViewerVal', role: 'viewer'};
	const vip = {id: '2002', name: 'VipVictor', role: 'vip'};
	const mod = {id: '2001', name: 'ModMia', role: 'moderator'};
	const admin = {id: '9999', name: 'AdminAda', role: 'viewer', admin: true};
	eq('v21: ranks', [C.youRank(null), C.youRank({role: 'anonymous'}), C.youRank(viewer), C.youRank(vip), C.youRank(mod), C.youRank({id: 'x', role: 'broadcaster'}), C.youRank(admin)], [0, 0, 1, 2, 3, 4, 5]);
	const commands = [
		{name: '!bsr', aliases: ['!sr', '!request'], kind: 'builtin', minRole: 'viewer', usage: '!bsr <key>'},
		{name: '!clearqueue', aliases: [], kind: 'builtin', minRole: 'moderator'},
		{name: '!discord', aliases: ['!dc'], kind: 'text', minRole: 'viewer'},
		{name: '!beast', aliases: [], kind: 'streamer', minRole: 'vip'},
		{name: '!secret', aliases: [], kind: 'text', minRole: 'broadcaster'},
	];
	eq('v21: ! dropdown for a viewer (role filter)', C.commandMatches(commands, viewer, '!').map(c => c.name), ['!bsr', '!discord']);
	eq('v21: ! dropdown for a VIP', C.commandMatches(commands, vip, '!').map(c => c.name), ['!bsr', '!discord', '!beast']);
	eq('v21: ! dropdown for a moderator', C.commandMatches(commands, mod, '!').map(c => c.name), ['!bsr', '!clearqueue', '!discord', '!beast']);
	eq('v21: ! dropdown for an admin', C.commandMatches(commands, admin, '!').length, 5);
	eq('v21: ! dropdown prefix and aliases', C.commandMatches(commands, viewer, '!s').map(c => [c.name, c.alias]), [['!bsr', '!sr']]);
	eq('v21: ! dropdown anonymous: none', C.commandMatches(commands, null, '!').length, 0);
	eq('v21: compose: a command word', C.composeContext('!bs', 3), {kind: 'command', query: '!bs', start: 0, end: 3});
	eq('v21: compose: past the command word: none', C.composeContext('!bsr 25f', 8), null);
	eq('v21: compose: a mention', C.composeContext('hi @cy', 6), {kind: 'mention', query: 'cy', start: 3, end: 6});
	eq('v21: compose: a mention with a space', C.composeContext('hi @Cyber Ra', 12), {kind: 'mention', query: 'Cyber Ra', start: 3, end: 12});
	eq('v21: compose: an e-mail is no mention', C.composeContext('me@mail', 7), null);
	eq('v21: compose: a bare @', C.composeContext('@', 1), {kind: 'mention', query: '', start: 0, end: 1});
	eq('v21: insert a pick', C.insertAt('hi @cy', 3, 6, '@Cyber Ramen'), {text: 'hi @Cyber Ramen ', caret: 16});
	eq('v21: insert before a space', C.insertAt('!bs rest', 0, 3, '!bsr'), {text: '!bsr rest', caret: 4});
	const info = {version: 4, about: {description: 'x', links: []}, commands, emotes: [{id: 'e1', code: 'mockHype', url: 'u1'}, {id: 'e9', code: 'blHeart', url: 'u9'}], globalEmotes: [{id: 'g1', code: 'blHeart', url: 'g'}, {id: 'g2', code: 'blWave', url: 'w'}], requests: {enabled: true}};
	const ix = C.emoteIndex(info);
	eq('v21: a channel emote wins over the global one', [ix.byCode.get('blHeart').id, ix.byCode.get('blWave').id, ix.byId.get('g1').code], ['e9', 'g2', 'blHeart']);
	const text = 'hi @MockStreamer mockHype and @Mod Mia blHeart 🎉 mockHype';
	const m21 = {text, mentions: [{userId: '1001', name: 'MockStreamer', start: 3, end: 16}], emotes: [{id: 'e1', code: 'mockHype', start: 17, end: 25}, {id: 'e9', code: 'blHeart', start: 39, end: 46}, {id: 'zz', code: 'gone', start: 47, end: 49}]};
	const parts = C.messageParts(m21, {youId: '1001', emotes: ix});
	eq('v21: message parts from the ranges', parts.map(p => (p.mention ? `@${p.mention.name}${p.me ? '*' : ''}` : p.emote ? `[${p.emote.code}]` : p.text)), ['hi ', '@MockStreamer*', ' ', '[mockHype]', ' and @Mod Mia ', '[blHeart]', ' 🎉 mockHype']);
	eq('v21: parts rebuild the text', parts.map(p => (p.mention ? '@' + p.mention.name : p.emote ? p.emote.code : p.text)).join(''), text);
	eq('v21: overlapping / out-of-text ranges stay text', C.messageParts({text: 'abc', mentions: [{userId: 'a', start: 0, end: 2}, {userId: 'b', start: 1, end: 3}], emotes: [{id: 'e1', start: 2, end: 9}]}, {emotes: ix}).map(p => p.text || '@'), ['@', 'c']);
	eq('v21: a v2 message (no ranges): the @name reading', C.messageParts({text: 'hey @ViewerVal!'}, {youName: 'ViewerVal'}).map(p => (p.mention ? [p.mention.name, p.me] : p.text)), ['hey ', ['ViewerVal', true], '!']);
	eq('v21: mention / reply highlights', [C.mentionsYou(m21, {id: '1001'}), C.mentionsYou(m21, {id: '2003'}), C.repliesToYou({replyTo: {userId: '2003'}}, viewer), C.repliesToYou({replyTo: {userId: '2001'}}, viewer), C.repliesToYou({replyTo: {userId: '2003'}}, null)], [true, false, true, false, false]);
	eq('v21: links in the about box', C.linkParts('Join https://discord.gg/abc. Or see https://beatleader.com/u/1, ok').map(p => p.link || p.text), ['Join ', 'https://discord.gg/abc', '. Or see ', 'https://beatleader.com/u/1', ', ok']);
	// a `!link` reply's URL keeps its query, loses the sentence's full stop
	eq('links in a !link reply', C.linkParts('@viewer the replay: https://replay.beatleader.com/?scoreId=35119148&time=60000.').map(p => p.link || p.text), ['@viewer the replay: ', 'https://replay.beatleader.com/?scoreId=35119148&time=60000', '.']);
	eq('no link in plain text', C.linkParts('gg wp, see you at beatleader.com').map(p => p.link || p.text), ['gg wp, see you at beatleader.com']);
	eq('v21: request keys', ['25f', ' 3BEF7 ', 'https://beatsaver.com/maps/1fd8a', 'beatsaver://abc', 'ghost', '1234567'].map(C.requestKey), ['25f', '3bef7', '1fd8a', 'abc', null, null]);
	eq('v21: difficulty and length words', [C.difficultyLabel('ExpertPlus'), C.difficultyLabel(null), C.lengthText(214), C.lengthText(3725)], ['Expert+', 'Any', '3:34', '1:02:05']);
	eq('v21: quiz phases', [C.quizPhase({kind: 'poll'}), C.quizPhase({kind: 'quiz', status: 'active'}), C.quizPhase({kind: 'quiz', status: 'closed'}), C.quizPhase({kind: 'quiz', status: 'revealed'}), C.quizPhase({kind: 'quiz', status: 'cancelled'})], ['poll', 'voting', 'closed', 'revealed', 'cancelled']);
	eq('v21: request refusals in the page words', [C.errorText({code: 'queue_full', error: 'The queue is full (15)'}), C.errorText({code: 'emote_only'}), C.errorText({code: 'map_not_found', error: 'no such map on BeatSaver'})], ['The queue is full (15).', 'Emote-only mode: send emotes only.', 'No such map: no such map on BeatSaver.']);
	// the info is fetched only when its version changed (PROTOCOL 2.9)
	const cm = new C.ChatModel();
	eq('v21: info fetched on the first join', cm.state({chat: {}, you: viewer, features: ['quiz', 'emotes'], channel: {infoVersion: 4}}), true);
	cm.setInfo(info);
	eq('v21: the same version on a reconnect: no fetch', cm.state({chat: {}, you: viewer, features: ['quiz'], channel: {infoVersion: 4}}), false);
	eq('v21: a new version: fetch', cm.state({chat: {}, you: viewer, features: ['quiz'], channel: {infoVersion: 5}}), true);
	eq('v21: a v2 server: no version, no fetch, no features', [cm.state({chat: {}, you: viewer, channel: {}}), cm.has('quiz')], [false, false]);
	eq('v21: emotes from the info', cm.emotes.byCode.get('mockHype').url, 'u1');
	cm.state({chat: {}, you: viewer, features: ['requests'], channel: {infoVersion: 4}});
	cm.setQueue({enabled: true, open: true, current: null, items: [{id: 'r1', requestedBy: {id: '2003'}}, {id: 'r2', requestedBy: {id: '2001'}}, {id: 'r3', requestedBy: {id: '2003'}}], history: [], totalDuration: 400});
	eq('v21: my requests', cm.myRequests().map(i => i.id), ['r1', 'r3']);
	cm.quizResult({pollId: 'p7', option: 1, correct: true, points: 3, rank: 2});
	eq('v21: a quiz result kept by poll', cm.quizResults.get('p7').rank, 2);
	eq('v21: emote upload URL (production)', T.emoteUploadUrl('wss://sockets.api.beatleader.com/stream/player/listen', '76561198', 'blHype'), 'https://sockets.api.beatleader.com/stream/emotes/76561198?code=blHype');
	eq('v21: emote upload URL (the mock: ?as= kept)', T.emoteUploadUrl('ws://127.0.0.1:3243/stream/player/listen?as=2001', '1001', 'x1'), 'http://127.0.0.1:3243/stream/emotes/1001?code=x1&as=2001');
	eq('v21: command fields', T.commandFields({name: 'Rules', kind: 'text', response: ' Be nice, {user} ', aliases: 'r, !rl', minRole: 'viewer', cooldown: '5'}).fields, {name: '!rules', kind: 'text', description: null, usage: null, minRole: 'viewer', cooldown: 5, aliases: ['!r', '!rl'], response: 'Be nice, {user}'});
	eq('v21: emote upload refusals (503 unavailable: try again)', [T.uploadErrorText(503, {code: 'unavailable', error: 'Image store unreachable'}), T.uploadErrorText(503, {}), T.uploadErrorText(403, {code: 'not_allowed'}), T.uploadErrorText(401, {code: 'login_required'}), T.uploadErrorText(400, {code: 'bad_request', error: 'That code is taken'}), T.uploadErrorText(0, null)], ["The emote store can't be reached: try again in a minute.", "The emote store can't be reached: try again in a minute.", "You can't upload emotes here.", 'Log in on BeatLeader to upload.', 'That code is taken.', 'The upload failed: no answer.']);
	{
		// PROTOCOL 2.7: emote URLs are absolute (the assets CDN)
		const cdn = C.emoteIndex({emotes: [{id: 'e7', code: 'blHype', url: 'https://cdn.assets.beatleader.com/stream-emotes/76561198/e7.webp'}], globalEmotes: []});
		const p = C.messageParts({text: 'gg blHype', mentions: [], emotes: [{id: 'e7', code: 'blHype', start: 3, end: 9}]}, {emotes: cdn});
		eq('v21: an emote URL used as given', p[1].emote.url, 'https://cdn.assets.beatleader.com/stream-emotes/76561198/e7.webp');
	}
	eq('v21: a streamer command needs no reply',T.commandFields({name: '!beast', kind: 'streamer'}).fields.response, undefined);
	ok('v21: bad command names', T.commandFields({name: '!no way', kind: 'text', response: 'x'}).error && T.commandFields({name: '!ok', kind: 'text', response: ''}).error && T.commandFields({name: '!ok', kind: 'text', response: 'x', aliases: '!a !b !c !d !e !f'}).error);
	// Up next (PROTOCOL 1.7)
	const u = {hash: 'E0DED3EDC57A9281E224295BA8BAC61FFA71F966', mode: 'Standard', difficulty: 'Expert'};
	const rec = (hash, difficulty, mode = 'Standard') => ({id: 9, info: {hash, difficulty, mode}});
	eq('v21: up next key', P.upNextKey(u), 'e0ded3edc57a9281e224295ba8bac61ffa71f966|Standard|Expert');
	eq('v21: up next matches its recording', [P.upNextMatches(u, rec('e0ded3edc57a9281e224295ba8bac61ffa71f966', 'Expert')), P.upNextMatches(u, rec('E0DED3EDC57A9281E224295BA8BAC61FFA71F966_extra', 'Expert')), P.upNextMatches(u, rec('e0ded3edc57a9281e224295ba8bac61ffa71f966', 'Hard')), P.upNextMatches({...u, difficulty: null}, rec('e0ded3edc57a9281e224295ba8bac61ffa71f966', 'Hard')), P.upNextMatches(u, rec('e0ded3edc57a9281e224295ba8bac61ffa71f966', 'Expert', 'Lawless')), P.upNextMatches(null, rec('x', 'y'))], [true, true, false, true, false, false]);
	eq('v21: countdowns', [P.countdownText(70500, 10000), P.countdownText(10000, 10000), P.countdownText(null, 0), P.countdownText(12000, 10000)], ['in 1:01', 'Starting…', '', 'in 0:02']);
	// a live stream's fresh load stages with its own map (Player.stage_load), committed when the live view says
	const calls = [];
	const fake = {swap_replay: () => calls.push(['swap_replay']), stage_load: (...a) => (calls.push(['stage_load', ...a]), true), stage_replay:(...a) => (calls.push(['stage_replay', ...a]), true), stage_focus: on => (calls.push(['focus', on]), true), reset: (...a) => calls.push(['reset', ...a]), map_info: () => (calls.push(['map_info']), '{}')};
	const lf = {stage: 'pending', stageFresh: true};
	const sp = S.stagedPlayer(fake, lf);
	sp.reset('Standard', 'Expert');
	sp.map_info();
	eq('v21: a staged fresh load: reset -> stage_load, its calls focused', calls, [['stage_load', 'Standard', 'Expert'], ['focus', true], ['map_info'], ['focus', false]]);
	calls.length = 0;
	S.stagedPlayer(fake, {stage: 'pending'}).swap_replay('Standard', 'Expert');
	eq('v21: a staged swap still stages the replay', calls, [['stage_replay', 'Standard', 'Expert']]);
	let due = false;
	const ll = {stage: 'pending', stagedSession: {}, envDone: true, live: {due: () => due}};
	eq('v21: a live switch waits for its turn (no frames rule)', S.commitWait(ll, {lastFrameTime: 0}, 100, true), 'due');
	due = true;
	eq('v21: a live switch due', S.commitWait(ll, {lastFrameTime: 0}, 100, true), null);
	eq('v21: a live switch waits for its setup first', S.commitWait({...ll, stagedSession: null}, null, 0, true), 'setup');
}

// the startup graph (boot.ts, early.ts, main.ts and their static imports; type-only imports are erased) leaves the
// live view out: the package, the view and its UI load with the first live view
{
	const graph = new Set();
	const visit = file => {
		if (graph.has(file) || !/\.(js|ts)$/.test(file) || !fs.existsSync(path.join(WEB, file))) return;
		graph.add(file);
		const text = fs.readFileSync(path.join(WEB, file), 'utf8');
		for (const m of text.matchAll(/^\s*(?:import|export)\b(?!\s+type\b)[^'"();]*?\bfrom\s*['"](\.[^'"]+)['"]|^\s*import\s*['"](\.[^'"]+)['"]/gm)) visit(path.posix.join(path.posix.dirname(file), m[1] || m[2]));
	};
	['boot.ts', 'early.ts', 'main.ts'].forEach(visit);
	eq('the startup graph holds main.ts', graph.has('main.ts'), true);
	eq('the startup graph leaves the live view out', [...graph].filter(f => /^(live|ta-live)|^pkg-live\/|islands\/live\//.test(f)), []);
}

console.log(`${passed} passed, ${failed} failed`);
if (failed) process.exit(1);
