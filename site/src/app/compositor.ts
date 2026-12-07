// The compositor page (compositor.html): one canvas / device, one music clock and independent player simulations.
// Camera views refer to players by id.
import {mountCompositor, type TileLabel} from '../islands/compositor/compositor-view.svelte.ts';
import DATA from '../../../shared/data.json' with {type: 'json'};
import {CompositorAssets} from './compositor-assets.ts';
import {autoOwner, legacyCompositor, liveBounds, placements, type CompositorConfig, type LiveState, type Placed, type PlayerSpec, type ScoreBase, type ViewSpec} from './compositor-protocol.ts';
import {customModels} from './custom-models.svelte.ts';
import {EmbedControl, fetchConfig, type Config, type Source, type Transport} from './embed.ts';
import {HitScoreConfigs} from './hit-score-configs.svelte.ts';
import {HitScores} from './hit-scores.ts';
import {HitSounds, type HitSoundsPlayer} from './hitsounds.ts';
import {Hud} from './hud.ts';
import type {LiveFeed, LiveSocket, RecordingSummary} from './live-shell.ts';
import {Loader, yieldTask} from './loader.ts';
import {MapSettings} from './map-settings.ts';
import {dataUrl, net} from './net.ts';
import {packUrl} from './pack.ts';
import init, {Compositor as GpuCompositor, replay_speed, type Player} from './pkg/bsr_web.js';
import {ZEN_WALLS} from './query.ts';
import {defaults, Settings, type Values} from './settings.ts';
import {SceneIndex} from './boot-pkg.ts';
import {Song} from './song.ts';
import type {TaLiveView} from './ta-live.ts';
import type {Vivify} from './vivify.ts';
import {topScoreId} from './top-replay.ts';
import {ViewerSettings} from './viewer.ts';

const page = mountCompositor(document.body);
const canvas = page.canvas;
const params = new URLSearchParams(location.search);
const scenes = new SceneIndex(JSON.stringify(DATA.scenes));
let cssWidth = Math.max(1, window.innerWidth),
	cssHeight = Math.max(1, window.innerHeight),
	maxCanvas = 8192,
	canvasBudget = Infinity;
const resizeObserver = new ResizeObserver(([entry]) => {
	cssWidth = Math.max(1, entry.contentRect.width);
	cssHeight = Math.max(1, entry.contentRect.height);
});
resizeObserver.observe(canvas);

interface Diagnostics {
	compositor: true;
	frames: unknown[];
	errors: string[];
	prepared: number;
	rendered: number;
	frameCount?: number;
	cpuMs?: number;
	state?: object;
	gpu?: GpuCompositor;
	song?: Song;
	players?: Map<string, Entry>;
}

const diagnostics: Diagnostics = ((window as unknown as {__bsr: Diagnostics}).__bsr = {compositor: true, frames: [], errors: [], prepared: 0, rendered: 0});
const context = new (window.AudioContext || (window as unknown as {webkitAudioContext: typeof AudioContext}).webkitAudioContext)({latencyHint: 'interactive'});
const song = new Song(context);
const assets = new CompositorAssets();
const players = new Map<string, Entry>();
const targets = new Map<string, number>();

interface State extends Required<Omit<CompositorConfig, 'transport' | 'audio' | 'views'>> {
	views: ViewSpec[] | null;
	audio?: string | null;
}

const config: State = {players: [], views: null, layout: 'auto', focus: null, showNames: true, settings: {}, scores: {rateHz: 10}, enabled: true};
let gpu: GpuCompositor | undefined,
	control: EmbedControl,
	owner: Entry | null = null,
	audioKey: string | null = null,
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
let rateOverride: number | null = null,
	preroll: {time: number; at: number} | null = null;
let pendingTime = 0,
	baseRate = 1,
	volume = 0.5,
	hitVolume = 0.5;
const audioSettings = new Settings({...defaults(), volume: 1, musicMix: 1, hitSoundMix: hitVolume});
// One scheduler and gain for cut sounds. Its player facade follows the selected audio owner.
const audioPlayer = new Proxy(
	{} as HitSoundsPlayer,
	{
		get:
			(_, key) =>
			(...args: unknown[]) =>
				owner && owner.ready ? (owner.player as unknown as Record<string | symbol, (...a: unknown[]) => unknown>)[key](...args) : undefined,
	},
);
const hitSounds = new HitSounds(audioPlayer, audioSettings, context, {
	time: () => song.currentTime(),
	speed: () => song.speed,
	playing: () => !!(owner?.ready && song.playing && wantedPlaying && !held && !preroll),
	contextTimeAt: (time: number) => song.contextTimeAt(time),
	voice: () => song.source,
});

