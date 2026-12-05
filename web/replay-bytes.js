// TA and TARF are adapted to the BSOR records the Rust player already consumes. This keeps rendering, scoring,
// interpolation and incremental live event handling on the existing path.
import {encodeInfo} from './live-protocol.js';

// BSOR's legacy name-length recovery recognizes its canonical platform strings. TA can send labels such as "PC".
export function bsorPlatform(value) {
	const platform = String(value || '').trim().toLowerCase();
	if (platform === 'oculuspc') return 'oculuspc';
	return /oculus|quest|android/.test(platform) ? 'oculus' : 'steam';
}

// TA sends modifier names (TA's GameOptions or the game's); BSOR and the page use BeatLeader's codes.
const MODIFIERS = {
	NF: ['NoFail', 'NoFailOn0Energy'], IF: ['InstaFail'], BE: ['BatteryEnergy'], NB: ['NoBombs'], NO: ['NoObstacles'], NA: ['NoArrows'],
	GN: ['GhostNotes'], DA: ['DisappearingArrows'], SC: ['SmallCubes'], PM: ['ProMode'], SA: ['StrictAngles'],
	SS: ['SlowSong', 'SlowerSong'], FS: ['FastSong', 'FasterSong'], SF: ['SuperFastSong'],
};
const modifierCodes = new Map(Object.entries(MODIFIERS).flatMap(([code, names]) => names.map(name => [name.toLowerCase(), code])));

export function bsorModifiers(names = []) {
	return names.map(name => modifierCodes.get(String(name).replace(/[\s_]/g, '').toLowerCase()) || name).join(',');
}

export function concat(parts) {
	const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
	let at = 0;
	for (const part of parts) {
		out.set(part, at);
		at += part.length;
	}
	return out;
}

class Writer {
	constructor(size) {
		this.bytes = new Uint8Array(size);
		this.view = new DataView(this.bytes.buffer);
		this.at = 0;
	}
	byte(n) { this.view.setUint8(this.at++, n); }
	int(n) { this.view.setInt32(this.at, n || 0, true); this.at += 4; }
	float(n) { this.view.setFloat32(this.at, n || 0, true); this.at += 4; }
	long(n) { this.view.setBigInt64(this.at, BigInt(Math.round(n || 0)), true); this.at += 8; }
	vector(v) { for (const k of ['x', 'y', 'z']) this.float(v && v[k]); }
	pose(p) {
		this.vector(p && p.position);
		const q = p && p.rotation;
		for (const k of ['x', 'y', 'z', 'w']) this.float(q ? q[k] : k === 'w' ? 1 : 0);
	}
}

export function frameBytes(frames) {
	const w = new Writer(frames.length * 92);
	for (const f of frames) {
		w.float(f.time);
		w.int(f.fps);
		for (const key of ['head', 'left', 'right']) w.pose(f[key]);
	}
	return w.bytes;
}

export function noteId(n) {
	if (n.bsorNoteId !== undefined) return n.bsorNoteId;
	// Structured TA/ScoreSaber identities match by time, cell, color and direction. Their scoring enums differ
	// between game versions; the loaded map supplies scoring types. An original BSOR id above remains exact.
	return n.lineIndex * 1000 + n.lineLayer * 100 + n.colorType * 10 + n.cutDirection;
}

export function eventSections({notes = [], walls = [], heights = [], pauses = []}) {
	const sections = [];
	const section = (type, size, list, write) => {
		const w = new Writer(5 + size);
		w.byte(type);
		w.int(list.length);
		for (const item of list) write(w, item);
		sections.push(w.bytes);
	};
	section(2, notes.reduce((n, e) => n + 16 + (e.kind === 1 || e.kind === 2 ? 72 : 0), 0), notes, (w, e) => {
		const n = e.note || {};
		w.int(noteId(n));
		w.float(e.time);
		w.float(n.time);
		w.int(e.kind - 1);
		if (e.kind !== 1 && e.kind !== 2) return;
		const c = e.cut || {};
		w.byte(c.speedOk === undefined ? true : c.speedOk);
		w.byte(c.directionOk);
		w.byte(c.saberTypeOk === undefined ? c.saberType === n.colorType : c.saberTypeOk);
		w.byte(c.wasCutTooSoon);
		w.float(c.saberSpeed);
		w.vector(c.saberDirection);
		w.int(c.saberType);
		w.float(c.timeDeviation);
		w.float(c.cutDirectionDeviation);
		w.vector(c.cutPoint);
		w.vector(c.cutNormal);
		for (const key of ['cutDistanceToCenter', 'cutAngle', 'beforeCutRating', 'afterCutRating']) w.float(c[key]);
	});
	section(3, walls.length * 16, walls, (w, e) => {
		const wall = e.wall || {};
		w.int(wall.bsorWallId === undefined ? wall.lineIndex * 100 + (wall.lineLayer || 0) * 10 + wall.width : wall.bsorWallId);
		w.float(e.energy);
		w.float(e.time);
		w.float(wall.time);
	});
	section(4, heights.length * 8, heights, (w, e) => { w.float(e.height); w.float(e.time); });
	section(5, pauses.length * 12, pauses, (w, e) => { w.long(Number(e.durationMs) / 1000); w.float(e.time); });
	return sections;
}

export function bsorBytes(info, frames, events, offsets = null, extensions = []) {
	const records = frameBytes(frames);
	const frameHeader = new Writer(5);
	frameHeader.byte(1);
	frameHeader.int(frames.length);
	const parts = [new Uint8Array([0x69, 0x3d, 0x2d, 0x44, 1, 0]), encodeInfo(info), frameHeader.bytes, records, ...eventSections(events)];
	if (offsets && offsets.left && offsets.left.quaternion && offsets.right && offsets.right.quaternion) {
		const w = new Writer(57);
		w.byte(6);
		for (const o of [offsets.left, offsets.right]) w.pose({position: o.position, rotation: o.quaternion});
		parts.push(w.bytes);
	}
	const custom = extensions.filter(e => e.id.startsWith('bsor.custom-data/') && e.version === 1);
	if (custom.length) {
		const enc = new TextEncoder();
		const entries = custom.map(e => {
			const key = enc.encode(e.id.slice('bsor.custom-data/'.length));
			const head = new Writer(4); head.int(key.length);
			const length = new Writer(4); length.int(e.payload.length);
			return concat([head.bytes, key, length.bytes, e.payload]);
		});
		const head = new Writer(5); head.byte(7); head.int(entries.length);
		parts.push(head.bytes, ...entries);
	}
	return concat(parts);
}
