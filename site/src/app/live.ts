// Watching a player live (?live=<playerId>): BeatLeader's live streaming (./live-shell.ts) shown with the replay player.
//   - map: the channel's recording plays as a growing replay `delay` behind its newest frame, the song in sync: held at
//     the edge (no frames: a pause, a slow link), caught up when far behind, seekable back; Go live returns to the edge.
//   - menu: the streamer's head and hands as an open-ended replay of a stand-in empty map.
//   - offline / private / friends-only / no such player: a card.
// One timeline at one delay: every phase (a recording, the menu movement between two) plays from its own first frame
// once the phase before it reached its last one. The next phase is staged beside the one that plays and swapped in on
// one frame; the menu after a map plays in the announced next map's environment (./live-upnext.ts), so that map stages
// in the environment loaded. A phase in another environment loads unstaged with the canvas kept.
// The decisions are the package's; the loads, the socket's events, the timers and the UI (../islands/live) are here.
import {UpNext} from './live-upnext.ts';
import {getApiUrl, net} from './net.ts';
import * as shell from './live-shell.ts';
import {LiveFeed, LiveSocket, MenuFeed, MENU_DIFFICULTY_FILE, type Channel, type CommandError, type Json, type Phase, type RecordingSummary, type You} from './live-shell.ts';

// the view's UI: an island chunk of its own
const {ChatPanel, LiveUi, mountLiveView, mountUpNext} = await import('../islands/live/mount.ts');

/** The intermission: the menu movement since the last recording ended. `over`: a recording started since. */
interface Intermission {
	rec: Json;
	gen: number;
	messages: Uint8Array[];
	over: boolean;
	joined?: boolean;
}

interface LiveCommon {
	from: 'first' | 'live';
	dueSince?: number;
	startAt(): number;
	due(): boolean;
	restage(): void;
}

interface MapLive extends LiveCommon {
	kind: 'map';
	recordingId: Json;
	generation: number;
	summary: RecordingSummary;
	feed: LiveFeed;
	endType?: string;
	menu?: undefined;
	inter?: undefined;
	scene?: undefined;
}

interface MenuLive extends LiveCommon {
	kind: 'menu';
	menu: MenuFeed;
	inter: Intermission;
	scene: string;
	feed?: undefined;
	recordingId?: undefined;
	generation?: undefined;
	summary?: undefined;
	endType?: undefined;
}

type LiveDescriptor = MapLive | MenuLive;

interface Loader {
	player: Json;
	replayReady?: boolean;
	mapReady?: boolean;
	swapped?: boolean;
	liveInfo(): void;
	liveReady(): void;
	liveEnd(): void;
	loadLive(summary: RecordingSummary, map: Json, folder: string | undefined): unknown;
	loadMenu(files: {info: Uint8Array; difficulty: Uint8Array; difficultyName: string; infoBytes: Uint8Array}): unknown;
}

/** The page's load (page/state.ts). */
export interface Load {
	live?: LiveDescriptor;
	loader: Loader;
	stage?: string | null;
	started?: boolean;
	finished?: boolean;
	session?: unknown;
	keepCanvas?: boolean;
	scene?: string | null;
	env?: string | null;
	replayInfo?: {failTime: number} | null;
}

/** What the page gives the view (page/live-view.ts). */
export interface LivePage {
	params: URLSearchParams;
	song: {playing: boolean; pause(): void; resume(): void};
	player(): Json;
	load(): Load | null;
	pending(): Load | null;
	dropPending(): void;
	newLoad(open: (loader: Loader) => unknown, options: {swap?: boolean; stage?: boolean; liveStage?: boolean; keepCanvas?: boolean; live: (l: Load) => LiveDescriptor}): Load;
	seek(t: number): void;
	currentTime(): number;
	duration(): number;
	hitSoundsRefresh(): void;
	loadedEnv(): string | null;
	/** A map's environment from its info.dat, its pack started. */
	envOfInfo(bytes: Uint8Array, mode: string, difficulty: string): {scene: string; pack: string} | null;
	packOf(scene: string): string | null;
}

interface Profile {
	missing?: boolean;
	id?: string;
	name?: string;
	avatar?: string;
}

