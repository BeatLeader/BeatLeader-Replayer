// The page's state shared by its modules: the URL's switches, the settings, the diagnostics (window.__bsr), the services
// main.ts makes at startup and the load that plays.
import type {PageView} from '../../islands/page/page-view.svelte.ts';
import type {ReplayInfo as ChromeReplayInfo} from '../../islands/chrome/info.svelte.ts';
import type {MapLeaderboard} from '../../islands/chrome/leaderboard.svelte.ts';
import type {MapTools} from '../../islands/chrome/map-tools.svelte.ts';
import type {Overlay} from '../../islands/chrome/overlay.svelte.ts';
import type {PreviewUi} from '../../islands/chrome/preview.svelte.ts';
import type {Ui} from '../../islands/chrome/ui.svelte.ts';
import type {LazyPlaylist} from '../../islands/playlist/lazy.ts';
import type {LazyStartPage} from '../../islands/start/lazy.ts';
import type {Cinema} from '../cinema.ts';
import type {CustomLevels} from '../customlevels.ts';
import {gameView} from '../early.ts';
import type {EmbedControl, Source} from '../embed.ts';
import type {LoadingBackground} from '../../islands/page/loading-background.svelte.ts';
import type {IntroSkip, MediaSession, Pauser, RandomReplay} from '../extras.ts';
import type {HitScoreConfigs} from '../hit-score-configs.svelte.ts';
import type {HitScores} from '../hit-scores.ts';
import type {HitSounds} from '../hitsounds.ts';
import type {Hud} from '../hud.ts';
import type {Loader} from '../loader.ts';
import type {LocalWatch} from '../local-watch.ts';
import type {LocalMap} from '../maps-folder.svelte.ts';
import type {MapSettings} from '../map-settings.ts';
import {WheelSteps} from '../map-view.ts';
import type {Player} from '../pkg/bsr_web.js';
import {integrationPage, viewOf, viewPage} from '../query.ts';
import {GAME_SETTINGS, Settings} from '../settings.ts';
import type {Showcase} from '../showcase.ts';
import type {Song} from '../song.ts';
import type {SongSpectrum} from '../spectrum.ts';
import type {ViewerSettings} from '../viewer.ts';
import type {Vivify} from '../vivify.ts';

export const params = new URLSearchParams(location.search);
const number = (name: string): number | null => (params.get(name) !== null ? parseFloat(params.get(name)!) : null);
// ?bench=<fps>: a frame-cost sweep
export const benchFps: number | null = params.get('bench') !== null ? number('bench') || 60 : null;
const timeMs = parseFloat((params.get('time') || '').trim());
// ?time=<ms>: the page's first load starts there without a click
export const timeParam: number | null = isNaN(timeMs) ? null : timeMs / 1000;
// ?t=<s>: the song held there (comparisons, no audio); a bench sweep drives the song time itself, held likewise
export const held: number | null = params.get('t') !== null ? number('t') : benchFps !== null ? timeParam || 0 : null;
// a game capture's frames frozen before its first pose's shot: its settle (60) + one
export const CAPTURE_FROZEN_FRAMES = 61;
export const diag = !!params.get('diag');
// the crash box's "Play on without Vivify"
export const vivifyOff = params.get('vivify') === '0';
// the game's view (GAME_SETTINGS): comparisons with game captures and benchmarks
export const gameSettings = gameView;

// the URL's view: page values (never saved) over the game's view
export const view = viewOf(params);
export const settings = new Settings({...(gameSettings ? GAME_SETTINGS : {}), ...viewPage(view), ...integrationPage(params)});

export interface MapView {
	source: PreviewSource;
	hash: string | null;
	difficulty: string | null | undefined;
	mode: string | null | undefined;
}

// What a map preview opens: a BeatSaver key, a hash, a zip URL, a BeatLeader leaderboard, a dropped file or a local
// folder.
export interface PreviewSource {
	key?: string;
	hash?: string;
	zip?: string;
	leaderboard?: string;
	file?: File;
	local?: LocalMap;
}

// {scoreId | link, playlistId, playlistItemId, playlistEntry}: what plays, as the playlists name it
export interface CurrentSource {
	scoreId?: string;
	link?: string;
	playlistId?: string;
	playlistItemId?: number;
	playlistEntry?: string;
}

