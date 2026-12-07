// The page's TARF path in node: site/src/app/live/tarf-shell.ts over the wasm package site/src/app/pkg-tarf (crates/bsr-format's
// ta module, whose own tests hold the TypeScript's frozen outputs), its BSOR records walked independently with the BSOR
// stream reader of site/src/app/pkg-live. Extra paths / URLs exercise real recordings without modifying this test; no
// network is needed for the default run.
//   node tools/tarf-tests.mjs [file or URL ...] [--bsor-dir <dir>]
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {readFile, writeFile, mkdir} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
import {crc32, deflateRawSync} from 'node:zlib';
import {initSync as initLive} from '../site/src/app/pkg-live/bsr_live_web.js';
import {initSync as initTarf} from '../site/src/app/pkg-tarf/bsr_tarf_web.js';

// the packages the page fetches
initLive({module: await readFile(new URL('../site/src/app/pkg-live/bsr_live_web_bg.wasm', import.meta.url))});
initTarf({module: await readFile(new URL('../site/src/app/pkg-tarf/bsr_tarf_web_bg.wasm', import.meta.url))});
const {walkSections, playerCalls} = await import('../site/src/app/live/shell/index.ts');
const {downloadTarf, parseTarf} = await import('../site/src/app/live/tarf-shell.ts');

const concat = parts => Uint8Array.from(parts.flatMap(p => [...p]));
const infoOf = bsor => playerCalls(bsor, walkSections(bsor, 5).sections).find(c => c.kind === 'info').info;
// BSOR's note records: [event type (0 good, 1 bad, 2 miss, 3 bomb)]
function noteTypes(bsor) {
	const section = walkSections(bsor, 5).sections.find(s => s.type === 2);
	const view = new DataView(bsor.buffer, bsor.byteOffset);
	const types = [];
	for (let at = section.start + 5; at < section.end; ) {
		const type = view.getInt32(at + 12, true);
		types.push(type);
		at += 16 + (type === 0 || type === 1 ? 72 : 0);
	}
	return types;
}

const args = process.argv.slice(2);
const dirAt = args.indexOf('--bsor-dir');
const outDir = dirAt >= 0 ? args.splice(dirAt, 2)[1] : null;
if (outDir) await mkdir(outDir, {recursive: true});
const fixture = fileURLToPath(new URL('./fixtures/ta-captured.tarf', import.meta.url));
const sources = [fixture, ...args];
let checks = 0;
for (const [index, source] of sources.entries()) {
	const bytes = new Uint8Array(/^https?:/.test(source) ? await (await fetch(source)).arrayBuffer() : await readFile(source));
	const replay = parseTarf(bytes);
	assert(replay.frames > 0);
	const {sections, used} = walkSections(replay.bsor, 5);
	assert.equal(used, replay.bsor.length);
	const calls = playerCalls(replay.bsor, sections);
	const info = calls.find(c => c.kind === 'info').info;
	assert.equal(info.mode, replay.mode);
	assert.equal(info.difficulty, replay.difficulty);
	assert.equal(calls.filter(c => c.kind === 'frames').reduce((n, c) => n + c.count, 0), replay.frames);
	const notes = noteTypes(replay.bsor);
	assert.equal(calls.find(c => c.kind === 'events' && c.type === 2).count, notes.length);
	if (index === 0) {
		assert.equal(replay.frames, 3098);
		assert.equal(replay.events, 1073);
		assert.equal(notes.length, 1073);
		assert.equal(notes.filter(t => t === 0).length, 1061);
		assert.equal(info.hash, '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC');
		const headerLength = new DataView(bytes.buffer).getUint32(12, true);
		const records = bytes.subarray(24 + headerLength);
		assert.equal(createHash('sha256').update(records).digest('hex'), 'db578f2dfc45767aae4a2ae35c662e0149d1bce259223a8387d34622059bd0dc');
		const corrupt = bytes.slice();
		corrupt[20] ^= 1; // decoded header CRC
		assert.throws(() => parseTarf(corrupt), /checksum/);
		const partial = parseTarf(bytes.subarray(0, bytes.length - 1));
		assert(partial.interrupted);
		assert.equal(partial.frames, replay.frames);
		assert(!replay.interrupted);
		const version = bytes.slice();
		version[4] = 2;
		assert.throws(() => parseTarf(version), /major version/);
		// Its practice block is the neutral {startTime: 0, songSpeed: 1}: not practice, so the modifiers set the speed.
		assert.equal(info.speed, 0);
		assert.equal(info.modifiers, 'NA');
		assert.equal(replay.mapFiles, null);
		checks += 14;
	}
	if (outDir) await writeFile(path.join(outDir, `replay-${index}.bsor`), replay.bsor);
	console.log(`${source}: ${replay.frames} frames, ${notes.length} notes, ${replay.mapFiles?.size || 0} embedded files`);
	checks += 6;
}

