// BeatLeader's live streaming, protocol v2 (BeatLeader-Replay-Sockets PROTOCOL.md), the parts with no socket or page:
// the binary sections (BSOR sections without the file's magic, `[u8 type][struct]`, little endian) walked and batched
// for the player (a join's dump is a few wasm calls, not one per frame), the recording mirror (PROTOCOL 1.3), the socket
// URL, reconnects, clocks and the menu's stand-in map.

export const SECTION = {info: 0, frames: 1, notes: 2, walls: 3, heights: 4, pauses: 5, end: 99, menu: 100};
export const FRAME_SIZE = 92;
const NOTE_SIZE = 16;
const CUT_INFO_SIZE = 72;
const WALL_SIZE = 16;
const HEIGHT_SIZE = 8;
const PAUSE_SIZE = 12;
export const END_TYPES = ['Unknown', 'Clear', 'Fail', 'Restart', 'Quit', 'Practice'];

export const LIVE_SOCKET = 'wss://sockets.api.beatleader.com/stream/player/listen';
const LIVE_PATH = '/stream/player/listen';
const DEV_HOSTS = ['localhost', '127.0.0.1', '[::1]'];

// A section that does not end within the bytes yet (more may come).
export class Incomplete extends Error {}

const utf8 = new TextDecoder();

// The ReplayInfo struct as bsr-format reads it, with its recoveries of early mod versions' files: a string length
// outside 0..300 is a misaligned read (skip a byte); a player name whose stored length is short of its bytes is extended
// until the next i32 is a platform's length (5 / 6 / 8). Returns [info, the offset after it].
export function readInfo(v, p) {
	const i32 = at => {
		if (at < 0 || at + 4 > v.byteLength) throw new Incomplete();
		return v.getInt32(at, true);
	};
	const bytes = (from, to) => {
		if (to > v.byteLength) throw new Incomplete();
		return utf8.decode(new Uint8Array(v.buffer, v.byteOffset + from, Math.max(0, to - from)));
	};
	const string = () => {
		for (;;) {
			const n = i32(p);
			if (n < 0 || n > 300) {
				p++;
				continue;
			}
			const s = bytes(p + 4, p + 4 + n);
			p += 4 + n;
			return s;
		}
	};
	const name = () => {
		const n = i32(p);
		let extra = 0;
		if (n > 0) {
			for (;;) {
				const x = i32(p + 4 + n + extra);
				if (x === 6 || x === 5 || x === 8) break;
				extra++;
			}
		}
		const start = p + 4;
		const s = bytes(start, Math.max(start, start + n + extra));
		const next = p + 4 + n + extra;
		if (next < 0) throw new Incomplete();
		p = next;
		return s;
	};
	const f32 = () => {
		if (p + 4 > v.byteLength) throw new Incomplete();
		const x = v.getFloat32(p, true);
		p += 4;
		return x;
	};
	const info = {};
	info.version = string();
	info.gameVersion = string();
	info.timestamp = string();
	info.playerID = string();
	info.playerName = name();
	for (const k of ['platform', 'trackingSystem', 'hmd', 'controller', 'hash', 'songName', 'mapper', 'difficulty']) info[k] = string();
	info.score = i32(p);
	p += 4;
	info.mode = string();
	info.environment = string();
	info.modifiers = string();
	info.jumpDistance = f32();
	if (p + 1 > v.byteLength) throw new Incomplete();
	info.leftHanded = v.getUint8(p) !== 0;
	p += 1;
	info.height = f32();
	info.startTime = f32();
	info.failTime = f32();
	info.speed = f32();
	return [info, p];
}

