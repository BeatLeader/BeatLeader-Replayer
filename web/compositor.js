import {customModels} from './custom-models.js';
// One canvas/device, one music clock and independent player simulations. Camera views refer to players by id.
import init, {Compositor as GpuCompositor} from './pkg/bsr_web.js';
import {DATA} from './data.js';
import {dataUrl, net} from './net.js';
import {Loader, yieldTask} from './loader.js';
import {Song} from './song.js';
import {Settings, defaults} from './settings.js';
import {ViewerSwitches} from './viewer.js';
import {Colors} from './colors.js';
import {HitSounds} from './hitsounds.js';
import {HitScores} from './hit-scores.js';
import {HitScoresUi} from './hit-scores-ui.js';
import {MapSettings} from './map-settings.js';
import {Hud} from './hud.js';
import {EmbedControl, fetchConfig} from './embed.js';
import {placements, legacyCompositor, SCORE_BASE, replaySpeed, liveBounds, autoOwner} from './compositor-protocol.js';
import {topScoreId} from './top-replay.js';
import {CompositorAssets} from './compositor-assets.js';
import {packUrl} from './pack.js';
import {TaLiveView} from './ta-live.js';
import {LiveSocket} from './live-socket.js';
import {LiveFeed} from './live.js';
import {liveSocketUrl} from './live-protocol.js';
import {ZEN_WALLS} from './query.js';

const canvas = document.getElementById('view');
const labels = document.getElementById('labels');
const play = document.getElementById('play');
const errorBox = document.getElementById('error');
const params = new URLSearchParams(location.search);
let cssWidth = Math.max(1, window.innerWidth),
	cssHeight = Math.max(1, window.innerHeight),
	maxCanvas = 8192,
	canvasBudget = Infinity;
const resizeObserver = new ResizeObserver(([entry]) => {
	cssWidth = Math.max(1, entry.contentRect.width);
	cssHeight = Math.max(1, entry.contentRect.height);
});
resizeObserver.observe(canvas);

const diagnostics = (window.__bsr = {compositor: true, frames: [], errors: [], prepared: 0, rendered: 0});
const context = new (window.AudioContext || window.webkitAudioContext)({latencyHint: 'interactive'});
const song = new Song(context);
const assets = new CompositorAssets();
const players = new Map();
const targets = new Map();
const config = {players: [], views: null, layout: 'auto', focus: null, showNames: true, settings: {}, scores: {rateHz: 10}, enabled: true};
let gpu,
	control,
	owner = null,
	audioKey = null,
	audioSerial = 0,
	started = false,
	loadingAudio = false;
let wantedPlaying = true,
	held = false,
	liveAnchored = false,
	following = true,
	disposed = false;
let lastFrame = 0,
	lastState = 0,
	lastScore = 0,
	nextTarget = 1;
let rateOverride = null,
	preroll = null;
let pendingTime = 0,
	baseRate = 1,
	volume = 0.5,
	hitVolume = 0.5;
const audioSettings = new Settings({...defaults(), volume: 1, musicMix: 1, hitSoundMix: hitVolume});
// One scheduler and gain for cut sounds. Its player facade follows the selected audio owner.
const audioPlayer = new Proxy(
	{},
	{
		get:
			(_, key) =>
			(...args) =>
				owner && owner.ready ? owner.player[key](...args) : undefined
	}
);
const hitSounds = new HitSounds(audioPlayer, audioSettings, context, {
	time: () => song.currentTime(),
	speed: () => song.speed,
	playing: () => !!owner?.ready && song.playing && wantedPlaying && !held && !preroll,
	contextTimeAt: (time) => song.contextTimeAt(time),
	voice: () => song.source
});

function report(error) {
	const text = String(error.message || error);
	diagnostics.errors.push(text);
	errorBox.textContent = text;
	errorBox.hidden = false;
	console.error('compositor', error);
}
function clock() {
	if (preroll) return Math.max(0, preroll.time + (wantedPlaying && !held ? (context.currentTime - preroll.at) * baseRate : 0));
	return started ? Math.max(0, song.currentTime() - (owner?.offset || 0)) : pendingTime;
}
// Audio offsets can put the owner's song before zero. Keep the shared audio-context clock moving silently until
// the song begins; no negative offset is ever passed to an AudioBufferSource or media element.
function startSong(localTime) {
	if (localTime < 0) {
		song.pause();
		song.seek(0);
		preroll = {time: localTime - (owner?.offset || 0), at: context.currentTime};
		context.resume().catch(() => {});
	} else {
		preroll = null;
		song.start(localTime);
		if (!wantedPlaying || held) song.pause();
	}
}
function seekClock(time) {
	pendingTime = time;
	if (!started) return;
	const local = time + (owner?.offset || 0);
	if (local < 0 || preroll) startSong(local);
	else song.seek(local);
}