export interface Session {
	replayEnd?: number;
	songDuration?: number;
	characteristic?: string;
	difficulty?: string;
}

export interface ReplayInfo extends ChromeReplayInfo {
	mode?: string;
	difficulty?: string;
	failTime?: number;
	speed?: number;
}

export interface LoadInfo {
	preview?: boolean;
	song?: string;
	mapper?: string;
	hash?: string;
	player?: string;
	replay?: ReplayInfo;
	difficulty?: string;
	mode?: string;
}

// A live view's descriptor of its load (live.ts, ta-live.ts)
export interface LiveOfLoad {
	kind?: 'map' | 'menu' | 'ta';
	startAt?(): number;
	restage?(): void;
	due?(): boolean;
}

// A map zip's song as it inflates (song.ts loadPushed)
export interface PushedSong {
	want(t: number): void;
	playable: Promise<unknown>;
	push(bytes: Uint8Array): void;
	end(): void;
	restart(): void;
}

// A load: a replay, a map preview or a live phase, from its request to its end.
export interface Load {
	loader: Loader;
	session: Session | null;
	env: string | null;
	envDone: boolean;
	songReady: boolean;
	songSource: {kept?: true; url?: string; pushed?: true; bytes?: true} | null;
	vivifyDone: boolean;
	ready: boolean;
	started: boolean;
	finished: boolean;
	gesture: boolean;
	startTime: number;
	loadedFrames: number;
	message: string;
	drawn: boolean;
	shown: boolean;
	preview: boolean;
	keepSong: boolean;
	mapView: MapView | null;
	swap: boolean;
	resumeSong: boolean;
	first: boolean;
	// staged: the page's resets and the UI the hooks update wait for the switch (`deferred`)
	stage: 'pending' | 'committed' | 'promoted' | 'cancelled' | null;
	deferred: (() => void)[] | null;
	// another map staged (Player.stage_load)
	stageFresh: boolean;
	keepCanvas: boolean;
	// the leaderboard marks the row of the score a staged switch brings
	scoreId: string | null;
	previousView: MapView | null;
	maybeStart: () => void;
	// commitSwap hands the session in through it
	sessionIn: (session: Session) => void;
	live?: LiveOfLoad;
	cinemaScene?: string | null;
	scene?: string;
	heldPcm?: boolean;
	heldSeconds?: number;
	heldSong?: boolean;
	coverChecked?: boolean;
	waitingGesture?: boolean;
	songStarts?: boolean;
	audioStarted?: boolean;
	info?: LoadInfo;
	replayInfo?: ReplayInfo;
	songLater?: (() => void) | null;
	pushed?: PushedSong;
	stagedSession?: Session;
	vivifyKept?: boolean;
	vivifyMap?: boolean;
	previewSource?: PreviewSource;
	reloadAt?: number;
	commitMs?: number;
	songLengthSent?: boolean;
	firstFrames?: {at: number; cpu: number; dt: number; t: number}[];
	hitsAt?: number;
	framesDoneForHits?: boolean;
}

// The live view as the page drives it (live.ts LiveView, ta-live.ts TaLiveView).
export interface PageLiveView {
	status?: string | null;
	error?: string | null;
	playerId: string;
	userPaused: boolean;
	following: boolean;
	holding: boolean;
	start(playerId: string): void;
	stop(): void;
	goLive(): void;
	shows(playerId: string): boolean;
	clampSeek(t: number): number;
	seeked(t: number): void;
	togglePlay(): boolean;
	frame(t: number, now: number): void;
	holdText(): string | null;
	loadingText(l: Load): string;
}

export interface Frame {
	dt: number;
	cpu: number;
	t: number;
	ui: number;
}

// window.__bsr: the page's diagnostics and handles for tests and tools.
export interface Diagnostics {
	frames: Frame[];
	timing: Record<string, number>;
	pageTiming?: Record<string, number>;
	events: object[];
	error?: string;
	timeBase?: number;
	[name: string]: unknown;
}

export const bsr: Diagnostics = ((window as unknown as {__bsr: Diagnostics}).__bsr = {frames: [], timing: {}, events: []});

