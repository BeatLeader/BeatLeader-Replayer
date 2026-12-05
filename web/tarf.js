// TARF v1, from TournamentAssistant's TARF/README.md and tarf.proto (copies in protocols/).
// Complete records of an interrupted recording remain playable. Corrupt complete records fail with their offset.
import {decode, WireReader, signed} from './protobuf.js';
import {TARF} from './ta-schema.js';
import {unpackJson} from './packed-json.js';
import {bsorBytes, concat, bsorPlatform, bsorModifiers} from './replay-bytes.js';

// Real recordings: records under 16 KB (240-frame motion blocks); a second holds 29 frames, 10 events, 0.3 records.
const MAX_HEADER = 65 << 20; // an embedded map as large as a map zip (64 MiB) and metadata
const MAX_RECORD = 1 << 20;
const MAX_DECODED = 128 << 20;
const MAX_RECORDS = 1 << 17;
const MAX_FRAMES = 1 << 19;
const MAX_EVENTS = 1 << 17;
const utf8 = new TextEncoder();
const difficulties = ['', 'Easy', 'Normal', 'Hard', 'Expert', 'ExpertPlus'];
const crcTable = Uint32Array.from({length: 256}, (_, index) => {
	let v = index;
	for (let bit = 0; bit < 8; bit++) v = v & 1 ? 0xedb88320 ^ (v >>> 1) : v >>> 1;
	return v;
});

export function crc32(bytes) {
	let crc = 0xffffffff;
	for (const b of bytes) crc = crcTable[(crc ^ b) & 255] ^ (crc >>> 8);
	return (crc ^ 0xffffffff) >>> 0;
}

export function isTarf(bytes) {
	return bytes.length >= 4 && bytes[0] === 84 && bytes[1] === 65 && bytes[2] === 82 && bytes[3] === 70;
}

export async function inflateRaw(bytes, limit) {
	const reader = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('deflate-raw')).getReader();
	const parts = [];
	let total = 0;
	try {
		for (;;) {
			const {done, value} = await reader.read();
			if (done) return concat(parts);
			total += value.length;
			if (total > limit) throw new Error('decoded TARF data is too large');
			parts.push(value);
		}
	} finally {
		await reader.cancel();
	}
}

function pose(values, start, encoding) {
	const p = encoding.positionStepNm / 1e9;
	const q = encoding.rotationStepNano / 1e9;
	const rotation = Object.fromEntries(['x', 'y', 'z', 'w'].map((k, i) => [k, values[start + 3 + i] * q]));
	const length = Math.hypot(...Object.values(rotation));
	if (length > 0) for (const k of Object.keys(rotation)) rotation[k] /= length;
	return {position: {x: values[start] * p, y: values[start + 1] * p, z: values[start + 2] * p}, rotation};
}

export function motionFrames(block, encoding) {
	if (!encoding || !(encoding.positionStepNm > 0) || !(encoding.rotationStepNano > 0)) throw new Error('TARF motion encoding is missing or invalid');
	// Each frame needs at least 23 bytes, even when every residual is zero.
	if (block.frameCount > Math.floor(block.frames.length / 23)) throw new Error('truncated TARF motion block');
	const reader = new WireReader(block.frames);
	const frames = [];
	let previous = null;
	let before = null;
	for (let i = 0; i < block.frameCount; i++) {
		const values = Array.from({length: 23}, (_, k) => (previous ? before ? 2 * previous[k] - before[k] : previous[k] : 0) + signed(reader.varint()));
		if (!values.every(Number.isSafeInteger)) throw new Error('TARF motion prediction exceeds exact browser range');
		frames.push({time: values[0] / 1e6, fps: values[1], head: pose(values, 2, encoding), left: pose(values, 9, encoding), right: pose(values, 16, encoding)});
		before = previous;
		previous = values;
	}
	if (reader.at !== block.frames.length) throw new Error('TARF motion block has trailing bytes');
	return frames;
}

export function tarfInfo(header, footer) {
	const {player: p = {}, map: m = {}, settings: s = {}, recorder: r = {}} = header;
	// Practice is for practice plays only, yet writers also send the neutral {startTime: 0, songSpeed: 1}.
	const practice = s.practice && (s.practice.startTime > 0 || s.practice.songSpeed !== 1) ? s.practice : null;
	return {
		version: r.source === 2 ? r.sourceVersion : `TARF ${r.sourceVersion || '1'}`,
		gameVersion: p.gameVersion, timestamp: String(Math.floor(Number(header.recordedAtUnixMs) / 1000)),
		playerID: p.id, playerName: p.name, platform: bsorPlatform(p.platform), trackingSystem: p.trackingSystem, hmd: p.hmd, controller: p.controller,
		hash: m.hash || m.levelId, songName: m.songName, mapper: m.mapper, difficulty: difficulties[m.difficulty] || 'ExpertPlus',
		mode: m.characteristic || 'Standard', environment: m.environment, modifiers: bsorModifiers(s.modifiers),
		score: footer && footer.finalScore || 0, jumpDistance: s.jumpDistance || 0, leftHanded: !!s.leftHanded, height: s.playerHeight || 1.7,
		startTime: practice && practice.startTime || 0, failTime: footer && footer.completion === 2 ? Number(footer.endTimeUs || 0) / 1e6 : 0,
		speed: practice && Number.isFinite(practice.songSpeed) && practice.songSpeed > 0 ? practice.songSpeed : 0,
	};
}