function viewList() {
	return config.views || config.players.map((p) => ({id: p.id, player: p.id}));
}
function visibleViews() {
	return placements(viewList(), config.layout, config.focus, config.players, cssWidth / cssHeight);
}
function quality() {
	const count = visibleViews().length;
	return {
		showHud: false,
		hitScores: false,
		antiAliasing: '0',
		mirrorQuality: 'off',
		screenDisplacementEffects: false,
		reducedDebris: true,
		// the single viewer's side view from behind is a page control, not part of a POV
		orthographicBackEnabled: false,
		gameTrailLength: count > 4 ? 8 : count > 2 ? 10 : 12,
		pixelRatio: count > 4 ? 0.65 : count > 2 ? 0.75 : 0.85
	};
}
function chooseOwner() {
	if (config.audio !== undefined && config.audio !== null) return players.get(config.audio) || null;
	const usable = config.players.map((p) => players.get(p.id)).filter((p) => p?.source && !p.error);
	return autoOwner(usable, owner, mapHash);
}

function mapHash(entry) {
	return entry?.info?.replay?.hash?.toLowerCase() || entry?.loader?.mapHash || '';
}
function duration() {
	return Math.max(0, ...[...players.values()].map((p) => Math.max(0, p.duration - p.offset)));
}
// How many of a sorted list's times are at or before `time`.
function countTo(times, time) {
	let low = 0,
		high = times.length;
	while (low < high) {
		const middle = (low + high) >> 1;
		if (times[middle] <= time) low = middle + 1;
		else high = middle;
	}
	return low;
}
function scoreOf(entry) {
	if (!entry.ready || !entry.drawn) return null;
	const values = entry.player.score_hud();
	if (!values.length) return null;
	const score = Object.fromEntries(
		[
			'score',
			'maxScore',
			'multiplier',
			'multiplierProgress',
			'combo',
			'maxCombo',
			'mistakes',
			'accuracy',
			'energy',
			'fullComboAccuracy'
		].map((key, i) => [key, values[i]])
	);
	const marks = entry.marks();
	if (!marks) return score;
	const base = entry.scoreBase() || {};
	const misses = countTo(marks.miss, entry.time),
		badCuts = countTo(marks.badCut, entry.time);
	return {
		...score,
		maxCombo: Math.max(score.maxCombo, base.maxCombo || 0),
		notesMissed: misses + (base.notesMissed || 0),
		badCuts: badCuts + (base.badCuts || 0),
		bombHits: countTo(marks.bomb, entry.time) + (base.bombHits || 0),
		wallHits: countTo(marks.wall, entry.time) + (base.wallHits || 0),
		goodCuts: countTo(marks.notes, entry.time) - misses - badCuts,
		songPosition: entry.time
	};
}
// The last frame of a replay played out: a TARF at its end, a TA recording after its end packet at its buffered edge.
function ended(entry) {
	if (!entry.ready || entry.source?.kind === 'preview') return false;
	if (entry.live) return !!entry.live.ended && entry.live.edge !== null && entry.time >= entry.live.edge - 0.05;
	return entry.duration > 0 && entry.time >= entry.duration - 0.05;
}
function state() {
	return {
		compositor: true,
		ready:
			players.size > 0 && [...players.values()].every((p) => p.ready || p.error) && (!owner || owner.error || (started && !loadingAudio)),
		audioReady: started && !loadingAudio,
		playing: started && (song.playing || !!preroll) && wantedPlaying && !held,
		time: clock(),
		duration: duration(),
		rate: baseRate,
		mapHash: mapHash(owner) || null,
		map: owner?.session
			? {
					title: owner.session.songName || '',
					subtitle: owner.session.songSubName || '',
					author: owner.session.songAuthor || '',
					mapper: owner.session.mapper || ''
				}
			: null,
		beat: owner?.ready ? owner.player.time_to_beat(clock() + owner.offset) : 0,
		audio: owner?.id || null,
		muted: config.audio === null,
		audioBlocked: context.state !== 'running',
		buffering: held,
		players: [...players.values()].map((p) => ({
			id: p.id,
			platformIds: p.spec.platformIds || [],
			playerId: p.source?.playerId || p.info?.replay?.playerId || p.info?.replay?.playerID || null,
			status: p.error ? 'error' : ended(p) ? 'ended' : p.ready ? (song.playing && p.drawn ? 'playing' : 'ready') : p.live?.status || 'loading',
			error: p.error || null,
			time: p.time,
			duration: p.duration,
			mapHash: mapHash(p),
			environment: p.pack || null,
			score: scoreOf(p),
			sabers: p.customModels.saber.snapshot(),
			notes: p.customModels.note.snapshot(),
			walls: p.customModels.wall.snapshot()
		})),
		views: visibleViews().map((v) => ({id: v.id, player: v.player, rect: v.rect})),
		diagnostics: {
			devices: gpu ? 1 : 0,
			audioTracks: audioKey && config.audio !== null && !owner?.descriptor?.silent ? 1 : 0,
			targets: gpu?.target_count() || 0,
			prepared: diagnostics.prepared,
			rendered: diagnostics.rendered,
			frames: diagnostics.frameCount || 0,
			cpuMs: diagnostics.cpuMs || 0,
			assets: assets.stats(),
			gpuAssets: gpu ? JSON.parse(gpu.asset_stats()) : null
		}
	};
}