// Hand-built files: the size limits, an embedded map, 64-bit values, packed JSON and the speed rule.
const u8 = list => Uint8Array.from(list);
const varint = value => {
	let v = BigInt.asUintN(64, BigInt(value));
	const out = [];
	do {
		out.push(Number(v & 127n) | (v > 127n ? 128 : 0));
		v >>= 7n;
	} while (v);
	return out;
};
const int = (n, value) => [...varint(n * 8), ...varint(value)];
const len = (n, body) => [...varint(n * 8 + 2), ...varint(body.length), ...body];
const str = (n, text) => len(n, [...new TextEncoder().encode(text)]);
const f32 = (n, value) => [...varint(n * 8 + 5), ...new Uint8Array(Float32Array.of(value).buffer)];
const zigzag = value => (BigInt(value) << 1n) ^ (BigInt(value) < 0n ? -1n : 0n);
function record(type, payload, codec = 0) {
	const body = codec === 1 ? new Uint8Array(deflateRawSync(payload)) : payload;
	const head = new DataView(new ArrayBuffer(16));
	head.setUint8(0, type);
	head.setUint8(1, codec);
	head.setUint32(4, body.length, true);
	head.setUint32(8, payload.length, true);
	head.setUint32(12, crc32(payload), true);
	return concat([new Uint8Array(head.buffer), body]);
}
function declared(type, decoded) {
	const head = new DataView(new ArrayBuffer(16));
	head.setUint8(0, type);
	head.setUint32(8, decoded, true);
	return new Uint8Array(head.buffer);
}
const file = (...records) => {
	const out = new Uint8Array(8 + records.reduce((n, r) => n + r.length, 0));
	out.set([84, 65, 82, 70, 1, 0, 0, 0]);
	let at = 8;
	for (const r of records) {
		out.set(r, at);
		at += r.length;
	}
	return out;
};
const mapFile = (name, encoding, data) => len(10, [...str(1, name), ...int(2, encoding), ...len(3, [...data])]);
const header = (files = [], extra = []) => record(1, u8([
	...len(4, [...str(1, '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC'), ...files.flat()]),
	...len(10, [...int(1, 20000), ...int(2, 10000), ...int(3, 240)]),
	...extra,
]));
const oneFrame = () => record(2, u8([...int(1, 0), ...int(2, 1), ...len(3, Array(23).fill(0))]));
const timed = (bytes, pattern) => {
	const start = performance.now();
	assert.throws(() => parseTarf(bytes), pattern);
	return performance.now() - start;
};

const fast = [
	timed(file(declared(1, 66 << 20)), /record at 8 is too large/),
	timed(file(header(), declared(2, (1 << 20) + 1)), /is too large/),
	timed(file(header(), record(2, u8([...int(1, 0), ...int(2, (1 << 19) + 1)]))), /more than 524288 motion frames/),
];
const empty = new Uint8Array(16 << 17);
for (let at = 0; at < empty.length; at += 16) empty[at] = 9;
fast.push(timed(file(header(), empty), /more than 131072 records/));
const events = new Uint8Array(2 * ((1 << 17) + 1));
for (let at = 0; at < events.length; at += 2) events[at] = 0x0a;
fast.push(timed(file(header(), record(3, events)), /more than 131072 events/));
const mebibyte = record(9, new Uint8Array(1 << 20), 1);
const budget = timed(file(header(), ...Array(130).fill(mebibyte)), /decodes to more than 128 MiB/);
const bomb = timed(file(header([mapFile('Info.dat', 2, deflateRawSync(new Uint8Array(130 << 20)))])), /decoded TARF data is too large/);
console.log(`limits: oversize, frames, records, events in ${fast.map(t => t.toFixed(0)).join(' / ')} ms; 128 MiB budget ${budget.toFixed(0)} ms; map bomb ${bomb.toFixed(0)} ms`);
checks += 7;

