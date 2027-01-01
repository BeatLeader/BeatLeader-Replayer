// The TA live view (site/src/app/live/ta-live.ts) over site/src/app/pkg-tarf with real packets: tools/fixtures/ta-live-start.bin
// and the 55 of ta-live-captured.bin (start and chunks of a production stream), and hand-built ones. This verifies
// ingest, not socket availability: use ta-live-check.mjs with an actively streaming player for that separate check.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {initSync as initLive} from '../site/src/app/pkg-live/bsr_live_web.js';
import {initSync as initTarf} from '../site/src/app/pkg-tarf/bsr_tarf_web.js';

// ta-live.ts's live clock and the BSOR walk are the live package's, its packets the TARF package's (the page fetches both)
initLive({module: await readFile(new URL('../site/src/app/pkg-live/bsr_live_web_bg.wasm', import.meta.url))});
initTarf({module: await readFile(new URL('../site/src/app/pkg-tarf/bsr_tarf_web_bg.wasm', import.meta.url))});
const {taSocketUrl, TaLiveView} = await import('../site/src/app/live/ta-live.ts');
const {decodeTaPacket} = await import('../site/src/app/live/tarf-shell.ts');
const {walkSections, playerCalls, readInfo, encodeInfo} = await import('../site/src/app/live/shell/index.ts');

const player = '76561198373666538';
assert.equal(taSocketUrl(player), `wss://server.tournamentassistant.net:8676/live/u/${player}`);
assert.equal(taSocketUrl('player one', 'ws://localhost:8676'), 'ws://localhost:8676/live/u/player%20one');
assert.throws(() => taSocketUrl('player', 'https://example.com'), /ws:/);

// A view of a stand-in page and player recording what the view feeds the player
function viewOf(playerId) {
	const calls = {info: [], frames: 0, frameBytes: 0, sections: [], end: null, recorded: []};
	const player = {
		live_info: bytes => calls.info.push(bytes),
		live_events: bytes => calls.sections.push(bytes),
		replay_frames: bytes => ((calls.frames++, (calls.frameBytes += bytes.length)), 2),
		live_end_info: (bytes, completion, failTime) => (calls.end = {bytes, completion, failTime}),
	};
	const loader = {player, hooks: {recorded: header => calls.recorded.push(header)}, loadLive: summary => (calls.summary = summary), liveInfo() {}, liveReady() {}, liveEnd() {}};
	const load = {loader};
	const view = new TaLiveView({newLoad: open => (open(loader), load), load: () => load, song: {pause() {}}});
	view.playerId = playerId;
	const feed = bytes => {
		const packet = decodeTaPacket(bytes);
		try {
			view.packet(packet);
		} finally {
			packet.free();
		}
	};
	return {view, calls, feed};
}

// Captured from the active production stream which exposed the non-BSOR "PC" platform label.
// A start packet with one extension id replaced: the packet's start (10) and its extensions (14) are re-encoded
function renameExtension(packet, from, to) {
	const varint = (value) => {
		const out = [];
		for (; value >= 0x80; value >>>= 7) out.push((value & 0x7f) | 0x80);
		return [...out, value];
	};
	const read = (bytes, at) => {
		let value = 0;
		for (let shift = 0; ; shift += 7) {
			const byte = bytes[at++];
			value |= (byte & 0x7f) << shift;
			if (byte < 0x80) return [value >>> 0, at];
		}
	};
	const field = (number, body) => [...varint((number << 3) | 2), ...varint(body.length), ...body];

	const rewrite = (bytes, number, change) => {
		const out = [];
		for (let at = 0; at < bytes.length; ) {
			const [tag, body] = read(bytes, at);
			const wire = tag & 7;
			let end = body;
			if (wire === 0) end = read(bytes, body)[1];
			else if (wire === 1) end = body + 8;
			else if (wire === 5) end = body + 4;
			else {
				const [length, start] = read(bytes, body);
				end = start + length;
				if (tag >> 3 === number) {
					out.push(...field(number, change(bytes.subarray(start, end))));
					at = end;
					continue;
				}
			}
			out.push(...bytes.subarray(at, end));
			at = end;
		}
		return out;
	};

	const encoder = new TextEncoder();
	const id = (extension) => (new TextDecoder().decode(extension).includes(from) ? rewrite(extension, 1, () => encoder.encode(to)) : extension);
	return new Uint8Array(rewrite(packet, 10, (start) => new Uint8Array(rewrite(start, 14, id))));
}

