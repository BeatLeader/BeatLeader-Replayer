// Watching a player live (?live=<playerId>): BeatLeader's live streaming (live-socket.js) shown with the replay player.
//   - map: the channel's recording plays as a growing replay `delay` behind its newest frame, the song in sync: held at
//     the edge (no frames: a pause, a slow link), caught up when far behind, seekable back; Go live returns to the edge.
//   - menu: the streamer's head and hands as an open-ended replay of a stand-in empty map.
//   - offline / private / friends-only / no such player: a card.
// One timeline at one delay: every phase (a recording, the menu movement between two) plays from its own first frame
// once the phase before it reached its last one. The next phase is staged beside the one that plays and swapped in on
// one frame; the menu after a map plays in the announced next map's environment (live-upnext.js), so that map stages in
// the environment loaded. A phase in another environment loads unstaged with the canvas kept.

import {LiveSocket} from './live-socket.js';
import {ChatPanel} from './live-chat-ui.js';
import {UpNext} from './live-upnext.js';
import {walkSections, playerCalls, liveSocketUrl, liveStep, menuMap, rebaseFrames, sameRecordingMap, upNextMatches, SECTION, MENU_DIFFICULTY_FILE, END_TYPES} from './live-protocol.js';
import {getApiUrl, net} from './net.js';

// s behind the newest frame (?liveDelay=), the menu's too
const DEFAULT_DELAY = 2;
// s of frames a menu or a staged next map needs before it can be set up
const MENU_READY = 0.35;
const STAGE_READY = 0.3;
// The received events go into the session when the song time is this near the earliest of them (s): each apply sets the
// level up again (Player.live_apply), so a small lead applies less often.
const APPLY_LEAD = 0.35;
// ms the pill says a map ended
const END_LINGER_MS = 3000;
// s: a seek within this of the delay behind the edge follows it
const FOLLOW_SLACK = 0.75;
// s: a phase within this of its last frame has ended (the live clock holds there)
const END_SLACK = 0.3;
// ms a join between maps waits for the announced map's environment before the menu loads without it
const JOIN_ENV_WAIT_MS = 1500;
// ms after its turn a staged next phase not made loads unstaged instead
const STAGE_GIVE_UP_MS = 6000;

const STATUS_TEXT = {
	MainMenu: 'In the main menu',
	SoloSongSelection: 'Picking a song',
	MultiplayerLobby: 'In a multiplayer lobby',
	Campaign: 'In the campaign',
	online: 'In the menu',
	startedMap: 'Starting a map',
	paused: 'Paused',
	resumed: 'Playing',
	playing: 'Playing',
	offline: 'Offline',
};

function esc(s) {
	return String(s == null ? '' : s).replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]);
}

// The recording's sections into one load's player, in order (`carry`: a section cut at a message's end).
export class LiveFeed {
	constructor(load, recordingId, ready) {
		this.load = load;
		this.recordingId = recordingId;
		// s of frames the load needs to start
		this.ready = ready;
		this.received = 0;
		this.carry = null;
		this.firstTime = null;
		this.lastTime = null;
		this.info = null;
		this.end = null;
		this.ended = false;
		this.calls = 0;
		this.events = 0;
		this.frames = 0;
	}

	get player() {
		return this.load.loader.player;
	}

	push(bytes, from) {
		if (from + bytes.byteLength <= this.received) return;
		if (from < this.received) bytes = bytes.subarray(this.received - from);
		this.received += bytes.byteLength;
		let all = bytes;
		if (this.carry) {
			all = new Uint8Array(this.carry.byteLength + bytes.byteLength);
			all.set(this.carry);
			all.set(bytes, this.carry.byteLength);
			this.carry = null;
		}
		const {sections, used} = walkSections(all);
		if (used < all.byteLength) this.carry = all.slice(used);
		const loader = this.load.loader;
		for (const c of playerCalls(all, sections)) {
			this.calls++;
			if (c.kind === 'info') {
				this.info = c.info;
				this.player.live_info(c.bytes);
				loader.liveInfo();
			} else if (c.kind === 'frames') {
				const last = this.player.replay_frames(c.bytes);
				this.frames += c.count;
				if (this.firstTime === null) this.firstTime = c.bytes.byteLength >= 4 ? new DataView(c.bytes.buffer, c.bytes.byteOffset).getFloat32(0, true) : last;
				if (last >= 0) this.lastTime = last;
			} else if (c.kind === 'events') {
				this.events += this.player.live_events(c.bytes);
			} else if (c.kind === 'end') {
				this.end = {endType: END_TYPES[c.endType] || 'Unknown', failTime: c.failTime, shouldUpload: c.shouldUpload, info: c.info};
				this.player.live_end_info(c.bytes, c.endType, c.failTime);
				if (this.load.replayInfo && c.failTime > 0) this.load.replayInfo.failTime = c.failTime;
			}
		}
		if (this.info && this.lastTime !== null && this.firstTime !== null && (this.lastTime - this.firstTime >= this.ready || this.ended)) loader.liveReady();
	}