// {type, start, end, body (the struct's first byte), count, records, ...}. Throws Incomplete when it does not end within
// the bytes, an Error for an unknown type (a section has no length: nothing after it can be read).
export function readSection(v, p) {
	const start = p;
	if (p >= v.byteLength) throw new Incomplete();
	const type = v.getUint8(p++);
	const need = n => {
		if (p + n > v.byteLength) throw new Incomplete();
	};
	const count = () => {
		need(4);
		const n = v.getUint32(p, true);
		p += 4;
		return n;
	};
	const s = {type, start, body: start + 1};
	switch (type) {
		case SECTION.info: {
			[s.info, p] = readInfo(v, p);
			break;
		}
		case SECTION.end: {
			[s.info, p] = readInfo(v, p);
			s.infoEnd = p;
			need(9);
			s.endType = v.getInt32(p, true);
			s.failTime = v.getFloat32(p + 4, true);
			s.shouldUpload = v.getUint8(p + 8) !== 0;
			p += 9;
			break;
		}
		case SECTION.frames:
		case SECTION.menu: {
			s.count = count();
			need(s.count * FRAME_SIZE);
			s.records = p;
			if (s.count) {
				s.firstTime = v.getFloat32(p, true);
				s.lastTime = v.getFloat32(p + (s.count - 1) * FRAME_SIZE, true);
			}
			p += s.count * FRAME_SIZE;
			break;
		}
		case SECTION.notes: {
			s.count = count();
			s.records = p;
			for (let i = 0; i < s.count; i++) {
				need(NOTE_SIZE);
				const eventType = v.getInt32(p + 12, true);
				p += NOTE_SIZE + (eventType === 0 || eventType === 1 ? CUT_INFO_SIZE : 0);
			}
			need(0);
			break;
		}
		case SECTION.walls:
		case SECTION.heights:
		case SECTION.pauses: {
			s.count = count();
			s.records = p;
			const size = type === SECTION.walls ? WALL_SIZE : type === SECTION.heights ? HEIGHT_SIZE : PAUSE_SIZE;
			need(s.count * size);
			p += s.count * size;
			break;
		}
		default:
			throw new Error(`unknown live section type ${type} at ${start}`);
	}
	s.end = p;
	return s;
}

// `used`: the offset of the first incomplete section (the rest waits for more bytes).
export function walkSections(bytes, from = 0) {
	const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	const sections = [];
	let p = from;
	while (p < bytes.byteLength) {
		let s;
		try {
			s = readSection(v, p);
		} catch (e) {
			if (e instanceof Incomplete) break;
			throw e;
		}
		sections.push(s);
		p = s.end;
	}
	return {sections, used: p};
}

function concat(parts, total) {
	const out = new Uint8Array(total);
	let at = 0;
	for (const p of parts) {
		out.set(p, at);
		at += p.byteLength;
	}
	return out;
}

// The player's calls for walkSections' list, in order: {kind: 'info', bytes (the struct), info}, {kind: 'frames', bytes
// (92-byte records), count, lastTime}, {kind: 'events', type, bytes (one section: the type, the summed count, the
// records), count}, {kind: 'end', bytes (the info struct), info, endType, failTime, shouldUpload}. Runs of frames and of
// each event kind between an info and an end are merged (a replay keeps the lists apart: only the order within a kind
// matters).
export function playerCalls(bytes, sections) {
	const calls = [];
	let frames = [];
	let framesBytes = 0;
	let frameCount = 0;
	let lastTime = null;
	const events = new Map();
	const flush = () => {
		if (frameCount) calls.push({kind: 'frames', bytes: concat(frames, framesBytes), count: frameCount, lastTime});
		frames = [];
		framesBytes = 0;
		frameCount = 0;
		for (const [type, e] of [...events].sort((a, b) => a[0] - b[0])) {
			const head = new Uint8Array(5);
			head[0] = type;
			new DataView(head.buffer).setUint32(1, e.count, true);
			calls.push({kind: 'events', type, bytes: concat([head, ...e.parts], 5 + e.size), count: e.count});
		}
		events.clear();
	};
	for (const s of sections) {
		if (s.type === SECTION.info) {
			flush();
			calls.push({kind: 'info', bytes: bytes.slice(s.body, s.end), info: s.info});
		} else if (s.type === SECTION.end) {
			flush();
			calls.push({kind: 'end', bytes: bytes.slice(s.body, s.infoEnd), info: s.info, endType: s.endType, failTime: s.failTime, shouldUpload: s.shouldUpload});
		} else if (s.type === SECTION.frames) {
			if (!s.count) continue;
			frames.push(bytes.subarray(s.records, s.end));
			framesBytes += s.end - s.records;
			frameCount += s.count;
			lastTime = s.lastTime;
		} else if (s.type !== SECTION.menu) {
			if (!s.count) continue;
			let e = events.get(s.type);
			if (!e) events.set(s.type, (e = {count: 0, size: 0, parts: []}));
			e.count += s.count;
			e.size += s.end - s.records;
			e.parts.push(bytes.subarray(s.records, s.end));
		}
	}
	flush();
	return calls;
}

// The page's copy of the channel's recording, bytes [0, length) in the server's order, and how far the consumer (the
// live load) has taken them. PROTOCOL 1.3's merge rule: after a `replay` header the copy is ours up to `offset`, then
// the dump that follows the header; later recording messages append; live bytes that came before the header are in the
// dump already. Resume: `getReplay` with the id and the bytes held.
export class RecordingMirror {
	constructor() {
		this.rec = null;
		// getReplays sent whose header is not in yet: live recording bytes meanwhile are in the dump
		this.awaiting = 0;
		// the header came with length > 0: the next recording message is the dump, from `dumpAt`
		this.dumpAt = null;
		// bumped when the consumer must restart (another recording, or the copy rebuilt from 0)
		this.generation = 0;
	}

