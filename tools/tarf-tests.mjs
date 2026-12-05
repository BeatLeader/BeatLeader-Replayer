// Exercise captured TA motion and events, then walk every adapted record independently with the BSOR stream reader.
// Extra paths / URLs exercise real recordings without modifying this test. No network is needed for the default run.
import assert from 'node:assert/strict';
import {readFile, writeFile, mkdir} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
import {deflateRawSync} from 'node:zlib';
import {downloadTarf, parseTarf, tarfInfo, crc32} from '../web/tarf.js';
import {unpackJson} from '../web/packed-json.js';
import {concat} from '../web/replay-bytes.js';
import {walkSections, playerCalls} from '../web/live-protocol.js';

const args = process.argv.slice(2);
const dirAt = args.indexOf('--bsor-dir');
const outDir = dirAt >= 0 ? args.splice(dirAt, 2)[1] : null;
if (outDir) await mkdir(outDir, {recursive: true});
const fixture = fileURLToPath(new URL('./fixtures/ta-captured.tarf', import.meta.url));
const sources = [fixture, ...args];
let checks = 0;
for (const [index, source] of sources.entries()) {
	const bytes = new Uint8Array(/^https?:/.test(source) ? await (await fetch(source)).arrayBuffer() : await readFile(source));
	const replay = await parseTarf(bytes);
	assert(replay.frames.length > 0);
	assert(replay.frames.every(f => Number.isFinite(f.time) && Number.isFinite(f.head.position.y)));
	assert(replay.frames.slice(1).every((f, i) => f.time >= replay.frames[i].time));
	const {sections, used} = walkSections(replay.bsor, 5);
	assert.equal(used, replay.bsor.length);
	const calls = playerCalls(replay.bsor, sections);
	assert.equal(calls.find(c => c.kind === 'info').info.hash, replay.info.hash);
	assert.equal(calls.filter(c => c.kind === 'frames').reduce((n, c) => n + c.count, 0), replay.frames.length);
	const noteCount = replay.events.filter(e => e.note && e.note.kind >= 1 && e.note.kind <= 4).length;
	assert.equal(calls.find(c => c.kind === 'events' && c.type === 2).count, noteCount);
	if (index === 0) {
		assert.equal(replay.frames.length, 3098);
		assert.equal(replay.events.length, 1073);
		assert.equal(noteCount, 1073);
		assert.equal(replay.events.filter(e => e.note?.kind === 1).length, 1061);
		assert.equal(replay.info.hash, '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC');
		const headerLength = new DataView(bytes.buffer).getUint32(12, true);
		const records = bytes.subarray(24 + headerLength);
		assert.equal(createHash('sha256').update(records).digest('hex'), 'db578f2dfc45767aae4a2ae35c662e0149d1bce259223a8387d34622059bd0dc');
		const corrupt = bytes.slice();
		corrupt[20] ^= 1; // decoded header CRC
		await assert.rejects(parseTarf(corrupt), /checksum/);
		const partial = await parseTarf(bytes.subarray(0, bytes.length - 1));
		assert(partial.interrupted);
		assert.equal(partial.frames.length, replay.frames.length);
		assert.equal(partial.footer, null);
		const version = bytes.slice(); version[4] = 2;
		await assert.rejects(parseTarf(version), /major version/);
		// Its practice block is the neutral {startTime: 0, songSpeed: 1}: not practice, so the modifiers set the speed.
		assert.equal(replay.info.speed, 0);
		assert.equal(replay.info.modifiers, 'NA');
		checks += 12;
	}
	if (outDir) await writeFile(path.join(outDir, `replay-${index}.bsor`), replay.bsor);
	console.log(`${source}: ${replay.frames.length} frames, ${noteCount} notes, ${replay.mapFiles?.size || 0} embedded files`);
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
const file = (...records) => concat([u8([84, 65, 82, 70, 1, 0, 0, 0]), ...records]);
const mapFile = (name, encoding, data) => len(10, [...str(1, name), ...int(2, encoding), ...len(3, [...data])]);
const header = (files = [], extra = []) => record(1, u8([
	...len(4, [...str(1, '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC'), ...files.flat()]),
	...len(10, [...int(1, 20000), ...int(2, 10000), ...int(3, 240)]),
	...extra,
]));
const timed = async (bytes, pattern) => {
	const start = performance.now();
	await assert.rejects(parseTarf(bytes), pattern);
	return performance.now() - start;
};

const fast = [
	await timed(file(declared(1, 66 << 20)), /record at 8 is too large/),
	await timed(file(header(), declared(2, (1 << 20) + 1)), /is too large/),
	await timed(file(header(), record(2, u8([...int(1, 0), ...int(2, (1 << 19) + 1)]))), /more than 524288 motion frames/),
];
const empty = new Uint8Array(16 << 17);
for (let at = 0; at < empty.length; at += 16) empty[at] = 9;
fast.push(await timed(file(header(), empty), /more than 131072 records/));
const events = new Uint8Array(2 * ((1 << 17) + 1));
for (let at = 0; at < events.length; at += 2) events[at] = 0x0a;
fast.push(await timed(file(header(), record(3, events)), /more than 131072 events/));
const mebibyte = record(9, new Uint8Array(1 << 20), 1);
const budget = await timed(file(header(), ...Array(130).fill(mebibyte)), /decodes to more than 128 MiB/);
const bomb = await timed(file(header([mapFile('Info.dat', 2, deflateRawSync(new Uint8Array(130 << 20)))])), /decoded TARF data is too large/);
console.log(`limits: oversize, frames, records, events in ${fast.map(t => t.toFixed(0)).join(' / ')} ms; 128 MiB budget ${budget.toFixed(0)} ms; map bomb ${bomb.toFixed(0)} ms`);
checks += 7;

// {"b": "x", "a": [1, 2]} with a flat list
const packed = u8([3, 1, 98, 1, 120, 1, 97, 3, 0, 2, 0, 0, 1, 1, 2, 0, 2, 0, 4, 1, 0, 1, 0, 0, 2, 4]);
assert.deepEqual(unpackJson(packed), {b: 'x', a: [1, 2]});
assert.deepEqual(unpackJson(u8([0, 2, 0, 4, 1, 2, 0, 4, 2, 0, 0, 1, 0, 0, 2, 6, 0, 1, 0, 0, 4])), [[1, 2], [3]]);
// ten million empty objects from a few bytes
assert.throws(() => unpackJson(u8([0, 2, 0, ...varint(zigzag(1e7)), 1, 3, 0, 0])), /too many values/);
// thirty string indices declared, five present
assert.throws(() => unpackJson(u8([1, 25, ...Array(25).fill(97), 2, 0, 60, 1, 1, 0, 0, 0, 0, 0])), /truncated/);
// one 100-character string referenced thirty times
const references = u8([1, 100, ...Array(100).fill(97), 2, 0, 60, 1, 1, ...Array(30).fill(0)]);
assert.equal(unpackJson(references).length, 30);
assert.throws(() => unpackJson(references, 1000), /text is too long/);
checks += 6;

const synthetic = await parseTarf(file(
	header([mapFile('Info.dat', 2, deflateRawSync('{"_songFilename":"song.ogg"}')), mapFile('EasyStandard.dat', 3, deflateRawSync(packed))], int(2, 2n ** 60n)),
	record(2, u8([...int(1, 0), ...int(2, 1), ...len(3, Array(23).fill(0))]), 1),
	record(3, u8(len(1, [...int(1, zigzag(2_000_000)), ...len(5, int(1, 2n ** 60n))]))),
	record(4, u8(int(1, 1))),
));
assert.equal(synthetic.header.recordedAtUnixMs, 2n ** 60n);
assert.match(synthetic.info.timestamp, /^\d{16}$/);
assert.equal(synthetic.events[0].pause.durationMs, 2n ** 60n);
assert.equal(synthetic.frames.length, 1);
assert.equal(new TextDecoder().decode(synthetic.mapFiles.get('Info.dat')), '{"_songFilename":"song.ogg"}');
assert.equal(new TextDecoder().decode(synthetic.mapFiles.get('EasyStandard.dat')), '{"b":"x","a":[1,2]}');
assert.equal(playerCalls(synthetic.bsor, walkSections(synthetic.bsor, 5).sections).find(c => c.kind === 'events' && c.type === 5).count, 1);
checks += 7;

// BSOR's speed is the practice speed; outside practice the modifiers decide.
const neutral = tarfInfo({settings: {modifiers: ['SF'], practice: {startTime: 0, songSpeed: 1}}}, null);
assert.equal(neutral.speed, 0);
assert.equal(neutral.modifiers, 'SF');
const practice = tarfInfo({settings: {modifiers: ['FasterSong', 'NoFail'], practice: {startTime: 12.5, songSpeed: 0.75}}}, null);
assert.equal(practice.speed, 0.75);
assert.equal(practice.startTime, 12.5);
assert.equal(practice.modifiers, 'FS,NF');
assert.equal(tarfInfo({settings: {modifiers: [], songSpeed: 1.2}}, null).speed, 0);
checks += 6;
const streamed = new Response(new ReadableStream({start(c) { c.enqueue(new Uint8Array([1, 2])); c.enqueue(new Uint8Array([3])); c.close(); }}));
assert.deepEqual([...(await downloadTarf(streamed))], [1, 2, 3]);
await assert.rejects(downloadTarf(new Response('x', {headers: {'content-length': String(129 << 20)}})), /too large/);
checks += 2;
console.log(`tarf-tests: ${checks} checks passed`);