const startBytes = new Uint8Array(await readFile(new URL('./fixtures/ta-live-start.bin', import.meta.url)));
const startPacket = decodeTaPacket(startBytes);
assert.equal(startPacket.kind, 'start');
assert.equal(startPacket.target, player);
const start = startPacket.start(player);
const liveInfo = JSON.parse(start.json);
assert.equal(liveInfo.platform, 'steam');
const encoded = start.bytes(0, 0);
const [decoded, used] = readInfo(new DataView(encoded.buffer, encoded.byteOffset, encoded.byteLength), 0);
assert.equal(used, encoded.length);
assert.equal(decoded.playerID, player);
assert.equal(decoded.playerName, liveInfo.playerName);
assert.equal(decoded.hash, liveInfo.hash);
// the live package's struct writer agrees with the TARF package's
assert.deepEqual([...encodeInfo(liveInfo)], [...encoded]);
// The capture is from a released plugin, which streams its play settings under ScoreSaber's id: the player's whole
// scheme applies, as it does under TA's own id
const gold = {r: 0.7506498098373413, g: 0.6591382622718811, b: 0.37254902720451355, a: 1};
const blue = {r: 0.6666666865348816, g: 0.7254902124404907, b: 0.9372549057006836, a: 1};
const capturedColors = JSON.parse(start.colors);
assert.deepEqual([capturedColors.saberA, capturedColors.saberB], [gold, blue]);
assert.deepEqual([capturedColors.environment0, capturedColors.environment1, capturedColors.obstacle], [gold, blue, blue]);
assert.equal(capturedColors.supportsEnvironmentBoost, true);
// the player plays with no effects (the game's preset 10), the viewer's filter 2
assert.equal(start.effects, 2);
assert.equal(start.saber, undefined);
// and its HitScoreVisualizer profile in ScoreSaber's codec
const capturedHsv = JSON.parse(start.hsv);
assert.deepEqual([capturedHsv.majorVersion, capturedHsv.displayMode, capturedHsv.judgments.length], [3, 'Format', 17]);
assert.deepEqual(capturedHsv.judgments[0], {threshold: 115, text: '<size=500%>115</size>', color: [1, 1, 1, 1], fade: false});
const renamed = decodeTaPacket(renameExtension(startBytes, 'scoresaber.play-settings', 'ta.play-settings')).start(player);
assert.deepEqual(JSON.parse(renamed.colors), capturedColors);
// Without play settings the metadata's saber colors apply
const bare = decodeTaPacket(renameExtension(startBytes, 'scoresaber.play-settings', 'other.play-settings')).start(player);
assert.deepEqual(JSON.parse(bare.colors), {saberA: gold, saberB: blue});
console.log('ta-live-tests: captured PC start packet consumes exactly one BSOR ReplayInfo');

// TA names its modifiers; BSOR uses BeatLeader's codes. BSOR's speed is the practice speed, which TA streams lack.
assert.equal(liveInfo.modifiers, 'NF');
assert.equal(liveInfo.speed, 0);

