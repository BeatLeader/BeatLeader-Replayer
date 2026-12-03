// The page's client of BeatLeader's live streaming server, protocol v2 (BeatLeader-Replay-Sockets PROTOCOL.md): one
// connection to a channel's viewer endpoint. A changed `state.epoch` means the server restarted (seq from 0, the chat
// history gone, the recording copy dropped). Pings every 15 s give the server's clock and a heartbeat (25 s without a
// message: reconnect). Commands carry a requestId: a promise of the direct reply (an `error` rejects with {code, error,
// retryAfter}). Server messages are dispatched by `type`; binary ones as 'menu' or 'recordingBytes'. No DOM.

import {RecordingMirror, ClockOffset, CommandBudget, backoffMs, SECTION} from './live-protocol.js';

const PING_MS = 15000;
const DEAD_MS = 25000;
const REQUEST_TIMEOUT_MS = 20000;
// the server's rule for a join's playerId
const PLAYER_ID = /^[A-Za-z0-9_-]{1,32}$/;

export class LiveSocket {
	// `WebSocketImpl`, `now`, `timers`, `random`: the tests' stand-ins
	constructor({url, playerId, stream = true, WebSocketImpl = globalThis.WebSocket, now = () => Date.now(), timers = globalThis, random = Math.random} = {}) {
		this.url = url;
		this.playerId = String(playerId);
		this.stream = stream;
		this.WS = WebSocketImpl;
		this.now = now;
		this.timers = timers;
		this.random = random;
		this.handlers = new Map();
		this.mirror = new RecordingMirror();
		this.clock = new ClockOffset();
		this.budget = new CommandBudget();
		this.queue = [];
		this.pending = new Map();
		this.nextId = 0;
		this.ws = null;
		this.open = false;
		this.joined = false;
		this.stopped = false;
		// a refused join (forbidden, bad_request): no reconnect
		this.final = null;
		this.attempt = 0;
		this.epoch = null;
		this.state = null;
		// lastChatSeq: chatHistory's afterSeq after a reconnect
		this.lastSeq = 0;
		this.lastChatSeq = 0;
		this.connects = 0;
		this.lastMessageAt = 0;
		this.retryTimer = null;
		this.pingTimer = null;
		this.queueTimer = null;
		this.stats = {binary: 0, recordingBytes: 0, menuMessages: 0, dumps: 0, resumes: 0, reconnects: 0, droppedBeforeHeader: 0};
	}

	on(type, fn) {
		if (!this.handlers.has(type)) this.handlers.set(type, new Set());
		this.handlers.get(type).add(fn);
		return () => this.handlers.get(type).delete(fn);
	}

	emit(type, ...args) {
		for (const fn of this.handlers.get(type) || []) {
			try {
				fn(...args);
			} catch (e) {
				console.warn(`[live] ${type} handler`, e);
			}
		}
	}

	start() {
		this.stopped = false;
		this.connect();
	}

	// For good: nothing retried, the pending requests rejected.
	stop() {
		this.stopped = true;
		this.timers.clearTimeout(this.retryTimer);
		this.timers.clearTimeout(this.queueTimer);
		this.timers.clearInterval(this.pingTimer);
		this.rejectAll({code: 'closed', error: 'The page left the stream'});
		if (this.ws) {
			try {
				this.ws.close(1000, 'leave');
			} catch (e) {}
		}
		this.ws = null;
		this.open = false;
		this.joined = false;
	}

	connect() {
		if (this.stopped || this.final) return;
		this.connects++;
		let ws;
		try {
			ws = new this.WS(this.url);
		} catch (e) {
			this.closed(ws, {code: 0, reason: String(e)});
			return;
		}
		this.ws = ws;
		ws.binaryType = 'arraybuffer';
		ws.onopen = () => {
			if (ws !== this.ws) return;
			this.open = true;
			this.lastMessageAt = this.now();
			this.emit('open', {reconnect: this.connects > 1});
			// the state reply is handled as it arrives (message)
			this.send({action: 'join', playerId: this.playerId, stream: this.stream}, 'join').catch(e => this.joinFailed(e));
			this.timers.clearInterval(this.pingTimer);
			this.pingTimer = this.timers.setInterval(() => this.tick(), PING_MS / 3);
		};
		ws.onmessage = e => {
			if (ws !== this.ws) return;
			this.lastMessageAt = this.now();
			if (typeof e.data === 'string') this.message(e.data);
			else this.binary(new Uint8Array(e.data));
		};
		ws.onclose = e => this.closed(ws, e);
		ws.onerror = () => {};
	}