	static empty(summary) {
		return {id: summary ? summary.id : null, summary: summary || null, chunks: [], length: 0, finished: !!(summary && summary.finished), taken: 0};
	}

	// recording.started: its info binary follows. (A getReplay still unanswered answers for whatever the server holds
	// then: the header's own id decides.)
	started(summary) {
		this.rec = RecordingMirror.empty(summary);
		this.generation++;
	}

	// recording.ended (with or without a 99 section)
	ended(summary) {
		if (this.rec && (!summary || summary.id === this.rec.id)) {
			this.rec.finished = true;
			this.rec.summary = summary || this.rec.summary;
		}
	}

	// The state on (re)join. A recording other than ours (another id, or a server restart: `fresh`) starts over.
	joined(summary, fresh = false) {
		if (!summary) {
			if (fresh) this.reset();
			return;
		}
		if (fresh || !this.rec || this.rec.id !== summary.id) this.started(summary);
		else this.rec.summary = summary;
	}

	reset() {
		this.rec = null;
		this.awaiting = 0;
		this.dumpAt = null;
		this.generation++;
	}

	// The getReplay to send: {recordingId, fromOffset} to resume what we hold, {} for a whole dump.
	resumeRequest() {
		this.awaiting++;
		if (this.rec && this.rec.id !== null && this.rec.length > 0) return {recordingId: this.rec.id, fromOffset: this.rec.length};
		return {};
	}

	// The `replay` header. `available` false: the channel has no recording (none since the game connected).
	header(msg) {
		this.awaiting = Math.max(0, this.awaiting - 1);
		if (!msg.available || !msg.recording) {
			if (!this.awaiting) this.dumpAt = null;
			return;
		}
		const offset = msg.offset || 0;
		if (!this.rec || this.rec.id !== msg.recording.id) this.started(msg.recording);
		const r = this.rec;
		r.summary = msg.recording;
		if (msg.recording.finished) r.finished = true;
		truncate(r, offset);
		// bytes the consumer took past the offset come again in the dump (the same bytes: a recording only grows)
		this.dumpAt = msg.length > 0 ? offset : null;
	}

	// A recording binary message (not menu movement).
	binary(bytes) {
		if (this.dumpAt !== null) {
			this.dumpAt = null;
			append(this.rec, bytes);
			return 'dump';
		}
		if (!this.rec) return 'dropped';
		append(this.rec, bytes);
		return this.awaiting ? 'pending' : 'live';
	}

	// The bytes not taken yet, or null (nothing new, or a getReplay unanswered: the copy may still be cut back).
	take() {
		const r = this.rec;
		if (!r || this.awaiting || this.dumpAt !== null || r.taken >= r.length) return null;
		const from = r.taken;
		const bytes = slice(r, from);
		r.taken = r.length;
		return {generation: this.generation, id: r.id, from, bytes};
	}

	all() {
		return this.rec ? slice(this.rec, 0) : new Uint8Array(0);
	}

	// a new load of the same recording
	rewind() {
		if (this.rec) this.rec.taken = 0;
	}
}

function append(r, bytes) {
	if (!bytes.byteLength) return;
	r.chunks.push(bytes);
	r.length += bytes.byteLength;
}

function truncate(r, n) {
	if (n >= r.length) return;
	let total = 0;
	const kept = [];
	for (const c of r.chunks) {
		if (total + c.byteLength <= n) {
			kept.push(c);
			total += c.byteLength;
		} else {
			if (n > total) kept.push(c.subarray(0, n - total));
			total = n;
			break;
		}
	}
	r.chunks = kept;
	r.length = total;
}

function slice(r, from) {
	const out = new Uint8Array(r.length - from);
	let at = 0;
	let pos = 0;
	for (const c of r.chunks) {
		const end = pos + c.byteLength;
		if (end > from) {
			const s = Math.max(0, from - pos);
			out.set(c.subarray(s), at);
			at += c.byteLength - s;
		}
		pos = end;
	}
	return out;
}

