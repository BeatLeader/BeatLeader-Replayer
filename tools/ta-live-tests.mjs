// Exercise the live adapter with the real poses and cuts in the captured TA recording. This verifies ingest, not
// socket availability: use ta-live-check.mjs with an actively streaming player for that separate check.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {parseTarf} from '../web/tarf.js';
import {taChunkRecords, taStartInfo, taSocketUrl} from '../web/ta-live.js';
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