class Entry {
	constructor(spec) {
		this.id = spec.id;
		this.time = 0;
		this.duration = 0;
		this.ready = false;
		this.player = gpu.create_player();
		this.source = spec.source || null;
		this.sourceKey = JSON.stringify(this.source);
		this.settings = new Settings({...quality(), ...config.settings, ...spec.settings});
		this.settings.user = defaults();
		this.settings.compose();
		this.visualPlayer = new Proxy(this.player, {
			get: (player, key) =>
				typeof player[key] === 'function'
					? (...args) => {
							if (!this.gone) return player[key](...args);
						}
					: player[key]
		});
		this.hitScores = new HitScores(this.visualPlayer, this.settings);
		this.hitScoresUi = new HitScoresUi(this.hitScores, this.settings, {headless: true});
		this.mapSettings = new MapSettings(this.player, this.settings, {headless: true});
		this.switches = new ViewerSwitches(this.player, this.settings, {isHead: () => true});
		this.colors = new Colors(this.player, this.settings, {headless: true});
		this.customModels = customModels(this.player, this.settings, {headless: true});
		this.settings.onChange(() => this.apply());
		this.tasks = new Set();
		this.update(spec);
		this.objectTask = this.track(
			assets.pack(dataUrl(DATA.objects)).then((bytes) => {
				if (!this.gone) this.player.load_objects(bytes);
			})
		);
		this.apply();
	}