// The production server, or (a test switch) ?liveSocket=<ws url> only for a localhost host (never an arbitrary host from
// a link); the mock's login ?as=<userId> only with such a dev socket. `ignored`: an override refused.
export function liveSocketUrl(params) {
	const raw = params.get('liveSocket');
	if (raw) {
		let u = null;
		try {
			u = new URL(raw);
		} catch (e) {}
		if (u && (u.protocol === 'ws:' || u.protocol === 'wss:') && DEV_HOSTS.includes(u.hostname.toLowerCase())) {
			if (u.pathname === '/' || u.pathname === '') u.pathname = LIVE_PATH;
			const as = params.get('as');
			if (as && /^[A-Za-z0-9_-]{1,32}$/.test(as)) u.searchParams.set('as', as);
			return {url: u.href, dev: true, ignored: false};
		}
		return {url: LIVE_SOCKET, dev: false, ignored: true};
	}
	return {url: LIVE_SOCKET, dev: false, ignored: false};
}

// The protocol's channel ids: letters, digits, _ and -, up to 32.
export function livePlayerId(value) {
	const v = String(value || '').trim();
	return /^[A-Za-z0-9_-]{1,32}$/.test(v) ? v : null;
}

const BACKOFF = [1000, 2000, 4000, 8000, 16000, 30000];
// The wait before reconnect attempt `n` (0-based), up to 30 % longer.
export function backoffMs(n, random = Math.random()) {
	return Math.round(BACKOFF[Math.min(Math.max(0, n), BACKOFF.length - 1)] * (1 + 0.3 * random));
}

// offset = server ts - (send + rtt / 2) of the lowest-rtt sample among the last `keep` pings.
export class ClockOffset {
	constructor(keep = 6) {
		this.keep = keep;
		this.samples = [];
	}
	add(sent, received, serverTs) {
		const rtt = Math.max(0, received - sent);
		this.samples.push({rtt, offset: serverTs - (sent + rtt / 2)});
		if (this.samples.length > this.keep) this.samples.shift();
	}
	get best() {
		return this.samples.length ? this.samples.reduce((a, b) => (b.rtt < a.rtt ? b : a)) : null;
	}
	// ms to add to Date.now() for the server's clock
	get offset() {
		const b = this.best;
		return b ? b.offset : 0;
	}
}

// A sliding-window command budget (the server allows 30 commands per 10 s per connection).
export class CommandBudget {
	constructor(max = 25, windowMs = 10000) {
		this.max = max;
		this.windowMs = windowMs;
		this.sent = [];
	}
	// ms until the next command may go
	wait(now) {
		this.sent = this.sent.filter(t => now - t < this.windowMs);
		return this.sent.length < this.max ? 0 : this.sent[0] + this.windowMs - now;
	}
	use(now) {
		this.sent.push(now);
	}
}

// The live clock's step at song time `t`, the newest frame at `edge`. Following the edge the view plays `delay` behind
// it: it holds within `low` of the edge (a pause, a slow link) and resumes at `delay` behind; more than `catchUp` past
// that (a hidden tab) it seeks to `delay` behind. A finished recording plays to its end. Watching back, only the edge
// holds it.
export function liveStep({t, edge, finished = false, following = true, holding = false, delay = 2, low = 0.25, catchUp = 4}) {
	if (edge === null || edge === undefined) return {action: holding ? null : 'hold'};
	if (finished) return holding ? {action: 'resume'} : {action: null};
	if (holding) return edge - t >= (following ? delay : low * 2) ? {action: 'resume'} : {action: null};
	if (t > edge - low) return {action: 'hold'};
	if (following && edge - t > delay + catchUp) return {action: 'seek', to: edge - delay};
	return {action: null};
}

const enc = new TextEncoder();

// The ReplayInfo struct's bytes: strings as i32 byte length + UTF-8.
export function encodeInfo(info) {
	const parts = [];
	const str = s => {
		const b = enc.encode(String(s == null ? '' : s));
		const n = new Uint8Array(4);
		new DataView(n.buffer).setInt32(0, b.byteLength, true);
		parts.push(n, b);
	};
	const num = (x, kind) => {
		const b = new Uint8Array(kind === 'b' ? 1 : 4);
		const d = new DataView(b.buffer);
		if (kind === 'i') d.setInt32(0, x | 0, true);
		else if (kind === 'f') d.setFloat32(0, +x || 0, true);
		else d.setUint8(0, x ? 1 : 0);
		parts.push(b);
	};
	for (const k of ['version', 'gameVersion', 'timestamp', 'playerID', 'playerName', 'platform', 'trackingSystem', 'hmd', 'controller', 'hash', 'songName', 'mapper', 'difficulty']) str(info[k]);
	num(info.score, 'i');
	for (const k of ['mode', 'environment', 'modifiers']) str(info[k]);
	num(info.jumpDistance, 'f');
	num(info.leftHanded, 'b');
	for (const k of ['height', 'startTime', 'failTime', 'speed']) num(info[k], 'f');
	return concat(parts, parts.reduce((s, p) => s + p.byteLength, 0));
}