type Connection = 'connecting' | 'open' | 'joined' | 'reconnecting' | 'closed';

const feedOf = (live: LiveDescriptor) => live.feed || live.menu;

/** What the timeline's decisions read of load `l`. */
function phaseOf(l: Load | null | undefined): Phase | null {
	if (!l || !l.live) return null;
	const f = feedOf(l.live);
	return {menu: l.live.kind === 'menu', started: !!l.started, finished: !!l.finished, session: !!l.session, feedEnded: !!(l.live.feed && l.live.feed.ended), first: f.firstTime, last: f.lastTime};
}

export class LiveView {
	page: LivePage;
	/** s behind the newest frame (?liveDelay=), the menu's too. */
	delay: number;
	ui = new LiveUi();
	socket: LiveSocket | null = null;
	upNext: UpNext | null = null;
	chat: InstanceType<typeof ChatPanel> | null = null;
	unmountUi: (() => void) | null = null;
	url = '';
	dev = false;
	playerId = '';
	opened = '';
	channel: Channel | null = null;
	you: You | null = null;
	card: {kind: string; detail: string} | null = null;
	following = true;
	holding = false;
	userPaused = false;
	endedAt: number | null = null;
	endType: string | null = null;
	lastScene: string | null = null;
	connection: Connection = 'connecting';
	profile: Profile | null = null;
	inter: Intermission | null = null;
	/** A recording whose map's environment differs from the one loaded: loaded unstaged at its turn. */
	unstaged: Json = null;
	stopped = false;
	joinWait: ReturnType<typeof setTimeout> | null = null;
	renderedLoad: Load | null = null;
	renderedSession = false;
	renderedAt = 0;
	stats: {loads: number; menus: number; maps: number; swaps: number; staged: number; commits: number; unstagedLoads: number; restaged: number; holds: number; catchUps: number; applies: number; applyMs: number[]; refused: string | null; switches: Json[]; resolved?: {from: string; to: string}; menuMoved?: number; gaveUp?: number} = {loads: 0, menus: 0, maps: 0, swaps: 0, staged: 0, commits: 0, unstagedLoads: 0, restaged: 0, holds: 0, catchUps: 0, applies: 0, applyMs: [], refused: null, switches: []};

	constructor(page: LivePage) {
		this.page = page;
		this.delay = shell.liveDelay(page.params.get('liveDelay'));
	}