	track(promise) {
		this.tasks.add(promise);
		promise.finally(() => this.tasks.delete(promise)).catch(() => {});
		return promise;
	}
	update(spec) {
		this.spec = spec;
		this.offset = spec.offsetSeconds || 0;
		if (spec.scoreBase && JSON.stringify(spec.scoreBase) !== JSON.stringify(this.bases?.at(-1)?.value)) {
			this.bases = [...(this.bases || []), {value: spec.scoreBase, at: performance.now()}].slice(-30);
		}
		this.settings.page = {...quality(), ...config.settings, ...spec.settings};
		this.settings.setPage(this.settings.page);
		const selected = this.settings.get('environment');
		if (this.scene !== undefined && selected !== this.selectedEnvironment) this.environment(this.scene);
	}
	apply() {
		const p = this.player,
			s = this.settings;
		p.set_view(
			!!s.get('disableJumps'),
			s.get('showNoteModifierVisuals') !== false,
			s.num('movementSmoothing') || 0,
			s.num('saberOffset') || 0,
			!!s.get('showTreecks'),
			!!s.get('highlightErrors'),
			!!s.get('highlight115s')
		);
		p.set_fpv(
			s.num('cameraZPosition'),
			s.num('cameraXRotation'),
			s.num('cameraPositionSmoothing'),
			s.num('cameraRotationSmoothing'),
			!!s.get('forceForwardLookDirection'),
			s.num('fov'),
			s.num('cameraUprightTilt') || 0
		);
		p.set_camera_mode(1);
		const jump = {dynamic: 1, static: 2, distance: 3}[s.get('noteJumpType')] || 0;
		const value = jump === 1 ? s.num('noteJumpStartBeatOffset') : jump === 2 ? s.num('noteJumpFixedDuration') : 0;
		p.set_start_jump(jump, value || 0);
		if (this.ready) p.set_jump(jump, value || 0);
	}
	// TA's counts before a live stream was joined: the latest base sent for a song time up to the first frame drawn,
	// kept once found. A new recording starts over.
	scoreBase() {
		if (!this.live) return null;
		this.firstTime ??= this.time;
		this.base ||= (this.bases || []).filter((b) => (b.value.songPosition ?? 0) <= this.firstTime + 0.05).at(-1)?.value || null;
		return this.base;
	}
	// Sorted times of the notes, misses, bad cuts, bombs hit and walls entered, from the session's timeline. It grows
	// while a replay's frames arrive, so it is read again now and then (a live one more often).
	marks() {
		const now = performance.now();
		if (!this.timeline || now - this.timeline.at > (this.live ? 500 : 2000)) {
			let data;
			try {
				data = JSON.parse(this.player.timeline() || '{}');
			} catch (e) {
				return null;
			}
			const times = (type) => (data.markers || []).filter((m) => m.type === type).map((m) => m.time).sort((a, b) => a - b);
			const notes = (data.accuracy || []).map((a) => a[0]).sort((a, b) => a - b);
			this.timeline = {at: now, notes, miss: times('miss'), badCut: times('badCut'), bomb: times('bomb'), wall: times('wall')};
		}
		return this.timeline;
	}
	environment(scene) {
		this.scene = scene;
		this.selectedEnvironment = this.settings.get('environment');
		const chosen = this.selectedEnvironment;
		const pack = chosen && chosen !== 'map' ? DATA.scenes[chosen] || chosen : DATA.scenes[scene] || 'weave';
		if (this.pack === pack && this.envTask) return this.envTask;
		this.pack = pack;
		this.envDone = false;
		const previous = this.envTask;
		this.envTask = this.track(
			(async () => {
				if (previous) await previous.catch(() => {});
				const bytes = await assets.pack(packUrl(pack));
				if (this.gone || pack !== this.pack) return;
				this.player.env_stream_begin();
				for (let at = 0; at < bytes.length; at += 65536) {
					if (this.gone || pack !== this.pack) return;
					const state = gpu.environment_chunk(this.player, packUrl(pack), bytes.subarray(at, at + 65536));
					if (state >= 1) this.player.step_env(3);
					await yieldTask();
				}
				this.player.env_stream_end();
				while (!this.player.step_env(3)) {
					await yieldTask();
					if (this.gone) return;
				}
				if (this.gone) return;
				this.switches.environment(pack, scene);
				this.envDone = true;
				this.checkReady();
			})()
		);
		this.envTask.catch((error) => this.fail(error));
		return this.envTask;
	}
	newLoad(run, options = {}) {
		this.loader?.abort();
		if (owner === this) {
			preroll = null;
			if (this.live) following = true;
			audioSerial++;
			audioKey = null;
			started = false;
			liveAnchored = false;
			song.release();
		}
		this.ready = false;
		this.error = null;
		this.session = null;
		this.descriptor = null;
		this.time = 0;
		this.duration = 0;
		this.drawn = false;
		this.timeline = null;
		// bases sent just before a recording's start packet are for it; older ones were for the last song
		this.bases = (this.bases || []).filter((b) => performance.now() - b.at < 3000);
		this.base = null;
		this.firstTime = undefined;
		this.switches.reset();
		this.colors.recordedColors(null);
		this.hitScoresUi.recordedProfile(null);
		this.mapSettings.newLoad();
		const token = (this.loadToken = (this.loadToken || 0) + 1);
		const valid = () => !this.gone && token === this.loadToken;
		const descriptor = (value) => {
			if (valid()) {
				this.descriptor = value;
				syncAudio();
			}
		};
		let chunks = [];
		const hooks = {
			status: (text) => {
				if (valid()) this.status = text;
			},
			timing: () => {},
			info: (info) => {
				if (valid()) this.info = info;
			},
			recorded: (header) => {
				if (valid()) {
					this.colors.recordedColors(header.colors);
					this.hitScoresUi.recordedProfile(header.hsv);
				}
			},
			zenWalls: () => ZEN_WALLS[this.settings.get('zenWalls')] || 0,
			environment: (scene) => {
				if (valid()) {
					this.mapSettings.load();
					this.environment(scene);
				}
			},
			song: {
				url: (url, duration) => descriptor({url: net(url), duration}),
				whole: (bytes) => descriptor({bytes}),
				pushed: () => {
					chunks = [];
				},
				push: (bytes) => chunks.push(bytes.slice()),
				end: () => {
					const bytes = new Uint8Array(chunks.reduce((n, c) => n + c.length, 0));
					let at = 0;
					for (const c of chunks) {
						bytes.set(c, at);
						at += c.length;
					}
					descriptor({bytes});
					chunks = [];
				},
				restart: () => {
					chunks = [];
				}
			},
			ready: (session) => {
				if (!valid()) return;
				this.session = session;
				this.duration = session.duration || session.songDuration || session.replayEnd || 0;
				this.switches.session();
				this.colors.apply();
				this.mapSettings.load();
				this.contentDone = false;
				const content = this.player.vivify_request() !== 'null' && params.get('vivify') !== '0';
				this.track(
					(content
						? import('./vivify.js').then(({Vivify}) => {
								if (!valid()) return;
								this.vivify = new Vivify(this.visualPlayer, {
									mark: () => {},
									scheduleFrame: (callback) => {
										this.videoTick = callback;
									}
								});
								return this.vivify.open({loader: this.loader, replayInfo: this.info?.replay}, valid);
							})
						: Promise.resolve()
					).then(() => {
						if (valid()) {
							this.contentDone = true;
							this.mapSettings.vivify();
							this.checkReady();
						}
					})
				).catch((error) => {
					if (valid()) this.fail(error);
				});
			},
			failed: (message) => {
				if (valid()) this.fail(message);
			}
		};
		const guarded = new Proxy(this.player, {
			get: (player, key) =>
				typeof player[key] === 'function'
					? (...args) => {
							if (!valid()) throw new DOMException('Replay load replaced', 'AbortError');
							return player[key](...args);
						}
					: player[key]
		});
		const loader = (this.loader = new Loader(guarded, hooks, {
			whole: true,
			startTime: Math.max(0, clock() + this.offset),
			resources: assets
		}));
		const l = (this.load = {loader, started: false, session: null});
		if (options.live) l.live = options.live(l);
		const result = run(loader);
		if (result?.then)
			this.track(result).catch((error) => {
				if (valid()) this.fail(error);
			});
		return l;
	}
	checkReady() {
		if (this.gone || !this.session || !this.envDone || !this.contentDone) return;
		this.track(
			this.objectTask.then(() => {
				if (this.gone || !this.session || !this.envDone || !this.contentDone) return;
				this.ready = true;
				this.load.started = true;
				this.load.session = this.session;
				this.apply();
				if (this.settings.get('showHud') && !this.hud) this.hud = new Hud(this.visualPlayer, this.settings, {headless: true});
				if (!this.descriptor) {
					const bytes = this.player.take_song();
					if (bytes?.length) this.descriptor = {bytes};
				}
				if (this.descriptor?.duration) this.duration = this.descriptor.duration;
				const token = this.loadToken;
				this.loader.mapComplete.then(() => {
					if (!this.gone && token === this.loadToken && !this.descriptor) {
						this.descriptor = {silent: true};
						syncAudio();
					}
				});
				syncAudio();
			})
		).catch((error) => this.fail(error));
	}
	fail(error) {
		if (this.gone) return;
		this.error = String(error.message || error);
		this.ready = false;
		console.warn(`compositor player ${this.id}:`, error);
	}
	open() {
		const source = this.source;
		if (!source) return;
		if (source.kind === 'taLive') {
			this.live = new TaLiveView(
				{
					newLoad: (run, options) => this.newLoad(run, options),
					load: () => this.load,
					// Stream shutdown must not pause the other players' shared transport.
					song: {pause: () => {}},
					hitSoundsRefresh: () => {}
				},
				{socket: source.socket, delay: source.delay}
			);
			this.live.start(source.playerId);
		} else if (source.kind === 'live') this.openBeatLeader(source);
		else
			this.newLoad((loader) => {
				switch (source.kind) {
					case 'tarf':
						return loader.loadTarfUrl(source.path, source.map);
					case 'link':
						return loader.loadLink(source.link);
					case 'files':
						return loader.loadUrls(source.map, source.bsor);
					case 'score':
						return loader.loadScore(source.scoreId, {countWatch: false});
					case 'preview':
						return source.replay === 'beatleader' ? this.openTopReplay(loader, source) : this.openPreview(loader, source);
				}
			});
	}
	openPreview(loader, source) {
		return loader.loadPreview(source.source, {
			mode: source.mode,
			difficulty: source.difficulty,
			zen: this.settings.get('lightshowMode') === 'full-lightshow'
		});
	}
	async openTopReplay(loader, source) {
		const scoreId = await topScoreId(source.source, source.difficulty, source.mode).catch(() => null);
		this.replayAvailable = !!scoreId;
		return scoreId ? loader.loadScore(scoreId, {countWatch: false}) : this.openPreview(loader, source);
	}
	openBeatLeader(source) {
		const socket = (this.socket = new LiveSocket({url: liveSocketUrl(new URLSearchParams()).url, playerId: source.playerId}));
		this.live = {first: null, edge: null, delay: source.delay || 2, status: 'connecting', ended: false, stop: () => socket.stop()};
		const open = (summary) => {
			if (!summary?.info || summary.id === this.recordingId) return;
			this.recordingId = summary.id;
			const l = this.newLoad((loader) => loader.loadLive(summary, socket.state?.channel?.map));
			this.feed = new LiveFeed(l, summary.id, this.live.delay);
			socket.mirror.rewind();
			pull();
		};
		const pull = () => {
			const bytes = socket.mirror.take();
			if (!bytes || !this.feed || bytes.id !== this.recordingId) return;
			try {
				this.feed.push(bytes.bytes, bytes.from);
				this.live.first = this.feed.firstTime;
				this.live.edge = this.feed.lastTime;
				this.live.status = this.ready ? 'watching' : 'buffering';
				if (socket.mirror.rec?.finished) {
					this.feed.finish();
					this.live.ended = true;
				}
			} catch (error) {
				this.fail(error);
			}
		};
		socket.on('state', (message) => {
			if (message.channel?.recording) open(message.channel.recording);
		});
		socket.on('recording', (message) => {
			if (message.event === 'started') {
				this.live.ended = false;
				open(message.recording);
			} else if (message.event === 'ended' && message.recording.id === this.recordingId) {
				this.feed?.finish();
				this.live.ended = true;
			}
		});
		socket.on('recordingBytes', pull);
		socket.on('refused', (error) => this.fail(error.error || error.code));
		socket.on('open', () => (this.live.status = 'waiting'));
		socket.on('close', () => (this.live.status = 'reconnecting'));
		socket.start();
	}
	dispose() {
		this.gone = true;
		for (const model of Object.values(this.customModels)) model.dispose();
		this.live?.stop();
		this.videoTick?.();
		this.videoTick = null;
		this.loader?.abort();
		this.loadToken++;
		// Abort stops future loader feeds. A setup slice already running finishes before freeing its wasm owner.
		Promise.allSettled([...this.tasks]).then(() => {
			this.settings.listeners.length = 0;
			this.player.free();
		});
	}
}

