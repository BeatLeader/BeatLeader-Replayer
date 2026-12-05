// Exercise the live adapter with the real poses and cuts in the captured TA recording. This verifies ingest, not
// socket availability: use ta-live-check.mjs with an actively streaming player for that separate check.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {parseTarf} from '../web/tarf.js';
import {taChunkRecords, taStartInfo, taSocketUrl, TaLiveView} from '../web/ta-live.js';
import {decode} from '../web/protobuf.js';
import {TA_LIVE} from '../web/ta-schema.js';
import {walkSections, playerCalls, readInfo, encodeInfo} from '../web/live-protocol.js';

const replay = await parseTarf(new Uint8Array(await readFile(new URL('./fixtures/ta-captured.tarf', import.meta.url))));
const {header} = replay;
const info = taStartInfo({
	protocolVersion: 1,
	player: {playerId: header.player.id, gameVersion: header.player.gameVersion},
	beatmap: {mapHash: header.map.hash, difficulty: 9, characteristic: header.map.characteristic, modifiers: header.settings.modifiers},
	replayMetadata: {initialHeight: header.settings.playerHeight, jumpDistance: header.settings.jumpDistance, songSpeed: header.settings.songSpeed},
}, header.player.id);
assert.equal(info.hash, replay.info.hash);
assert.equal(info.gameVersion, replay.info.gameVersion);
assert.equal(info.difficulty, replay.info.difficulty);
assert.equal(info.jumpDistance, replay.info.jumpDistance);
const records = taChunkRecords({events: {
	poseFrames: replay.frames.map(f => ({...f, timeSeconds: f.time})),
	noteEvents: replay.events.filter(e => e.note).map(e => ({
		...e.note.cut, eventType: e.note.kind, timeSeconds: e.timeUs / 1e6,
		noteId: {...e.note.note, timeSeconds: e.note.note.time},
	})),
}});
assert.equal(records.bytes.length, replay.frames.length * 92);
for (let i = 0; i < replay.frames.length; i++) {
	const view = new DataView(records.bytes.buffer, i * 92, 92);
	assert.equal(view.getFloat32(0, true), Math.fround(replay.frames[i].time));
	assert.equal(view.getFloat32(12, true), Math.fround(replay.frames[i].head.position.y));
}
const actual = playerCalls(records.sections[0], walkSections(records.sections[0]).sections)[0];
assert.equal(actual.count, 1073);
const bsorNotes = walkSections(replay.bsor, 5).sections.find(s => s.type === 2);
const expected = replay.bsor.slice(bsorNotes.start, bsorNotes.end);
// TA's live schema omits BSOR's speed/type/early-cut flags. The adapter derives those flags; every recorded
// timestamp, identity and cut float still needs to match the TARF path byte for byte.
let offset = 5;
for (const event of replay.events) {
	if (!event.note) continue;
	if (event.note.kind === 1 || event.note.kind === 2) {
		for (const byte of [16, 18, 19]) expected[offset + byte] = records.sections[0][offset + byte];
		offset += 72;
	}
	offset += 16;
}
assert.deepEqual(records.sections[0], expected);
assert.equal(taSocketUrl(header.player.id), `wss://server.tournamentassistant.net:8676/live/u/${header.player.id}`);
assert.equal(taSocketUrl('player one', 'ws://localhost:8676'), 'ws://localhost:8676/live/u/player%20one');
assert.throws(() => taSocketUrl('player', 'https://example.com'), /ws:/);
console.log(`ta-live-tests: verified ${replay.frames.length} captured frames and ${actual.count} note records`);

// Captured from the active production stream which exposed the non-BSOR "PC" platform label.
const livePacket = decode(TA_LIVE, 'ReplayStreamPacket', new Uint8Array(await readFile(new URL('./fixtures/ta-live-start.bin', import.meta.url))));
assert.equal(livePacket.start.replayMetadata.platform, 'PC');
const liveInfo = taStartInfo(livePacket.start, livePacket.playerId);
assert.equal(liveInfo.platform, 'steam');
const encoded = encodeInfo(liveInfo);
const [decoded, used] = readInfo(new DataView(encoded.buffer, encoded.byteOffset, encoded.byteLength), 0);
assert.equal(used, encoded.length);
assert.equal(decoded.playerID, livePacket.playerId);
assert.equal(decoded.playerName, liveInfo.playerName);
assert.equal(decoded.hash, liveInfo.hash);
console.log('ta-live-tests: captured PC start packet consumes exactly one BSOR ReplayInfo');

