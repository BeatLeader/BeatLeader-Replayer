// TA live: binary ReplayStreamPacket messages on /live/u/<player id>. The schema is kept in protocols/.
// This adapter uses the existing Rust live feeds; it never rebuilds a whole BSOR file on each chunk.
import {decode} from './protobuf.js';
import {TA_LIVE} from './ta-schema.js';
import {encodeInfo, liveStep, backoffMs} from './live-protocol.js';
import {frameBytes, eventSections, bsorPlatform, bsorModifiers} from './replay-bytes.js';

export const TA_SOCKET = 'wss://server.tournamentassistant.net:8676';
const difficulties = {1: 'Easy', 3: 'Normal', 5: 'Hard', 7: 'Expert', 9: 'ExpertPlus'};

export function taSocketUrl(playerId, base = TA_SOCKET) {
	const url = new URL(base);
	if (!['ws:', 'wss:'].includes(url.protocol)) throw new Error('TA socket must use ws: or wss:');
	url.pathname = url.pathname.replace(/\/$/, '') + '/live/u/' + encodeURIComponent(playerId);
	return url.href;
}

export function taStartInfo(start, playerId) {
	const b = start.beatmap || {};
	const m = start.replayMetadata || {};
	const p = start.player || {};
	const hash = (b.mapHash || m.levelId || b.levelId || '').replace(/^custom_level_/i, '').slice(0, 40);
	if (!/^[0-9a-f]{40}$/i.test(hash)) throw new Error('TA start packet has no BeatSaver hash');
	if (start.protocolVersion > 1) throw new Error(`unsupported TA live version ${start.protocolVersion}`);
	return {
		version: m.replayVersion || 'TA live', gameVersion: m.gameVersion || p.gameVersion,
		timestamp: String(Math.floor(Number(start.serverStartTimeUnixMs || start.clientStartTimeUnixMs) / 1000)),
		playerID: p.playerId || playerId, playerName: p.playerId || playerId,
		platform: bsorPlatform(({1: 'steam', 2: 'oculuspc', 3: 'oculus'}[p.platform]) || m.platform),
		hash, songName: '', mapper: '', difficulty: b.difficultyName || difficulties[b.difficulty || m.difficulty] || 'ExpertPlus',
		mode: (b.characteristic || m.characteristic || 'Standard').replace(/^Solo/i, ''), environment: m.environment || '',
		modifiers: bsorModifiers(b.modifiers && b.modifiers.length ? b.modifiers : m.modifiers),
		jumpDistance: m.jumpDistance || 0, leftHanded: !!m.leftHanded, height: m.initialHeight || 1.7,
		// BSOR's speed is the practice speed; TA streams carry no practice settings, so the modifiers decide.
		startTime: 0, failTime: 0, speed: 0, score: 0,
	};
}

export function taChunkRecords(chunk) {
	const e = chunk.events || {};
	const frames = (e.poseFrames || []).filter(f => Number.isFinite(f.timeSeconds)).map(f => ({time: f.timeSeconds, fps: f.fps, head: f.head, left: f.left, right: f.right}));
	const notes = (e.noteEvents || []).filter(n => n.eventType >= 1 && n.eventType <= 4).map(n => ({
		time: n.timeSeconds, kind: n.eventType,
		note: {...n.noteId, time: n.noteId && n.noteId.timeSeconds},
		cut: {...n, saberTypeOk: n.saberType === n.noteId?.colorType, speedOk: true},
	}));
	const heights = (e.heightEvents || []).map(h => ({height: h.height, time: h.timeSeconds}));
	const pauses = (e.pauseEvents || []).filter(p => Number.isFinite(p.timeSeconds));
	return {frames, bytes: frameBytes(frames), sections: eventSections({notes, heights}).filter(b => new DataView(b.buffer).getUint32(1, true) > 0), pauses};
}

export class TaLiveView {
	constructor(page, {socket = TA_SOCKET, delay = 1.5} = {}) {
		this.page = page;
		this.base = socket;
		this.delay = delay;
		this.active = false;
		this.status = 'waiting';
		this.attempt = 0;
		this.following = true;
		this.holding = false;
		this.userPaused = false;
		this.l = null;
		this.queue = Promise.resolve();
	}

	start(playerId) {
		this.playerId = playerId;
		this.active = true;
		this.connect();
	}

	connect() {
		if (!this.active) return;
		this.status = 'connecting';
		let socket;
		try { socket = new WebSocket(taSocketUrl(this.playerId, this.base)); }
		catch (e) { this.reconnect(e); return; }
		this.socket = socket;
		socket.binaryType = 'arraybuffer';
		socket.onopen = () => { this.status = 'waiting'; this.attempt = 0; };
		socket.onmessage = event => {
			// Message tasks stay ordered even if a future adapter needs asynchronous decoding.
			this.queue = this.queue.then(() => {
				if (!this.active || socket !== this.socket) return;
				if (!(event.data instanceof ArrayBuffer)) throw new Error('TA live expected a binary packet');
				this.packet(decode(TA_LIVE, 'ReplayStreamPacket', new Uint8Array(event.data)));
			}).catch(e => { this.status = 'error'; this.error = String(e.message || e); });
		};
		socket.onclose = () => { if (this.active && socket === this.socket) this.reconnect(); };
		socket.onerror = () => socket.close();
	}