	finish() {
		if (this.ended) return;
		this.ended = true;
		this.load.loader.liveEnd();
	}
}

// The menu movement into a menu load's player, times on the menu's own clock (the first frame's raw time + 1 s).
class MenuFeed {
	constructor(load) {
		this.load = load;
		this.t0 = null;
		this.lastRaw = null;
		this.firstTime = null;
		this.lastTime = null;
		this.messages = 0;
	}

	// false: the streamer's clock went back (the game restarted): a new menu load
	push(bytes) {
		const {sections} = walkSections(bytes);
		for (const s of sections) {
			if (s.type !== SECTION.menu || !s.count) continue;
			if (this.lastRaw !== null && s.firstTime < this.lastRaw - 5) return false;
			if (this.t0 === null) this.t0 = s.firstTime;
			this.lastRaw = s.lastTime;
			const last = this.load.loader.player.replay_frames(rebaseFrames(bytes.subarray(s.records, s.end), this.t0));
			this.messages++;
			if (this.firstTime === null) this.firstTime = s.firstTime - this.t0 + 1;
			if (last >= 0) this.lastTime = last;
		}
		if (this.lastTime !== null && this.lastTime - this.firstTime >= MENU_READY) this.load.loader.liveReady();
		return true;
	}
}

export class LiveView {
	// `page` (main.js): {params, settings, player(), song, load(), pending(), newLoad(open, options), seek(t),
	// currentTime(), duration(), notify, hitSoundsRefresh(), mark(name), onLoad(l), loadedEnv(), envOfInfo(bytes, mode,
	// difficulty) -> {scene, pack} (its pack started), packOf(scene)}
	constructor(page) {
		this.page = page;
		const p = page.params;
		this.delay = Math.min(30, Math.max(0.5, parseFloat(p.get('liveDelay')) || DEFAULT_DELAY));
		this.socket = null;
		this.playerId = null;
		this.channel = null;
		this.you = null;
		this.chat = null;
		this.card = null;
		this.following = true;
		this.holding = false;
		this.userPaused = false;
		this.endedAt = null;
		this.endType = null;
		this.lastScene = null;
		this.connection = 'connecting';
		this.profile = null;
		// the intermission: the menu movement since the last recording ended {rec: that recording's id, gen, messages,
		// over: a recording started since}
		this.inter = null;
		// a recording whose map's environment differs from the one loaded: loaded unstaged at its turn
		this.unstaged = null;
		this.stats = {loads: 0, menus: 0, maps: 0, swaps: 0, staged: 0, commits: 0, unstagedLoads: 0, restaged: 0, holds: 0, catchUps: 0, applies: 0, applyMs: [], refused: null, switches: []};
	}

	start(playerId) {
		this.playerId = playerId;
		this.opened = playerId;
		const {url, dev, ignored} = liveSocketUrl(this.page.params);
		if (ignored) console.warn('[live] ?liveSocket= names a host other than localhost / 127.0.0.1 / [::1]: the BeatLeader server is used');
		this.dev = dev;
		this.url = url;
		this.makeUi();
		this.showCard('connecting');
		this.fetchProfile();
		const s = (this.socket = new LiveSocket({url, playerId, stream: true}));
		this.upNext = new UpNext(this);
		s.on('state', (m, x) => this.onState(m, x));
		s.on('status', m => this.onStatus(m));
		s.on('recording', m => this.onRecording(m));
		s.on('map', m => {
			if (this.channel) this.channel.map = m.map;
		});
		s.on('viewers', m => {
			if (this.channel) this.channel.viewers = m.count;
			this.render();
		});
		s.on('you', m => {
			this.you = m.you;
			this.render();
		});
		s.on('upNext', m => {
			if (this.channel) this.channel.upNext = m.upNext;
			this.upNext.set(m.upNext);
			this.render();
		});
		s.on('recordingBytes', () => this.pull());
		s.on('menu', bytes => this.onMenu(bytes));
		s.on('refused', e => this.onRefused(e));
		s.on('resolved', r => this.onResolved(r));
		// ?stream=1: no panel drawn; a phone-sized page: closed at first
		this.chat = new ChatPanel(this, {stream: this.page.params.get('stream') === '1', phone: window.matchMedia ? window.matchMedia('(max-width: 640px)').matches : false});
		s.on('open', () => {
			this.connection = 'open';
			this.render();
		});
		s.on('close', e => {
			this.connection = e.retry ? 'reconnecting' : 'closed';
			this.render();
		});
		s.start();
	}

	// For good (the page left the live view): the socket closed, no more loads, the view's UI removed.
	stop() {
		this.stopped = true;
		clearTimeout(this.joinWait);
		this.joinWait = null;
		if (this.socket) this.socket.stop();
		if (this.chat) this.chat.destroy();
		if (this.upNext) this.upNext.destroy();
		if (this.pill) this.pill.remove();
		if (this.cardEl) this.cardEl.remove();
		this.pill = null;
		document.documentElement.classList.remove('live', 'liveMenu');
	}