function syncAudio() {
	const selected = chooseOwner();
	if (owner !== selected) {
		pendingTime = clock();
		owner = selected;
		preroll = null;
		if (owner?.live) following = true;
		audioKey = null;
		audioSerial++;
		started = false;
		liveAnchored = false;
		song.release();
		hitSounds.refreshTimes(true);
	}
	if (!owner?.ready || !owner.descriptor) return;
	if (!owner.live && [...players.values()].some((p) => p.source && !p.ready && !p.error)) return;
	const key = `${owner.id}:${owner.loadToken}`;
	if (key === audioKey) return;
	audioKey = key;
	const serial = ++audioSerial;
	const descriptor = owner.descriptor;
	if (rateOverride === null) baseRate = Math.max(0.01, Math.min(2, replaySpeed(owner.info?.replay)));
	loadingAudio = true;
	started = false;
	liveAnchored = false;
	song.release();
	const load = descriptor.silent
		? song.noSong()
		: descriptor.url
			? song.load(descriptor.url, {whole: true, duration: descriptor.duration})
			: song.loadBytes(descriptor.bytes, {whole: true});
	Promise.resolve(load).then(
		() => {
			if (serial !== audioSerial || disposed) return;
			loadingAudio = false;
			owner.duration = song.duration || owner.duration;
			for (const entry of players.values()) if (mapHash(entry) === mapHash(owner)) entry.duration = song.duration || entry.duration;
			const at =
				owner.live && following ? Math.max(owner.live.first || 0, (owner.live.edge || 0) - owner.live.delay) : pendingTime + owner.offset;
			pendingTime = Math.max(0, at - owner.offset);
			song.setSpeed(baseRate);
			song.setVolume(config.audio === null ? 0 : volume);
			startSong(at);
			started = true;
			liveAnchored = !!owner.live;
			if (!wantedPlaying) song.pause();
			hitSounds.refreshTimes(true);
			hitSounds.resync();
		},
		(error) => {
			if (serial === audioSerial) {
				loadingAudio = false;
				owner?.fail(`song: ${error.message || error}`);
			}
		}
	);
}