const errorText = (error: unknown) => String((error as Error)?.message || error);

function report(error: unknown) {
	const text = errorText(error);
	diagnostics.errors.push(text);
	page.error = text;
	console.error('compositor', error);
}
function clock(): number {
	if (preroll) return Math.max(0, preroll.time + (wantedPlaying && !held ? (context.currentTime - preroll.at) * baseRate : 0));
	return started ? Math.max(0, song.currentTime() - (owner?.offset || 0)) : pendingTime;
}
// Audio offsets can put the owner's song before zero. Keep the shared audio-context clock moving silently until
// the song begins; no negative offset is ever passed to an AudioBufferSource or media element.
function startSong(localTime: number) {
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
function seekClock(time: number) {
	pendingTime = time;
	if (!started) return;
	const local = time + (owner?.offset || 0);
	if (local < 0 || preroll) startSong(local);
	else song.seek(local);
}

function viewList(): ViewSpec[] {
	return config.views || config.players.map(p => ({id: p.id, player: p.id}));
}
function visibleViews(): Placed[] {
	return placements(viewList(), config.layout, config.focus, config.players, cssWidth / cssHeight);
}
function quality(): Values {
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
		pixelRatio: count > 4 ? 0.65 : count > 2 ? 0.75 : 0.85,
	};
}
function chooseOwner(): Entry | null {
	if (config.audio !== undefined && config.audio !== null) return players.get(config.audio) || null;
	const usable = config.players.map(p => players.get(p.id)).filter((p): p is Entry => !!p?.source && !p.error);
	return autoOwner(usable, owner, mapHash);
}

function mapHash(entry: Entry | null | undefined): string {
	return entry?.info?.replay?.hash?.toLowerCase() || entry?.loader?.mapHash || '';
}
function duration(): number {
	return Math.max(0, ...[...players.values()].map(p => Math.max(0, p.duration - p.offset)));
}
// How many of a sorted list's times are at or before `time`.
function countTo(times: number[], time: number): number {
	let low = 0,
		high = times.length;
	while (low < high) {
		const middle = (low + high) >> 1;
		if (times[middle] <= time) low = middle + 1;
		else high = middle;
	}
	return low;
}
const SCORE_KEYS = ['score', 'maxScore', 'multiplier', 'multiplierProgress', 'combo', 'maxCombo', 'mistakes', 'accuracy', 'energy', 'fullComboAccuracy'];
function scoreOf(entry: Entry): Record<string, number> | null {
	if (!entry.ready || !entry.drawn) return null;
	const values = entry.player.score_hud();
	if (!values.length) return null;
	const score: Record<string, number> = Object.fromEntries(SCORE_KEYS.map((key, i) => [key, values[i]]));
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
		songPosition: entry.time,
	};
}
// The last frame of a replay played out: a TARF at its end, a TA recording after its end packet at its buffered edge.
function ended(entry: Entry): boolean {
	if (!entry.ready || entry.source?.kind === 'preview') return false;
	if (entry.live) return !!entry.live.ended && entry.live.edge !== null && entry.time >= entry.live.edge - 0.05;
	return entry.duration > 0 && entry.time >= entry.duration - 0.05;
}
function state() {
	return {
		compositor: true,
		ready: players.size > 0 && [...players.values()].every(p => p.ready || p.error) && (!owner || owner.error || (started && !loadingAudio)),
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
					mapper: owner.session.mapper || '',
				}
			: null,
		beat: owner?.ready ? owner.player.time_to_beat(clock() + owner.offset) : 0,
		audio: owner?.id || null,
		muted: config.audio === null,
		audioBlocked: context.state !== 'running',
		buffering: held,
		players: [...players.values()].map(p => ({
			id: p.id,
			platformIds: p.spec.platformIds || [],
			playerId: (p.source && 'playerId' in p.source ? p.source.playerId : null) || p.info?.replay?.playerId || p.info?.replay?.playerID || null,
			status: p.error ? 'error' : ended(p) ? 'ended' : p.ready ? (song.playing && p.drawn ? 'playing' : 'ready') : p.live?.status || 'loading',
			error: p.error || null,
			time: p.time,
			duration: p.duration,
			mapHash: mapHash(p),
			environment: p.pack || null,
			score: scoreOf(p),
			sabers: p.customModels.saber.snapshot(),
			notes: p.customModels.note.snapshot(),
			walls: p.customModels.wall.snapshot(),
		})),
		views: visibleViews().map(v => ({id: v.id, player: v.player, rect: v.rect})),
		diagnostics: {
			devices: gpu ? 1 : 0,
			audioTracks: audioKey && config.audio !== null && !owner?.descriptor?.silent ? 1 : 0,
			targets: gpu?.target_count() || 0,
			prepared: diagnostics.prepared,
			rendered: diagnostics.rendered,
			frames: diagnostics.frameCount || 0,
			cpuMs: diagnostics.cpuMs || 0,
			assets: assets.stats(),
			gpuAssets: gpu ? JSON.parse(gpu.asset_stats()) : null,
		},
	};
}