	// The channel this view shows: the id it was opened with or the main id that alias resolved to (any case).
	shows(id) {
		const x = String(id).toLowerCase();
		return x === String(this.playerId).toLowerCase() || x === String(this.opened).toLowerCase();
	}

	// the name and avatar for a refused join; a 404: no such player
	fetchProfile() {
		const id = this.playerId;
		fetch(net(`${getApiUrl()}/player/${encodeURIComponent(id)}?stats=false`))
			.then(r => (r.status === 404 ? {missing: true} : r.ok ? r.json() : null))
			.then(p => {
				// an alias the server resolved since: the resolved id's profile is asked for
				if (id !== this.playerId) return;
				this.profile = p;
				if (this.card && this.card.kind === 'offline' && p && p.missing && this.name === this.playerId) this.card.kind = 'missing';
				this.render();
			})
			.catch(() => {});
	}

	get name() {
		return (this.channel && this.channel.name) || (this.profile && this.profile.name) || this.playerId;
	}

	newInter(rec = null, messages = []) {
		return {rec, gen: this.socket.mirror.generation, messages, over: false};
	}

	onState(msg, how = {}) {
		this.channel = msg.channel;
		this.you = msg.you;
		this.connection = 'joined';
		// the server restarted: the recording that plays is gone from it (ids start over): it plays to its end
		const l = this.page.load();
		if (how.fresh && l && l.live && l.live.feed && !l.live.feed.ended) l.live.feed.finish();
		this.upNext.set(msg.channel ? msg.channel.upNext : null);
		// joined between maps: the intermission starts now
		if (msg.channel && msg.channel.activity === 'menu' && !this.inter) this.inter = {...this.newInter(msg.channel.recording ? msg.channel.recording.id : null), joined: true};
		this.showActivity(true);
		this.render();
	}

	onStatus(m) {
		if (!this.channel) return;
		this.channel.status = m.status;
		const was = this.channel.activity;
		this.channel.activity = m.activity;
		this.channel.online = m.activity !== 'offline';
		if (was !== m.activity) this.showActivity(false);
		this.render();
	}

	onRecording(m) {
		if (!this.channel) return;
		this.channel.recording = m.recording;
		if (m.event === 'started') {
			this.channel.activity = 'map';
			this.channel.map = null;
			if (this.inter) this.inter.over = true;
			this.stats.switches.push({at: Math.round(performance.now()), event: 'started', rec: m.recording && m.recording.id});
			this.showActivity(false);
		} else if (m.event === 'ended') {
			const l = this.page.load();
			const p = this.page.pending();
			for (const x of [l, p]) {
				if (x && x.live && x.live.feed && this.isCurrent(x, m.recording)) {
					// the bytes before `ended` first (the 99 section came right before it)
					this.pull();
					x.live.feed.finish();
					if (x.live.feed.end === null) x.live.endType = m.recording.endType || 'Unknown';
				}
			}
			this.inter = this.newInter(m.recording ? m.recording.id : null);
			this.stats.switches.push({at: Math.round(performance.now()), event: 'ended', rec: m.recording && m.recording.id});
			this.plan();
		}
		this.render();
	}