	tick() {
		if (!this.open) return;
		const now = this.now();
		if (now - this.lastMessageAt > DEAD_MS) {
			try {
				this.ws.close(4000, 'no message');
			} catch (e) {}
			this.closed(this.ws, {code: 4000, reason: 'no message for ' + DEAD_MS + ' ms'});
			return;
		}
		if (!this.lastPingAt || now - this.lastPingAt >= PING_MS) this.ping();
	}

	ping() {
		const sent = this.now();
		this.lastPingAt = sent;
		this.send({action: 'ping'}, 'ping').then(
			msg => {
				if (typeof msg.ts === 'number') this.clock.add(sent, this.now(), msg.ts);
			},
			() => {}
		);
	}

	serverNow() {
		return this.now() + this.clock.offset;
	}

	closed(ws, e) {
		if (ws && ws !== this.ws) return;
		const was = this.open;
		this.open = false;
		this.joined = false;
		this.ws = null;
		this.timers.clearInterval(this.pingTimer);
		this.rejectAll({code: 'closed', error: 'The connection closed'});
		// the mirror stays (a reconnect resumes it); a getReplay never answered is asked again
		this.mirror.awaiting = 0;
		this.mirror.dumpAt = null;
		const retry = !this.stopped && !this.final;
		const inMs = retry ? backoffMs(this.attempt++, this.random()) : null;
		this.emit('close', {code: e && e.code, reason: e && e.reason, wasOpen: was, retry, inMs});
		if (retry) {
			this.stats.reconnects++;
			this.timers.clearTimeout(this.retryTimer);
			this.retryTimer = this.timers.setTimeout(() => this.connect(), inMs);
		}
	}

	// PROTOCOL §1.1: a join's playerId may be an alias or a linked account id; the server answers with the main id
	// (state.playerId, a refused join's error too), which later joins name.
	resolve(id) {
		const s = id === undefined || id === null ? '' : String(id);
		if (!PLAYER_ID.test(s) || s === this.playerId) return;
		const requested = this.playerId;
		this.playerId = s;
		this.emit('resolved', {playerId: s, requested});
	}

	joinedState(msg) {
		this.resolve(msg.playerId);
		const fresh = this.epoch !== null && msg.epoch !== undefined && msg.epoch !== this.epoch;
		const reconnect = this.connects > 1;
		if (msg.epoch !== undefined) this.epoch = msg.epoch;
		if (fresh) {
			this.lastSeq = 0;
			this.lastChatSeq = 0;
		}
		this.attempt = 0;
		this.joined = true;
		this.state = msg;
		if (typeof msg.seq === 'number') this.lastSeq = Math.max(this.lastSeq, msg.seq);
		const rec = msg.channel && msg.channel.recording;
		this.mirror.joined(rec, fresh);
		this.emit('state', msg, {reconnect, fresh});
		// while a map plays, or resuming what we hold
		if (rec && (msg.channel.activity === 'map' || (this.mirror.rec && this.mirror.rec.length > 0))) this.fetchRecording();
	}

	joinFailed(e) {
		if (e && (e.code === 'forbidden' || e.code === 'bad_request')) {
			this.resolve(e.playerId);
			this.final = e;
			this.emit('refused', e);
			try {
				this.ws.close(1000, 'refused');
			} catch (x) {}
			return;
		}
		if (e && e.code === 'closed') return;
		this.emit('error', e);
	}