function playerSettings(id, values) {
	const entry = players.get(id);
	if (!entry) throw new Error(`unknown compositor player ${id}`);
	const spec = {...entry.spec, settings: {...entry.spec.settings, ...values}};
	config.players = config.players.map((p) => (p.id === id ? spec : p));
	entry.update(spec);
}

function effectiveSettings(id) {
	if (id === undefined) return {...defaults(), ...quality(), ...config.settings};
	const entry = players.get(id);
	if (!entry) throw new Error(`unknown compositor player ${id}`);
	return {...entry.settings.settings};
}

async function configure(value) {
	if (value.source || value.showcase || value.view) throw new Error('use compositor.players and compositor.views on the compositor page');
	const patch = value.compositor || {};
	const previousTime = clock(),
		previousOffset = owner?.offset;
	const previousViews = JSON.stringify([config.views, config.layout, config.focus]);
	const next = {...config, ...patch, settings: {...config.settings, ...value.settings, ...patch.settings}};
	if (patch.players) {
		next.players = patch.players.map((p) => ({...(config.players.find((old) => old.id === p.id) || {}), ...p}));
		if (patch.views === undefined && config.views === null) next.views = null;
	}
	const ids = new Set(next.players.map((p) => p.id));
	for (const v of next.views || []) if (!ids.has(v.player)) throw new Error(`view ${v.id} refers to missing player ${v.player}`);
	if (next.audio !== undefined && next.audio !== null && !ids.has(next.audio)) throw new Error('audio must name a player or be null');
	const views = next.views || next.players.map((p) => ({id: p.id, player: p.id}));
	if (next.focus && !views.some((v) => v.id === next.focus)) throw new Error('focus must name a view or be null');
	Object.assign(config, next);
	for (const [id, entry] of players) {
		const spec = next.players.find((p) => p.id === id);
		const retry = entry.error && patch.players?.some((p) => p.id === id && Object.hasOwn(p, 'source'));
		if (!spec || retry || JSON.stringify(spec.source || null) !== entry.sourceKey) {
			entry.dispose();
			players.delete(id);
		}
	}
	for (const spec of config.players) {
		const entry = players.get(spec.id);
		if (entry) entry.update(spec);
		else {
			const created = new Entry(spec);
			players.set(spec.id, created);
			created.open();
		}
	}
	const visible = visibleViews();
	const retained = [];
	for (const view of visible) {
		if (!targets.has(view.id)) targets.set(view.id, nextTarget++);
		retained.push(targets.get(view.id));
	}
	for (const id of targets.keys()) if (!visible.some((v) => v.id === id)) targets.delete(id);
	gpu.retain(new Uint32Array(retained));
	if (previousViews !== JSON.stringify([config.views, config.layout, config.focus]))
		for (const entry of players.values()) gpu.release_targets(entry.player);
	updateLabels();
	if (started && owner && previousOffset !== owner.offset) {
		seekClock(previousTime);
		hitSounds.resync();
	}
	syncAudio();
	if (value.transport || patch.transport) await transport({...value.transport, ...patch.transport});
}
async function transport(value) {
	if (preroll) preroll = {time: clock(), at: context.currentTime};
	if (value.playing !== undefined) wantedPlaying = value.playing;
	if (value.rate !== undefined) {
		rateOverride = baseRate = value.rate;
		song.setSpeed(baseRate);
	}
	if (value.volume !== undefined) volume = value.volume;
	if (value.hitsoundVolume !== undefined) hitVolume = value.hitsoundVolume;
	if (value.time !== undefined) {
		pendingTime = value.time;
		following = false;
		if (started) seekClock(value.time);
		hitSounds.resync();
	}
	song.setVolume(config.audio === null ? 0 : volume);
	audioSettings.setPage({...config.settings, ...owner?.spec.settings, volume: config.audio === null ? 0 : 1, hitSoundMix: hitVolume});
	if (started) {
		if (!wantedPlaying || held || preroll) song.pause();
		else song.resume();
	}
}
function goLive() {
	following = true;
	wantedPlaying = true;
	if (owner?.live?.edge !== null && owner?.live?.edge !== undefined) {
		const at = Math.max(owner.live.first || 0, owner.live.edge - owner.live.delay);
		pendingTime = Math.max(0, at - owner.offset);
		if (started) song.seek(at);
	}
	hitSounds.resync();
}
function stop() {
	for (const entry of players.values()) entry.dispose();
	players.clear();
	owner = null;
	preroll = null;
	audioKey = null;
	audioSerial++;
	started = false;
	loadingAudio = false;
	pendingTime = 0;
	song.release();
	hitSounds.refreshTimes(true);
	config.players = [];
	config.views = null;
	config.focus = null;
	delete config.audio;
	following = true;
	gpu.retain(new Uint32Array());
	labels.replaceChildren();
}
function updateLabels() {
	labels.replaceChildren();
	for (const view of visibleViews()) {
		const label = document.createElement('div');
		label.className = 'tile-label';
		label.dataset.view = view.id;
		const [x, y, w, h] = view.rect;
		Object.assign(label.style, {left: `${x * 100}%`, top: `${y * 100}%`, width: `${w * 100}%`, height: `${h * 100}%`});
		const name = document.createElement('strong');
		name.textContent = players.get(view.player)?.spec.name || view.player;
		name.hidden = !config.showNames;
		const status = document.createElement('span');
		label.append(name, status);
		if (view.textColor) label.style.color = view.textColor;
		labels.append(label);
	}
}
function liveClock() {
	held = false;
	if (!owner?.live || !started || !liveAnchored) return;
	const map = mapHash(owner);
	const {active, edge, delay, end} = liveBounds([...players.values()].filter((p) => p.ready && p.live && mapHash(p) === map));
	let t = clock();
	if (!active.length) {
		held = end === null;
		if (held || !wantedPlaying || t >= end) {
			if (song.playing) song.pause();
		} else {
			if (song.speed !== baseRate) song.setSpeed(baseRate);
			if (!song.playing) song.resume();
		}
		return;
	}
	if (following && t > edge + 0.05) {
		song.seek(Math.max(0, edge - delay) + owner.offset);
		t = clock();
		hitSounds.resync();
	}
	held =
		t >= edge - 0.1 ||
		active.some((p) => {
			let paused = false;
			for (const event of p.live.pauseEvents || []) {
				if (event.timeSeconds > t + p.offset + 0.02) break;
				paused = event.paused;
			}
			return paused;
		});
	if (held || !wantedPlaying) {
		if (song.playing) song.pause();
	} else if (wantedPlaying) {
		if (!song.playing && edge - t < Math.min(delay, 0.5)) {
			held = true;
			return;
		}
		if (!song.playing) song.resume();
		// Absorb ordinary drift gently; explicit go-live and recording changes are the only catch-up seeks.
		const drift = edge - delay - t;
		song.setSpeed(following && Math.abs(drift) > 0.2 ? baseRate * (1 + Math.max(-0.05, Math.min(0.05, drift * 0.025))) : baseRate);
	}
}
// An uncaptured error (out of memory at a large canvas) halves the canvas pixel budget; a lost device is fatal.
function gpuStatus() {
	const status = gpu.gpu_status();
	if (!status) return;
	if (!status.startsWith('error')) throw new Error(`device lost: ${status.slice(6)}`);
	console.warn(`[gpu] ${status}`);
	const pixels = canvas.width * canvas.height;
	if (pixels > 1920 * 1080) canvasBudget = Math.max(1920 * 1080, Math.floor(pixels / 2));
}
function frame(now) {
	if (disposed) return;
	requestAnimationFrame(frame);
	try {
		const cpuStart = performance.now();
		const views = config.enabled ? visibleViews() : [];
		const visiblePlayers = new Set(views.map((v) => v.player));
		const caps = [...visiblePlayers].map((id) => players.get(id)?.settings.num('fpsLimit') || 0).filter((n) => n > 0);
		const fps = caps.length ? Math.min(...caps) : 0;
		if (fps && now - lastFrame < 1000 / fps - 0.5) return;
		lastFrame = now;
		gpuStatus();
		const ratio = Math.min(devicePixelRatio || 1, 2, maxCanvas / cssWidth, maxCanvas / cssHeight, Math.sqrt(canvasBudget / (cssWidth * cssHeight)));
		const width = Math.max(1, Math.round(cssWidth * ratio)),
			height = Math.max(1, Math.round(cssHeight * ratio));
		if (canvas.width !== width || canvas.height !== height) {
			canvas.width = width;
			canvas.height = height;
			gpu.resize(width, height);
			updateLabels();
		}
		syncAudio();
		liveClock();
		const t = clock();
		if (preroll && t + (owner?.offset || 0) >= 0) startSong(t + owner.offset);
		if (owner?.ready && owner.live && !visiblePlayers.has(owner.id) && owner.player.live_apply(t + owner.offset, 0.1))
			hitSounds.refreshTimes(true);
		if (!owner?.live && started && t >= duration() && duration() > 0) {
			if (config.settings.loopReplays) {
				song.seek(owner?.offset || 0);
				hitSounds.resync();
			} else {
				wantedPlaying = false;
				song.pause();
			}
		}
		for (const entry of players.values()) entry.drawn = false;
		if (gpu.begin()) {
			const prepared = new Set();
			for (const view of views) {
				const entry = players.get(view.player);
				if (!entry?.ready || entry.error) continue;
				if (entry.live && owner?.live && mapHash(entry) !== mapHash(owner)) {
					entry.drawn = false;
					continue;
				}
				let local = Math.max(0, t + entry.offset);
				if (entry.live) {
					if (entry.live.first !== null && local < entry.live.first - 0.05) continue;
					local = Math.min(local, entry.live.edge ?? local);
				}
				const [nx, ny, nw, nh] = view.rect;
				const x = Math.round(nx * width),
					y = Math.round(ny * height);
				const w = Math.max(1, Math.round((nx + nw) * width) - x),
					h = Math.max(1, Math.round((ny + nh) * height) - y);
				if (!prepared.has(entry)) {
					if (entry.live && entry.player.live_apply(local, 0.1) && entry === owner) hitSounds.refreshTimes(true);
					entry.hitScores.frame(local, entry.source?.kind !== 'preview' && entry.settings.get('lightshowMode') !== 'full-lightshow');
					if (!gpu.prepare(entry.player, local, w, h)) continue;
					prepared.add(entry);
					entry.time = local;
					diagnostics.prepared++;
				}
				const camera = view.camera || {mode: 'pov'};
				gpu.render(
					entry.player,
					targets.get(view.id),
					local,
					x,
					y,
					w,
					h,
					view.renderScale || entry.settings.num('pixelRatio') || 1,
					camera.mode === 'free',
					camera.mode === 'raw',
					camera.px || 0,
					camera.py ?? 1.7,
					camera.pz ?? -2,
					camera.ry || 0,
					camera.rx || 0,
					camera.fov || (camera.mode === 'free' ? 80 : 0)
				);
				entry.drawn = true;
				diagnostics.rendered++;
			}
			for (const entry of prepared) {
				if (entry.settings.get('showHud') && !entry.hud) entry.hud = new Hud(entry.visualPlayer, entry.settings, {headless: true});
				entry.hud?.update({session: true, preview: entry.source?.kind === 'preview', paused: !song.playing, finished: false});
				const tick = entry.videoTick;
				entry.videoTick = null;
				tick?.();
				gpu.finish_player(entry.player);
			}
			gpu.present();
		}
		diagnostics.cpuMs = performance.now() - cpuStart;
		diagnostics.frameCount = (diagnostics.frameCount || 0) + 1;
		play.hidden = context.state === 'running' || !wantedPlaying || !players.size;
		if (now - lastState >= 250) {
			lastState = now;
			const snapshot = state();
			diagnostics.state = snapshot;
			control.emit({type: 'replayx:state', state: snapshot});
			for (const type of ['beatkhana:replay-compositor-state', 'beatkhana:multiview-state']) control.emit({type, ...snapshot});
			for (const label of labels.children) {
				const view = views.find((v) => v.id === label.dataset.view);
				const entry = view && players.get(view.player);
				// a view's own waiting text and background stand in while its player has nothing on screen
				const waiting = !!view?.waitingText && !entry?.error && (!entry?.drawn || ended(entry));
				label.classList.toggle('waiting', waiting);
				label.style.background = (waiting || !entry?.drawn) && view?.background ? view.background : '';
				label.lastChild.textContent = entry?.error || (waiting ? view.waitingText : entry?.ready ? '' : entry?.status || entry?.live?.status || 'Waiting for replay');
			}
		}
		if (config.scores.rateHz && now - lastScore >= 1000 / config.scores.rateHz) {
			lastScore = now;
			const scores = {
				players: [...players.values()].map((p) => ({
					id: p.id,
					playerId: p.source?.playerId || null,
					platformIds: p.spec.platformIds || [],
					score: scoreOf(p),
					time: p.time
				}))
			};
			control.emit({type: 'replayx:scores', ...scores});
			control.emit({type: 'beatkhana:multiview-scores', ...scores});
		}
	} catch (error) {
		disposed = true;
		song.pause();
		report(error);
	}
}