	start(playerId: string) {
		this.playerId = playerId;
		this.opened = playerId;
		const {url, dev, ignored} = shell.liveSocketUrl(this.page.params);
		if (ignored) console.warn('[live] ?liveSocket= names a host other than localhost / 127.0.0.1 / [::1]: the BeatLeader server is used');
		this.dev = dev;
		this.url = url;
		this.unmountUi = mountLiveView(this.ui, () => this.goLive());
		this.showCard('connecting');
		this.fetchProfile();
		const s = (this.socket = new LiveSocket({url, playerId, stream: true}));
		this.upNext = new UpNext(this, this.ui, mountUpNext(this.ui));
		s.on('state', (m, how) => this.onState(m, how));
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
			this.upNext!.set(m.upNext);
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

	/** For good (the page left the live view): the socket closed, no more loads, the view's UI removed. */
	stop() {
		this.stopped = true;
		if (this.joinWait) clearTimeout(this.joinWait);
		this.joinWait = null;
		if (this.socket) this.socket.stop();
		if (this.chat) this.chat.destroy();
		if (this.upNext) this.upNext.destroy();
		if (this.unmountUi) this.unmountUi();
		this.unmountUi = null;
	}

	/** The channel this view shows: the id it was opened with or the main id that alias resolved to (any case). */
	shows(id: string): boolean {
		return shell.showsChannel(id, this.playerId, this.opened);
	}

	/** The name and avatar for a refused join; a 404: no such player. */
	fetchProfile() {
		const id = this.playerId;
		fetch(net(`${getApiUrl()}/player/${encodeURIComponent(id)}?stats=false`))
			.then(r => (r.status === 404 ? {missing: true} : r.ok ? r.json() : null))
			.then((p: Profile | null) => {
				// an alias the server resolved since: the resolved id's profile is asked for
				if (id !== this.playerId) return;
				this.profile = p;
				if (this.card && this.card.kind === 'offline' && p && p.missing && this.name === this.playerId) this.card.kind = 'missing';
				this.render();
			})
			.catch(() => {});
	}

	get name(): string {
		return shell.channelName(this.channel, this.profile, this.playerId);
	}

	get generation(): number {
		return this.socket!.mirror.generation;
	}

	newInter(rec: Json = null, messages: Uint8Array[] = []): Intermission {
		return {rec, gen: this.generation, messages, over: false};
	}

	onState(msg: {channel: Channel | null; you: You | null}, how: {fresh?: boolean} = {}) {
		this.channel = msg.channel;
		this.you = msg.you;
		this.connection = 'joined';
		// the server restarted: the recording that plays is gone from it (ids start over): it plays to its end
		const l = this.page.load();
		if (how.fresh && l && l.live && l.live.feed && !l.live.feed.ended) l.live.feed.finish();
		this.upNext!.set(msg.channel ? msg.channel.upNext : null);
		// joined between maps: the intermission starts now
		if (msg.channel && msg.channel.activity === 'menu' && !this.inter) this.inter = {...this.newInter(msg.channel.recording ? msg.channel.recording.id : null), joined: true};
		this.showActivity(true);
		this.render();
	}

	onStatus(m: {status: string; activity: 'map' | 'menu' | 'offline'}) {
		if (!this.channel) return;
		this.channel.status = m.status;
		const was = this.channel.activity;
		this.channel.activity = m.activity;
		this.channel.online = m.activity !== 'offline';
		if (was !== m.activity) this.showActivity(false);
		this.render();
	}

	onRecording(m: {event: string; recording: RecordingSummary}) {
		if (!this.channel) return;
		this.channel.recording = m.recording;
		if (m.event === 'started') {
			this.channel.activity = 'map';
			this.channel.map = null;
			if (this.inter) this.inter.over = true;
			this.stats.switches.push({at: Math.round(performance.now()), event: 'started', rec: m.recording && m.recording.id});
			this.showActivity(false);
		} else if (m.event === 'ended') {
			for (const x of [this.page.load(), this.page.pending()]) {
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

	/** PROTOCOL §1.1: ?live= named an alias or a linked account id; the view and the URL follow the main id. */
	onResolved({playerId, requested}: {playerId: string; requested: string}) {
		this.playerId = playerId;
		this.stats.resolved = {from: requested, to: playerId};
		this.profile = null;
		this.fetchProfile();
		try {
			const search = shell.resolvedSearch(location.search, playerId);
			if (search !== location.search) history.replaceState(history.state, '', location.pathname + search + location.hash);
		} catch {}
		this.render();
	}

	onRefused(e: CommandError) {
		this.stats.refused = e.code + ': ' + (e.error || '');
		this.showCard(shell.refusalCard(e.error), String(e.error || ''));
	}

	/** Kept for the intermission (a later menu load plays it from its first frame) and fed to the menu load that plays or
	 * is staged. */
	onMenu(bytes: Uint8Array) {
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
		const t = this.socket!.mirror.take();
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

	/** The channel's activity in the view. A map playing on is not interrupted: its end takes the view on (frame). */
	showActivity(joined: boolean) {
		const c = this.channel;
		if (!c) return;
		const l = this.page.load();
		const live = l && l.live;
		const recording = c.recording;
		const {hideCard, action} = shell.showActivity({
			activity: c.activity ?? null,
			recordingOpen: !!(recording && !recording.finished),
			recordingPlays: !!(live && live.kind === 'map' && this.isCurrent(l, recording)),
			recordingEnded: !!(live && recording && recording.id === live.recordingId && recording.finished),
			loaded: !!l,
			playing: phaseOf(l),
			joined,
			following: this.following,
			sceneComing: !!(this.upNext!.next && !this.upNext!.next.scene && !this.joinWait),
			missing: !!(this.profile && this.profile.missing && this.name === this.playerId),
		});
		if (action === 'finishThenPlan') live!.feed!.finish();
		if (hideCard) this.hideCard();
		if (action === 'plan' || action === 'finishThenPlan') this.plan();
		else if (action === 'render') this.render();
		else if (action === 'loadMap') this.mapLoad(recording!, {from: 'live'});
		else if (action === 'loadMenu') this.menuLoad({from: 'live'});
		else if (action === 'waitForScene') {
			// joined between maps: the menu in the announced map's environment once its info names it (a moment)
			this.joinWait = setTimeout(() => {
				this.joinWait = null;
				if (!this.page.load()) this.menuLoad({from: 'live'});
			}, shell.JOIN_ENV_WAIT_MS);
		} else if (action.startsWith('card:')) this.showCard(action.slice(5));
	}

	/** The announced next map's scene (its prefetch read it), else the last one's. */
	menuScene(): string {
		const n = this.upNext!.next;
		return shell.menuScene(n && n.scene, this.lastScene);
	}

	/** The pack of the load that plays or the staged one (a dropped prefetch keeps it). */
	envInUse(pack: string): boolean {
		return [this.page.load(), this.page.pending()].some(l => l && l.env === pack);
	}

	/** The pack a recording's map plays in when known before its load; null: not known. */
	packOfRecording(summary: RecordingSummary): string | null {
		const n = this.upNext!.forRecording(summary);
		const l = this.page.load();
		// a restart: the map that plays
		const same = !!(l && l.live && l.live.kind === 'map' && l.live.summary && shell.sameRecordingMap(l.live.summary, summary));
		return shell.packOfRecording(n && n.pack, same, this.page.loadedEnv());
	}

	/** The menu movement after map load `l` came (the map ended). */
	menuAfter(l: Load): boolean {
		const i = this.inter;
		return shell.menuAfter(i && {rec: i.rec, messages: i.messages.length, over: i.over}, l.live!.recordingId);
	}

	/** The recording newer than the one load `l` plays, not finished, or null. */
	newer(l: Load | null): RecordingSummary | null {
		const r = this.channel && this.channel.recording;
		return r && shell.isNewer(r, this.isCurrent(l, r)) ? r : null;
	}

	/**
	 * Stages the next phase beside the one that plays, while following: the intermission's menu once its movement comes,
	 * a newer recording once it started, each only in the environment loaded (else it loads at its turn). Called on every
	 * event that may change it.
	 */
	plan() {
		if (!this.socket) return;
		const l = this.page.load();
		const p = this.page.pending();
		const newer = this.newer(l);
		const decision = shell.plan({
			following: this.following,
			channel: !!this.channel,
			// ?swap=0: no staged switch: every next phase loads at its turn
			noSwap: this.page.params.get('swap') === '0',
			playing: phaseOf(l),
			staged: p && p.live ? (p.live.kind === 'menu' ? {kind: 'menu', pack: this.page.packOf(p.live.scene)} : {kind: 'map', newer: !!newer && this.isCurrent(p, newer)}) : null,
			newer: !!newer,
			newerUnstaged: !!newer && this.unstaged === newer.id,
			newerPack: newer ? this.packOfRecording(newer) : null,
			menuAfter: !!(l && l.live) && this.menuAfter(l),
			menuPack: this.page.packOf(this.menuScene()),
			loadedPack: this.page.loadedEnv(),
		});
		if (decision === 'stageMap') this.mapLoad(newer!, {stage: true});
		else if (decision === 'stageMenu') this.menuLoad({stage: true});
		else if (decision === 'dropStaged') {
			// a menu staged before the announced map's environment was known, in another one: it loads in the next map's
			// environment at this map's end (the stream's hold of the last pose covers the load)
			this.stats.menuMoved = (this.stats.menuMoved || 0) + 1;
			this.page.dropPending();
		}
	}

	/** The phase that plays reached its end (following): the page makes a staged next phase then (`due`). */
	phaseEnded(l = this.page.load()): boolean {
		const over = !!(this.inter && this.inter.over && l && l.live && l.live.inter === this.inter);
		return shell.phaseEnded(phaseOf(l), this.following, over, this.page.currentTime());
	}

	/**
	 * `stage`: set up beside the phase that plays; `from`: 'first' (after another phase: its first frame) or 'live' (a
	 * join, Go live: `delay` behind its newest frame). Unstaged after a phase that played: the canvas kept. The same map
	 * and difficulty as the session that plays (a restart): the player keeps the map.
	 */
	mapLoad(summary: RecordingSummary, {stage = false, from = 'first'}: {stage?: boolean; from?: 'first' | 'live'} = {}): Load | null {
		if (this.stopped) return null;
		const prev = this.page.load();
		const same = !!(prev && prev.live && prev.live.kind === 'map' && prev.session && prev.live.summary && shell.sameRecordingMap(prev.live.summary, summary));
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
		const n = this.upNext!.forRecording(summary);
		const folder = n && n.folder ? n.folder : undefined;
		const generation = this.generation;
		const live = (l: Load): MapLive => {
			const staged = l.stage === 'pending';
			return {
				kind: 'map',
				recordingId: summary.id,
				generation,
				summary,
				// from its first frame a few frames are enough: the rest is there or on its way
				feed: new LiveFeed(l, summary.id, shell.mapReady(staged, from === 'first', this.delay)),
				from: staged ? 'first' : from,
				startAt: () => this.startAt(l),
				due: () => this.phaseEnded(),
				restage: () => this.restage(l, summary),
			};
		};
		const l = this.page.newLoad(loader => loader.loadLive(summary, map, folder), {swap: same, stage: stage && same, liveStage: stage, keepCanvas, live});
		this.stats.switches.push({at: Math.round(performance.now()), event: l.stage === 'pending' ? 'stageMap' : 'loadMap', rec: summary.id, keepCanvas: !!l.keepCanvas, same});
		this.socket!.mirror.rewind();
		this.pull();
		this.render();
		return l;
	}

	/** A staged switch whose map plays in another environment is dropped; it loads unstaged at its turn. */
	restage(l: Load, summary: {id: Json}) {
		if (this.page.pending() !== l) return;
		this.stats.restaged++;
		this.unstaged = summary.id;
		this.page.dropPending();
		this.render();
	}

	/** The intermission's movement from its first message on the stand-in map in menuScene(). `stage`, `from` as mapLoad's. */
	menuLoad({stage = false, from = 'first'}: {stage?: boolean; from?: 'first' | 'live'} = {}): Load | null {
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
		const m = shell.menuMap(scene, {id: this.playerId, name: this.name});
		const live = (l: Load): MenuLive => ({kind: 'menu', menu: new MenuFeed(l), inter, scene, from: l.stage === 'pending' ? 'first' : from, startAt: () => this.startAt(l), due: () => this.phaseEnded(), restage: () => this.restage(l, {id: 'menu'})});
		const l = this.page.newLoad(loader => loader.loadMenu({info: m.info, difficulty: m.difficulty, difficultyName: MENU_DIFFICULTY_FILE, infoBytes: m.infoBytes}), {liveStage: stage, keepCanvas, live});
		this.stats.switches.push({at: Math.round(performance.now()), event: l.stage === 'pending' ? 'stageMenu' : 'loadMenu', scene, keepCanvas: !!l.keepCanvas});
		// the movement so far (loadMenu ran in newLoad: the loader's player is set up)
		for (const bytes of inter.messages) l.live!.menu!.push(bytes);
		this.render();
		return l;
	}

	/** Ids start over after a server restart: the mirror's generation tells them apart. */
	isCurrent(l: Load | null | undefined, summary: RecordingSummary | null | undefined): boolean {
		return !!(l && l.live && summary) && shell.isCurrent(l.live, summary, this.generation);
	}

	/** After another phase: its first frame (the view stays `delay` behind the stream); else `delay` behind its newest. */
	startAt(l: Load): number {
		const f = feedOf(l.live!);
		return shell.startAt(f.firstTime, f.lastTime, l.live!.from === 'first', !!(l.live!.feed && l.live!.feed.ended), this.delay);
	}

	/** Every animation frame, before Player.frame. */
	frame(t: number, now: number) {
		const l = this.page.load();
		if (!l || !l.live) return;
		// a switch made, a session in: the pill and the Up next card follow at once
		if (l !== this.renderedLoad || !!l.session !== this.renderedSession) {
			this.renderedLoad = l;
			this.renderedSession = !!l.session;
			this.render();
		}
		const menu = l.live.kind === 'menu';
		const f = feedOf(l.live);
		if (!menu && l.session) {
			const a = performance.now();
			if (this.page.player().live_apply(t, shell.APPLY_LEAD)) {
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
		const ended = !menu && !!l.live.feed && l.live.feed.ended;
		const step = shell.liveStep({t, edge, finished: ended, following: this.following, holding: this.holding, delay: this.delay});
		if (step.action === 'hold' && !this.holding) {
			this.holding = true;
			this.stats.holds++;
			if (song.playing) song.pause();
		} else if (step.action === 'resume' && this.holding) {
			this.holding = false;
			if (!this.userPaused && !l.finished) song.resume();
		} else if (step.action === 'seek') {
			this.stats.catchUps++;
			this.page.seek(step.to!);
		}
		if (shell.endReached(t, edge, ended, !!l.finished)) {
			l.finished = true;
			song.pause();
			this.endedAt = now;
			this.endType = l.live.endType || (l.live.feed && l.live.feed.end && l.live.feed.end.endType) || 'Unknown';
			this.stats.switches.push({at: Math.round(performance.now()), event: 'mapEnd', rec: l.live.recordingId});
			this.plan();
			this.render();
		}
		// The phase ended: the page makes a staged switch; else the next phase loads now. A staged switch still not made a
		// while after its turn (the player refused the stage, a failure) is dropped and loaded unstaged.
		const p = this.page.pending();
		if (this.following && this.phaseEnded(l)) {
			if (!p) this.nextPhase(l);
			else if (p.live) {
				p.live.dueSince = p.live.dueSince || now;
				if (shell.gaveUp(now, p.live.dueSince)) {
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

	/** The phase after `l` when nothing is staged: the intermission's menu, else a newer recording, else wait (held at the
	 * end); an offline channel: its card. */
	nextPhase(l: Load) {
		const c = this.channel;
		if (!c) return;
		const newer = this.newer(l);
		const next = shell.nextPhase(l.live!.kind === 'menu', this.menuAfter(l), !!newer, c.activity === 'offline', performance.now() - (this.endedAt || 0));
		if (next === 'menu') this.menuLoad();
		else if (next === 'map') this.mapLoad(newer!);
		else if (next.startsWith('card:')) this.showCard(next.slice(5));
	}

	/** A live recording: `delay` behind its newest frame; once ended: its end. */
	clampSeek(t: number): number {
		const l = this.page.load();
		if (!l || !l.live) return t;
		const f = feedOf(l.live);
		return shell.clampSeek(t, f.firstTime, f.lastTime, !!(l.live.feed && l.live.feed.ended), this.delay);
	}

	seeked(t: number) {
		const l = this.page.load();
		if (!l || !l.live) return;
		const f = feedOf(l.live);
		const after = shell.seeked(t, f.firstTime, f.lastTime, this.delay, !!l.finished);
		if (!after) return;
		this.following = after.following;
		if (after.unfinish) l.finished = false;
		if (!this.following && this.page.pending()) this.page.dropPending();
		// the song's clock may not have taken the seek yet
		this.render(t);
	}

	/** True when handled here (holding: only the user's intent changes). */
	togglePlay(): boolean {
		const song = this.page.song;
		const action = shell.togglePlay(phaseOf(this.page.load()), this.holding, song.playing);
		if (action === 'notLive') return false;
		if (action === 'goLive') {
			this.goLive();
			return true;
		}
		if (action === 'flipIntent') {
			this.userPaused = !this.userPaused;
			if (this.userPaused) this.following = false;
		} else if (action === 'pause') {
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
		const recording = c && c.recording;
		const action = shell.goLive(c ? (c.activity ?? null) : null, !!(recording && !recording.finished && !this.isCurrent(l, recording)), phaseOf(l));
		if (action === 'loadMap') this.mapLoad(recording!, {from: 'live'});
		else if (action === 'loadMenu') this.menuLoad({from: 'live'});
		else if (action === 'seek') {
			l!.finished = false;
			this.page.seek(this.clampSeek(Infinity));
			if (!this.page.song.playing && !this.holding) this.page.song.resume();
			this.plan();
			this.render();
		}
	}

	/** The HUD's line while the live clock holds the song (instead of PAUSED). */
	holdText(): string | null {
		const l = this.page.load();
		if (!l || !l.live) return null;
		return shell.holdText({holding: this.holding, userPaused: this.userPaused, reconnecting: this.connection === 'reconnecting', pausedByStreamer: !!this.channel && this.channel.status === 'paused', nextMapComing: l.live.kind === 'menu' && !!this.inter && this.inter.over, name: this.name});
	}

	loadingText(l: Load): string {
		return shell.loadingText(!!l.live && l.live.kind === 'menu', !!l.loader.replayReady, !!l.loader.mapReady, this.connection === 'reconnecting');
	}

	showCard(kind: string, detail = '') {
		this.card = {kind, detail};
		this.render();
	}

	hideCard() {
		if (!this.card) return;
		this.card = null;
		this.render();
	}

	/** `at`: the song time to show the pill for (a seek just made), else the song's. */
	render(at: number | null = null) {
		this.renderedAt = performance.now();
		if (!this.unmountUi) return;
		const l = this.page.load();
		const c = this.channel;
		const live = l && l.live;
		const f = live && feedOf(live);
		const load = live ? {menu: live.kind === 'menu', started: !!l.started, keepCanvas: !!l.keepCanvas, finished: !!l.finished, edge: f ? f.lastTime : null} : null;
		this.ui.pill = shell.pill({
			reconnecting: this.connection === 'reconnecting',
			load,
			sinceEnd: this.endedAt === null ? null : performance.now() - this.endedAt,
			endType: this.endType,
			following: this.following,
			delay: this.delay,
			t: at !== null ? at : this.page.currentTime(),
			newer: !!this.newer(l),
			inMenu: !!c && c.activity === 'menu',
			status: c && typeof c.status === 'string' ? c.status : null,
			viewers: c && typeof c.viewers === 'number' ? c.viewers : null,
		});
		if (this.chat) this.chat.draw();
		this.ui.menu = !!(live && live.kind === 'menu');
		if (this.upNext) this.upNext.draw(shell.upNextMoment(!!this.card, load, !!(l && l.session), !!(this.inter && this.inter.over)));
		const card = this.card;
		this.ui.card = card && shell.card(card.kind, card.detail, this.name, this.playerId, this.you, c, this.profile);
	}

	/** window.__bsr.live */
	info() {
		const l = this.page.load();
		const p = this.page.pending();
		const f = l && l.live && feedOf(l.live);
		const loadInfo = (x: Load | null) => x && x.live && {kind: x.live.kind, recordingId: x.live.recordingId, generation: x.live.generation, stage: x.stage || null, keepCanvas: !!x.keepCanvas, started: x.started, finished: x.finished, session: !!x.session, swapped: !!(x.loader && x.loader.swapped), scene: x.scene || x.live.scene || null};
		const s = this.socket && this.socket.info;
		return {
			connection: this.connection,
			playerId: this.playerId,
			profile: this.profile && (this.profile.missing ? 'missing' : this.profile.id || null),
			channel: this.channel && {activity: this.channel.activity, status: this.channel.status, recording: this.channel.recording && this.channel.recording.id, viewers: this.channel.viewers},
			you: this.you && {role: this.you.role, canChat: this.you.canChat},
			load: loadInfo(l),
			pending: loadInfo(p),
			feed: f && {firstTime: f.firstTime, lastTime: f.lastTime, ended: f instanceof LiveFeed && f.ended, received: f instanceof LiveFeed ? f.received : undefined, frames: f instanceof LiveFeed ? f.frames : undefined, events: f instanceof LiveFeed ? f.events : undefined, messages: f instanceof MenuFeed ? f.messages : undefined},
			inter: this.inter && {rec: this.inter.rec, messages: this.inter.messages.length, over: this.inter.over},
			upNext: this.upNext ? this.upNext.info() : null,
			following: this.following,
			holding: this.holding,
			userPaused: this.userPaused,
			card: this.card && this.card.kind,
			socket: s && {...s.stats, playerId: s.playerId, epoch: s.epoch, offset: s.offset, rtt: s.best && s.best.rtt, lastSeq: s.lastSeq},
			stats: this.stats,
			delay: this.delay,
			dev: this.dev,
		};
	}
}