// {"b": "x", "a": [1, 2]} packed with a flat list
const packed = u8([3, 1, 98, 1, 120, 1, 97, 3, 0, 2, 0, 0, 1, 1, 2, 0, 2, 0, 4, 1, 0, 1, 0, 0, 2, 4]);
const synthetic = parseTarf(file(
	header([mapFile('Info.dat', 2, deflateRawSync('{"_songFilename":"song.ogg"}')), mapFile('EasyStandard.dat', 3, deflateRawSync(packed))], int(2, 2n ** 60n)),
	record(2, u8([...int(1, 0), ...int(2, 1), ...len(3, Array(23).fill(0))]), 1),
	record(3, u8(len(1, [...int(1, zigzag(2_000_000)), ...len(5, int(1, 2n ** 60n))]))),
	record(4, u8(int(1, 1))),
));
assert.match(infoOf(synthetic.bsor).timestamp, /^\d{16}$/);
assert.equal(synthetic.frames, 1);
assert.equal(synthetic.events, 1);
assert.deepEqual([...synthetic.mapFiles.keys()], ['Info.dat', 'EasyStandard.dat']);
assert.equal(new TextDecoder().decode(synthetic.mapFiles.get('Info.dat')), '{"_songFilename":"song.ogg"}');
assert.equal(new TextDecoder().decode(synthetic.mapFiles.get('EasyStandard.dat')), '{"b":"x","a":[1,2]}');
assert.equal(playerCalls(synthetic.bsor, walkSections(synthetic.bsor, 5).sections).find(c => c.kind === 'events' && c.type === 5).count, 1);
checks += 7;

// BSOR's speed is the practice speed; outside practice the modifiers decide.
const settings = (modifiers, fields = []) => header([], len(5, [...modifiers.flatMap(m => str(1, m)), ...fields]));
const practice = (startTime, songSpeed) => len(7, [...f32(1, startTime), ...f32(2, songSpeed)]);
const neutral = infoOf(parseTarf(file(settings(['SF'], practice(0, 1)), oneFrame())).bsor);
assert.equal(neutral.speed, 0);
assert.equal(neutral.modifiers, 'SF');
const played = infoOf(parseTarf(file(settings(['FasterSong', 'NoFail'], practice(12.5, 0.75)), oneFrame())).bsor);
assert.equal(played.speed, 0.75);
assert.equal(played.startTime, 12.5);
assert.equal(played.modifiers, 'FS,NF');
assert.equal(infoOf(parseTarf(file(settings([], f32(6, 1.2)), oneFrame())).bsor).speed, 0);
// the recorded colors and HitScoreVisualizer config for the loader's `recorded` hook
const color = (n, r, g, b) => len(n, [...f32(1, r), ...f32(2, g), ...f32(3, b), ...f32(4, 1)]);
const recorded = parseTarf(file(header([], [...len(6, [...color(1, 1, 0, 0), ...color(4, 0, 0.5, 1)]), ...len(7, [...str(1, '{"majorVersion":3}'), ...int(2, 1)])]), oneFrame())).recorded;
assert.deepEqual(recorded, {colors: {saberA: {r: 1, g: 0, b: 0, a: 1}, environment0: {r: 0, g: 0.5, b: 1, a: 1}}, hsv: {json: '{"majorVersion":3}'}});
assert.deepEqual(parseTarf(file(header(), oneFrame())).recorded, {colors: undefined, hsv: undefined});
checks += 8;
const streamed = new Response(new ReadableStream({start(c) { c.enqueue(new Uint8Array([1, 2])); c.enqueue(new Uint8Array([3])); c.close(); }}));
assert.deepEqual([...(await downloadTarf(streamed))], [1, 2, 3]);
await assert.rejects(downloadTarf(new Response('x', {headers: {'content-length': String(129 << 20)}})), /too large/);
checks += 2;

// The startup graph (boot.ts, early.ts, main.ts and their static imports; type-only imports are erased) leaves the
// package out: it loads with the first recording or TA stream.
const WEB = fileURLToPath(new URL('../site/src/app/', import.meta.url));
const graph = new Set();
const visit = name => {
	if (graph.has(name) || !/\.(js|ts)$/.test(name) || !fs.existsSync(path.join(WEB, name))) return;
	graph.add(name);
	const text = fs.readFileSync(path.join(WEB, name), 'utf8');
	for (const m of text.matchAll(/^\s*(?:import|export)\b(?!\s+type\b)[^'"();]*?\bfrom\s*['"](\.[^'"]+)['"]|^\s*import\s*['"](\.[^'"]+)['"]/gm)) visit(path.posix.join(path.posix.dirname(name), m[1] || m[2]));
};
['boot.ts', 'early.ts', 'main.ts'].forEach(visit);
assert(graph.has('main.ts'));
assert.deepEqual([...graph].filter(f => /^live\/(tarf-shell|ta-live)\.ts$|^pkg-tarf\//.test(f)), []);
checks += 2;
console.log(`tarf-tests: ${checks} checks passed`);