// TA names its modifiers; BSOR uses BeatLeader's codes. BSOR's speed is the practice speed, which TA streams lack.
assert.equal(liveInfo.modifiers, 'NF');
assert.equal(liveInfo.speed, 0);
const named = taStartInfo({protocolVersion: 1, beatmap: {mapHash: header.map.hash, modifiers: ['FastSong', 'GhostNotes', 'DisappearingArrows', 'Unknown']}, replayMetadata: {songSpeed: 1}}, 'p');
assert.equal(named.modifiers, 'FS,GN,DA,Unknown');
assert.equal(named.speed, 0);
assert.equal(taStartInfo({protocolVersion: 1, beatmap: {mapHash: header.map.hash}, replayMetadata: {modifiers: ['SlowerSong', 'SuperFastSong']}}, 'p').modifiers, 'SS,SF');

// Hand-built packets: NaN floats and 64-bit integers beyond 2^53 decode; sequences that share a double stay distinct.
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
const float = (n, value) => [...varint(n * 8 + 5), ...new Uint8Array(Float32Array.of(value).buffer)];
const double = (n, value) => [...varint(n * 8 + 1), ...new Uint8Array(Float64Array.of(value).buffer)];
const packet = body => decode(TA_LIVE, 'ReplayStreamPacket', u8([...str(1, 'stream'), ...str(3, 'p1'), ...body]));
const start = packet(len(10, [...int(1, 1), ...len(3, [...str(1, header.map.hash), ...str(7, 'NoFail'), ...str(7, 'SuperFastSong')]), ...int(10, 2n ** 62n)]));
assert.equal(start.start.serverStartTimeUnixMs, 2n ** 62n);
const chunk = sequence => packet(len(11, [...len(1, int(1, sequence)), ...len(2, [
	...len(1, float(5, NaN)), ...len(1, float(5, 1)), ...len(1, float(5, 2)),
	...len(10, [...int(1, 1), ...float(2, NaN)]),
])]));
const end = packet(len(13, [
	...len(1, [...int(1, 2n ** 64n - 1n), ...int(2, 90_000), ...int(4, -1)]),
	...int(2, 2),
	...len(3, [...int(1, 123), ...double(4, NaN)]),
	...int(5, 2n ** 63n),
]));
assert(Number.isNaN(end.end.score.accuracy));
assert.equal(end.end.cursor.sequence, 2n ** 64n - 1n);
assert.equal(end.end.cursor.songTimeMs, 90_000);
assert.equal(end.end.cursor.clientTimeUnixMs, -1);
assert.equal(end.end.chunkCount, 2n ** 63n);
const sequence = 2n ** 60n + 1n;
assert.equal(Number(sequence), Number(sequence + 1n));
const calls = {frames: 0, end: null};
const player = {live_info() {}, live_events() {}, replay_frames: () => (calls.frames++, 2), live_end_info: (info, completion, failTime) => (calls.end = {completion, failTime})};
const loader = {player, hooks: {}, loadLive() {}, liveInfo() {}, liveReady() {}, liveEnd() {}};
const load = {loader};
const view = new TaLiveView({newLoad: open => (open(loader), load), load: () => load, song: {pause() {}}});
view.playerId = 'p1';
view.packet(start);
assert.equal(view.info.modifiers, 'NF,SF');
view.packet(chunk(sequence));
view.packet(chunk(sequence + 1n));
view.packet(chunk(sequence + 1n));
assert.equal(calls.frames, 2);
assert.equal(view.first, 1);
assert.equal(view.pauseEvents.length, 0);
view.packet(end);
assert.deepEqual(calls.end, {completion: 2, failTime: 90});
console.log('ta-live-tests: NaN floats, 64-bit integers, exact sequences and modifier names');