play.addEventListener('click', () => {
	song.unlock();
	context.resume().then(() => {
		if (wantedPlaying && !held && started) song.resume();
	});
});
window.addEventListener('pagehide', () => {
	disposed = true;
	stop();
	assets.clear();
	resizeObserver.disconnect();
	context.close();
	gpu?.free();
});

try {
	await init();
	gpu = await GpuCompositor.create(canvas);
	maxCanvas = gpu.gpu_device().limits.maxTextureDimension2D;
	diagnostics.gpu = gpu;
	diagnostics.song = song;
	diagnostics.players = players;
	let initialConfig, configError;
	if (params.has('config')) {
		try {
			initialConfig = await fetchConfig(params.get('config'), location.href);
		} catch (error) {
			configError = `configuration: ${error.message || error}`;
		}
	}
	control = new EmbedControl({
		initialConfig,
		features: ['scoreBase', 'viewLabels'],
		configure,
		transport,
		state,
		settings: effectiveSettings,
		playerSettings,
		goLive,
		stop
	});
	window.addEventListener('message', (event) => {
		if (!event.data?.type?.startsWith('beatkhana:')) return;
		if (
			!['beatkhana:replay-compositor-config', 'beatkhana:multiview-config', 'beatkhana:replay-compositor-transport'].includes(
				event.data.type
			)
		)
			return;
		if (!control.accepts(event)) return;
		control.queue = control.queue.then(async () => {
			try {
				const adapted = legacyCompositor(event.data, location.href);
				if (adapted) await configure(adapted);
			} catch (error) {
				control.reply(event.source, {
					type: 'replayx:result',
					ok: false,
					requestId: event.data.requestId || null,
					error: String(error.message || error)
				});
			}
		});
	});
	for (const type of ['beatkhana:replay-compositor-ready', 'beatkhana:multiview-ready']) control.emit({type});
	requestAnimationFrame(frame);
	if (configError) {
		await control.queue;
		report(configError);
		control.emit({type: 'replayx:error', error: configError});
	}
} catch (error) {
	report(error);
}