	// PROTOCOL §1.1: ?live= named an alias or a linked account id; the view and the URL follow the main id.
	onResolved({playerId, requested}) {
		this.playerId = playerId;
		this.stats.resolved = {from: requested, to: playerId};
		this.profile = null;
		this.fetchProfile();
		try {
			const search = location.search.replace(/([?&])live=[^&#]*/, (m, sep) => `${sep}live=${encodeURIComponent(playerId)}`);
			if (search !== location.search) history.replaceState(history.state, '', location.pathname + search + location.hash);
		} catch (e) {}
		this.render();
	}

	onRefused(e) {
		this.stats.refused = e.code + ': ' + (e.error || '');
		const text = String(e.error || '');
		this.showCard(/private/i.test(text) ? 'private' : /friend/i.test(text) ? 'friends' : /authenticat|log ?in/i.test(text) ? 'login' : 'refused', text);
	}

	// Kept for the intermission (a later menu load plays it from its first frame) and fed to the menu load that plays or
	// is staged.
	onMenu(bytes) {
		// menu movement only comes between maps: after a recording started, more of it is a new intermission
		if (!this.inter || this.inter.over) this.inter = this.newInter();
		this.inter.messages.push(bytes);
		for (const l of [this.page.load(), this.page.pending()]) {
			if (!l || !l.live || l.live.kind !== 'menu' || !l.live.menu || l.live.inter !== this.inter) continue;
			if (!l.live.menu.push(bytes) && l === this.page.load()) {
				this.inter = this.newInter(null, [bytes]);
				this.menuLoad({from: 'live'});
				return;
			}
		}
		this.plan();
	}

	pull() {
		const t = this.socket.mirror.take();
		if (!t) return;
		for (const l of [this.page.load(), this.page.pending()]) {
			// the same id after a server restart is another recording (another generation)
			if (!l || !l.live || !l.live.feed || l.live.recordingId !== t.id || l.live.generation !== t.generation) continue;
			try {
				l.live.feed.push(t.bytes, t.from);
			} catch (e) {
				console.warn('[live] the recording does not read', e);
			}
			return;
		}
	}

	// The channel's activity in the view. A map playing on is not interrupted: its end takes the view on (frame).
	showActivity(joined) {
		const c = this.channel;
		if (!c) return;
		const l = this.page.load();
		const playing = l && l.live && !l.finished && (l.live.kind === 'menu' || (l.live.feed && !(l.live.feed.ended && !l.session)));
		if (c.activity === 'map' && c.recording && !c.recording.finished) {
			if (l && l.live && l.live.kind === 'map' && this.isCurrent(l, c.recording)) return this.hideCard();
			// a phase plays: the new recording waits for its turn (staged meanwhile)
			if (playing && !joined) return this.plan();
			// watching back an earlier recording: stay; the pill offers the new one
			if (playing && !this.following) return this.render();
			this.hideCard();
			return this.mapLoad(c.recording, {from: 'live'});
		}
		if (l && l.live && l.live.kind === 'map' && !l.finished && l.live.feed && (this.following || joined)) {
			if (!l.live.feed.ended && c.recording && c.recording.id === l.live.recordingId && c.recording.finished) l.live.feed.finish();
			return this.plan();
		}
		if (c.activity === 'menu') {
			this.hideCard();
			if (!(l && l.live && l.live.kind === 'menu')) {
				// joined between maps: the menu in the announced map's environment once its info names it (a moment)
				if (!l && this.upNext.next && !this.upNext.next.scene && !this.joinWait) {
					this.joinWait = setTimeout(() => {
						this.joinWait = null;
						if (!this.page.load()) this.menuLoad({from: 'live'});
					}, JOIN_ENV_WAIT_MS);
					return;
				}
				if (!l) this.menuLoad({from: 'live'});
				else this.plan();
			}
			return;
		}
		if (c.activity === 'offline') {
			if (l && l.live && l.live.kind === 'map' && !l.finished) return;
			this.showCard(this.profile && this.profile.missing && this.name === this.playerId ? 'missing' : 'offline');
		}
	}

	// The announced next map's scene (its prefetch read it), else the last one's.
	menuScene() {
		const n = this.upNext.next;
		return (n && n.scene) || this.lastScene || 'DefaultEnvironment';
	}

	isCurrentAnnounced(next, summary) {
		return !!next && upNextMatches({hash: next.hash, mode: next.mode, difficulty: next.difficulty}, summary);
	}

	// The pack of the load that plays or the staged one (a dropped prefetch keeps it).
	envInUse(pack) {
		return [this.page.load(), this.page.pending()].some(l => l && l.env === pack);
	}

	// The pack a recording's map plays in when known before its load; null: not known.
	packOfRecording(summary) {
		const n = this.upNext.forRecording(next => this.isCurrentAnnounced(next, summary));
		if (n && n.pack) return n.pack;
		const l = this.page.load();
		// a restart: the map that plays
		if (l && l.live && l.live.kind === 'map' && l.live.summary && sameRecordingMap(l.live.summary, summary)) return this.page.loadedEnv();
		return null;
	}

	// The menu movement after map load `l` came (the map ended).
	menuAfter(l) {
		return this.inter && this.inter.rec === l.live.recordingId && this.inter.messages.length && !this.inter.over;
	}

	// Stages the next phase beside the one that plays, while following: the intermission's menu once its movement comes,
	// a newer recording once it started, each only in the environment loaded (else it loads at its turn). Called on every
	// event that may change it.
	plan() {
		// ?swap=0: no staged switch: every next phase loads at its turn
		if (!this.following || !this.channel || this.page.params.get('swap') === '0') return;
		const l = this.page.load();
		if (!l || !l.live || !l.session) return;
		const p = this.page.pending();
		const c = this.channel;
		const loaded = this.page.loadedEnv();
		const newer = c.recording && !c.recording.finished && !this.isCurrent(l, c.recording) ? c.recording : null;
		if (l.live.kind === 'map') {
			const menu = this.menuAfter(l);
			if (newer) return this.stageMap(newer, p, loaded);
			// a menu staged before the announced map's environment was known, in another one, is dropped; the menu then
			// loads in the next map's environment at this map's end (the stream's hold of the last pose covers the load)
			const pack = this.page.packOf(this.menuScene());
			if (p && p.live && p.live.kind === 'menu' && this.page.packOf(p.live.scene) !== pack) {
				this.stats.menuMoved = (this.stats.menuMoved || 0) + 1;
				this.page.dropPending();
				return;
			}
			if (menu && !p && pack === loaded) this.menuLoad({stage: true});
			return;
		}
		if (l.live.kind === 'menu' && newer) this.stageMap(newer, p, loaded);
	}

	// Staged when its map's environment is the one loaded or not known yet (on trust: restage drops it when it is
	// another); one known to be another loads unstaged at its turn.
	stageMap(newer, p, loaded) {
		if (p && p.live && p.live.kind === 'map' && this.isCurrent(p, newer)) return;
		const pack = this.packOfRecording(newer);
		if ((!pack || pack === loaded) && this.unstaged !== newer.id) this.mapLoad(newer, {stage: true});
	}

	// The phase that plays reached its end (following): its last frame drawn, and for the menu no more frames to come.
	// main.js makes a staged next phase then (`due`).
	phaseEnded(l = this.page.load()) {
		if (!l || !l.live || !this.following || !l.started) return false;
		if (l.live.kind === 'map') return !!l.finished;
		const f = l.live.menu;
		if (!this.inter || !this.inter.over || l.live.inter !== this.inter || !f || f.lastTime === null) return false;
		return this.page.currentTime() >= f.lastTime - END_SLACK;
	}

	// `stage`: set up beside the phase that plays; `from`: 'first' (after another phase: its first frame) or 'live' (a
	// join, Go live: `delay` behind its newest frame). Unstaged after a phase that played: the canvas kept. The same map
	// and difficulty as the session that plays (a restart): the player keeps the map.
	mapLoad(summary, {stage = false, from = 'first'} = {}) {
		if (this.stopped) return null;
		const prev = this.page.load();
		const same = !!(prev && prev.live && prev.live.kind === 'map' && prev.session && prev.live.summary && sameRecordingMap(prev.live.summary, summary));
		const keepCanvas = !stage && !!(prev && prev.session && prev.live);
		if (!stage) {
			this.following = true;
			this.userPaused = false;
			this.holding = false;
		}
		this.stats.loads++;
		this.stats.maps++;
		if (same) this.stats.swaps++;
		if (stage) this.stats.staged++;
		else if (keepCanvas) this.stats.unstagedLoads++;
		const map = this.channel && this.channel.map;
		const n = this.upNext.forRecording(next => this.isCurrentAnnounced(next, summary));
		const folder = n && n.folder ? n.folder : undefined;
		const live = l => {
			const staged = l.stage === 'pending';
			return {
				kind: 'map',
				recordingId: summary.id,
				generation: this.socket.mirror.generation,
				summary,
				// from its first frame a few frames are enough: the rest is there or on its way
				feed: new LiveFeed(l, summary.id, staged || from === 'first' ? STAGE_READY : this.delay),
				from: staged ? 'first' : from,
				startAt: () => this.startAt(l),
				due: () => this.phaseEnded(),
				restage: () => this.restage(l, summary),
			};
		};
		const l = this.page.newLoad(loader => loader.loadLive(summary, map, folder), {swap: same, stage: stage && same, liveStage: stage, keepCanvas, live});
		this.stats.switches.push({at: Math.round(performance.now()), event: l.stage === 'pending' ? 'stageMap' : 'loadMap', rec: summary.id, keepCanvas: !!l.keepCanvas, same});
		this.socket.mirror.rewind();
		this.pull();
		this.render();
		return l;
	}

	// A staged switch whose map plays in another environment is dropped; it loads unstaged at its turn.
	restage(l, summary) {
		if (this.page.pending() !== l) return;
		this.stats.restaged++;
		this.unstaged = summary.id;
		this.page.dropPending();
		this.render();
	}

	// The intermission's movement from its first message on the stand-in map in menuScene(). `stage`, `from` as mapLoad's.
	menuLoad({stage = false, from = 'first'} = {}) {
		if (this.stopped) return null;
		const prev = this.page.load();
		const scene = this.menuScene();
		const keepCanvas = !stage && !!(prev && prev.session && prev.live);
		if (!stage) {
			this.following = true;
			this.userPaused = false;
			this.holding = false;
		}
		this.stats.loads++;
		this.stats.menus++;
		if (stage) this.stats.staged++;
		else if (keepCanvas) this.stats.unstagedLoads++;
		if (!this.inter) this.inter = this.newInter();
		const inter = this.inter;
		const m = menuMap(scene, {id: this.playerId, name: this.name});
		const live = l => ({kind: 'menu', menu: new MenuFeed(l), inter, scene, from: l.stage === 'pending' ? 'first' : from, startAt: () => this.startAt(l), due: () => this.phaseEnded(), restage: () => this.restage(l, {id: 'menu'})});
		const l = this.page.newLoad(loader => loader.loadMenu({info: m.info, difficulty: m.difficulty, difficultyName: MENU_DIFFICULTY_FILE, infoBytes: m.infoBytes}), {liveStage: stage, keepCanvas, live});
		this.stats.switches.push({at: Math.round(performance.now()), event: l.stage === 'pending' ? 'stageMenu' : 'loadMenu', scene, keepCanvas: !!l.keepCanvas});
		// the movement so far (loadMenu ran in newLoad: the loader's player is set up)
		for (const bytes of inter.messages) l.live.menu.push(bytes);
		this.render();
		return l;
	}

	// ids start over after a server restart: the mirror's generation tells them apart
	isCurrent(l, summary) {
		return !!(l && l.live && summary && l.live.recordingId === summary.id && l.live.generation === this.socket.mirror.generation);
	}

	// After another phase: its first frame (the view stays `delay` behind the stream); else `delay` behind its newest.
	startAt(l) {
		const f = l.live.feed || l.live.menu;
		if (!f || f.lastTime === null) return 0;
		if (l.live.from === 'first') return f.firstTime || 0;
		if (l.live.feed && l.live.feed.ended && f.lastTime - f.firstTime < this.delay) return f.firstTime;
		return Math.max(f.firstTime || 0, f.lastTime - this.delay);
	}

	// Every animation frame, before Player.frame.
	frame(t, now) {
		const l = this.page.load();
		if (!l || !l.live) return;
		// a switch made, a session in: the pill and the Up next card follow at once
		if (l !== this.renderedLoad || !!l.session !== this.renderedSession) {
			this.renderedLoad = l;
			this.renderedSession = !!l.session;
			this.render();
		}
		const player = this.page.player();
		const menu = l.live.kind === 'menu';
		const f = l.live.feed || l.live.menu;
		if (!menu && l.session) {
			const a = performance.now();
			if (player.live_apply(t, APPLY_LEAD)) {
				const ms = performance.now() - a;
				this.stats.applies++;
				if (this.stats.applyMs.length < 2000) this.stats.applyMs.push(+ms.toFixed(2));
				this.page.hitSoundsRefresh();
			}
		}
		if (l.session && l.scene) this.lastScene = l.scene;
		if (!l.started || !f) return;
		const song = this.page.song;
		const edge = f.lastTime;
		const ended = !menu && l.live.feed.ended;
		const step = liveStep({t, edge, finished: ended, following: this.following, holding: this.holding, delay: this.delay});
		if (step.action === 'hold' && !this.holding) {
			this.holding = true;
			this.stats.holds++;
			if (song.playing) song.pause();
		} else if (step.action === 'resume' && this.holding) {
			this.holding = false;
			if (!this.userPaused && !l.finished) song.resume();
		} else if (step.action === 'seek') {
			this.stats.catchUps++;
			this.page.seek(step.to);
		}
		if (ended && edge !== null && t >= edge - 0.02 && !l.finished) {
			l.finished = true;
			song.pause();
			this.endedAt = now;
			this.endType = l.live.endType || (l.live.feed.end && l.live.feed.end.endType) || 'Unknown';
			this.stats.switches.push({at: Math.round(performance.now()), event: 'mapEnd', rec: l.live.recordingId});
			this.plan();
			this.render();
		}
		// The phase ended: main.js makes a staged switch; else the next phase loads now. A staged switch still not made
		// STAGE_GIVE_UP_MS after its turn (the player refused the stage, a failure) is dropped and loaded unstaged.
		const p = this.page.pending();
		if (this.following && this.phaseEnded(l)) {
			if (!p) this.nextPhase(l);
			else if (p.live) {
				p.live.dueSince = p.live.dueSince || now;
				if (now - p.live.dueSince > STAGE_GIVE_UP_MS) {
					this.stats.gaveUp = (this.stats.gaveUp || 0) + 1;
					this.stats.switches.push({at: Math.round(performance.now()), event: 'gaveUp', kind: p.live.kind, rec: p.live.recordingId});
					if (p.live.kind === 'map') this.unstaged = p.live.recordingId;
					this.page.dropPending();
					this.nextPhase(l);
				}
			}
		}
		if (now - (this.renderedAt || 0) > 250) this.render();
	}

	// The phase after `l` when nothing is staged: the intermission's menu, else a newer recording, else wait (held at the
	// end); an offline channel: its card.
	nextPhase(l) {
		const c = this.channel;
		if (!c) return;
		const newer = c.recording && !c.recording.finished && !this.isCurrent(l, c.recording) ? c.recording : null;
		if (l.live.kind === 'map') {
			if (this.menuAfter(l) && !newer) return this.menuLoad();
			if (newer) return this.mapLoad(newer);
			if (c.activity === 'offline' && performance.now() - (this.endedAt || 0) > END_LINGER_MS) return this.showCard('offline');
			return;
		}
		if (newer) this.mapLoad(newer);
	}

	// A live recording: `delay` behind its newest frame; once ended: its end.
	clampSeek(t) {
		const l = this.page.load();
		if (!l || !l.live) return t;
		const f = l.live.feed || l.live.menu;
		if (!f || f.lastTime === null) return t;
		const ended = l.live.feed && l.live.feed.ended;
		return Math.min(t, ended ? f.lastTime : f.lastTime - this.delay);
	}

	seeked(t) {
		const l = this.page.load();
		if (!l || !l.live) return;
		const f = l.live.feed || l.live.menu;
		if (!f || f.lastTime === null) return;
		this.following = t >= f.lastTime - this.delay - FOLLOW_SLACK;
		if (l.finished && t < f.lastTime) l.finished = false;
		if (!this.following && this.page.pending()) this.page.dropPending();
		// the song's clock may not have taken the seek yet
		this.render(t);
	}

	// True when handled here (holding: only the user's intent changes).
	togglePlay() {
		const l = this.page.load();
		if (!l || !l.live || !l.started) return false;
		if (l.finished) {
			this.goLive();
			return true;
		}
		const song = this.page.song;
		if (this.holding) {
			this.userPaused = !this.userPaused;
			if (this.userPaused) this.following = false;
			this.render();
			return true;
		}
		if (song.playing) {
			song.pause();
			this.userPaused = true;
			this.following = false;
			if (this.page.pending()) this.page.dropPending();
		} else {
			this.userPaused = false;
			song.resume();
		}
		this.render();
		return true;
	}

	goLive() {
		const l = this.page.load();
		const c = this.channel;
		this.following = true;
		this.userPaused = false;
		if (c && c.activity === 'map' && c.recording && !c.recording.finished && !this.isCurrent(l, c.recording)) return this.mapLoad(c.recording, {from: 'live'});
		if (c && c.activity === 'menu' && !(l && l.live && l.live.kind === 'menu') && (!l || !l.live || l.finished || (l.live.feed && l.live.feed.ended))) return this.menuLoad({from: 'live'});
		if (!l || !l.live) return;
		const f = l.live.feed || l.live.menu;
		if (!f || f.lastTime === null) return;
		l.finished = false;
		this.page.seek(this.clampSeek(Infinity));
		if (!this.page.song.playing && !this.holding) this.page.song.resume();
		this.plan();
		this.render();
	}

	// The HUD's line while the live clock holds the song (instead of PAUSED).
	holdText() {
		const l = this.page.load();
		if (!l || !l.live || !this.holding || this.userPaused) return null;
		const c = this.channel;
		if (this.connection === 'reconnecting') return 'Reconnecting to the stream...';
		if (c && c.status === 'paused') return `${this.name} paused`;
		// the next map is on its way: the Up next card says what comes
		if (l.live.kind === 'menu' && this.inter && this.inter.over) return null;
		return 'Waiting for the stream...';
	}

	loadingText(l) {
		if (l.live && l.live.kind === 'menu') return 'Joining the menu...';
		if (!l.loader.replayReady) return this.connection === 'reconnecting' ? 'Reconnecting to the stream...' : 'Joining the stream...';
		return l.loader.mapReady ? 'Downloading song...' : 'Downloading map...';
	}

	makeUi() {
		document.documentElement.classList.add('live');
		const pill = (this.pill = document.createElement('button'));
		pill.type = 'button';
		pill.id = 'liveButton';
		pill.className = 'barButton pill liveButton';
		pill.innerHTML = '<span class="liveDot"></span><span class="liveText">LIVE</span>';
		pill.addEventListener('click', () => this.goLive());
		const time = document.getElementById('songTime');
		if (time && time.parentNode) time.parentNode.insertBefore(pill, time.nextSibling);
		const card = (this.cardEl = document.createElement('div'));
		card.id = 'liveCard';
		card.className = 'liveCard glass';
		card.hidden = true;
		document.body.appendChild(card);
	}

	showCard(kind, detail = '') {
		this.card = {kind, detail};
		this.render();
	}

	hideCard() {
		if (!this.card) return;
		this.card = null;
		this.render();
	}

	// `at`: the song time to show the pill for (a seek just made), else the song's
	render(at = null) {
		this.renderedAt = performance.now();
		if (!this.pill) return;
		const l = this.page.load();
		const c = this.channel;
		const live = l && l.live;
		const f = live && (live.feed || live.menu);
		let text = 'LIVE';
		let title = 'Watching live';
		let state = 'on';
		const justEnded = this.endedAt !== null && performance.now() - this.endedAt < END_LINGER_MS && this.following;
		if (this.connection === 'reconnecting') {
			text = 'Reconnecting';
			title = 'The connection to the stream dropped: reconnecting';
			state = 'wait';
		} else if (!live || !l.started) {
			state = live && l.keepCanvas ? 'on' : 'wait';
		} else if (justEnded && (live.kind === 'menu' || l.finished)) {
			text = this.endType === 'Fail' ? 'Failed' : 'Ended';
			title = 'The map ended: the stream goes on';
			state = 'wait';
		} else if (live.kind === 'map' && (!this.following || l.finished)) {
			const behind = f && f.lastTime !== null ? Math.max(0, f.lastTime - this.delay - (at !== null ? at : this.page.currentTime())) : 0;
			const newer = c && c.recording && !this.isCurrent(l, c.recording) && !c.recording.finished;
			text = newer ? 'New map · Go live' : l.finished ? (c && c.activity === 'menu' ? 'Go live' : 'Ended') : `-${Math.round(behind)} s · Go live`;
			title = 'Back to the live stream';
			state = l.finished && !newer ? 'wait' : 'behind';
		}
		if (live && live.kind === 'menu' && state === 'on') {
			text = 'LIVE';
			title = (c && STATUS_TEXT[c.status]) || 'In the menu';
		}
		const viewers = c && typeof c.viewers === 'number' ? c.viewers : null;
		const status = live && live.kind === 'menu' ? (c && STATUS_TEXT[c.status]) || 'In the menu' : '';
		const html = `<span class="liveDot"></span><span class="liveText">${esc(text)}</span>${status ? `<span class="liveSub">${esc(status)}</span>` : ''}${viewers !== null ? `<span class="liveViewers" title="Watching now">${viewers}</span>` : ''}`;
		if (html !== this.pillHtml) {
			this.pillHtml = html;
			this.pill.innerHTML = html;
		}
		this.pill.dataset.state = state;
		this.pill.title = title;
		if (this.chat) this.chat.draw();
		document.documentElement.classList.toggle('liveMenu', !!(live && live.kind === 'menu'));
		if (this.upNext) {
			const loading = !!(live && l.keepCanvas && !l.session);
			// the next map started: its announcement (cleared by the server then) stays until that map draws
			const starting = !!(live && live.kind === 'menu' && this.inter && this.inter.over);
			const on = this.card ? null : loading ? 'loading' : starting ? 'starting' : live && (live.kind === 'menu' || l.finished) ? 'menu' : null;
			this.upNext.draw(false, on);
		}
		const card = this.card;
		this.cardEl.hidden = !card;
		if (card) {
			const avatar = (c && c.avatar) || (this.profile && this.profile.avatar) || '';
			const name = esc(this.name);
			const profile = `https://beatleader.com/u/${encodeURIComponent(this.playerId)}`;
			const lines = {
				connecting: [`Joining ${name}'s stream...`, ''],
				offline: [`${name} is offline`, 'The stream shows here as soon as they play.'],
				private: [`${name}'s stream is private`, ''],
				friends: [`Only ${name}'s friends can watch`, this.you && this.you.role !== 'anonymous' ? '' : 'Log in on BeatLeader if you are one of them.'],
				login: [`Log in to watch ${name}'s stream`, 'Only their friends can watch it.'],
				missing: [`No BeatLeader player ${esc(this.playerId)}`, ''],
				refused: ['This stream cannot be watched', esc(card.detail)],
			}[card.kind] || ['', ''];
			const login = card.kind === 'friends' || card.kind === 'login' ? '<a class="glassButton" href="https://beatleader.com/signin" target="_blank" rel="noopener">Log in</a>' : '';
			const link = card.kind !== 'missing' && card.kind !== 'connecting' ? `<a class="glassButton" href="${profile}" target="_blank" rel="noopener">Profile</a>` : '';
			const html2 = `${avatar && card.kind !== 'missing' ? `<img class="liveAvatar" src="${esc(avatar)}" alt="" />` : ''}<div class="liveCardTitle">${lines[0]}</div>${lines[1] ? `<div class="liveCardText">${lines[1]}</div>` : ''}${login || link ? `<div class="liveCardRow">${login}${link}</div>` : ''}`;
			if (html2 !== this.cardHtml) {
				this.cardHtml = html2;
				this.cardEl.innerHTML = html2;
			}
		}
	}

	// window.__bsr.live
	info() {
		const l = this.page.load();
		const p = this.page.pending();
		const f = l && l.live && (l.live.feed || l.live.menu);
		const loadInfo = x => x && x.live && {kind: x.live.kind, recordingId: x.live.recordingId, generation: x.live.generation, stage: x.stage || null, keepCanvas: !!x.keepCanvas, started: x.started, finished: x.finished, session: !!x.session, swapped: !!(x.loader && x.loader.swapped), scene: x.scene || x.live.scene || null};
		return {
			connection: this.connection,
			playerId: this.playerId,
			profile: this.profile && (this.profile.missing ? 'missing' : this.profile.id || null),
			channel: this.channel && {activity: this.channel.activity, status: this.channel.status, recording: this.channel.recording && this.channel.recording.id, viewers: this.channel.viewers},
			you: this.you && {role: this.you.role, canChat: this.you.canChat},
			load: loadInfo(l),
			pending: loadInfo(p),
			feed: f && {firstTime: f.firstTime, lastTime: f.lastTime, ended: !!f.ended, received: f.received, frames: f.frames, events: f.events, messages: f.messages},
			inter: this.inter && {rec: this.inter.rec, messages: this.inter.messages.length, over: this.inter.over},
			upNext: this.upNext ? this.upNext.info() : null,
			following: this.following,
			holding: this.holding,
			userPaused: this.userPaused,
			card: this.card && this.card.kind,
			socket: this.socket && {...this.socket.stats, playerId: this.socket.playerId, epoch: this.socket.epoch, offset: this.socket.clock.offset, rtt: this.socket.clock.best && this.socket.clock.best.rtt, lastSeq: this.socket.lastSeq},
			stats: this.stats,
			delay: this.delay,
			dev: this.dev,
		};
	}
}