	reconnect(error) {
		this.status = 'reconnecting';
		if (error) this.error = String(error.message || error);
		clearTimeout(this.retry);
		this.retry = setTimeout(() => this.connect(), backoffMs(this.attempt++));
	}

	packet(packet) {
		const target = packet.playerId || packet.start?.player?.playerId;
		if (target && target !== this.playerId) return;
		if (packet.start) {
			// A reconnect can repeat the start and all chunks. Keep our cursor when it names the same stream.
			if (packet.streamId === this.streamId && this.l) return;
			this.streamId = packet.streamId;
			this.sequence = -1;
			this.first = null;
			this.edge = null;
			this.ended = false;
			this.holding = false;
			this.following = true;
			this.pauseEvents = [];
			this.info = taStartInfo(packet.start, this.playerId);
			this.status = 'loading';
			this.l = this.page.newLoad(loader => {
				loader.loadLive({id: this.streamId, info: this.info});
				loader.player.live_info(encodeInfo(this.info));
				loader.liveInfo();
			}, {live: () => ({kind: 'ta', startAt: () => Math.max(this.first || 0, (this.edge || 0) - this.delay)})});
			this.l.gesture = true;
			const metadata = packet.start.replayMetadata;
			if (metadata && this.l.loader.hooks.recorded) this.l.loader.hooks.recorded({colors: {saberA: metadata.leftSaberColor, saberB: metadata.rightSaberColor}});
			return;
		}
		const l = this.l;
		if (!l || packet.streamId !== this.streamId || l !== this.page.load()) return;
		const body = packet.chunk || packet.end;
		if (!body) return;
		const sequence = body.cursor?.sequence;
		if (sequence > 0 && sequence <= this.sequence) return;
		if (sequence > 0) this.sequence = sequence;
		if (packet.chunk) {
			const records = taChunkRecords(packet.chunk);
			if (records.frames.length) {
				if (this.first === null) this.first = records.frames[0].time;
				const edge = l.loader.player.replay_frames(records.bytes);
				if (edge >= 0) this.edge = edge;
			}
			for (const section of records.sections) l.loader.player.live_events(section);
			this.pauseEvents.push(...records.pauses);
			this.pauseEvents.sort((a, b) => a.timeSeconds - b.timeSeconds);
			if (this.first !== null && this.edge - this.first >= this.delay) l.loader.liveReady();
			this.status = l.started ? 'watching' : 'buffering';
		} else {
			this.ended = true;
			this.info.score = packet.end.score?.score || 0;
			const completion = packet.end.completion;
			const failTime = completion === 2 ? Number(packet.end.cursor?.songTimeMs || 0) / 1000 : 0;
			l.loader.player.live_end_info(encodeInfo({...this.info, failTime}), ({1: 1, 2: 2, 3: 4, 4: 0})[completion] || 0, failTime);
			l.loader.liveEnd();
		}
	}

	frame(t) {
		const l = this.l;
		if (!l || l !== this.page.load()) return;
		if (l.session && l.loader.player.live_apply(t, 0.1)) this.page.hitSoundsRefresh();
		if (!l.started || this.userPaused) return;
		let paused = false;
		for (const event of this.pauseEvents) {
			if (event.timeSeconds > t + 0.02) break;
			paused = event.paused;
		}
		const step = paused && !this.ended ? {action: 'hold'} : liveStep({t, edge: this.edge, finished: this.ended, following: this.following, holding: this.holding, delay: this.delay});
		if (step.action === 'hold') { this.holding = true; if (this.page.song.playing) this.page.song.pause(); }
		else if (step.action === 'resume') { this.holding = false; this.page.song.resume(); }
		else if (step.action === 'seek') { this.page.seek(step.to); this.following = true; }
	}

	clampSeek(t) { return Math.max(this.first || 0, Math.min(this.edge === null ? t : this.edge, t)); }
	seeked() { this.following = false; }
	shows(id) { return id === this.playerId; }
	togglePlay() {
		this.userPaused = !this.userPaused;
		if (this.userPaused) this.page.song.pause();
		else if (!this.holding) this.page.song.resume();
		return true;
	}
	goLive() {
		this.userPaused = false;
		if (this.edge !== null) this.page.seek(Math.max(this.first || 0, this.edge - this.delay));
		this.following = true;
	}
	holdText() { return this.holding && !this.userPaused ? 'Buffering TA live replay' : null; }
	loadingText() { return this.error || `${this.status} TA live replay`; }
	stop() {
		this.active = false;
		clearTimeout(this.retry);
		if (this.socket) { this.socket.onclose = null; this.socket.close(); }
		this.page.song.pause();
	}
}