// What the loader hands the player's song as: a URL, the file, or none.
interface SongDescriptor {
	url?: string;
	duration?: number;
	bytes?: Uint8Array;
	silent?: boolean;
}

interface Session {
	duration?: number;
	songDuration?: number;
	replayEnd?: number;
	songName?: string;
	songSubName?: string;
	songAuthor?: string;
	mapper?: string;
}

interface Info {
	replay?: {hash?: string; playerId?: string; playerID?: string; speed?: number; modifiers?: string; gameVersion?: string};
}

interface Timeline {
	at: number;
	notes: number[];
	miss: number[];
	badCut: number[];
	bomb: number[];
	wall: number[];
}

// The load record the live views drive (ta-live.ts, as main.ts's).
interface EntryLoad {
	loader: Loader;
	started: boolean;
	session: Session | null;
	live?: unknown;
}

type EntryLive = LiveState & {stop(): void};

type LoadRun = (loader: Loader) => unknown;

// A player's sources' live views
const liveModules = {
	ta: () => import('./ta-live.ts'),
	beatLeader: () => import('./live-shell.ts'),
};

class Entry {
	readonly id: string;
	time = 0;
	duration = 0;
	ready = false;
	drawn = false;
	gone = false;
	error: string | null = null;
	status = '';
	offset = 0;
	spec!: PlayerSpec;
	bases: {value: ScoreBase; at: number}[] = [];
	base: ScoreBase | null = null;
	firstTime: number | undefined;
	timeline: Timeline | null = null;
	scene: string | undefined;
	selectedEnvironment: unknown;
	pack: string | undefined;
	envDone = false;
	envTask: Promise<void> | undefined;
	contentDone = false;
	session: Session | null = null;
	descriptor: SongDescriptor | null = null;
	info: Info | undefined;
	loader: Loader | undefined;
	load!: EntryLoad;
	loadToken = 0;
	live: EntryLive | TaLiveView | null = null;
	socket: LiveSocket | undefined;
	feed: LiveFeed | undefined;
	recordingId: unknown;
	replayAvailable: boolean | undefined;
	hud: Hud | undefined;
	vivify: Vivify | undefined;
	videoTick: (() => void) | null = null;
	readonly player: Player;
	readonly source: Source | null;
	readonly sourceKey: string;
	readonly settings: Settings;
	// the player for everything but the entry itself: its calls stop once the entry is disposed (async replies after
	// dispose() would otherwise reach the freed wasm Player)
	readonly guardedPlayer: Player;
	readonly hitScores: HitScores;
	readonly hitScoresUi: HitScoreConfigs;
	readonly mapSettings: MapSettings;
	readonly switches: ViewerSettings;
	readonly colors: ViewerSettings['colors'];
	readonly customModels: ReturnType<typeof customModels>;
	readonly tasks = new Set<Promise<unknown>>();
	readonly objectTask: Promise<void>;

	constructor(spec: PlayerSpec) {
		this.id = spec.id;
		this.player = gpu!.create_player();
		this.source = spec.source || null;
		this.sourceKey = JSON.stringify(this.source);
		this.settings = new Settings({...quality(), ...config.settings, ...spec.settings});
		this.settings.resetUser();
		this.guardedPlayer = new Proxy(this.player, {
			get: (player, key) => {
				const value = (player as unknown as Record<string | symbol, unknown>)[key];
				if (typeof value !== 'function') return value;
				return (...args: unknown[]) => {
					if (!this.gone) return value.apply(player, args);
				};
			},
		});
		this.hitScores = new HitScores(this.guardedPlayer, this.settings);
		this.hitScoresUi = new HitScoreConfigs(this.hitScores, this.settings, {headless: true});
		this.mapSettings = new MapSettings(this.guardedPlayer, this.settings, {headless: true});
		this.switches = new ViewerSettings(this.guardedPlayer, this.settings, {headless: true});
		this.colors = this.switches.colors;
		this.customModels = customModels(this.guardedPlayer, this.settings, {headless: true});
		this.settings.onChange(() => this.apply());
		this.update(spec);
		this.objectTask = this.track(
			assets.pack(dataUrl(DATA.objects)).then(bytes => {
				if (!this.gone) this.player.load_objects(bytes);
			}),
		);
		this.apply();
	}