// The page's services (made once at startup by main.ts) and its loads.
class PageState {
	// timings: ms since the page's time origin, or since the start of a load opened from the page
	timeBase = 0;
	player!: Player;
	song!: Song;
	ui!: Ui;
	view!: PageView;
	huds!: Hud;
	cameras!: NonNullable<ViewerSettings['camera']>;
	info!: Ui['info'];
	introSkip!: IntroSkip;
	pauser!: Pauser;
	random!: RandomReplay;
	media!: MediaSession;
	gameView!: NonNullable<ViewerSettings['jump']>;
	colors!: ViewerSettings['colors'];
	hitScores!: HitScores;
	hitScoresUi!: HitScoreConfigs;
	switches!: ViewerSettings;
	mapSettings!: MapSettings;
	hitSounds!: HitSounds;
	playlist!: LazyPlaylist;
	customLevels!: CustomLevels;
	overlay!: Overlay;
	cinema!: Cinema;
	startPage!: LazyStartPage;
	previewUi!: PreviewUi;
	// the loading screen's environment picture
	loadBg!: LoadingBackground;
	mapTools!: MapTools;
	songSpectrum!: SongSpectrum;
	mapLeaderboard!: MapLeaderboard;
	showcase!: Showcase;
	embedControl: EmbedControl | null = null;
	vivify: Vivify | null = null;
	// the map preview's notes fly past instead of being cut (kept for the page's next previews)
	previewPassThrough = false;
	previewZen = view.zen;
	// the session's BPM regions' first beats
	bpmOrigins = [0];
	#wheelSteps: WheelSteps | null = null;
	// engine-backed: made at its first use (the engine package is ready by then)
	get wheelSteps(): WheelSteps {
		return (this.#wheelSteps ??= new WheelSteps());
	}
	currentSource: CurrentSource | null = null;
	// a user gesture has been seen (later loads start without a click)
	hadGesture = false;
	unlocked = false;
	// the replays pushed into this page's history (the media keys' previous / next track)
	historyIndex: number = (history.state && history.state.replayIndex) || 0;
	historyLength = this.historyIndex + 1;
	// the page's first load takes ?time= / ?jd=
	loads = 0;
	// a load's first frame waits for the objects file
	objectsLoaded = false;
	loadedEnv: string | null = null;
	envLoading: {env: string; promise: Promise<void>} | null = null;
	load: Load | null = null;
	// a switch staged beside `load`, which plays on until the switch is made (stage.ts)
	pending: Load | null = null;
	liveView: PageLiveView | null = null;
	liveStarts = 0;
	localWatch: LocalWatch | null = null;
	speedFromUrl = false;
	// the embedder's source, transport and camera
	embeddedSource: Source | null = null;
	embeddedTransport: {playing?: boolean; time?: number; rate?: number; volume?: number; hitsoundVolume?: number} = {};
	embeddedCamera: {mode: 'free' | 'pov' | 'raw'; px?: number; py?: number; pz?: number; rx?: number; ry?: number} | null = null;
	// {replay, replayAvailable} for an embedded preview source; replayAvailable is null until the lookup answers
	embeddedPreview: {replay: string | null; replayAvailable: boolean | null} | null = null;
	previewLookups = 0;
}

export const page = new PageState();
bsr.settings = settings;
bsr.view = view;

export function mark(name: string, at = performance.now()) {
	if (bsr.timing[name] === undefined) bsr.timing[name] = Math.round(at - page.timeBase);
}

// Without a song: the replay's last frame or the map info's songDuration.
export function duration(): number {
	const {song, load} = page;
	if (song && song.duration > 0) return song.duration;
	const s = load && load.session;
	return Math.max((s && s.replayEnd) || 0, (s && s.songDuration) || 0);
}

export function currentTime(): number {
	const l = page.load;
	if (held !== null) return held;
	if (!l || !l.started) return l ? l.startTime : 0;
	// soundDelay: the scene runs that far ahead of the audio, paused too
	const t = Math.max(0, page.song.currentTime() + (settings.num('soundDelay') || 0));
	// A finished replay stands at its end, where the random replay's countdown looks for it (within 0.1 s): the pauser
	// stops it up to a second late in a hidden tab whose timers Chrome throttles.
	return l.finished ? Math.min(t, duration()) : t;
}