class Budget {
	left = MAX_DECODED;
	spend(n) {
		if (n > this.left) throw new Error(`TARF decodes to more than ${MAX_DECODED >> 20} MiB`);
		this.left -= n;
	}
}

async function mapFiles(files, budget) {
	const out = new Map();
	for (const file of files) {
		let data;
		if (file.encoding === 1) data = file.data;
		else if (file.encoding === 2 || file.encoding === 3) {
			data = await inflateRaw(file.data, budget.left);
			if (file.encoding === 3) data = utf8.encode(JSON.stringify(unpackJson(data, budget.left)));
			budget.spend(data.length);
		} else return null; // a newer writer: fetch the map by hash instead
		out.set(file.name, data);
	}
	return out.size ? out : null;
}

export async function downloadTarf(response) {
	if (Number(response.headers.get('content-length')) > MAX_DECODED) throw new Error('TARF file is too large');
	const reader = response.body.getReader();
	const chunks = [];
	let total = 0;
	for (;;) {
		const {done, value} = await reader.read();
		if (done) return concat(chunks);
		total += value.byteLength;
		if (total > MAX_DECODED) {
			reader.cancel().catch(() => {});
			throw new Error('TARF file is too large');
		}
		chunks.push(value);
	}
}

export async function parseTarf(bytes) {
	if (!isTarf(bytes) || bytes.length < 8) throw new Error('invalid TARF header');
	const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	if (view.getUint16(4, true) !== 1) throw new Error(`unsupported TARF major version ${view.getUint16(4, true)}`);
	let header = null;
	let footer = null;
	let interrupted = false;
	const frames = [];
	const events = [];
	const budget = new Budget();
	let records = 0;
	let at = 8;
	while (at < bytes.length) {
		if (bytes.length - at < 16) { interrupted = true; break; }
		if (++records > MAX_RECORDS) throw new Error(`TARF has more than ${MAX_RECORDS} records`);
		const type = view.getUint8(at);
		const codec = view.getUint8(at + 1);
		const stored = view.getUint32(at + 4, true);
		const decoded = view.getUint32(at + 8, true);
		const checksum = view.getUint32(at + 12, true);
		const limit = type === 1 ? MAX_HEADER : MAX_RECORD;
		if (stored > limit || decoded > limit) throw new Error(`TARF record at ${at} is too large`);
		if (stored > bytes.length - at - 16) { interrupted = true; break; }
		budget.spend(decoded);
		let payload = bytes.subarray(at + 16, at + 16 + stored);
		if (codec === 1) payload = await inflateRaw(payload, decoded);
		else if (codec !== 0) throw new Error(`unsupported TARF codec ${codec}`);
		if (payload.length !== decoded || crc32(payload) !== checksum) throw new Error(`TARF record at ${at} failed length or checksum validation`);
		if (!header && type !== 1) throw new Error('TARF must start with a header');
		if (footer) throw new Error('TARF has records after its footer');
		if (type === 1) {
			if (header) throw new Error('TARF has more than one header');
			header = decode(TARF, 'Header', payload);
		} else if (type === 2) {
			const block = decode(TARF, 'MotionBlock', payload);
			if (block.firstFrameIndex !== frames.length) throw new Error('TARF motion blocks are out of sequence');
			if (frames.length + block.frameCount > MAX_FRAMES) throw new Error(`TARF has more than ${MAX_FRAMES} motion frames`);
			for (const frame of motionFrames(block, header.motionEncoding)) frames.push(frame);
		} else if (type === 3) {
			const batch = decode(TARF, 'EventBatch', payload).events;
			if (events.length + batch.length > MAX_EVENTS) throw new Error(`TARF has more than ${MAX_EVENTS} events`);
			for (const event of batch) events.push(event);
		} else if (type === 4) footer = decode(TARF, 'Footer', payload);
		at += 16 + stored;
	}
	if (!header) throw new Error('TARF has no complete header');
	events.sort((a, b) => Number(a.timeUs) - Number(b.timeUs));
	const lists = {notes: [], walls: [], heights: [], pauses: []};
	for (const e of events) {
		const time = Number(e.timeUs) / 1e6;
		if (e.note && e.note.kind >= 1 && e.note.kind <= 4) lists.notes.push({...e.note, time});
		else if (e.wall) lists.walls.push({...e.wall, time});
		else if (e.height) lists.heights.push({...e.height, time});
		else if (e.pause) lists.pauses.push({...e.pause, time});
	}
	const info = tarfInfo(header, footer);
	return {header, footer, frames, events, info, interrupted: interrupted || !footer, mapFiles: await mapFiles(header.map && header.map.files || [], budget), bsor: bsorBytes(info, frames, lists, header.controllerOffsets, header.sourceExtensions)};
}