	track<T>(promise: Promise<T>): Promise<T> {
		this.tasks.add(promise);
		promise.finally(() => this.tasks.delete(promise)).catch(() => {});
		return promise;
	}
	update(spec: PlayerSpec) {
		this.spec = spec;
		this.offset = spec.offsetSeconds || 0;
		if (spec.scoreBase && JSON.stringify(spec.scoreBase) !== JSON.stringify(this.bases.at(-1)?.value)) {
			this.bases = [...this.bases, {value: spec.scoreBase, at: performance.now()}].slice(-30);
		}
		this.settings.replacePage({...quality(), ...config.settings, ...spec.settings});
		const selected = this.settings.get('environment');
		if (this.scene !== undefined && selected !== this.selectedEnvironment) this.environment(this.scene);
	}
	apply() {
		const p = this.player,
			s = this.settings;
		p.set_view(!!s.get('disableJumps'), s.get('showNoteModifierVisuals') !== false, s.num('movementSmoothing') || 0, s.num('saberOffset') || 0, !!s.get('showTreecks'), !!s.get('highlightErrors'), !!s.get('highlight115s'));
		p.set_fpv(s.num('cameraZPosition'), s.num('cameraXRotation'), s.num('cameraPositionSmoothing'), s.num('cameraRotationSmoothing'), !!s.get('forceForwardLookDirection'), s.num('fov'), s.num('cameraUprightTilt') || 0);
		p.set_camera_mode(1);
		const jump = ({dynamic: 1, static: 2, distance: 3} as Record<string, number>)[s.get('noteJumpType') as string] || 0;
		const value = jump === 1 ? s.num('noteJumpStartBeatOffset') : jump === 2 ? s.num('noteJumpFixedDuration') : 0;
		p.set_start_jump(jump, value || 0);
		if (this.ready) p.set_jump(jump, value || 0);
	}
	// TA's counts before a live stream was joined: the latest base sent for a song time up to the first frame drawn,
	// kept once found. A new recording starts over.
	scoreBase(): ScoreBase | null {
		if (!this.live) return null;
		this.firstTime ??= this.time;
		const first = this.firstTime;
		this.base ||= this.bases.filter(b => (b.value.songPosition ?? 0) <= first + 0.05).at(-1)?.value || null;
		return this.base;
	}
	// Sorted times of the notes, misses, bad cuts, bombs hit and walls entered, from the session's timeline. It grows
	// while a replay's frames arrive, so it is read again now and then (a live one more often).
	marks(): Timeline | null {
		const now = performance.now();
		if (!this.timeline || now - this.timeline.at > (this.live ? 500 : 2000)) {
			let data: {markers?: {type: string; time: number}[]; accuracy?: number[][]};
			try {
				data = JSON.parse(this.player.timeline() || '{}');
			} catch {
				return null;
			}
			const times = (type: string) =>
				(data.markers || [])
					.filter(m => m.type === type)
					.map(m => m.time)
					.sort((a, b) => a - b);
			const notes = (data.accuracy || []).map(a => a[0]).sort((a, b) => a - b);
			this.timeline = {at: now, notes, miss: times('miss'), badCut: times('badCut'), bomb: times('bomb'), wall: times('wall')};
		}
		return this.timeline;
	}
	environment(scene: string): Promise<void> {
		this.scene = scene;
		this.selectedEnvironment = this.settings.get('environment');
		// a tile's Environment setting, else the map's (no ?env= here)
		const pack = scenes.env_override(JSON.stringify(this.selectedEnvironment ?? null), false, undefined) ?? scenes.pack_of(scene);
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
					const state = gpu!.environment_chunk(this.player, packUrl(pack), bytes.subarray(at, at + 65536));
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
			})(),
		);
		this.envTask.catch(error => this.fail(error));
		return this.envTask;
	}
	newLoad(run: LoadRun, options: {live?: (l: EntryLoad) => unknown} = {}): EntryLoad {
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
		this.bases = this.bases.filter(b => performance.now() - b.at < 3000);
		this.base = null;
		this.firstTime = undefined;
		this.switches.reset();
		this.colors.recordedColors(null);
		this.hitScoresUi.recordedProfile(null);
		this.mapSettings.newLoad();
		const token = (this.loadToken = this.loadToken + 1);
		const valid = () => !this.gone && token === this.loadToken;
		const descriptor = (value: SongDescriptor) => {
			if (valid()) {
				this.descriptor = value;
				syncAudio();
			}
		};
		let chunks: Uint8Array[] = [];
		const hooks = {
			status: (text: string) => {
				if (valid()) this.status = text;
			},
			timing: () => {},
			info: (info: Info) => {
				if (valid()) this.info = info;
			},
			recorded: (header: {colors: unknown; hsv: {json: unknown} | null}) => {
				if (valid()) {
					this.colors.recordedColors(header.colors);
					this.hitScoresUi.recordedProfile(header.hsv);
				}
			},
			zenWalls: () => (ZEN_WALLS as Record<string, number>)[this.settings.get('zenWalls') as string] || 0,
			environment: (scene: string) => {
				if (valid()) {
					this.mapSettings.load();
					this.environment(scene);
				}
			},
			song: {
				url: (url: string, duration: number) => descriptor({url: net(url), duration}),
				whole: (bytes: Uint8Array) => descriptor({bytes}),
				pushed: () => {
					chunks = [];
				},
				push: (bytes: Uint8Array) => chunks.push(bytes.slice()),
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
				},
			},
			ready: (session: Session) => {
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
						? import('./vivify.ts').then(({Vivify}) => {
								if (!valid()) return;
								this.vivify = new Vivify(this.guardedPlayer, {
									mark: () => {},
									scheduleFrame: (callback: () => void) => {
										this.videoTick = callback;
									},
								});
								return this.vivify.open({loader: this.loader!, replayInfo: this.info?.replay}, valid);
							})
						: Promise.resolve()
					).then(() => {
						if (valid()) {
							this.contentDone = true;
							this.mapSettings.vivify();
							this.checkReady();
						}
					}),
				).catch(error => {
					if (valid()) this.fail(error);
				});
			},
			failed: (message: string) => {
				if (valid()) this.fail(message);
			},
		};
		const guarded = new Proxy(this.player, {
			get: (player, key) => {
				const value = (player as unknown as Record<string | symbol, unknown>)[key];
				if (typeof value !== 'function') return value;
				return (...args: unknown[]) => {
					if (!valid()) throw new DOMException('Replay load replaced', 'AbortError');
					return value.apply(player, args);
				};
			},
		});
		const loader = (this.loader = new Loader(guarded, hooks, {
			whole: true,
			startTime: Math.max(0, clock() + this.offset),
			resources: assets,
		}));
		const l: EntryLoad = (this.load = {loader, started: false, session: null});
		if (options.live) l.live = options.live(l);
		const result = run(loader);
		if (result instanceof Promise)
			this.track(result).catch(error => {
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
				if (this.settings.get('showHud') && !this.hud) this.hud = new Hud(this.guardedPlayer, this.settings, {headless: true});
				if (!this.descriptor) {
					const bytes = this.player.take_song();
					if (bytes?.length) this.descriptor = {bytes};
				}
				if (this.descriptor?.duration) this.duration = this.descriptor.duration;
				const token = this.loadToken;
				this.loader!.mapComplete.then(() => {
					if (!this.gone && token === this.loadToken && !this.descriptor) {
						this.descriptor = {silent: true};
						syncAudio();
					}
				});
				syncAudio();
			}),
		).catch(error => this.fail(error));
	}
	fail(error: unknown) {
		if (this.gone) return;
		this.error = errorText(error);
		this.ready = false;
		console.warn(`compositor player ${this.id}:`, error);
	}
	open() {
		const source = this.source;
		if (!source) return;
		if (source.kind === 'taLive') this.openTaLive(source);
		else if (source.kind === 'live') this.openBeatLeader(source);
		else
			this.newLoad(loader => {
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
	// TournamentAssistant's stream: its module (and the live package) once a player shows one
	openTaLive(source: Extract<Source, {kind: 'taLive'}>) {
		this.track(liveModules.ta()).then(({TaLiveView}) => {
			if (this.gone) return;
			const live = new TaLiveView(
				{
					newLoad: (run: LoadRun, options: {live?: (l: EntryLoad) => unknown}) => this.newLoad(run, options),
					load: () => this.load,
					// Stream shutdown must not pause the other players' shared transport.
					song: {pause: () => {}},
					hitSoundsRefresh: () => {},
				},
				{socket: source.socket, delay: source.delay},
			);
			this.live = live;
			live.start(source.playerId);
		});
	}
	openPreview(loader: Loader, source: Extract<Source, {kind: 'preview'}>) {
		return loader.loadPreview(source.source, {
			mode: source.mode,
			difficulty: source.difficulty,
			zen: this.settings.get('lightshowMode') === 'full-lightshow',
		});
	}
	async openTopReplay(loader: Loader, source: Extract<Source, {kind: 'preview'}>) {
		const scoreId = await topScoreId(source.source, source.difficulty, source.mode).catch(() => null);
		this.replayAvailable = !!scoreId;
		return scoreId ? loader.loadScore(scoreId, {countWatch: false}) : this.openPreview(loader, source);
	}
	// BeatLeader's live stream: the live package once a player shows one
	openBeatLeader(source: Extract<Source, {kind: 'live'}>) {
		const live: EntryLive = {first: null, edge: null, delay: source.delay || 2, status: 'connecting', ended: false, stop: () => this.socket?.stop()};
		this.live = live;
		this.track(liveModules.beatLeader()).then(({LiveSocket, LiveFeed, liveSocketUrl}) => {
			if (this.gone) return;
			const socket = (this.socket = new LiveSocket({url: liveSocketUrl(new URLSearchParams()).url, playerId: source.playerId}));
			const open = (summary: RecordingSummary | undefined) => {
				if (!summary?.info || summary.id === this.recordingId) return;
				this.recordingId = summary.id;
				const l = this.newLoad(loader => loader.loadLive(summary, socket.state?.channel?.map));
				this.feed = new LiveFeed(l, summary.id, live.delay);
				socket.mirror.rewind();
				pull();
			};
			const pull = () => {
				const bytes = socket.mirror.take();
				if (!bytes || !this.feed || bytes.id !== this.recordingId) return;
				try {
					this.feed.push(bytes.bytes, bytes.from);
					live.first = this.feed.firstTime;
					live.edge = this.feed.lastTime;
					live.status = this.ready ? 'watching' : 'buffering';
					if (socket.mirror.rec?.finished) {
						this.feed.finish();
						live.ended = true;
					}
				} catch (error) {
					this.fail(error);
				}
			};
			socket.on('state', message => {
				if (message.channel?.recording) open(message.channel.recording);
			});
			socket.on('recording', message => {
				if (message.event === 'started') {
					live.ended = false;
					open(message.recording);
				} else if (message.event === 'ended' && message.recording.id === this.recordingId) {
					this.feed?.finish();
					live.ended = true;
				}
			});
			socket.on('recordingBytes', pull);
			socket.on('refused', error => this.fail(error.error || error.code));
			socket.on('open', () => (live.status = 'waiting'));
			socket.on('close', () => (live.status = 'reconnecting'));
			socket.start();
		});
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
			this.settings.clearListeners();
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
	if (!owner.live && [...players.values()].some(p => p.source && !p.ready && !p.error)) return;
	const key = `${owner.id}:${owner.loadToken}`;
	if (key === audioKey) return;
	audioKey = key;
	const serial = ++audioSerial;
	const descriptor = owner.descriptor;
	// the single viewer's rule: the recorded practice speed, else the SS / FS / SF modifier's, else 1
	if (rateOverride === null) baseRate = Math.max(0.01, Math.min(2, replay_speed(owner.info?.replay?.speed, String(owner.info?.replay?.modifiers || ''))));
	loadingAudio = true;
	started = false;
	liveAnchored = false;
	song.release();
	const load = descriptor.silent ? song.noSong() : descriptor.url ? song.load(descriptor.url, {whole: true, duration: descriptor.duration}) : song.loadBytes(descriptor.bytes!, {whole: true});
	Promise.resolve(load).then(
		() => {
			if (serial !== audioSerial || disposed || !owner) return;
			loadingAudio = false;
			owner.duration = song.duration || owner.duration;
			for (const entry of players.values()) if (mapHash(entry) === mapHash(owner)) entry.duration = song.duration || entry.duration;
			const live = owner.live;
			const at = live && following ? Math.max(live.first || 0, (live.edge || 0) - live.delay) : pendingTime + owner.offset;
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
		error => {
			if (serial === audioSerial) {
				loadingAudio = false;
				owner?.fail(`song: ${errorText(error)}`);
			}
		},
	);
}

function playerSettings(id: string, values: Values) {
	const entry = players.get(id);
	if (!entry) throw new Error(`unknown compositor player ${id}`);
	const spec = {...entry.spec, settings: {...entry.spec.settings, ...values}};
	config.players = config.players.map(p => (p.id === id ? spec : p));
	entry.update(spec);
}

function effectiveSettings(id?: string): Values {
	if (id === undefined) return {...defaults(), ...quality(), ...config.settings};
	const entry = players.get(id);
	if (!entry) throw new Error(`unknown compositor player ${id}`);
	return {...entry.settings.settings};
}

async function configure(value: Config | {compositor?: CompositorConfig; transport?: Transport; settings?: undefined; source?: undefined; showcase?: undefined; view?: undefined}) {
	if (value.source || value.showcase || value.view) throw new Error('use compositor.players and compositor.views on the compositor page');
	const patch: CompositorConfig = value.compositor || {};
	const previousTime = clock(),
		previousOffset = owner?.offset;
	const previousViews = JSON.stringify([config.views, config.layout, config.focus]);
	const next = {...config, ...patch, settings: {...config.settings, ...value.settings, ...patch.settings}} as State;
	if (patch.players) {
		next.players = patch.players.map(p => ({...(config.players.find(old => old.id === p.id) || {}), ...p}));
		if (patch.views === undefined && config.views === null) next.views = null;
	}
	const ids = new Set(next.players.map(p => p.id));
	for (const v of next.views || []) if (!ids.has(v.player)) throw new Error(`view ${v.id} refers to missing player ${v.player}`);
	if (next.audio !== undefined && next.audio !== null && !ids.has(next.audio)) throw new Error('audio must name a player or be null');
	const views = next.views || next.players.map(p => ({id: p.id, player: p.id}));
	if (next.focus && !views.some(v => v.id === next.focus)) throw new Error('focus must name a view or be null');
	Object.assign(config, next);
	for (const [id, entry] of players) {
		const spec = next.players.find(p => p.id === id);
		const retry = entry.error && patch.players?.some(p => p.id === id && Object.hasOwn(p, 'source'));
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
	const retained: number[] = [];
	for (const view of visible) {
		if (!targets.has(view.id)) targets.set(view.id, nextTarget++);
		retained.push(targets.get(view.id)!);
	}
	for (const id of targets.keys()) if (!visible.some(v => v.id === id)) targets.delete(id);
	gpu!.retain(new Uint32Array(retained));
	if (previousViews !== JSON.stringify([config.views, config.layout, config.focus])) for (const entry of players.values()) gpu!.release_targets(entry.player);
	updateLabels();
	if (started && owner && previousOffset !== owner.offset) {
		seekClock(previousTime);
		hitSounds.resync();
	}
	syncAudio();
	if (value.transport || patch.transport) await transport({...value.transport, ...patch.transport});
}
async function transport(value: Transport) {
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
	const live = owner?.live;
	if (owner && live && live.edge !== null && live.edge !== undefined) {
		const at = Math.max(live.first || 0, live.edge - live.delay);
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
	gpu!.retain(new Uint32Array());
	page.labels = [];
}
function updateLabels() {
	page.labels = visibleViews().map(
		(view): TileLabel => ({
			view: view.id,
			rect: view.rect,
			name: players.get(view.player)?.spec.name || view.player,
			nameShown: config.showNames,
			color: view.textColor || undefined,
			status: '',
			waiting: false,
			background: undefined,
		}),
	);
}
function liveClock() {
	held = false;
	if (!owner?.live || !started || !liveAnchored) return;
	const map = mapHash(owner);
	const {active, edge, delay, end} = liveBounds([...players.values()].filter(p => p.ready && p.live && mapHash(p) === map));
	let t = clock();
	if (!active.length) {
		held = end === null;
		if (held || !wantedPlaying || t >= end!) {
			if (song.playing) song.pause();
		} else {
			if (song.speed !== baseRate) song.setSpeed(baseRate);
			if (!song.playing) song.resume();
		}
		return;
	}
	if (following && t > edge! + 0.05) {
		song.seek(Math.max(0, edge! - delay) + owner.offset);
		t = clock();
		hitSounds.resync();
	}
	held =
		t >= edge! - 0.1 ||
		active.some(p => {
			let paused = false;
			for (const event of p.live!.pauseEvents || []) {
				if (event.timeSeconds > t + p.offset + 0.02) break;
				paused = event.paused;
			}
			return paused;
		});
	if (held || !wantedPlaying) {
		if (song.playing) song.pause();
	} else if (wantedPlaying) {
		if (!song.playing && edge! - t < Math.min(delay, 0.5)) {
			held = true;
			return;
		}
		if (!song.playing) song.resume();
		// Absorb ordinary drift gently; explicit go-live and recording changes are the only catch-up seeks.
		const drift = edge! - delay - t;
		song.setSpeed(following && Math.abs(drift) > 0.2 ? baseRate * (1 + Math.max(-0.05, Math.min(0.05, drift * 0.025))) : baseRate);
	}
}
// An uncaptured error (out of memory at a large canvas) halves the canvas pixel budget; a lost device is fatal.
function gpuStatus(gpu: GpuCompositor) {
	const status = gpu.gpu_status();
	if (!status) return;
	if (!status.startsWith('error')) throw new Error(`device lost: ${status.slice(6)}`);
	console.warn(`[gpu] ${status}`);
	const pixels = canvas.width * canvas.height;
	if (pixels > 1920 * 1080) canvasBudget = Math.max(1920 * 1080, Math.floor(pixels / 2));
}
// The labels' texts, waiting states and backgrounds as the players are now.
function updateLabelStates(views: Placed[]) {
	for (const label of page.labels) {
		const view = views.find(v => v.id === label.view);
		const entry = view && players.get(view.player);
		const waiting = !!view?.waitingText && !entry?.error && (!entry?.drawn || ended(entry));
		label.waiting = waiting;
		label.background = (waiting || !entry?.drawn) && view?.background ? view.background : undefined;
		label.status = entry?.error || (waiting ? view!.waitingText! : entry?.ready ? '' : entry?.status || (entry?.live as EntryLive | undefined)?.status || 'Waiting for replay');
	}
}
function frame(now: number) {
	if (disposed || !gpu) return;
	requestAnimationFrame(frame);
	try {
		const cpuStart = performance.now();
		const views = config.enabled ? visibleViews() : [];
		const visiblePlayers = new Set(views.map(v => v.player));
		const caps = [...visiblePlayers].map(id => players.get(id)?.settings.num('fpsLimit') || 0).filter(n => n > 0);
		const fps = caps.length ? Math.min(...caps) : 0;
		if (fps && now - lastFrame < 1000 / fps - 0.5) return;
		lastFrame = now;
		gpuStatus(gpu);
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
		if (preroll && owner && t + owner.offset >= 0) startSong(t + owner.offset);
		if (owner?.ready && owner.live && !visiblePlayers.has(owner.id) && owner.player.live_apply(t + owner.offset, 0.1)) hitSounds.refreshTimes(true);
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
			const prepared = new Set<Entry>();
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
				gpu.render(entry.player, targets.get(view.id)!, local, x, y, w, h, view.renderScale || entry.settings.num('pixelRatio') || 1, camera.mode === 'free', camera.mode === 'raw', camera.px || 0, camera.py ?? 1.7, camera.pz ?? -2, camera.ry || 0, camera.rx || 0, camera.fov || (camera.mode === 'free' ? 80 : 0));
				entry.drawn = true;
				diagnostics.rendered++;
			}
			for (const entry of prepared) {
				if (entry.settings.get('showHud') && !entry.hud) entry.hud = new Hud(entry.guardedPlayer, entry.settings, {headless: true});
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
		page.audioBlocked = !(context.state === 'running' || !wantedPlaying || !players.size);
		if (now - lastState >= 250) {
			lastState = now;
			const snapshot = state();
			diagnostics.state = snapshot;
			control.emit({type: 'replayx:state', state: snapshot});
			for (const type of ['beatkhana:replay-compositor-state', 'beatkhana:multiview-state']) control.emit({type, ...snapshot});
			updateLabelStates(views);
		}
		if (config.scores.rateHz && now - lastScore >= 1000 / config.scores.rateHz) {
			lastScore = now;
			const scores = {
				players: [...players.values()].map(p => ({
					id: p.id,
					playerId: (p.source && 'playerId' in p.source ? p.source.playerId : null) || null,
					platformIds: p.spec.platformIds || [],
					score: scoreOf(p),
					time: p.time,
				})),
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

page.onAudioClick = () => {
	song.unlock();
	context.resume().then(() => {
		if (wantedPlaying && !held && started) song.resume();
	});
};
window.addEventListener('pagehide', () => {
	disposed = true;
	stop();
	assets.clear();
	resizeObserver.disconnect();
	context.close();
	gpu?.free();
});

const LEGACY_COMMANDS = ['beatkhana:replay-compositor-config', 'beatkhana:multiview-config', 'beatkhana:replay-compositor-transport'];

try {
	await init();
	const created = await GpuCompositor.create(canvas);
	gpu = created;
	maxCanvas = created.gpu_device().limits.maxTextureDimension2D;
	diagnostics.gpu = created;
	diagnostics.song = song;
	diagnostics.players = players;
	let initialConfig: Config | undefined, configError: string | undefined;
	if (params.has('config')) {
		try {
			initialConfig = await fetchConfig(params.get('config')!, location.href);
		} catch (error) {
			configError = `configuration: ${errorText(error)}`;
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
		stop,
	});
	window.addEventListener('message', event => {
		if (!event.data?.type?.startsWith('beatkhana:')) return;
		if (!LEGACY_COMMANDS.includes(event.data.type)) return;
		if (!control.accepts(event)) return;
		control.queue = control.queue.then(async () => {
			try {
				const adapted = legacyCompositor(event.data, location.href);
				if (adapted) await configure(adapted);
			} catch (error) {
				control.reply(event.source, {type: 'replayx:result', ok: false, requestId: event.data.requestId || null, error: errorText(error)});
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