	// getReplay from what the mirror holds (or whole); a rate limit waits its retryAfter.
	fetchRecording() {
		if (!this.joined) return;
		const req = this.mirror.resumeRequest();
		if (req.fromOffset) this.stats.resumes++;
		else this.stats.dumps++;
		// the header is merged as it arrives, before the dump that follows it (message)
		this.send({action: 'getReplay', ...req}, 'replay').then(
			msg => {
				if (!msg.length) this.emit('recordingBytes', 'header');
			},
			e => {
				this.mirror.awaiting = Math.max(0, this.mirror.awaiting - 1);
				if (e && e.code === 'rate_limited' && this.joined) this.timers.setTimeout(() => this.fetchRecording(), Math.max(1, e.retryAfter || 2) * 1000);
				else if (e && e.code !== 'closed') this.emit('error', e);
			}
		);
	}

	message(text) {
		let msg;
		try {
			msg = JSON.parse(text);
		} catch (e) {
			return;
		}
		if (!msg || typeof msg !== 'object') return;
		if (typeof msg.seq === 'number' && msg.type !== 'state') this.lastSeq = Math.max(this.lastSeq, msg.seq);
		if (msg.type === 'chat' && msg.message && typeof msg.message.seq === 'number') this.lastChatSeq = Math.max(this.lastChatSeq, msg.message.seq);
		if (msg.type === 'recording') {
			if (msg.event === 'started') this.mirror.started(msg.recording);
			else if (msg.event === 'ended') this.mirror.ended(msg.recording);
		}
		if (msg.type === 'replay') this.mirror.header(msg);
		const waiting = msg.requestId !== undefined && this.pending.get(msg.requestId);
		if (waiting) {
			this.pending.delete(msg.requestId);
			this.timers.clearTimeout(waiting.timer);
			if (msg.type === 'error') waiting.reject(msg);
			else waiting.resolve(msg);
		}
		// joinedState dispatches 'state' itself
		if (msg.type === 'state') return this.joinedState(msg);
		if (msg.type === 'error' && !waiting) this.emit('error', msg);
		if (msg.type) this.emit(msg.type, msg);
	}

	binary(bytes) {
		this.stats.binary++;
		if (bytes[0] === SECTION.menu) {
			this.stats.menuMessages++;
			this.emit('menu', bytes);
			return;
		}
		const how = this.mirror.binary(bytes);
		if (how === 'dropped') return;
		if (how === 'pending') this.stats.droppedBeforeHeader++;
		this.stats.recordingBytes += bytes.byteLength;
		this.emit('recordingBytes', how);
	}

	// `kind` names the requestId; resolves with the direct reply.
	send(fields, kind = fields.action) {
		const requestId = `${kind}-${++this.nextId}`;
		return new Promise((resolve, reject) => {
			const timer = this.timers.setTimeout(() => {
				if (this.pending.delete(requestId)) reject({code: 'timeout', error: 'No answer'});
			}, REQUEST_TIMEOUT_MS);
			this.pending.set(requestId, {resolve, reject, timer});
			this.queue.push(JSON.stringify({...fields, requestId}));
			this.flushQueue();
		});
	}

	flushQueue() {
		this.timers.clearTimeout(this.queueTimer);
		while (this.queue.length && this.open) {
			const wait = this.budget.wait(this.now());
			if (wait > 0) {
				this.queueTimer = this.timers.setTimeout(() => this.flushQueue(), wait);
				return;
			}
			this.budget.use(this.now());
			const text = this.queue.shift();
			try {
				this.ws.send(text);
			} catch (e) {
				this.queue.unshift(text);
				return;
			}
		}
	}

	// A channel command (chat, votes, moderation) once joined.
	command(action, fields = {}) {
		if (!this.joined) return Promise.reject({code: 'not_joined', error: 'Not connected to the stream'});
		return this.send({action, ...fields});
	}

	rejectAll(err) {
		for (const [id, w] of this.pending) {
			this.timers.clearTimeout(w.timer);
			w.reject(err);
			this.pending.delete(id);
		}
		this.queue = [];
	}
}