export const MENU_DIFFICULTY_FILE = 'Menu.dat';

// An Info.dat naming the environment with one empty Standard Expert+ difficulty, and its info (`player`: {id, name}).
// The streamer's head and hands play on it as a replay's poses.
export function menuMap(environmentName, player = {}) {
	const info = {
		_version: '2.0.0',
		_songName: 'Menu',
		_songSubName: '',
		_songAuthorName: '',
		_levelAuthorName: '',
		_beatsPerMinute: 120,
		_songTimeOffset: 0,
		_shuffle: 0,
		_shufflePeriod: 0.5,
		_previewStartTime: 0,
		_previewDuration: 0,
		_songFilename: '',
		_coverImageFilename: '',
		_environmentName: environmentName || 'DefaultEnvironment',
		_allDirectionsEnvironmentName: 'GlassDesertEnvironment',
		_difficultyBeatmapSets: [{_beatmapCharacteristicName: 'Standard', _difficultyBeatmaps: [{_difficulty: 'ExpertPlus', _difficultyRank: 9, _beatmapFilename: MENU_DIFFICULTY_FILE, _noteJumpMovementSpeed: 16, _noteJumpStartBeatOffset: 0}]}],
	};
	const difficulty = {_version: '2.6.0', _notes: [], _obstacles: [], _events: [], _waypoints: []};
	const replayInfo = {
		version: 'live-menu',
		gameVersion: '1.40.0',
		timestamp: '0',
		playerID: String(player.id || ''),
		playerName: String(player.name || ''),
		platform: 'steam',
		trackingSystem: '',
		hmd: '',
		controller: '',
		hash: 'menu',
		songName: 'Menu',
		mapper: '',
		difficulty: 'ExpertPlus',
		score: 0,
		mode: 'Standard',
		environment: environmentName || '',
		modifiers: '',
		jumpDistance: 0,
		leftHanded: false,
		height: 1.7,
		startTime: 0,
		failTime: 0,
		speed: 0,
	};
	return {info: enc.encode(JSON.stringify(info)), difficulty: enc.encode(JSON.stringify(difficulty)), replayInfo, infoBytes: encodeInfo(replayInfo)};
}

// A copy with the times on the menu's own clock: the streamer's realtime seconds less `t0`, plus 1 (a replay drops frames
// at time 0).
export function rebaseFrames(records, t0) {
	const out = records.slice();
	const v = new DataView(out.buffer, out.byteOffset, out.byteLength);
	for (let p = 0; p + FRAME_SIZE <= out.byteLength; p += FRAME_SIZE) v.setFloat32(p, v.getFloat32(p, true) - t0 + 1, true);
	return out;
}

export function recordingMap(summary) {
	const i = summary && summary.info;
	if (!i || !i.hash) return null;
	return {hash: String(i.hash).toLowerCase(), mode: i.mode || 'Standard', difficulty: i.difficulty || 'ExpertPlus', jumpDistance: i.jumpDistance || 0};
}

// The same map and difficulty (a restart: the player may keep the map: a staged switch).
export function sameRecordingMap(a, b) {
	const x = recordingMap(a);
	const y = recordingMap(b);
	return !!(x && y && x.hash.slice(0, 40) === y.hash.slice(0, 40) && x.mode === y.mode && x.difficulty === y.difficulty);
}

// The prefetch key of an upNext's map (PROTOCOL 1.7).
export function upNextKey(u) {
	if (!u || !u.hash) return null;
	return `${String(u.hash).slice(0, 40).toLowerCase()}|${u.mode || 'Standard'}|${u.difficulty || ''}`;
}

// PROTOCOL 1.7: the same hash, mode and difficulty; an upNext without a difficulty matches any of the map's.
export function upNextMatches(u, summary) {
	const r = recordingMap(summary);
	if (!u || !u.hash || !r) return false;
	if (String(u.hash).slice(0, 40).toLowerCase() !== r.hash.slice(0, 40)) return false;
	if ((u.mode || 'Standard') !== r.mode) return false;
	return !u.difficulty || u.difficulty === r.difficulty;
}

// startsAt / now: server ms
export function countdownText(startsAt, now) {
	if (typeof startsAt !== 'number' || !isFinite(startsAt)) return '';
	const s = Math.ceil((startsAt - now) / 1000);
	if (s <= 0) return 'Starting…';
	return `in ${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}