// The captured stream through the view: every chunk's frames and sections reach the player.
const captured = new Uint8Array(await readFile(new URL('./fixtures/ta-live-captured.bin', import.meta.url)));
const stream = viewOf(player);
let packets = 0;
let frames = 0;
for (let at = 0; at < captured.length; packets++) {
	const n = new DataView(captured.buffer, captured.byteOffset + at).getUint32(0, true);
	const bytes = captured.subarray(at + 4, at + 4 + n);
	const chunk = decodeTaPacket(bytes).chunk();
	if (chunk) frames += chunk.frameCount;
	stream.feed(bytes);
	at += 4 + n;
}
assert.equal(packets, 55);
assert.equal(stream.calls.info.length, 1);
assert.deepEqual([...stream.calls.info[0]], [...encoded]);
assert.equal(stream.calls.summary.info.hash, liveInfo.hash);
assert.equal(stream.calls.recorded.length, 1);
assert.equal(stream.calls.frames, 54);
assert.equal(stream.calls.frameBytes, frames * 92);
assert.equal(frames, 1295);
const notes = stream.calls.sections.map(s => playerCalls(s, walkSections(s).sections)[0]).filter(c => c.type === 2).reduce((n, c) => n + c.count, 0);
assert(notes > 0);
// a number while exact (the page's state as compositor-live-browser-tests.mjs reads it)
assert.equal(stream.view.sequence, 606);
assert(stream.view.first > 0);
console.log(`ta-live-tests: ${packets} captured packets, ${frames} frames and ${notes} note records through the view`);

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
const hash = '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC';
const packet = body => u8([...str(1, 'stream'), ...str(3, 'p1'), ...body]);
const startOf = beatmap => JSON.parse(decodeTaPacket(packet(len(10, [...int(1, 1), ...len(3, beatmap)]))).start('p').json);
assert.equal(startOf([...str(1, hash), ...['FastSong', 'GhostNotes', 'DisappearingArrows', 'Unknown'].flatMap(m => str(7, m))]).modifiers, 'FS,GN,DA,Unknown');
assert.equal(JSON.parse(decodeTaPacket(packet(len(10, [...int(1, 1), ...len(3, str(1, hash)), ...len(13, [...str(6, 'SlowerSong'), ...str(6, 'SuperFastSong')])]))).start('p').json).modifiers, 'SS,SF');
assert.throws(() => decodeTaPacket(packet(len(10, [...int(1, 1), ...len(3, str(1, 'abc'))]))).start('p'), /no BeatSaver hash/);
assert.throws(() => decodeTaPacket(packet(len(10, [...int(1, 2), ...len(3, str(1, hash))]))).start('p'), /unsupported TA live version 2/);
assert.throws(() => decodeTaPacket(u8([...str(1, 'stream'), ...int(3, 1)])), /wrong protobuf wire type for ReplayStreamPacket.playerId/);
const start2 = packet(len(10, [...int(1, 1), ...len(3, [...str(1, hash), ...str(7, 'NoFail'), ...str(7, 'SuperFastSong')]), ...int(10, 2n ** 62n)]));
assert.equal(JSON.parse(decodeTaPacket(start2).start('p1').json).timestamp, String(Math.floor(Number(2n ** 62n) / 1000)));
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
assert.equal(decodeTaPacket(end).sequence, 2n ** 64n - 1n);
const sequence = 2n ** 60n + 1n;
assert.equal(Number(sequence), Number(sequence + 1n));
const hand = viewOf('p1');
hand.feed(start2);
assert.equal(hand.view.info.modifiers, 'NF,SF');
hand.feed(chunk(sequence));
hand.feed(chunk(sequence + 1n));
hand.feed(chunk(sequence + 1n));
assert.equal(hand.calls.frames, 2);
assert.equal(hand.view.sequence, sequence + 1n);
assert.equal(hand.view.first, 1);
assert.equal(hand.view.pauseEvents.length, 0);
hand.feed(end);
assert.equal(hand.calls.end.completion, 2);
assert.equal(hand.calls.end.failTime, 90);
const [ended] = readInfo(new DataView(hand.calls.end.bytes.buffer), 0);
assert.equal(ended.score, 123);
assert.equal(ended.failTime, 90);
// a pause in a chunk holds the view's clock until its resume
const paused = viewOf('p1');
paused.feed(start2);
paused.feed(packet(len(11, [...len(1, int(1, 1)), ...len(2, [...len(10, [...int(1, 1), ...float(2, 2)]), ...len(10, [...int(1, 0), ...float(2, 1)]), ...len(10, [...int(1, 1), ...float(2, -Infinity)])])])));
assert.deepEqual(paused.view.pauseEvents, [{timeSeconds: 1, paused: false}, {timeSeconds: 2, paused: true}]);
// another player's packets are not this view's
const other = viewOf('p2');
other.feed(start2);
assert.equal(other.calls.info.length, 0);
console.log('ta-live-tests: NaN floats, 64-bit integers, exact sequences, pauses and modifier names');
