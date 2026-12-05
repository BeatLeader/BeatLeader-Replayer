// Page shell: the frame loop, canvas size, the song clock, loading, the UI and the playback state.
//   (none)                       the start page
//   ?scoreId=<id>                a BeatLeader score
//   ?link=<bsor url>             a replay by URL, the map by its hash
//   ?map=<zip url>&bsor=<url>    a map zip and a replay by URL
//   ?id=<key> / ?hash= / ?mapLink=<zip url> [&difficulty=&mode=]   a map preview; with playerID (+ context): that
//                                player's score (the old player's links)
//   ?playlist=<id or guid>       a BeatLeader playlist
//   ?env=<pack>                  an environment pack alone, or beside a replay the pack it plays in
//   ?time=<ms>                   start there without a click; ?t=<s> holds the song there (comparisons: no audio)
//   ?speed=<percent> ?whole=1 (files first) ?mirror=0 (no map folder mirror) ?jd=<m> ?forceFpv=true ?rawHead=1
//   ?bench=<fps>[&benchEnd=<s>]  frame-cost sweep: no audio, the song time advances 1/fps per frame (__bsr.bench)
//   ?diag=1 ?wasm=<path> ?setupSlice=<ms> ?vivify=0 ?gameSettings=1 (the game's view; on with ?bench and ?t=)
//   ?overlay=1[&overlayMode=collapsed]  the BeatLeader website's overlay player (overlay.js)
//   ?zen=1 ?zenWalls= ?hide= ?hud= ?stream=1   the view (query.js viewOf)
// Playback starts on a click / space unless "Autoplay on load" is on or ?time= is given.
import {Player, map_environment} from './pkg/bsr_web.js';
import {wasm, sceneIndex, objects as objectsFile, packOf, audioContext, earlyPack, gameView as gameViewPage, envOverride} from './early.js';
import {takePack, startPack} from './pack.js';
import {Loader, yieldTask} from './loader.js';
import {Song} from './song.js';
import {Ui, formatSeconds} from './ui.js';
import {Hud} from './hud.js';
import {Cameras} from './camera.js';
import {Info, pageMeta} from './info.js';
import {IntroSkip, Pauser, RandomReplay, MediaSession} from './extras.js';
import {Settings, GAME_SETTINGS} from './settings.js';
import {GameView} from './gameplay.js';
import {Colors} from './colors.js';
import {HitScores} from './hit-scores.js';
import {HitScoresUi} from './hit-scores-ui.js';
import {ViewerSwitches} from './viewer.js';
import {MapSettings} from './map-settings.js';
import {HitSounds} from './hitsounds.js';
import {Playlist, parsePlaylistId} from './playlist.js';
import {CustomLevels} from './customlevels.js';
import {Overlay} from './overlay.js';
import {prefetchScore, READY_AHEAD} from './loader.js';
import {inlineIcons, icon} from './icons.js';
import {net} from './net.js';
import {ReeSabersUi} from './reesabers-ui.js';
import {customModels} from './custom-models.js';
import {Cinema} from './cinema.js';
import {loadOf, previewQuery, mapScoreQuery, sameMapView, viewOf, viewPage, hiddenNames, OBJECT_KINDS, ZEN_WALLS, integrationPage} from './query.js';
import {StartPage} from './start.js';
import {PreviewUi} from './preview-ui.js';
import {LoadingBackground} from './env-shots.js';
import {SeekPrecision, BookmarkStrip, WheelSteps, stepBeat, EffectsToggle} from './map-view.js';
import {SongSpectrum} from './spectrum.js';
import {MapsFolder, LocalWatch, watchNames} from './maps-folder.js';
import {EmbedControl, startupConfig} from './embed.js';
import {Showcase} from './showcase.js';
import {topScoreId} from './top-replay.js';
import {MapLeaderboard} from './leaderboard.js';
import {collectDirectoryFiles, readMapFile} from './customlevels.js';
import {stagedPlayer, commitWait} from './stage.js';

const canvas = document.getElementById('view');
const hud = document.getElementById('hud');
const loading = document.getElementById('loading');
const params = new URLSearchParams(location.search);
const benchFps = params.get('bench') !== null ? parseFloat(params.get('bench')) || 60 : null;
const timeMs = parseFloat((params.get('time') || '').trim());
const timeParam = isNaN(timeMs) ? null : timeMs / 1000;
// a bench sweep drives the song time itself: the song is held (no audio) like ?t=
const held = params.get('t') !== null ? parseFloat(params.get('t')) : benchFps !== null ? timeParam || 0 : null;
// a game capture's frames frozen before its first pose's shot: its settle (60) + one
const CAPTURE_FROZEN_FRAMES = 61;
const diag = !!params.get('diag');

// timings: ms since the page's time origin, or since the start of a load opened from the page
const bsr = (window.__bsr = {frames: [], timing: {}, events: []});
let timeBase = 0;
function mark(name, at = performance.now()) {
	if (bsr.timing[name] === undefined) bsr.timing[name] = Math.round(at - timeBase);
}

function fail(message) {
	if (crashed()) return;
	const el = document.getElementById('error');
	el.textContent = message;
	el.style.display = 'flex';
	bsr.error = message;
}

// the crash box's "Play on without Vivify"
const vivifyOff = params.get('vivify') === '0';

// An engine panic leaves its message in globalThis.__bsrPanic before the trap reaches the page ("RuntimeError:
// unreachable executed"); the player is unusable after it (its objects stay borrowed). True when a panic happened.
let crashShown = false;
function crashed() {
	const panic = globalThis.__bsrPanic;
	if (!panic) return false;
	if (crashShown) return true;
	crashShown = true;
	bsr.error = 'panic: ' + panic;
	crashBox('The player crashed:', panic);
	return true;
}
// A panic or a lost device: the song paused, the message, Reload at the replay's time.
function crashBox(heading, message) {
	try {
		song.pause();
	} catch (e) {}
	const el = document.getElementById('error');
	el.textContent = '';
	const box = document.createElement('div');
	box.style.cssText = 'max-width: min(760px, 100%); display: flex; flex-direction: column; gap: 12px; align-items: center';
	const title = document.createElement('div');
	title.textContent = heading;
	const text = document.createElement('pre');
	text.textContent = message;
	text.style.cssText = 'margin: 0; max-height: 40vh; overflow: auto; white-space: pre-wrap; word-break: break-word; text-align: left; font-size: 12px; opacity: 0.85';
	const row = document.createElement('div');
	row.style.cssText = 'display: flex; gap: 8px; flex-wrap: wrap; justify-content: center';
	const reload = noVivify => {
		const url = new URL(location.href);
		if (load && load.started) url.searchParams.set('time', String(Math.round(currentTime() * 1000)));
		if (noVivify) url.searchParams.set('vivify', '0');
		location.replace(url.toString());
	};
	const button = (label, action) => {
		const b = document.createElement('button');
		b.textContent = label;
		b.addEventListener('click', action);
		// keeps the box's textContent readable; the flex layout ignores it
		if (row.childNodes.length) row.append(' ');
		row.appendChild(b);
	};
	button('Reload', () => reload(false));
	if (load && load.vivifyMap && !vivifyOff) button('Play on without Vivify', () => reload(true));
	box.append(title, '\n', text, '\n', row);
	el.appendChild(box);
	el.style.display = 'flex';
}
// a trap outside the frame loop's and the loads' catches
window.addEventListener('error', e => e.error instanceof WebAssembly.RuntimeError && crashed());
window.addEventListener('unhandledrejection', e => e.reason instanceof WebAssembly.RuntimeError && crashed());

const gameSettings = gameViewPage;
// the URL's view: page values (never saved) over the game's view
const view = viewOf(params);
const settings = new Settings({...(gameSettings ? GAME_SETTINGS : {}), ...viewPage(view), ...integrationPage(params)});
bsr.settings = settings;
bsr.view = view;
if (view.stream) document.documentElement.classList.add('stream');
if (['1', 'true'].includes(params.get('hideUI'))) document.documentElement.classList.add('embed-hide-ui');

// pixelRatio: drawing-buffer pixels per device pixel; the device pixel ratio follows the window, so the size is checked
// every frame. A new size reallocates the frame's targets (~70 bytes per pixel), so it applies once it held for
// CANVAS_SETTLE_MS: a slider or window drag resizes once. The size stays within the device's texture limit and the
// pixel budget (halved after an allocation failed).
const CANVAS_SETTLE_MS = 200;
const CANVAS_BUDGET_PX = 5120 * 2880;
let canvasBudget = CANVAS_BUDGET_PX;
let canvasPending = null;
function fitCanvas(now = performance.now()) {
	const ratio = (settings.num('pixelRatio') || 1) * (window.devicePixelRatio || 1);
	let w = Math.max(1, Math.round(canvas.clientWidth * ratio));
	let h = Math.max(1, Math.round(canvas.clientHeight * ratio));
	const max = player ? player.max_texture_size() : 8192;
	const k = Math.min(1, max / w, max / h, Math.sqrt(canvasBudget / (w * h)));
	if (k < 1) {
		w = Math.max(1, Math.floor(w * k));
		h = Math.max(1, Math.floor(h * k));
	}
	if (canvas.width === w && canvas.height === h) {
		canvasPending = null;
		return [w, h];
	}
	// before the player draws (the page start): at once
	if (player) {
		if (!canvasPending || canvasPending.w !== w || canvasPending.h !== h) canvasPending = {w, h, since: now};
		if (now - canvasPending.since < CANVAS_SETTLE_MS) return [canvas.width, canvas.height];
	}
	canvasPending = null;
	canvas.width = w;
	canvas.height = h;
	return [w, h];
}

// Once a second while a replay or map draws: a GPU that can't keep up at a canvas above 1920 x 1080 for SLOW_FOR_MS
// (frames over SLOW_FRAME_MS while this page's own work per frame is under a quarter of that) halves the canvas pixel
// budget, as an allocation failure does. With 4x MSAA at 4K, an 8 GB laptop GPU ran out of the video memory the
// browser's GPU process got: every frame took 50+ ms and other tabs' videos stalled.
const SLOW_FRAME_MS = 40;
const SLOW_FOR_MS = 3000;
// a smaller canvas takes a few seconds to bring the frames back
const SLOW_SETTLE_MS = 8000;
const slowFrames = {at: 0, since: 0, hold: 0};
function gpuBoundCheck(now, frames) {
	if (now - slowFrames.at < 1000 || now < slowFrames.hold) return;
	slowFrames.at = now;
	const px = canvas.width * canvas.height;
	const dts = [];
	const own = [];
	for (let i = frames.length - 1, sum = 0; i >= 0 && sum < 1000; i--) {
		sum += frames[i].dt;
		dts.push(frames[i].dt);
		own.push(frames[i].cpu + frames[i].ui);
	}
	const median = a => a.sort((x, y) => x - y)[a.length >> 1];
	if (!(px > 1920 * 1080 && dts.length >= 5 && median(dts) >= SLOW_FRAME_MS && median(own) * 4 <= median(dts))) {
		slowFrames.since = 0;
		return;
	}
	if (!slowFrames.since) slowFrames.since = now;
	if (now - slowFrames.since < SLOW_FOR_MS) return;
	slowFrames.since = 0;
	slowFrames.hold = now + SLOW_SETTLE_MS;
	canvasBudget = Math.max(1920 * 1080, Math.floor(px / 2));
	(bsr.gpuBound || (bsr.gpuBound = [])).push({at: Math.round(now), canvas: [canvas.width, canvas.height], budget: canvasBudget});
	console.warn(`[gpu] frames over ${SLOW_FRAME_MS} ms at ${canvas.width}x${canvas.height}: the canvas pixel budget is now ${canvasBudget}`);
}

// Once per frame: an uncaptured error (out of memory at a large canvas) halves the canvas pixel budget.
let gpuLost = false;
function gpuStatus() {
	const st = player.gpu_status();
	if (!st || gpuLost) return;
	if (st.startsWith('error')) {
		console.warn('[gpu] ' + st);
		if (canvas.width * canvas.height > 1920 * 1080) canvasBudget = Math.max(1920 * 1080, Math.floor((canvas.width * canvas.height) / 2));
		return;
	}
	deviceLostNow(st.slice(6, 200));
}

// From then on no call reaches the player (guardPlayer) and the error box shows the reason; a resolution scale above 1
// reloads at 1 instead. (Safari: wgpu's buffers over a lost device throw inside a call, leaving the player borrowed.)
let deviceLost = null;
function deviceLostNow(reason) {
	if (deviceLost !== null) return;
	deviceLost = reason || 'unknown';
	gpuLost = true;
	bsr.error = 'device lost: ' + deviceLost;
	console.error('[gpu] device lost: ' + deviceLost);
	const scaled = (settings.num('pixelRatio') || 1) > 1;
	if (!scaled) {
		crashBox('The graphics device was lost:', deviceLost);
		return;
	}
	try {
		song.pause();
	} catch (e) {}
	fail('The graphics device was lost (' + deviceLost + '). Reloading at resolution scale 1...');
	settings.set('pixelRatio', 1);
	const url = new URL(location.href);
	if (load && load.started) url.searchParams.set('time', String(Math.round(currentTime() * 1000)));
	setTimeout(() => location.replace(url.toString()), 1500);
}
// Firefox on Windows leaks every presented frame of its preferred canvas format on NVIDIA (~0.5 GB/s at 1080p 60 Hz,
// bug 2094407): 'safe' presents rgba8unorm through a pump (slower), 'fast' the preferred format; 'auto' is fast on AMD
// only. The vendor from a throwaway WebGL context's renderer string (Firefox sanitizes it but keeps the vendor).
function firefoxFastCanvas() {
	const ua = navigator.userAgent || '';
	if (!/Firefox\//.test(ua) || !/Windows/.test(ua)) return false;
	const mode = settings.get('firefoxCanvas');
	if (mode === 'fast') return true;
	if (mode === 'safe') return false;
	let renderer = '';
	try {
		const gl = document.createElement('canvas').getContext('webgl2') || document.createElement('canvas').getContext('webgl');
		if (gl) {
			const info = gl.getExtension('WEBGL_debug_renderer_info');
			renderer = String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER) || '');
			const lose = gl.getExtension('WEBGL_lose_context');
			if (lose) lose.loseContext();
		}
	} catch (e) {}
	const amd = /\b(AMD|ATI|Radeon)\b/i.test(renderer);
	console.log(`[canvas] Firefox on Windows, ${mode || 'auto'}: ${amd ? 'AMD: the fast canvas' : 'the leak-free canvas'} (${renderer.slice(0, 80)})`);
	return amd;
}
// WebKit's WebGPU (every iOS browser too), for its render bundle handling. No \b before the engines' names: headless
// Chrome says "HeadlessChrome/"; "CriOS/" / "FxiOS/" / "EdgiOS/" still don't match.
function webKit() {
	const ua = navigator.userAgent || '';
	return /AppleWebKit\//.test(ua) && !/(Chrome|Chromium|Edg|OPR|Firefox)\//.test(ua);
}

// A panicked call leaves the player borrowed: every later call would throw "recursive use of an object detected".
function playerDead() {
	return deviceLost !== null || !!globalThis.__bsrPanic;
}
// Once the player is gone its methods answer undefined without calling in.
function guardPlayer(p) {
	return new Proxy(p, {
		get(target, key) {
			const v = Reflect.get(target, key);
			if (typeof v !== 'function') return v;
			return (...args) => (playerDead() ? undefined : v.apply(target, args));
		},
	});
}

// Pushing inflated pack bytes yields a task after this many ms, keeping the page's frames and fetches going.
const ENV_PUSH_SLICE_MS = 8;

let player;
let song;
let ui;
let huds;
let cameras;
let info;
let introSkip;
let pauser;
let random;
let media;
let gameView;
let colors;
let hitScores;
let hitScoresUi;
let embedControl;
let embeddedSource = null;
let embeddedTransport = {};
let embeddedCamera = null;
let showcase;
// {replay, replayAvailable} for an embedded preview source; replayAvailable is null until the lookup answers
let embeddedPreview = null;
let previewLookups = 0;

function embedState() {
	return {
		status: bsr.error ? 'error' : load ? load.ready ? 'ready' : 'loading' : liveView ? liveView.status || 'waiting' : 'idle',
		source: embeddedSource, ready: !!(load && load.ready), playing: !!(load && load.started && song && song.playing),
		time: currentTime(), duration: duration(), rate: song ? song.speed : 1,
		audioBlocked: !!(song && song.context.state !== 'running'), error: bsr.error || liveView?.error || null,
		live: liveView ? {playerId: liveView.playerId, status: liveView.status || null} : null,
		showcase: showcase ? showcase.state() : null,
		preview: embeddedPreview,
		sabers: bsr.customModels?.saber.snapshot() || null,
		notes: bsr.customModels?.note.snapshot() || null,
		walls: bsr.customModels?.wall.snapshot() || null,
	};
}

function embedCamera() {
	const c = embeddedCamera;
	if (!c || !cameras) return;
	cameras.rawHead = c.mode === 'raw';
	cameras.setPov(c.mode !== 'free', true);
	if (c.mode === 'free') {
		for (const [i, key] of ['px', 'py', 'pz'].entries()) if (c[key] !== undefined) cameras.position[i] = c[key];
		if (c.rx !== undefined) cameras.pitch = c.rx;
		if (c.ry !== undefined) cameras.yaw = c.ry;
	}
	cameras.applyFpv();
}

function embedTransport(value) {
	Object.assign(embeddedTransport, value);
	if (value.volume !== undefined) settings.setPage({volume: String(value.volume)});
	if (value.hitsoundVolume !== undefined) settings.setPage({hitSoundMix: String(value.hitsoundVolume)});
	if (value.rate !== undefined) ui.speedHandler(value.rate);
	if (liveView && value.playing !== undefined) {
		liveView.userPaused = !value.playing;
		if (!value.playing) liveView.following = false;
	}
	const l = load;
	if (!l) return;
	if (value.time !== undefined) {
		if (l.started) seek(value.time);
		else l.startTime = value.time;
	}
	if (value.playing === false) {
		l.gesture = false;
		if (song.playing) song.pause();
	} else if (value.playing === true) {
		l.gesture = true;
		if (l.started) { if (!liveView || !liveView.holding) song.resume(); }
		else if (l.ready) userGesture();
	}
}

// A preview source, or with `replay: 'beatleader'` its map's #1 BeatLeader replay (the preview when there is none).
async function openPreviewSource(source, startTime = 0) {
	const lookup = ++previewLookups;
	embeddedPreview = {replay: source.replay || null, replayAvailable: source.replay ? null : false};
	if (source.replay === 'beatleader') {
		const scoreId = await topScoreId(source.source, source.difficulty, source.mode).catch(() => null);
		if (lookup !== previewLookups) return null;
		embeddedPreview.replayAvailable = !!scoreId;
		if (scoreId) {
			currentSource = {scoreId};
			return newLoad(loader => loader.loadScore(scoreId, {countWatch: false}), {startTime});
		}
	}
	return openPreview(source.source, {mode: source.mode, difficulty: source.difficulty, startTime, updateUrl: false});
}

function embedLoad(source, startTime = 0) {
	embeddedSource = source;
	if (source?.kind !== 'preview') {
		previewLookups++;
		embeddedPreview = null;
	}
	if (source === null) { leaveLive(); showStartPage(); canvas.style.visibility = 'hidden'; return; }
	currentSource = source.kind === 'score' ? {scoreId: source.scoreId} : source.kind === 'link' ? {link: source.link} : null;
	switch (source.kind) {
		case 'tarf': newLoad(loader => loader.loadTarfUrl(source.path, source.map), {startTime}); break;
		case 'link': newLoad(loader => loader.loadLink(source.link), {startTime}); break;
		case 'score': newLoad(loader => loader.loadScore(source.scoreId, {countWatch: false}), {startTime}); break;
		case 'files': newLoad(loader => loader.loadUrls(source.map, source.bsor), {startTime}); break;
		case 'playlist': openPlaylist(source.playlist); break;
		case 'preview': return openPreviewSource(source, startTime).then(embedCamera);
		case 'live': return startLive(source.playerId);
		case 'taLive': return startLive(source.playerId, {socket: source.socket, delay: source.delay});
	}
	embedCamera();
}

async function embedConfigure(config) {
	if (config.compositor) throw new Error('open /?compositor=1 to configure compositor players and views');
	if (config.settings) settings.setPage(config.settings);
	if (config.view) {
		if (config.view.hideUI !== undefined) document.documentElement.classList.toggle('embed-hide-ui', config.view.hideUI);
		if (config.view.camera) embeddedCamera = config.view.camera;
		if (config.view.zen !== undefined) {
			if ('source' in config) previewZen = config.view.zen;
			else setPreviewNotes(config.view.zen ? 'zen' : 'cut');
		}
	}
	if ('source' in config) {
		showcase.stop();
		delete embeddedTransport.time;
		await embedLoad(config.source, config.transport?.time || 0);
	}
	if ('showcase' in config) {
		if (config.showcase) {
			settings.setPage({loopReplays: false});
			showcase.configure(config.showcase);
		} else showcase.stop();
	}
	embedCamera();
	if (config.transport) embedTransport(config.transport);
}
let switches;
let mapSettings;
let hitSounds;
let playlist;
let customLevels;
let overlay;
let cinema;
let vivify;
let startPage;
let previewUi;
// the loading screen's environment picture
let loadBg;
// the map preview's notes fly past instead of being cut (kept for the page's next previews)
let previewPassThrough = false;
let previewZen = view.zen;
let seekPrecision;
let effectsToggle;
let bookmarkStrip;
let songSpectrum;
let mapLeaderboard;
// the replay bar's way back to the preview it was opened from
let backToPreview;
// the session's BPM regions' first beats
let bpmOrigins = [0];
const wheelSteps = new WheelSteps();
// {scoreId | link, playlistId, playlistItemId, playlistEntry}; null for local files and ?map=&bsor=
let currentSource = null;
// a user gesture has been seen (later loads start without a click)
let hadGesture = false;
let unlocked = false;
// the replays pushed into this page's history (the media keys' previous / next track)
let historyIndex = (history.state && history.state.replayIndex) || 0;
let historyLength = historyIndex + 1;
// the page's first load takes ?time= / ?jd=
let loads = 0;
let scenes = null;
// a load's first frame waits for the objects file
let objectsLoaded = false;
let loadedEnv = null;
let envLoading = null;
let load = null;
// A switch staged beside `load`, which plays on until the switch is made (stage.js).
let pending = null;
// ?live=<playerId>
let liveView = null;
let liveStarts = 0;

// The next animation frame; in a hidden tab (no frames there) the next task, so a replay opened there still loads and
// plays. A tab hidden while waiting moves on at the change.
function nextFrame() {
	return new Promise(resolve => {
		if (document.hidden) return setTimeout(resolve, 0);
		const done = new AbortController();
		const go = () => (done.abort(), resolve());
		requestAnimationFrame(go);
		document.addEventListener('visibilitychange', go, {signal: done.signal});
	});
}

// Cinema's override, else the map's own; null before a map.
function mapScene() {
	return (load && (load.cinemaScene || load.scene)) || null;
}

async function loadEnvironment(env) {
	if (loadedEnv === env) return;
	if (envLoading && envLoading.env === env) return envLoading.promise;
	// one pack streams into the player at a time: another one still loading finishes first
	const previous = envLoading ? envLoading.promise.catch(() => {}) : null;
	const promise = (async () => {
		if (previous) await previous;
		if (loadedEnv === env) return;
		const t = performance.now();
		// once the pack's tables and geometry are in, the scene is begun and the first step_env starts every pipeline's
		// compile while the texture levels keep arriving
		const stream = takePack(env);
		player.env_stream_begin();
		let begun = null;
		let pushMs = 0;
		let slice = performance.now();
		for (let chunk; (chunk = await stream.next()); ) {
			const a = performance.now();
			const state = player.env_push(chunk);
			if (state >= 1 && begun === null) begun = performance.now();
			pushMs += performance.now() - a;
			// the first step starts the compiles; later ones set the session's light show up on the pack's tables
			if (state >= 1) player.step_env(3);
			if (performance.now() - slice > ENV_PUSH_SLICE_MS) {
				await yieldTask();
				slice = performance.now();
			}
		}
		player.env_stream_end();
		const fetched = performance.now();
		let stats;
		while (!(stats = player.step_env(3))) await nextFrame();
		bsr.envStats = stats;
		loadedEnv = env;
		bsr.env = env;
		if (switches) switches.environment(env, mapScene());
		// ms from this load's start (negative request: started ahead); pushMs: the main thread's share
		bsr.envLoad = {at: Math.round(t), requestMs: Math.round(stream.startedAt - t), tablesMs: Math.round(begun - t), fetchMs: Math.round(fetched - t), loadMs: Math.round(performance.now() - t), pushMs: Math.round(pushMs), bytes: stream.bytes};
	})();
	envLoading = {env, promise};
	try {
		await promise;
	} finally {
		if (envLoading && envLoading.promise === promise) envLoading = null;
	}
}

// The video screen (pyro) shows the map's cover when the map has no event of the screen's type, else it is cleared (the
// environment stays loaded across replays).
async function videoCover(l) {
	const screen = player.video_screen();
	if (screen === 0) return;
	let image = null;
	if (screen === 1) {
		const bytes = await l.loader.coverBytes();
		if (bytes && l === load) image = await decodeImage(bytes).catch(e => (console.warn('cover', e), null));
	}
	if (l !== load) return;
	if (image) player.set_video_cover(image.data, image.width, image.height);
	else player.set_video_cover(new Uint8Array(0), 0, 0);
	bsr.videoCover = image ? {width: image.width, height: image.height} : null;
}

// RGBA8 as stored, as the game's MediaAsyncLoader reads it (no colour conversion, no premultiply). Exact for opaque
// pixels: the 2D canvas premultiplies translucent ones internally.
async function decodeImage(bytes) {
	const bitmap = await createImageBitmap(new Blob([bytes]), {colorSpaceConversion: 'none', premultiplyAlpha: 'none'});
	const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
	const ctx = canvas.getContext('2d', {willReadFrequently: true});
	ctx.drawImage(bitmap, 0, 0);
	const data = new Uint8Array(ctx.getImageData(0, 0, bitmap.width, bitmap.height).data.buffer);
	const out = {data, width: bitmap.width, height: bitmap.height};
	bitmap.close();
	return out;
}

function status() {
	if (!load) return;
	const lines = [];
	const t = bsr.timing;
	if (load.message) lines.push(load.message);
	if (load.session) {
		const s = JSON.parse(player.replay_status());
		// a live recording's frames never complete while it plays
		if (!s.framesComplete && !load.live) lines.push(`frames ${s.framesReceived}${s.frameCount ? ' / ' + s.frameCount : ''}`);
		if (song.copyLimited && song.loadedSeconds < song.duration - 1) lines.push(`song ${song.loadedSeconds.toFixed(0)} s decoded`);
		load.loadedFrames = s.framesComplete ? Infinity : s.lastFrameTime || 0;
	} else {
		if (load.preview) {
			// no replay
		} else if (t.replayHead === undefined) lines.push('replay…');
		else if (!load.loader.replayReady) lines.push('replay frames…');
		if (!load.loader.mapReady) lines.push('map…');
		if (load.env && !load.envDone) lines.push(`environment ${load.env}…`);
	}
	const text = lines.join('\n');
	if (text !== loading.textContent) loading.textContent = text;
}

// Without a user gesture (no autoplay, or the browser kept the AudioContext suspended) it waits for a click / space.
function startPlayback(l) {
	if (l !== load || l.started || !l.ready || embeddedTransport.playing === false) return;
	// a live load starts its delay behind the recording's newest frame as it is now
	if (l.live && l.live.startAt && held === null) l.startTime = l.live.startAt();
	// a map reloaded in place or a switch plays the kept song on (a staged switch from a load that never started:
	// songStarts)
	if (l.keepSong && !l.songStarts) {
		l.started = true;
		// a restarted live map the player kept: the song from the new recording's time
		if (l.live && held === null) song.seek(l.startTime);
		if (l.resumeSong && held === null) song.resume();
		hitSounds.resync();
		mark('playback');
		l.message = '';
		return;
	}
	if (held === null && (!l.gesture || song.context.state !== 'running')) {
		// a paused replay's context resumes as the next one loads
		if (l.gesture && song.context.state !== 'running') song.resumeContext().then(() => song.context.state === 'running' && startPlayback(l));
		if (!l.gesture || song.context.state !== 'running') {
			l.waitingGesture = true;
			return;
		}
	}
	l.waitingGesture = false;
	l.started = true;
	if (held === null) song.start(l.startTime);
	// the notes before the start stay silent
	hitSounds.resync();
	mark('playback');
	l.message = '';
}

// A click anywhere but the controls, space, or the play button. After the start a click on the page changes nothing: a
// paused replay stays paused, a finished one at THE END (a stray click or the end of a camera drag must not restart it).
function userGesture() {
	embeddedTransport.playing = true;
	hadGesture = true;
	const l = load;
	// a live page before its first load: the gesture unlocks the audio for the load to come
	if (!l) {
		if (liveView && !unlocked) {
			unlocked = true;
			song.unlock();
		}
		return;
	}
	l.gesture = true;
	if (!unlocked && !l.started) {
		unlocked = true;
		song.unlock();
	}
	// a started replay's suspended context holds the song time: a resume here ran the scene on without the music
	if (l.started) return;
	if (song.context.state !== 'running') song.resumeContext().then(() => startPlayback(l));
	startPlayback(l);
}

// `keepSong`: a local map reloaded in place; the song plays on, no loading picture.
// `mapView`: {source, hash, difficulty, mode} of the map view's map: a preview, or a replay opened from it.
// `swap`: a switch in the map view between its scores and its preview: the map session stays, only the replay is
// fetched. While a session plays the swap is staged (`stage`): `load` plays on while the new replay is set up beside it,
// and commitSwap switches on one frame once its frames reach the song's time.
// `liveStage`: a live stream's next map or menu staged even when it is another map. `keepCanvas`: the canvas keeps the
// last frame until the new session draws. `live(l)`: the live view's descriptor of the load.
function newLoad(open, {startTime = 0, preview = false, keepSong = false, mapView = null, swap = false, stage = true, liveStage = false, keepCanvas = false, live = null} = {}) {
	canvas.style.visibility = '';
	if (!live) leaveLive();
	if (pending) dropPending();
	const previous = load;
	const previousView = load && load.mapView;
	if (swap) keepSong = true;
	const staged = ((swap && stage) || liveStage) && stagesFrom(previous);
	// a switch made while the previous one still held the song: that one's resume carries over
	const resumeSong = !staged && swap && held === null && (song.playing || !!(previous && previous.resumeSong && !previous.started));
	if (!staged) {
		if (load) load.loader.abort();
		stopLocalWatch();
		startPage.hide();
		// not in the game's view, nor in the overlay's transparent page
		if (!gameSettings && !overlay.enabled && !keepSong && !keepCanvas) loadBg.show(true);
		if (!keepSong) song.release();
		if (swap && song.playing) song.pause();
	}
	timeBase = performance.now();
	bsr.timeBase = Math.round(timeBase);
	bsr.pageTiming = bsr.pageTiming || bsr.timing;
	bsr.timing = {};
	bsr.events = [];
	const first = loads++ === 0;
	const whole =params.get('whole') === '1' || settings.get('downloadFilesFirst');
	const gesture = held !== null || (first && timeParam !== null) || hadGesture || settings.shouldAutoplayOnLoad();
	const l = {session: null, env: null, envDone: false, songReady: keepSong, songSource: keepSong ? {kept: true} : null, vivifyDone: false, ready: false, started: false, finished: false, gesture: gesture || keepSong, startTime, loadedFrames: 0, message: '', drawn: false, shown: false, preview, keepSong, mapView: mapView ? {...mapView} : null, swap, resumeSong, first};
	if (swap && previous) {
		// what the kept map's session had
		l.cinemaScene = previous.cinemaScene;
		l.heldPcm = previous.heldPcm;
		l.heldSeconds = previous.heldSeconds;
	}
	// staged: the page's resets and the UI the hooks update wait for the switch (`later`); `gone`: a newer load or staged
	// switch replaced this one
	l.stage = staged ? 'pending' : null;
	l.deferred = staged ? [] : null;
	// another map staged (Player.stage_load)
	l.stageFresh = staged && liveStage && !swap;
	l.keepCanvas = keepCanvas && !staged;
	// the leaderboard marks the row of the score a staged switch brings
	l.scoreId = !preview && currentSource && currentSource.scoreId ? String(currentSource.scoreId) : null;
	const later = fn => (l.deferred ? l.deferred.push(fn) : fn());
	const gone = () => l !== load && l !== pending;
	l.previousView = previousView;
	if (!staged) resetPage(l);
	l.maybeStart = () => maybeStart();
	const maybeStart = () => {
		if (l === load && l.session && l.envDone && !l.coverChecked) {
			l.coverChecked = true;
			videoCover(l);
		}
		// also waits for the session's first frame on screen: the GPU process compiles the new pipelines first (up to a
		// second in Chrome) and the song would run on under a frozen picture; a hidden tab draws no frame
		const shown = l.shown || (document.hidden && objectsLoaded);
		if (l !== load || l.ready || !l.session || !l.envDone || !l.songReady || !l.vivifyDone || !shown) return;
		// held: AudioLink's analysis exact at the held time first (its background part runs in the frames drawn meanwhile)
		if (held !== null && l.heldPcm) {
			const a = JSON.parse(player.audio_link_state());
			if (a.wanted && a.reads && !(a.analysis && a.analysis.exact)) return;
		}
		// a start past the beginning of a song only its copy plays: its decoded prefix reaches it first (else the voice
		// starts stalled)
		if (held === null && song.copyLimited && song.loadedSeconds < l.startTime + 1) return;
		l.ready = true;
		// the loader's last step no longer shows while the load waits for a click
		l.message = '';
		mark('ready');
		startPlayback(l);
	};
	const songPlayable = () => {
		if (l !== load) return;
		mark('songPlayable');
		l.songReady = true;
		// a committed live switch plays on a silent clock until its song can play
		if (l.live && l.started && held === null && song.playing && !song.source) song.start(song.currentTime());
		maybeStart();
	};
	const songFailed = e => {
		console.warn('The song does not play', e);
		if (l !== load) return;
		song.noSong();
		songPlayable();
	};
	// Held (nothing plays): the song decoded once for the spectrogram and AudioLink; the load waits for it, so the held
	// frame reads the song's samples. `bytes`: the file, or a promise of it (null: none).
	const heldSong = bytes => {
		if (l !== load || l.heldSong) return;
		l.heldSong = true;
		Promise.resolve(bytes)
			.then(b => (b && b.length ? song.decodeHeld(b) : 0))
			.catch(e => (console.warn('The song does not load', e), 0))
			.then(seconds => {
				if (l !== load) return;
				l.heldSeconds = seconds;
				l.heldPcm = seconds > 0;
				if (seconds > 0) player.set_song_length(seconds);
				songPlayable();
			});
	};
	// The map's song file decoded whole, else none.
	const wholeSong = () => {
		const bytes = player.take_song();
		// held: a map folder's song comes through song.url
		if (held !== null) return (bytes || !l.loader.folderUrl) && heldSong(bytes);
		// a committed live switch's clock goes on through the song's load
		const keep = l.live && l.started ? keepClock : f => f();
		if (bytes) {
			keep(() => song.loadBytes(bytes, {whole: true})).then(songPlayable, songFailed);
		} else {
			keep(() => song.noSong());
			songPlayable();
		}
	};
	later(() => {
		song.onTrace = (step, at) => step === 'decoded' && mark('songDecoded', at);
		song.onAudioStart = () => {
			if (l !== load || l.audioStarted) return;
			l.audioStarted = true;
			mark('songAudio');
			playlist.prefetchNext();
		};
	});
	const hooks = {
		status: text => (l.message = text),
		timing: mark,
		// a staged switch's frames are wanted READY_AHEAD past the song's time then (the song plays on)
		now: staged ? () => currentTime() : null,
		zenWalls: zenWallsCode,
		info: i => {
			l.info = i;
			if (i.preview) {
				later(() => {
					info.preview({name: i.song, mapper: i.mapper, hash: i.hash});
					previewUi.map(i);
				});
			}
			if (i.replay) {
				l.replayInfo = i.replay;
				later(() => {
					info.replayInfo(i.replay);
					playlist.matchMapItem(i.replay.hash);
				});
			}
			// a replay in the map view: the played difficulty where its URL named none
			if (l.mapView && !i.preview) {
				l.mapView.difficulty = l.mapView.difficulty || i.difficulty || null;
				l.mapView.mode = l.mapView.mode || i.mode || null;
			}
		},
		recorded: header => later(() => {
			colors.recordedColors(header.colors);
			hitScoresUi.recordedProfile(header.hsv);
		}),
		score: data => {
			later(() => info.score(data));
			// a replay in the map view: its map's hash (a ?id=<key>&scoreId= URL names only the key)
			if (l.mapView && data && data.song && data.song.hash && !l.mapView.hash) l.mapView.hash = data.song.hash.toLowerCase();
		},
		mapSource: url => later(() => info.mapSource(url)),
		difficulties: (sets, pick) => later(() => l === load && previewUi.difficulties(sets, pick)),
		// a BeatLeader leaderboard resolved to its map: the URL's ?hash= form
		previewResolved: s => later(() => l === load && s.hash && history.replaceState(history.state, '', location.pathname + '?' + previewQuery({hash: s.hash}, s.difficulty, s.mode))),
		customData: () => l === load && l.session && switches.session(),
		environment: scene => {
			// the map's settings request before the pack's choice (it may ask for the map's own environment) and before
			// the session (Chroma's settings)
			later(() => l === load && mapSettings.load());
			// a switch keeps the scene Cinema chose for the map
			const env = envOverride(settings) || packOf(scenes, l.cinemaScene || scene);
			l.scene = scene;
			l.env = env;
			mark('environment');
			// a staged live switch plays in the environment loaded; another one (the next map guessed wrong) is loaded
			// the way an unstaged switch is
			if (l.stage === 'pending' && l.live && l.live.restage && env !== loadedEnv) {
				mark('stageEnvMismatch');
				setTimeout(() => !gone() && l.stage === 'pending' && l.live.restage(), 0);
				return;
			}
			if (!l.keepSong) loadBg.environment(env);
			loadEnvironment(env)
				.catch(e => console.warn('environment', e))
				.then(() => {
					if (gone()) return;
					mark('envLoaded');
					l.envDone = true;
					maybeStart();
				});
		},
		// the player cannot keep the map for a switch: the load goes on as a fresh one (a staged one replaces the load
		// that plays first)
		unswap: () => {
			if (gone() || !l.swap) return;
			if (l.stage === 'pending') promote(l);
			l.swap = false;
			l.keepSong = false;
			l.songReady = false;
			l.songSource = null;
			l.resumeSong = false;
			l.cinemaScene = undefined;
			if (!gameSettings && !overlay.enabled) loadBg.show(true);
			song.release();
			cinema.reset();
			mapSettings.newLoad();
			mark('unswap');
		},
		// a song kept across the load: none of these
		song: {
			url: (url, duration) => {
				if (l.keepSong) return;
				// a staged switch's song loads at its commit; a committed live one's clock goes on through the load
				if (l.stage === 'pending') {
					l.songLater = () => hooks.song.url(url, duration);
					return;
				}
				l.songSource = {url: net(url)};
				if (held !== null) return heldSong(fetch(net(url), {signal: l.loader.signal}).then(r => (r.ok ? r.arrayBuffer() : null)).then(b => b && new Uint8Array(b)));
				// the map view's spectrum comes from the decoded copy, unless the picture is in already
				const go = () => song.load(net(url), {duration, whole, copyNow: !!l.mapView && !songSpectrum.done});
				(l.live && l.started ? keepClock(go) : go()).then(songPlayable, songFailed);
			},
			// a map zip's song entry as it inflates
			pushed: duration => {
				if (l.keepSong) return;
				// staged: decoded whole once the switch is made
				if (l.stage === 'pending') return;
				l.songSource = {pushed: true};
				if (held !== null || !song.canStream) return;
				l.pushed = song.loadPushed(duration);
				if (startTime > 0) l.pushed.want(startTime);
				l.pushed.playable.then(songPlayable, songFailed);
			},
			push: bytes => l.pushed && l.pushed.push(bytes),
			end: () => {
				if (l.pushed) {
					mark('songComplete');
					l.pushed.end();
				}
			},
			restart: () => l.pushed && l.pushed.restart(),
			whole: bytes => {
				if (l.keepSong) return;
				if (l.stage === 'pending') {
					l.songLater = () => hooks.song.whole(bytes);
					return;
				}
				l.songSource = {bytes: true};
				if (held !== null) return heldSong(bytes);
				const go = () => song.loadBytes(bytes, {whole});
				(l.live && l.started ? keepClock(go) : go()).then(songPlayable, songFailed);
			},
		},
		// a staged switch's session waits for its frames (commitSwap hands it in)
		ready: session => {
			if (l.stage === 'pending') {
				l.stagedSession = session;
				mark('staged');
				return;
			}
			l.session = session;
			bsr.replay = session;
			ui.loaded();
			const replayInfo = l.replayInfo || {};
			ui.setReplaySpeed(replayInfo, speedFromUrl);
			if (embeddedTransport.rate !== undefined) ui.speedHandler(embeddedTransport.rate);
			embedCamera();
			info.session(session, l.loader.mode || replayInfo.mode || session.characteristic, l.loader.difficulty || replayInfo.difficulty || session.difficulty);
			info.mapCover(player.map_cover());
			if (held !== null) {
				// a zip's song entry once every map file is in (song.url / whole hand theirs on themselves)
				if (l.heldSeconds > 0) player.set_song_length(l.heldSeconds);
				if (!l.songSource || l.songSource.pushed) l.loader.mapComplete.then(() => l === load && wholeSong());
			} else if (l.songSource && l.songSource.pushed && !l.pushed && !l.songReady) {
				wholeSong();
			} else if (!l.songSource && !l.songReady) {
				// no song stream (yet): a zip may still bring the song entry; else the song file decoded whole
				l.loader.mapComplete.then(() => l === load && !l.songSource && !l.songReady && wholeSong());
			}
			l.loader.mapComplete.then(() => l === load && info.mapCover(player.map_cover()));
			l.loader.mapComplete.then(() => l === load && cinema.open(l));
			// Vivify: other difficulties load nothing of it (not even vivify.js). Content kept by a switch stays when this
			// replay's conversion would be the same, else it is converted again.
			if (l.swap) {
				if (vivify && vivify.content && vivify.fits(l)) l.vivifyKept = true;
				else player.vivify_reload();
			}
			l.vivifyMap = player.vivify_request() !== 'null';
			const vivifyMap = l.vivifyMap && !vivifyOff;
			if (l.vivifyKept && !vivifyMap) vivify.kept(l, () => l === load);
			(vivifyMap ? import('./vivify.js').then(m => (vivify = vivify || new m.Vivify(player, {mark})).open(l, () => l === load)) : Promise.resolve())
				// a panic in the player's Vivify steps: the crash box
				.catch(e => crashed() || console.warn('Vivify', e))
				.finally(() => {
					if (l !== load) return;
					l.vivifyDone = true;
					bsr.vivify = (vivifyMap || l.vivifyKept) && vivify ? vivify.info : null;
					// marks the settings the map's Vivify content sets
					if (vivifyMap) mapSettings.vivify();
					maybeStart();
				});
			// a preview's map as the loader resolved it (its hash: the leaderboard, the spectrum's key)
			if (l.preview && l.mapView) {
				const p = l.loader.preview || {};
				Object.assign(l.mapView, {hash: p.hash || l.mapView.hash || null, difficulty: l.loader.difficulty || l.mapView.difficulty, mode: l.loader.mode || l.mapView.mode});
			}
			if (l.mapView) {
				songSpectrum.setKey(l.mapView.hash);
				mapViewSession();
			}
			// a local map's files watched for the editor's saves
			if (l.preview && l.previewSource && l.previewSource.local) startLocalWatch(l);
			if (l.reloadAt) bsr.reloadMs = Math.round(performance.now() - l.reloadAt);
			gameView.sessionStarted();
			switches.session();
			// once more: a replay whose map info came before its own info named the difficulty
			mapSettings.load();
			hitSounds.refreshTimes(true);
			playlist.loaded();
			maybeStart();
		},
		failed: message => {
			if (gone()) return;
			// a staged switch that fails replaces the load that plays
			if (l.stage === 'pending') {
				promote(l);
				try {
					song.pause();
				} catch (e) {}
			}
			fail(message);
			// a map preview's error offers the start page (its Maps field) under the message
			if (l.preview) {
				const el = document.getElementById('error');
				const box = document.createElement('div');
				box.style.cssText = 'display: flex; flex-direction: column; gap: 12px; align-items: center';
				const text = document.createElement('div');
				text.textContent = message;
				const back = document.createElement('button');
				back.textContent = 'Start page';
				back.addEventListener('click', () => {
					history.pushState({}, '', location.pathname);
					showStartPage();
				});
				box.append(text, '\n', back);
				el.textContent = '';
				el.appendChild(box);
			}
			playlist.onLoadFailed();
			// the failed load's request (none before its map's info), not the previous map's
			mapSettings.load();
		},
	};
	// commitSwap hands the session in through the same hook
	l.sessionIn = hooks.ready;
	l.loader = new Loader(staged ? stagedPlayer(player, l) : player, hooks, {startTime: held !== null ? held : startTime, whole, mirror: params.get('mirror') !== '0', customLevels, song: held === null, keepSong, keepMap: swap && previous ? previous.loader : null});
	if (live) l.live = live(l);
	if (staged) {
		pending = l;
		bsr.pending = l;
		// a live stream's next phase is no switch the viewer made
		if (!liveStage) switching(l);
	} else {
		load = l;
		bsr.load = l;
		updateHiddenPill();
	}
	Promise.resolve(open(l.loader)).catch(e => hooks.failed(String(e)));
	return l;
}

// A swap stages beside `l` when its session plays (or waits for a click).
function stagesFrom(l) {
	return !!(l && l.session && params.get('swap') !== '0' && !playerDead());
}

// A song (re)load under a live load that already plays: `fn` releases the song and its clock with it, so the clock goes
// on from the time it had (silent until the new song can play). Returns fn's result.
function keepClock(fn) {
	const t = song.currentTime();
	const playing = song.playing;
	const r = fn();
	if (playing && held === null) song.start(t);
	return r;
}

// The staged load becomes the load: the page's resets, then the UI its hooks held back.
function installStaged(l) {
	resetPage(l);
	load = l;
	bsr.load = l;
	updateHiddenPill();
	const deferred = l.deferred || [];
	l.deferred = null;
	for (const f of deferred) f();
}

// The staged switch is made, in the loop before the frame it draws: it plays on at the song's time from this frame (the
// song never stopped), or waits for a click as the load before it did.
function commitSwap(l) {
	const previous = load;
	const t = currentTime();
	const at = performance.now();
	const json = player.stage_commit();
	if (!json) return false;
	pending = null;
	bsr.pending = null;
	l.stage = 'committed';
	if (previous) previous.loader.abort();
	// a live switch starts at the new phase's own time
	l.startTime = l.live && l.live.startAt ? l.live.startAt() : t;
	installStaged(l);
	// the Notes choice changed while it was staged (Auto-cut <-> Pass-through stays in a session)
	const p = l.loader.preview;
	if (p && !p.zen && p.passThrough !== previewPassThrough) {
		p.passThrough = previewPassThrough;
		player.set_preview_pass_through(previewPassThrough);
	}
	// the song plays on (a load before it that waited for a click: this one waits too; held: through maybeStart)
	if (previous && previous.started && held === null) l.started = true;
	else if (!(previous && previous.started)) l.songStarts = true;
	// a live switch's clock from the new phase's start, silent until its song (loaded now) can play
	if (l.live && l.started) {
		const later = l.songLater;
		l.songLater = null;
		if (!l.keepSong) song.noSong();
		song.start(l.startTime);
		if (later) later();
	}
	l.commitMs = +(performance.now() - at).toFixed(1);
	mark('committed');
	l.sessionIn(JSON.parse(json));
	if (l.started) {
		mark('playback');
		hitSounds.resync();
	}
	switching(null);
	return true;
}

// A staged switch that cannot be made beside the playing load (the player could not keep its map, or it failed) becomes
// the load at once; the playing one stops.
function promote(l) {
	if (pending !== l) return;
	const previous = load;
	pending = null;
	bsr.pending = null;
	l.stage = 'promoted';
	player.stage_cancel();
	if (previous) previous.loader.abort();
	stopLocalWatch();
	installStaged(l);
	switching(null);
}

// A newer load or switch replaces the staged one; the load that plays stays.
function dropPending() {
	const l = pending;
	if (!l) return;
	pending = null;
	bsr.pending = null;
	l.stage = 'cancelled';
	l.loader.abort();
	player.stage_cancel();
	switching(null);
}

// `bsr.stageWait` says what the staged switch waits for.
function tryCommit() {
	const l = pending;
	if (!l || l.stage !== 'pending') return;
	const t = currentTime();
	let status = null;
	if (l.stagedSession) {
		try {
			status = JSON.parse(l.loader.player.replay_status() || 'null');
		} catch (e) {}
	}
	const wait = commitWait(l, status, t, objectsLoaded);
	bsr.stageWait = wait;
	if (wait !== null) return;
	try {
		commitSwap(l);
	} catch (e) {
		// the player refused the session: the switch fails as a load does
		if (crashed()) return;
		if (pending === l) promote(l);
		fail(String(e));
	}
}

// The bar and the leaderboard show a switch under way (no loading line over the scene).
function switching(l) {
	document.documentElement.classList.toggle('switching', !!l);
	if (mapLeaderboard) mapLeaderboard.setPending(l ? (l.preview ? 'preview' : l.scoreId || null) : null);
}

// The page's state for load `l`; a switch keeps the map's Cinema video and its settings request.
function resetPage(l) {
	bsr.error = undefined;
	document.getElementById('error').style.display = 'none';
	ui.reset();
	info.reset();
	colors.recordedColors();
	hitScoresUi.recordedProfile();
	introSkip.reset();
	random.reset();
	gameView.reset(l.first);
	hitSounds.reset();
	if (!l.swap) cinema.reset();
	switches.reset();
	if (!l.swap) mapSettings.newLoad();
	previewUi.load(l.preview, !!l.mapView);
	gameView.setPreview(l.preview);
	cameras.setPreview(l.preview);
	embedCamera();
	mapViewLoad(l, l.keepSong, sameMapView(l.previousView, l.mapView));
}

// A load's own URL parameters (?env= stays: beside a replay it is the page's environment choice).
const REPLAY_URL_PARAMS = ['scoreId', 'link', 'is', 'hm', 'playerID', 'id', 'hash', 'difficulty', 'mode', 'context', 'time', 'speed', 'jd', 'mapLink', 'songLink', 'playlist', 'map', 'bsor', 't', 'live', 'tarfPath', 'tarfpath', 'taLive', 'taSocket', 'liveSource', 'livesource', 'playerId', 'playerid', 'scoreIdBL', 'replayUrl', 'characteristic'];

function replayUrl(source) {
	const p = new URLSearchParams(location.search);
	REPLAY_URL_PARAMS.forEach(name => p.delete(name));
	const replayParam = source.scoreId ? 'scoreId=' + encodeURIComponent(source.scoreId) : source.link ? 'link=' + encodeURI(source.link) : '';
	const playlistParam = source.playlistId && source.playlistId !== 'local' ? 'playlist=' + encodeURIComponent(source.playlistId) : '';
	const query = [playlistParam, replayParam, p.toString()].filter(Boolean).join('&');
	return location.pathname + (query ? '?' + query : '');
}

// Loads in this page; the URL and history follow (replaced for a playlist's first entry and in an iframe).
function openReplay(source, {updateUrl = true, replaceUrl = false, auto = false, startTime = 0, countWatch = !auto} = {}) {
	if (updateUrl) {
		const url = replayUrl(source);
		const state = {playlistItemId: source.playlistItemId, playlistEntry: source.playlistEntry};
		if (replaceUrl || window.location !== window.parent.location) {
			history.replaceState({...history.state, ...state}, '', url);
		} else {
			historyIndex++;
			historyLength = historyIndex + 1;
			history.pushState({...state, replayIndex: historyIndex}, '', url);
		}
	}
	currentSource = source;
	playlist.onReplayUnload({...source, auto});
	if (source.scoreId) newLoad(loader => loader.loadScore(source.scoreId, {countWatch: countWatch && !gameSettings}), {startTime});
	else newLoad(loader => loader.loadLink(source.link), {startTime});
}

// The overlay host's `open` as this page's query.
function hostQuery(m) {
	const p = new URLSearchParams();
	const set = (k, v) => v !== undefined && v !== null && v !== '' && p.set(k, String(v));
	if (m.live) {
		set('live', m.live);
		return p;
	}
	if (m.preview && typeof m.preview === 'object') {
		if (m.preview.id) set('id', m.preview.id);
		else set('hash', m.preview.hash);
		set('difficulty', m.preview.difficulty);
		set('mode', m.preview.mode);
	} else {
		set('playlist', m.playlist);
		if (m.scoreId) set('scoreId', m.scoreId);
		else set('link', m.link);
	}
	if (m.time > 0) set('time', Math.round(m.time));
	return p;
}

// Entering or leaving a live view in the overlay loads the page again in the same iframe (its mode kept): a live view
// holds its socket and UI for the page's life.
function reloadInOverlay(target) {
	const url = new URL(location.pathname, location.href);
	params.forEach((v, k) => !REPLAY_URL_PARAMS.includes(k) && !['overlayMode', 'overlayHost', 'autoplay'].includes(k) && url.searchParams.set(k, v));
	target.forEach((v, k) => url.searchParams.set(k, v));
	if (overlay.mode === 'collapsed' || overlay.mode === 'expanded') url.searchParams.set('overlayMode', overlay.mode);
	if (overlay.hostOrigin) url.searchParams.set('overlayHost', overlay.hostOrigin);
	url.searchParams.set('autoplay', 'true');
	location.replace(url.href);
}

// The overlay host's `open`: the host only sends it on a user's click, so it counts as the gesture.
function openFromHost(m) {
	const query = hostQuery(m);
	const target = loadOf(query);
	if (!target) return;
	const startTime = m.time > 0 ? m.time / 1000 : 0;
	if (target.kind === 'live' || liveView) {
		if (target.kind !== 'live' || !liveView || !liveView.shows(target.playerId)) return reloadInOverlay(query);
		liveView.goLive();
	} else if (target.kind === 'preview') {
		openPreview(target.source, {difficulty: target.difficulty, mode: target.mode, gesture: true, startTime});
		return;
	} else if (target.kind === 'score' || target.kind === 'link') {
		const playlistId = target.playlist ? parsePlaylistId(target.playlist) : null;
		openReplay({scoreId: target.scoreId, link: target.link, playlistId: playlistId || undefined}, {startTime});
	} else if (target.kind === 'playlist') {
		openPlaylist(parsePlaylistId(target.playlist));
	} else {
		return;
	}
	hadGesture = true;
	if (load) load.gesture = true;
}

// The overlay host's `close` (the host may open it again). A live view is left: opening it again joins anew.
function closeFromHost() {
	if (load && load.started && song.playing) song.pause();
	leaveLive();
}

// The watch counts when the viewer clicked it, not when a countdown ran out.
function openScore(id, countWatch = false) {
	openReplay({scoreId: String(id)}, {countWatch});
	load.gesture = true;
}

function openPlaylist(id) {
	if (!id) return;
	const url = new URL(location.href);
	REPLAY_URL_PARAMS.forEach(p => url.searchParams.delete(p));
	url.searchParams.set('playlist', id);
	history.pushState(null, '', url);
	currentSource = null;
	playlist.open(id);
}

// The start page's Replays entry; a link to a replay player loads as that page's URL here.
function openQuery(q) {
	if (q.kind === 'score') return openScore(q.scoreId, true);
	if (q.kind === 'link') {
		openReplay({link: q.link});
		load.gesture = hadGesture = true;
		return;
	}
	if (q.kind === 'playlist') return openPlaylist(q.id);
	if (q.kind === 'page') location.assign(location.pathname + '?' + q.query);
}

// Back to the empty page: the load stopped, the player and the UI emptied, the start page shown (no reload).
function showStartPage() {
	leaveLive();
	dropPending();
	if (load) load.loader.abort();
	stopLocalWatch();
	load = null;
	bsr.load = null;
	loadBg.show(false);
	try {
		song.pause();
	} catch (e) {}
	song.release();
	player.reset('', '');
	ui.reset();
	info.reset();
	colors.recordedColors();
	hitScoresUi.recordedProfile();
	introSkip.reset();
	random.reset();
	hitSounds.reset();
	cinema.reset();
	switches.reset();
	mapSettings.newLoad();
	previewUi.load(false);
	gameView.setPreview(false);
	cameras.setPreview(false);
	mapViewLoad(null);
	currentSource = null;
	playlist.onReplayUnload({});
	bsr.error = undefined;
	document.getElementById('error').style.display = 'none';
	pageMeta();
	startPage.show();
}

function openFiles(files) {
	const bsor = files.find(f => /\.(bsor(temp)?|tarf)$/i.test(f.name));
	const zip = files.find(f => /\.zip$/i.test(f.name));
	const bplist = files.find(f => /\.(bplist|bsorlist)$/i.test(f.name));
	if (!bsor && bplist) {
		playlist.openFile(bplist).catch(e => fail(`Could not read ${bplist.name}: ${e.message || e}`));
		return;
	}
	if (!bsor && zip) {
		// a map zip alone: its preview
		openPreview({file: zip}, {gesture: true});
		return;
	}
	if (!bsor) {
		fail('Drop a .bsor or .tarf replay, a map .zip or a .bplist / .bsorlist playlist');
		return;
	}
	currentSource = null;
	playlist.onReplayUnload({});
	newLoad(loader => loader.loadFiles(bsor, zip));
	load.gesture = true;
}

// `source`: {key} | {hash} | {zip} | {leaderboard} | {file} | {local}; the URL follows unless `updateUrl` is false.
// `hash`: the map's hash when known beyond `source` (the spectrogram stays for the same song).
function openPreview(source, {difficulty = null, mode = null, updateUrl = true, replaceUrl = false, gesture = false, startTime = 0, hash = null, swap = false} = {}) {
	// a leaderboard gets its ?hash= URL once the loader resolved it; a local map folder an entry without a map query
	const query = source.file ? null : source.leaderboard || source.local ? '' : previewQuery(source, difficulty, mode);
	if (updateUrl && query !== null) {
		const p = new URLSearchParams(location.search);
		REPLAY_URL_PARAMS.forEach(name => p.delete(name));
		const all = [query, p.toString()].filter(Boolean).join('&');
		const url = location.pathname + (all ? '?' + all : '');
		if (replaceUrl || window.location !== window.parent.location) history.replaceState({...history.state}, '', url);
		else {
			historyIndex++;
			historyLength = historyIndex + 1;
			history.pushState({replayIndex: historyIndex}, '', url);
		}
	}
	currentSource = null;
	playlist.onReplayUnload({});
	const mapView = {source, hash: source.hash || hash || null, difficulty, mode};
	const l = newLoad(loader => loader.loadPreview(source, {mode, difficulty, passThrough: previewPassThrough, zen: previewZen}), {preview: true, startTime, mapView, swap: swap && swapsFrom(mapView)});
	l.previewSource = source;
	// opened by a click, a key or a drop: the song starts without another click
	if (gesture) {
		hadGesture = true;
		l.gesture = true;
	}
	return l;
}

// The live view (?live=): its loads are newLoad's, marked `l.live`.
async function startLive(playerId, options = null) {
	leaveLive();
	const start = ++liveStarts;
	currentSource = null;
	// the cards show before any load
	startPage.hide();
	const m = await (options ? import('./ta-live.js') : import('./live.js'));
	// left before the module came
	if (start !== liveStarts) return;
	// a map's environment from its info.dat, its pack started ahead
	const envOfInfo = (bytes, mode, difficulty) => {
		const scene = map_environment(new Uint8Array(bytes), mode || '', difficulty || '');
		if (scene === undefined) return null;
		const pack = envOverride(settings) || packOf(scenes, scene);
		startPack(pack);
		return {scene, pack};
	};
	const Live = options ? m.TaLiveView : m.LiveView;
	liveView = new Live({params, settings, song, player: () => player, load: () => load, pending: () => pending, dropPending, newLoad, seek, currentTime, duration, notify: ui.notify, hitSoundsRefresh: () => hitSounds.refreshTimes(true), mark, loadedEnv: () => loadedEnv, envOfInfo, packOf: scene => envOverride(settings) || packOf(scenes, scene)}, options || {});
	bsr.live = liveView;
	liveView.start(playerId);
}

// The page leaves the live view (the start page, another load, the overlay closed): ?live= starts it again.
function leaveLive() {
	liveStarts++;
	if (!liveView) return;
	liveView.stop();
	liveView = null;
	bsr.live = null;
}

// The picker's choice: the same map again with it, the URL replaced.
function previewDifficulty(mode, difficulty) {
	const l = load;
	if (!l || !l.preview) return;
	const p = l.loader.preview || {};
	const source = l.previewSource;
	if (!source) return;
	// a file: the same File read again, no URL; a leaderboard: by the hash it named
	const s = source.leaderboard && p.hash ? {hash: p.hash} : source;
	openPreview(s, {mode, difficulty, replaceUrl: true, updateUrl: !s.file, gesture: true});
}

// The session's notes cut again or left to fly past, the hit sounds' outcomes with them.
function setPreviewPassThrough(on) {
	previewPassThrough = !!on;
	previewUi.renderToggle();
	const l = load;
	if (!l || !l.preview || !l.session) return;
	player.set_preview_pass_through(previewPassThrough);
	hitSounds.refreshTimes(true);
	hitSounds.resync();
}

// The Notes row's choice: 'cut', 'pass' or 'zen'. Auto-cut <-> Pass-through stays in the session; into or out of Zen
// Mode the level is another one (zenReload).
function previewNotesChoice() {
	return previewZen ? 'zen' : previewPassThrough ? 'pass' : 'cut';
}
function setPreviewNotes(choice) {
	const zen = choice === 'zen';
	if (!zen) previewPassThrough = choice === 'pass';
	const changed = zen !== previewZen;
	previewZen = zen;
	updateHiddenPill();
	if (!changed) return setPreviewPassThrough(previewPassThrough);
	previewUi.renderToggle();
	zenReload();
}

// The preview's session again with the Notes choice and Chroma's forced walls as they are now, at the song's time, as a
// swap on the kept map (no hash check: it is this load's map); a map still loading loads anew.
function zenReload() {
	// a staged preview's own choice changed: staged again from the load that plays
	const l = pending && pending.preview ? pending : load;
	if (!l || !l.preview || !l.previewSource) return;
	const source = l.previewSource;
	const {mode, difficulty} = l.loader;
	const swap = params.get('swap') !== '0' && !!l.loader.mapReady && !!l.songReady;
	const gesture = l.gesture;
	const n = newLoad(loader => loader.loadPreview(source, {mode, difficulty, passThrough: previewPassThrough, zen: previewZen}), {preview: true, startTime: currentTime(), mapView: l.mapView, swap});
	n.previewSource = source;
	if (gesture) n.gesture = true;
}

// The bar's pill: the hidden object kinds, and Zen Mode while a map preview plays in it.
function updateHiddenPill() {
	if (!ui) return;
	const names = hiddenNames(k => settings.get(k));
	ui.setHiddenObjects(names, !!(load && load.preview && previewZen), names.length === OBJECT_KINDS.length);
}

function zenWallsCode() {
	return ZEN_WALLS[settings.get('zenWalls')] || 0;
}

// A load starts (`l` null: the start page). The spectrogram stays for a reload in place and for a switch between the
// map view's preview and its replays (`same`: the same map and difficulty), where an open leaderboard stays on its page.
function mapViewLoad(l, keepSong = false, same = false) {
	const on = !!(l && l.mapView);
	const kept = keepSong || songSpectrum.reset(on && same ? l.mapView.hash : null);
	if (kept && songSpectrum.canvas) ui.timeline.setSpectrum(songSpectrum.canvas);
	seekPrecision.show(on);
	ui.setMapView(on);
	effectsToggle.show(!!l);
	mapLeaderboard.show(on, same);
	backToPreview.hidden = !(on && !l.preview);
	bookmarkStrip.set([], false);
	bpmOrigins = [0];
}

function inMapView(l = load) {
	return !!(l && l.mapView);
}

// The session's BPM regions (the steps' grids) and its editor bookmarks.
function mapViewSession() {
	const regions = player.bpm_regions();
	bpmOrigins = [];
	for (let i = 0; i < regions.length; i += 3) bpmOrigins.push(regions[i]);
	if (!bpmOrigins.length) bpmOrigins = [0];
	let list = [];
	try {
		list = JSON.parse(player.map_bookmarks());
	} catch (e) {}
	bsr.bookmarks = list;
	bookmarkStrip.set(list, settings.get('mapBookmarks'));
}

// Steps a precision box's beats on its grid (box 0: the wheel, 1: Ctrl + wheel; dir +1 later).
function mapViewStep(box, dir) {
	const l = load;
	if (!inMapView(l) || !l.session) return;
	const beat = player.time_to_beat(currentTime());
	const target = stepBeat(beat, seekPrecision.step(box), dir, bpmOrigins);
	ui.seek(Math.max(0, Math.min(duration(), player.beat_to_time(target))));
}

// The wheel over the scene in the map view; with Ctrl the page does not zoom (this listener is not passive). False: not
// the map view.
function mapViewWheel(e) {
	const l = load;
	if (!inMapView(l) || !l.session) return false;
	if (!settings.get('wheelSeek') || document.documentElement.classList.contains('collapsed')) return false;
	e.preventDefault();
	const steps = wheelSteps.take(e, performance.now());
	if (steps) mapViewStep(e.ctrlKey || e.metaKey ? 1 : 0, steps);
	return true;
}

// [ / ]: the previous / next bookmark.
function mapViewKey(e) {
	if (e.code !== 'BracketLeft' && e.code !== 'BracketRight') return;
	if (e.ctrlKey || e.altKey || e.metaKey || (e.target && e.target.tagName === 'INPUT' && e.target.type === 'text')) return;
	const l = load;
	if (!inMapView(l) || !l.session || !bookmarkStrip.list.length) return;
	e.preventDefault();
	const dir = e.code === 'BracketRight' ? 1 : -1;
	const m = bookmarkStrip.next(currentTime(), dir, song.playing);
	if (!m) {
		ui.notify(dir > 0 ? 'No later bookmark' : 'No earlier bookmark', 'bookmark');
		return;
	}
	ui.seek(m.time);
	ui.notify(m.name || 'Bookmark', 'bookmark');
}

let localWatch = null;

function stopLocalWatch() {
	if (localWatch) localWatch.stop();
	localWatch = null;
	mapViewWatchStatus();
}

// Folder handles only: a one-time pick's files do not change.
function startLocalWatch(l) {
	stopLocalWatch();
	const w = l.loader.localWatch;
	const source = l.previewSource;
	if (!w || !source || !source.local || !source.local.watch || !settings.get('mapHotReload')) return mapViewWatchStatus();
	localWatch = new LocalWatch(w.dir, watchNames(w.infoName, w.files), () => reloadLocal(l), {poll: params.get('watch') === 'poll'});
	localWatch.folder = w.folder;
	localWatch.labels = [w.infoName, ...w.files.map(f => f[0])];
	mapViewWatchStatus();
}

function mapViewWatchStatus() {
	const el = document.getElementById('mapViewWatch');
	if (!el) return;
	const l = load;
	if (localWatch) el.textContent = `Watching ${localWatch.folder}: a save in your editor reloads the map here.`;
	else if (l && l.previewSource && l.previewSource.local) el.textContent = l.previewSource.local.watch ? 'Reload on save is off.' : "This map won't reload on save: this browser has no folder access.";
	else el.textContent = 'Open one of your own maps to reload it here on each save.';
}

// The editor saved: the map is set up anew in place, the song playing on at its time. Files that do not parse yet (half
// written) wait for the next save.
async function reloadLocal(l) {
	if (l !== load || !l.session) return;
	const w = l.loader.localWatch;
	try {
		const files = await collectDirectoryFiles(w.dir);
		for (const name of [w.infoName, ...w.files.map(f => f[0])]) {
			const bytes = await readMapFile(files, name);
			if (bytes && /\.(dat|json)$/i.test(name)) JSON.parse(new TextDecoder().decode(bytes).replace(/^﻿/, ''));
		}
	} catch (e) {
		ui.notify('The saved map does not read yet: waiting for the next save', 'rotate-right');
		return;
	}
	if (l !== load) return;
	const t = currentTime();
	const at = performance.now();
	const source = l.previewSource;
	const {mode, difficulty} = l.loader;
	bsr.reloads = (bsr.reloads || 0) + 1;
	newLoad(loader => loader.loadPreview(source, {mode, difficulty, passThrough: previewPassThrough, zen: previewZen}), {preview: true, startTime: t, keepSong: true, mapView: l.mapView});
	load.previewSource = source;
	load.reloadAt = at;
	ui.notify('Map reloaded', 'rotate-right');
}

// The map view's map as known now: {source, hash, difficulty, mode}.
function mapViewOf(l = load) {
	if (!inMapView(l)) return null;
	const mv = {...l.mapView};
	if (l.preview) {
		const p = l.loader.preview || {};
		mv.hash = p.hash || mv.hash || null;
		mv.difficulty = l.loader.difficulty || mv.difficulty;
		mv.mode = l.loader.mode || mv.mode;
	}
	return mv;
}

// The leaderboard key: the map's hash (none for a zip or a local folder), difficulty, characteristic.
function previewTarget() {
	const mv = mapViewOf();
	return mv ? {hash: mv.hash || '', difficulty: mv.difficulty, mode: mv.mode || 'Standard'} : null;
}

// The score playing in the map view (a staged switch's once picked), null in the preview.
function mapViewScore() {
	const l = pending || load;
	return inMapView(l) && !l.preview && currentSource && currentSource.scoreId ? String(currentSource.scoreId) : null;
}

function mapScoreUrl(mv, scoreId) {
	const source = mv.source && mv.source.key ? {key: mv.source.key} : {hash: mv.hash || (mv.source && mv.source.hash)};
	return location.pathname + '?' + mapScoreQuery(source, mv.difficulty, mv.mode, scoreId);
}

// A replay inside the map view: the map view's tools stay, the replay plays as a replay. `mv`: the map view's map.
function openMapScore(scoreId, mv, {updateUrl = true, startTime = 0} = {}) {
	if (updateUrl) {
		const p = new URLSearchParams(location.search);
		REPLAY_URL_PARAMS.forEach(name => p.delete(name));
		const rest = p.toString();
		const url = mapScoreUrl(mv, scoreId) + (rest ? '&' + rest : '');
		if (window.location !== window.parent.location) history.replaceState({...history.state}, '', url);
		else {
			historyIndex++;
			historyLength = historyIndex + 1;
			history.pushState({replayIndex: historyIndex}, '', url);
		}
	}
	const swap = swapsFrom(mv);
	currentSource = {scoreId: String(scoreId)};
	playlist.onReplayUnload({...currentSource});
	return newLoad(loader => loader.loadScore(String(scoreId), {countWatch: !gameSettings}), {startTime, mapView: mv, swap});
}

// A load of the map view `mv` can keep the current load's map session: the same map and difficulty, its map files and
// song in. ?swap=0 turns it off.
function swapsFrom(mv) {
	const l = load;
	if (!l || !inMapView(l) || params.get('swap') === '0') return false;
	if (!l.loader.mapReady || !l.songReady || !(l.loader.mapHash || '').length) return false;
	return sameMapView(mapViewOf(l), mv);
}

// A score picked in the leaderboard plays from the song's time now.
function openFromLeaderboard(scoreId) {
	const mv = mapViewOf();
	if (!mv) return;
	openMapScore(scoreId, mv, {startTime: currentTime()}).gesture = hadGesture = true;
}

// "Back to map preview": the preview at the replay's time.
function backToMapPreview() {
	const l = load;
	const mv = mapViewOf(l);
	// a replay staged from the preview: the preview staged again instead
	if (!mv || (l.preview && !pending)) return;
	// a preview opened from a leaderboard link: by the hash it named
	const source = mv.source.leaderboard && mv.hash ? {hash: mv.hash} : mv.source;
	openPreview(source, {difficulty: mv.difficulty, mode: mv.mode, startTime: currentTime(), gesture: true, hash: mv.hash, swap: true});
}

function showLocalMaps() {
	history.pushState({}, '', location.pathname);
	showStartPage();
	startPage.showLocal();
}

// The start page in place with a history entry; a modified or middle click keeps the link's own behaviour.
function goHome(e) {
	if (e && (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey)) return;
	if (e) e.preventDefault();
	historyIndex++;
	historyLength = historyIndex + 1;
	history.pushState({replayIndex: historyIndex}, '', location.pathname);
	showStartPage();
}

// The timeline's buffered part: the prefix both the replay frames received and the song decoded reach (when only its
// decoded copy plays it: the <audio> element plays anywhere); null when everything is in.
function buffered(l, d) {
	const frames = l.loadedFrames;
	const songAt = song.copyLimited ? song.loadedSeconds : Infinity;
	if (frames === Infinity && songAt === Infinity) return null;
	if (!(d > 0)) return null;
	const parts = [];
	if (frames !== Infinity) parts.push(`replay frames to ${formatSeconds(frames)}`);
	if (songAt !== Infinity) parts.push(`song decoded to ${formatSeconds(songAt)}`);
	return {fraction: Math.min(frames, songAt, d) / d, title: 'Loaded: ' + parts.join(' · ')};
}

// Without a song: the replay's last frame or the map info's songDuration.
function duration() {
	if (song && song.duration > 0) return song.duration;
	const s = load && load.session;
	return Math.max((s && s.replayEnd) || 0, (s && s.songDuration) || 0);
}

function currentTime() {
	const l = load;
	if (held !== null) return held;
	if (!l || !l.started) return l ? l.startTime : 0;
	// soundDelay: the scene runs that far ahead of the audio, paused too
	const t = Math.max(0, song.currentTime() + (settings.num('soundDelay') || 0));
	// A finished replay stands at its end, where the random replay's countdown looks for it (within 0.1 s): the pauser
	// stops it up to a second late in a hidden tab whose timers Chrome throttles.
	return l.finished ? Math.min(t, duration()) : t;
}

function seek(t) {
	const l = load;
	if (!l || !l.session) return;
	// a live recording: not past its delay behind the newest frame (the menu has no song length)
	if (l.live && liveView) t = liveView.clampSeek(t);
	t = Math.max(0, Math.min(l.live && !(duration() > 0) ? t : duration(), t));
	if (l.live && liveView) liveView.seeked(t);
	l.finished = false;
	if (!l.started) l.startTime = t;
	else song.seek(t);
	hitSounds.resync();
	cameras.snap();
}

function togglePlay() {
	const l = load;
	if (!l || held !== null) return;
	if (!l.started) return userGesture();
	// the live clock's hold and Go live
	if (l.live && liveView && liveView.togglePlay()) return;
	if (l.finished) return restart();
	if (song.playing) song.pause();
	else song.resume();
}

function restart() {
	const l = load;
	if (!l || !l.started) return;
	l.finished = false;
	song.seek(0);
	if (!song.playing) song.resume();
	hitSounds.resync();
	cameras.snap();
}

function copyUrl(withTime, withCamera) {
	const now = new URLSearchParams(location.search);
	// the live view's link: the channel (no time: it plays live)
	if (liveView && now.get('live')) return `${location.origin}${location.pathname}?live=${encodeURIComponent(now.get('live'))}`;
	const p = new URLSearchParams();
	['scoreId', 'link', 'map', 'bsor', 'id', 'hash', 'mapLink', 'playerID', 'difficulty', 'mode', 'context', 'env', 'forceFpv', 'whole', 'mirror', 'playlist'].forEach(k => now.get(k) !== null && p.set(k, now.get(k)));
	// the JD slider's value once moved, else the URL's
	const jd = gameView.urlParam();
	if (jd && jd !== '-') p.set('jd', jd);
	let s = `${location.origin}${location.pathname}?${p.toString()}`;
	if (withCamera) s += '&' + cameras.positionQuery();
	if (withTime) s += `&time=${Math.round(currentTime() * 1000)}&speed=${Math.round(ui.baseSpeed * 100)}`;
	return s;
}

// "Open in the app": the desktop player takes the replay where the page is, by beatleader-replays://open?<copyUrl's
// query>. Nothing took the link within 3 s (the window kept its focus): a notice with the app's page. Not offered on iOS
// (no app there yet) nor in the overlay.
const APP_LINK = 'beatleader-replays://open';
const APP_PAGE = 'https://beatleader.com/app';
function appleMobile() {
	const ua = navigator.userAgent || '';
	return /\b(iPad|iPhone|iPod)\b/.test(ua) || (/\bMacintosh\b/.test(ua) && navigator.maxTouchPoints > 1);
}
function appLinksOffered() {
	return !appleMobile() && !overlay.enabled;
}
function openInApp() {
	const url = new URL(copyUrl(true, true));
	// a local file or nothing loaded: a link has nothing to name
	if (!loadOf(url.searchParams)) {
		ui.notify(load ? 'A local file: open it in the app itself' : 'Nothing to open yet', 'folder-open');
		return;
	}
	if (song.playing) song.pause();
	let frame = document.getElementById('appLinkFrame');
	if (!frame) {
		frame = document.createElement('iframe');
		frame.id = 'appLinkFrame';
		frame.style.display = 'none';
		document.body.appendChild(frame);
	}
	const onBlur = () => {
		clearTimeout(timer);
		window.removeEventListener('blur', onBlur);
	};
	const timer = setTimeout(() => {
		window.removeEventListener('blur', onBlur);
		ui.notify('Nothing opened?', 'up-right', {text: 'Get the app', href: APP_PAGE});
	}, 3000);
	window.addEventListener('blur', onBlur);
	bsr.appLink = `${APP_LINK}?${url.search.slice(1)}`;
	try {
		frame.contentWindow.location.href = bsr.appLink;
	} catch (e) {
		// a browser that throws for a scheme nothing handles: the notice follows
	}
}

let speedFromUrl = false;

async function main() {
	const configPath = params.get('config');
	let initialConfig = null;
	let configError = null;
	if (configPath) {
		try {
			initialConfig = await startupConfig(configPath, location.href);
			if (initialConfig.settings) settings.setPage(initialConfig.settings);
		} catch (e) { configError = `configuration: ${e.message || e}`; }
	}
	if (!navigator.gpu) {
		fail('This player needs WebGPU, which this browser does not provide.');
		return;
	}
	inlineIcons(document);
	settings.bind();
	if (diag) hud.style.display = 'block';
	const exports = await wasm;
	mark('wasm');
	bsr.wasmMemoryMB = () => Math.round(exports.memory.buffer.byteLength / 1048576);
	fitCanvas();
	try {
		// ?gpuLimits=default: the device at WebGPU's default limits (a test switch). The canvas format is chosen at creation:
		// a firefoxCanvas change applies on reload.
		const created = await Player.create(canvas, params.get('gpuLimits') === 'default', firefoxFastCanvas());
		// the device's loss as soon as it happens, not at the next frame's gpu_status
		const device = created.gpu_device();
		if (device && device.lost) device.lost.then(info => deviceLostNow(String((info && info.reason) || 'unknown') + (info && info.message ? ': ' + info.message : '')));
		player = guardPlayer(created);
		// index.html's start guard: its box, if a slow start showed it, goes
		window.__bsrReady = true;
		if (window.__bsrStartShown) document.getElementById('error').style.display = 'none';
	} catch (e) {
		fail(String(e));
		return;
	}
	bsr.player = player;
	try {
		bsr.limits = JSON.parse(player.device_limits());
	} catch (e) {}
	// WebKit loses its GPU process on render bundles carrying the scene's draws: it encodes them every frame. ?bundles=0|1
	// overrides.
	bsr.drawBundles = params.has('bundles') ? params.get('bundles') !== '0' : !webKit();
	player.set_draw_bundles(bsr.drawBundles);
	// the game's view: the game's per-run and per-frame randoms fixed, so one URL draws the same held frame on every load
	if (gameSettings) player.set_comparison(true);
	// ?t= (not ?bench): the held frame is a game capture's freeze, its frozen frames before the shot
	if (held !== null && benchFps === null) player.set_capture_freeze(CAPTURE_FROZEN_FRAMES);
	bsr.adapter = player.adapter_info();
	// ReeSabers presets: ?reesaber= / ?reesetup=, the replay player's setup or the viewer's own. Uploaded sabers or notes
	// draw instead of their presets; a note model with its own bomb, instead of the bombs' too.
	const uploads = () => {
		const m = bsr.customModels;
		return m ? [m.saber.active && 'sabers', m.note.active && 'notes', m.note.model()?.bomb && 'bombs'].filter(Boolean) : [];
	};
	const reesabersUi = new ReeSabersUi(player, settings, {gameView: gameSettings, params, onApplied: r => (bsr.reesabers = r), uploads});
	bsr.reesabersUi = reesabersUi;
	bsr.customModels = customModels(player, settings, {onActiveChange: kind => kind !== 'wall' && reesabersUi.changed()});
	// the map's environment pack goes into the player while the page sets its UI up
	earlyPack.then(env => {
		if (!loadedEnv && !envLoading) loadEnvironment(env).catch(e => console.warn('environment', e));
	});
	objectsFile.then(bytes => {
		if (bytes) {
			try {
				bsr.objectStats = player.load_objects(bytes);
			} catch (e) {
				console.warn('objects', e);
			}
		}
		objectsLoaded = true;
		mark('objects');
		if (load) load.maybeStart();
	});
	song = new Song(audioContext);
	bsr.song = song;
	// the song's channel 0 for the game's spectrogram bands, and the map view's timeline spectrogram
	songSpectrum = new SongSpectrum(canvas => inMapView() && ui.timeline.setSpectrum(canvas), s => (bsr.spectrumStats = s));
	song.onSpectrum = {
		append: (pcm, rate, from, complete) => {
			if (pcm.length) player.append_song_pcm(pcm, rate, from);
			if (inMapView()) songSpectrum.append(pcm, rate, from, complete);
		},
		// channel 1 only when the difficulty requires AudioLink (its analysis reads both channels)
		set: (pcm, rate, complete, right) => {
			player.set_song_pcm(pcm, rate, complete, right && player.audio_link_wanted() ? right : undefined);
			if (inMapView()) songSpectrum.song(pcm, rate);
		},
	};
	const loaded = () => !!(load && load.session);
	const playing = () => !!(load && load.started && song.playing && held === null);
	ui = new Ui(player, settings, {
		loaded,
		playing,
		finished: () => !!(load && load.finished),
		togglePlay,
		restart,
		seek,
		currentTime,
		duration,
		setSpeed: rate => song.setSpeed(rate),
		setVolume: v => song.setVolume(v),
		openFiles,
		copyUrl,
		openInApp,
		previous: () => playlist.previous(),
		next: () => playlist.next(),
	});
	bsr.ui = ui;
	cameras = new Cameras(player, settings, ui.notify);
	bsr.cameras = cameras;
	const pitch = () => song.setPitchCompensation(settings.get('pitchCompensation'), settings.num('pitchCompensationTreshold'));
	pitch();
	settings.onChange((s, key) => (key === null || /^pitchCompensation/.test(key)) && pitch());
	// the Environment setting moves the replay playing to the chosen pack
	settings.onChange((s, key) => {
		if ((key !== null && key !== 'environment') || !load || load.scene === undefined) return;
		const env = envOverride(settings) || packOf(scenes, load.scene);
		if (env === loadedEnv || (envLoading && envLoading.env === env)) return;
		load.env = env;
		loadEnvironment(env).catch(e => console.warn('environment', e));
	});
	gameView = new GameView(player, settings);
	bsr.gameView = gameView;
	colors = new Colors(player, settings, {gameView: gameSettings});
	bsr.colors = colors;
	switches = new ViewerSwitches(player, settings, cameras, {chromaMap: on => ui.setChromaMap(on), objects: () => updateHiddenPill(), mapScene});
	updateHiddenPill();
	bsr.switches = switches;
	if (loadedEnv) switches.environment(loadedEnv, mapScene());
	// a map's settings request (Heck's SettingsSetter) over the user's settings, never saved
	mapSettings = new MapSettings(player, settings, {gameView: gameSettings});
	bsr.mapSettings = mapSettings;
	// the music's own song time, without the scene's sound delay
	hitSounds = new HitSounds(player, settings, song.context, {time: () => song.currentTime(), speed: () => song.speed, playing, contextTimeAt: t => song.contextTimeAt(t), voice: () => song.source});
	bsr.hitSounds = hitSounds;
	customLevels = new CustomLevels(settings);
	bsr.customLevels = customLevels;
	// Cinema's environment override plays the replay in another scene's pack unless the viewer chose the pack
	cinema = new Cinema(player, settings, {
		stage: document.getElementById('stage'),
		canvas,
		hooks: {
			environment: scene => {
				if (!load || load.scene === undefined || envOverride(settings)) return false;
				load.cinemaScene = scene;
				const env = packOf(scenes, scene || load.scene);
				if (env !== loadedEnv && !(envLoading && envLoading.env === env)) {
					load.env = env;
					loadEnvironment(env).catch(e => console.warn('environment', e));
				}
				return true;
			},
			loadedScene: () => {
				const scene = load && (load.cinemaScene || load.scene);
				if (scene && packOf(scenes, scene) === (envLoading ? envLoading.env : loadedEnv)) return scene;
				return Object.keys(scenes || {}).find(k => scenes[k] === loadedEnv) || null;
			},
			cinemaMap: on => ui.setCinemaMap(on),
		},
	});
	playlist = new Playlist(settings, {
		openReplay,
		openPlaylist,
		source: () => currentSource,
		finished: () => !!(load && load.finished),
		notify: ui.notify,
		// not the replay playing: its load took the prefetch already
		prefetch: id => {
			if (currentSource && String(currentSource.scoreId) === String(id)) return;
			prefetchScore(id, {whole: params.get('whole') === '1' || !!settings.get('downloadFilesFirst'), song: held === null});
		},
	});
	bsr.playlist = playlist;
	huds = new Hud(player, settings);
	huds.restart = restart;
	bsr.hud = huds;
	info = new Info();
	// the score's contexts for the golf inversion
	hitScores = new HitScores(player, settings, {gameView: gameSettings, context: () => info.data && info.data.validContexts});
	bsr.hitScores = hitScores;
	hitScoresUi = new HitScoresUi(hitScores, settings, {gameView: gameSettings, notify: ui.notify});
	bsr.hitScoresUi = hitScoresUi;
	overlay = new Overlay(ui, {open: openFromHost, close: closeFromHost, source: () => currentSource, summary: () => info.summary(), barHeight: () => document.getElementById('controls').offsetHeight || 70});
	bsr.overlay = overlay;
	info.navigate = url => overlay.navigate(url);
	if (!appLinksOffered()) {
		document.getElementById('openInApp').style.display = 'none';
		document.getElementById('appRow').style.display = 'none';
	}
	// the replay player's BeatLeader profile (its saber colors, ReeSabers setup), null between replays
	info.onPlayer = p => (colors.replayPlayer(p), hitScoresUi.replayPlayer(p), reesabersUi.replayPlayer(p));
	introSkip = new IntroSkip(player, settings, {seek, currentTime, playing, duration}, ui.notify);
	pauser = new Pauser(settings, {
		playing,
		pause: () => song.pause(),
		seek,
		currentTime,
		duration,
		failTime: () => (load && load.replayInfo ? load.replayInfo.failTime : 0),
		finish: () => {
			load.finished = true;
			song.pause();
			playlist.startCountdown();
		},
	});
	// not after a map preview, a replay in the map view or a live load; in the overlay the host picks the replays
	random = new RandomReplay(settings, {openScore, loaded: () => loaded() && !load.preview && !load.mapView && !load.live, currentTime, duration, playlistActive: () => playlist.active || overlay.enabled});
	const mapsFolder = new MapsFolder(customLevels, document.getElementById('startLocal'), {open: local => openPreview({local}, {gesture: true})});
	startPage = new StartPage({
		openQuery: query => openQuery(query),
		openPreview: (source, options) => openPreview(source, {...options, gesture: true}),
		openFiles: files => openFiles(files),
		random: () => random.fetch(true),
		notify: ui.notify,
		mapsFolder,
	});
	bsr.startPage = startPage;
	bsr.mapsFolder = mapsFolder;
	document.getElementById('homeButton').addEventListener('click', goHome);
	// tests: a directory handle opened as a local map
	bsr.openLocal = (dir, watch = true) => openPreview({local: {dir, folder: dir.name, kind: 'test', watch}}, {gesture: true});
	document.getElementById('mapViewLocal').addEventListener('click', showLocalMaps);
	settings.onChange((s, key) => {
		if (key !== null && key !== 'mapHotReload') return;
		const l = load;
		if (l && l.session && l.previewSource && l.previewSource.local) startLocalWatch(l);
	});
	loadBg = new LoadingBackground(document.getElementById('stage'), document.getElementById('hudLayer'));
	// tests
	bsr.previewPassThrough = on => setPreviewPassThrough(on);
	bsr.previewNotes = choice => setPreviewNotes(choice);
	previewUi = new PreviewUi({difficulty: previewDifficulty, notes: setPreviewNotes, notesChoice: previewNotesChoice, mapViewTab: on => ui.setMapViewTab(on)}, {stream: view.stream});
	// Zen Mode's walls changed while a Zen preview plays with others: its session again (a staged one staged again)
	settings.onChange((s, key) => {
		const l = pending && pending.preview ? pending : load;
		if (key !== 'zenWalls' || !l || !l.preview || !previewZen) return;
		if (l === pending) return zenReload();
		const walls = player.preview_zen();
		if (walls !== undefined && walls !== zenWallsCode()) zenReload();
	});
	seekPrecision = new SeekPrecision(document.getElementById('barMid'), {step: mapViewStep});
	effectsToggle = new EffectsToggle(document.getElementById('effectsToggle'), settings, {
		openSettings: () => {
			ui.toggleSettings(true);
			ui.showTab('environment');
		},
	});
	mapLeaderboard = new MapLeaderboard(document.getElementById('infoChips'), {
		target: previewTarget,
		open: openFromLeaderboard,
		current: mapViewScore,
		preview: backToMapPreview,
		// a row under the pointer: the replay's frames to the song time ahead, nothing of the map (the switch keeps it)
		prefetch: id => {
			if (held !== null || mapViewScore() === String(id)) return;
			prefetchScore(id, {mirror: false, until: currentTime() + READY_AHEAD + 2});
		},
		href: id => {
			const mv = mapViewOf();
			return mv ? mapScoreUrl(mv, id) : `?scoreId=${encodeURIComponent(id)}`;
		},
	});
	backToPreview = document.createElement('button');
	backToPreview.type = 'button';
	backToPreview.id = 'backToPreview';
	backToPreview.className = 'chip backToPreview';
	backToPreview.hidden = true;
	backToPreview.title = 'Back to the map preview, at this time';
	backToPreview.innerHTML = `${icon('arrow-left')}<span class="chipText"><span class="chipTitle">Map preview</span><span class="chipSub">Back, at this time</span></span>`;
	backToPreview.addEventListener('click', backToMapPreview);
	document.getElementById('infoChips').prepend(backToPreview);
	bookmarkStrip = new BookmarkStrip(document.getElementById('timeline'), {seek: t => ui.seek(t), duration});
	ui.sceneWheel = mapViewWheel;
	ui.timeline.extraLabel = x => bookmarkStrip.near(x);
	document.addEventListener('keydown', mapViewKey);
	settings.onChange((s, key) => (key === null || key === 'mapBookmarks') && inMapView() && load.session && bookmarkStrip.set(bsr.bookmarks || [], settings.get('mapBookmarks')));
	// previous / next track: the playlist's, else back / forward in this page's replay history, else the start / a random
	// replay
	media = new MediaSession({
		togglePlay,
		seek,
		currentTime,
		duration,
		speed: () => song.speed,
		skipSeconds: () => settings.num('skipSeconds'),
		next: () => {
			if (playlist.active) playlist.next();
			else if (historyIndex < historyLength - 1) history.forward();
			else random.fetch(true);
		},
		previous: async () => {
			if (playlist.active) {
				if (await playlist.previous()) return;
			} else if (historyIndex > 0) {
				history.back();
				return;
			}
			if (load && load.session) seek(0);
		},
	});
	const speed = params.get('speed');
	if (speed && parseFloat(speed) >= 0 && parseFloat(speed) <= 200) {
		speedFromUrl = true;
		ui.speedHandler(parseFloat(speed) / 100);
	}
	// a click anywhere but the controls is the gesture
	document.addEventListener('click', e => {
		if (e.target.closest('#controls, #corner, #ctxMenu, #randomReplay, #playlistPanel, #playlistPicker, #settingsContainer, #miniChrome, #startPage, #previewPicker, a, button, input, select, label, .hotkey-help-overlay')) return;
		if (load || liveView) userGesture();
	});
	// a replay or map preview in the history loads in place, the empty URL shows the start page; anything else reloads
	window.addEventListener('popstate', e => {
		const p = new URLSearchParams(location.search);
		const scoreId = p.get('scoreId');
		const link = p.get('link');
		historyIndex = (e.state && e.state.replayIndex) || 0;
		const target = loadOf(p);
		// the song time carries over between states of the same map and difficulty
		const view = target && (target.kind === 'mapScore' || target.kind === 'preview') ? {source: target.source, hash: target.source.hash || null, difficulty: target.difficulty, mode: target.mode} : null;
		const carried = view && sameMapView(mapViewOf(), view) ? currentTime() : 0;
		if (target && target.kind === 'mapScore') {
			const l = openMapScore(target.scoreId, view, {updateUrl: false, startTime: carried});
			if (carried) l.gesture = true;
		} else if ((scoreId || link) && !p.get('map')) {
			const state = e.state || {};
			openReplay({scoreId, link, playlistId: p.get('playlist') || undefined, playlistItemId: state.playlistItemId, playlistEntry: state.playlistEntry}, {updateUrl: false});
		} else if (target && target.kind === 'preview') {
			openPreview(target.source, {difficulty: target.difficulty, mode: target.mode, updateUrl: false, startTime: carried, gesture: !!carried, swap: !!view && sameMapView(mapViewOf(), view)});
		} else if (!target && !p.get('env') && !overlay.enabled) {
			showStartPage();
		} else {
			location.reload();
		}
	});

	const drop = document.getElementById('drop');
	document.addEventListener('dragover', e => {
		e.preventDefault();
		drop.style.display = 'flex';
	});
	document.addEventListener('dragleave', e => {
		if (!e.relatedTarget) drop.style.display = 'none';
	});
	document.addEventListener('drop', e => {
		e.preventDefault();
		drop.style.display = 'none';
		const files = [...e.dataTransfer.files];
		if (files.length) openFiles(files);
	});

	scenes = await sceneIndex;

	showcase = new Showcase({
		open: async (map, lightshow) => {
			embeddedSource = {kind: 'preview', source: map.source, mode: map.mode, difficulty: map.difficulty};
			previewZen = lightshow;
			if (lightshow && !('zenWalls' in settings.page)) settings.setPage({zenWalls: 'nonInteractable'});
			const l = await openPreviewSource({...embeddedSource, replay: lightshow ? undefined : map.replay}, map.start || 0);
			if (!l) return null;
			l.gesture = embeddedTransport.playing !== false;
			embedCamera();
			return {load: l, replayAvailable: map.replay ? embeddedPreview.replayAvailable : undefined};
		},
		pause: () => song.pause(), time: currentTime, duration,
		changed: current => embedControl && embedControl.emit({type: 'replayx:showcase-map', ...current}),
	});
	embedControl = new EmbedControl({
		configure: embedConfigure, transport: embedTransport, state: embedState, initialConfig,
		settings: () => ({...settings.settings}),
		goLive: () => { embedTransport({playing: true}); if (liveView) liveView.goLive(); },
		stop: () => { showcase.stop(); embedLoad(null); },
	});
	bsr.embed = embedControl;
	setInterval(() => {
		showcase.tick();
		embedControl.emit({type: 'replayx:state', ...embedState()});
	}, 250);
	await embedControl.queue;
	if (configError) {
		fail(configError);
		embedControl.emit({type: 'replayx:error', error: configError});
	}
	const startTime = timeParam || 0;
	const playlistId = parsePlaylistId(params.get('playlist') || '');
	const state = history.state || {};
	if (!configPath && (params.get('scoreId') || params.get('link'))) {
		currentSource = {scoreId: params.get('scoreId') || undefined, link: params.get('link') || undefined, playlistId: playlistId || undefined, playlistItemId: state.playlistItemId, playlistEntry: state.playlistEntry};
	}
	// with a playlist only, the playlist opens its first replay
	if (playlistId && !configPath) playlist.open(playlistId);
	const target = loadOf(params);
	if (!configPath) embeddedSource = target;
	if (configPath) {
		if (!load && !liveView && !configError) startPage.show();
	} else if (target && target.kind === 'taLive') {
		startLive(target.playerId, {socket: target.socket || undefined});
	} else if (target && target.kind === 'tarf') {
		newLoad(loader => loader.loadTarfUrl(target.path, target.map), {startTime});
	} else if (target && target.kind === 'live') {
		startLive(target.playerId);
	} else if (target && target.kind === 'mapScore') {
		openMapScore(target.scoreId, {source: target.source, hash: target.source.hash || null, difficulty: target.difficulty, mode: target.mode}, {updateUrl: false, startTime});
	} else if (target && target.kind === 'score') {
		newLoad(loader => loader.loadScore(target.scoreId, {countWatch: !gameSettings}), {startTime});
	} else if (target && target.kind === 'link') {
		newLoad(loader => loader.loadLink(target.link), {startTime});
	} else if (params.get('map') && params.get('bsor')) {
		newLoad(loader => loader.loadUrls(params.get('map'), params.get('bsor')), {startTime});
	} else if (target && target.kind === 'playerScore') {
		newLoad(loader => loader.loadPlayerScore(target, {countWatch: !gameSettings}), {startTime});
	} else if (target && target.kind === 'preview') {
		openPreview(target.source, {difficulty: target.difficulty, mode: target.mode, updateUrl: false});
		if (startTime > 0) load.startTime = startTime;
	} else {
		const env = params.get('env');
		if (env) loadEnvironment(env).then(() => mark('envLoaded'), e => fail(String(e)));
		// the empty page: the start page (not in the overlay, nor under a playlist opening its first replay)
		else if (!playlistId && !overlay.enabled) startPage.show();
	}

	// a hidden tab runs no animation frames: a timer checks a load waiting to start and a staged switch
	setInterval(() => {
		if (!document.hidden) return;
		if (pending) tryCommit();
		if (load && !load.ready) load.maybeStart();
	}, 100);

	if (diag) {
		// main-thread heartbeat gaps over 50 ms (a blocked or starved main thread)
		let beat = performance.now();
		setInterval(() => {
			const n = performance.now();
			if (n - beat > 50 && bsr.events.length < 50) bsr.events.push({at: Math.round(beat - timeBase), main: Math.round(n - beat)});
			beat = n;
		}, 10);
	}

	const t0 = performance.now();
	let last = t0;
	let count = 0;
	// animation frames in the last second
	const frameTimes = [];
	let fpsText = {fps: 0, replayFps: 0, at: 0};
	let songLength = 0;
	let mediaAt = 0;
	let benchFrame = 0;
	let nextDraw = 0;
	let drawInterval = 0;
	if (benchFps !== null) bsr.bench = [];
	const loop = now => {
		if (playerDead()) return;
		const cap = settings.num('fpsLimit');
		const interval = cap > 0 && benchFps === null ? 1000 / Math.min(240, cap) : 0;
		if (interval !== drawInterval) { nextDraw = now; drawInterval = interval; }
		if (interval && now < nextDraw - 0.5) { requestAnimationFrame(loop); return; }
		nextDraw = interval ? nextDraw + Math.max(1, Math.floor((now - nextDraw) / interval) + 1) * interval : now;
		// nothing drawn while the overlay's host closed it or the start page covers the stage
		if (overlay.mode === 'closed' || (!load && startPage.visible)) {
			last = now;
			requestAnimationFrame(loop);
			return;
		}
		const loopStart = performance.now();
		const [w, h] = fitCanvas(now);
		player.resize(w, h);
		gpuStatus();
		// a staged switch ready at the song's time is made before this frame draws
		if (pending) tryCommit();
		const l = load;
		const started = l && l.started;
		let t = l ? currentTime() : (now - t0) / 1000;
		const benching = benchFps !== null && started && !bsr.benchDone;
		if (benching) {
			const end = parseFloat(params.get('benchEnd')) || (l.session && l.session.replayEnd) || duration();
			t = held + benchFrame / benchFps;
			if (t > end) {
				bsr.benchDone = true;
				t = end;
			}
			benchFrame++;
			player.set_profile(true);
		}
		// the live clock and the live events into the session before this frame draws them
		if (liveView && l && l.live) {
			liveView.frame(t, now);
			t = currentTime();
		}
		const isPlaying = playing();
		cameras.update(Math.min(1, (now - last) / 1000));
		// a Cinema video the engine draws itself: its current frame for this render
		try {
			cinema.beforeFrame();
		} catch (e) {
			console.warn('Cinema', e);
		}
		const a = performance.now();
		try {
			// "Interpolate replay frames" off: the recorded frame at or before t, held until the next one
			const scene = l && l.session && !l.preview && !settings.get('interpolateFrames') ? player.frame_time(t) : t;
			// a switch until its session is set up: the canvas keeps the last frame (the player has no session to draw)
			if (!(l && (l.swap || l.keepCanvas) && !l.session)) {
				hitScores.frame(scene, !!(l && l.session) && !l.preview && settings.get('lightshowMode') !== 'full-lightshow');
				player.frame(scene);
			}
		} catch (e) {
			fail(String(e));
			return;
		}
		const b = performance.now();
		// the Cinema video layer from this frame's camera
		try {
			cinema.frame(t, isPlaying, song.speed);
		} catch (e) {
			console.warn('Cinema', e);
		}
		if (benching && !bsr.benchDone) {
			const s = JSON.parse(player.frame_profile());
			bsr.bench.push({t, cpu: b - a, split: [s.game, s.lights, s.tracks, s.applyLights, s.objects, s.render]});
		}
		// the rAF after the first session frame with its environment: that frame has been presented
		if (l && l.drawn && !l.shown) {
			l.shown = true;
			loadBg.show(false);
			mark('firstFrame');
			l.maybeStart();
		}
		if (l && l.session && l.envDone && objectsLoaded && !l.drawn) l.drawn = true;
		if (l && l.shown && !l.ready) l.maybeStart();
		// load diagnostics: a session's first frames, long frames
		if (l && l.session && (l.firstFrames || (l.firstFrames = [])).length < 30) l.firstFrames.push({at: Math.round(a - timeBase), cpu: +(b - a).toFixed(2), dt: +(now - last).toFixed(1), t: +t.toFixed(3)});
		const f = bsr.frames;
		const entry = {dt: now - last, cpu: b - a, t, ui: 0};
		f.push(entry);
		if (now - last > 50 && bsr.events.length < 50) bsr.events.push({at: Math.round(a - timeBase), dt: Math.round(now - last), cpu: +(b - a).toFixed(1)});
		if (f.length > 600) f.shift();
		if (l && l.session && benchFps === null) gpuBoundCheck(now, f);
		last = now;
		count++;
		frameTimes.push(now);
		while (frameTimes.length && frameTimes[0] <= now - 1000) frameTimes.shift();
		const d = duration();
		if (l && l.session) {
			// no intro skip while live: nothing past the newest frame is recorded
			if (!l.live) introSkip.tick(t, song.duration);
			// a map reloaded in place keeps its song: its new session takes the length once too
			if (song.duration > 0 && (song.duration !== songLength || (l.keepSong && !l.songLengthSent))) {
				songLength = song.duration;
				l.songLengthSent = true;
				player.set_song_length(songLength);
			}
		}
		if (now - fpsText.at >= 100) fpsText = {fps: frameTimes.length, replayFps: l && l.session ? player.replay_fps(t) : 0, at: now};
		const session = !!(l && l.session);
		let loadingText = '';
		// none for a switch: the scene keeps its last frame
		if (l && !session && !bsr.error && !l.swap) loadingText = l.preview ? (l.loader.mapReady ? 'Downloading song...' : 'Downloading map...') : !l.loader.replayReady ? 'Downloading replay...' : 'Downloading song...';
		// a live load's own lines; the live clock holding the song is not PAUSED
		const liveHold = liveView && l && l.live ? liveView.holdText() : null;
		if (liveView && l && l.live && !session && !bsr.error && !l.swap) loadingText = l.keepCanvas ? '' : liveView.loadingText(l);
		if (liveHold && session) loadingText = liveHold;
		huds.update({
			session,
			// no score HUD or replay FPS
			preview: !!(l && (l.preview || (l.live && l.live.kind === 'menu'))),
			paused: session && held === null && !isPlaying && !(l && l.finished) && !(l && l.waitingGesture) && !liveHold,
			// a live map's end: no restart panel
			finished: !!(l && l.finished && !l.live),
			gesture: !!(l && l.ready && !l.started && l.waitingGesture),
			loadingText,
			fps: fpsText.fps,
			replayFps: fpsText.replayFps,
		});
		ui.update(t, {duration: d, playing: isPlaying, buffered: session ? buffered(l, d) : null});
		// the bookmarks are placed along the song's length
		if (bookmarkStrip.on && d !== bookmarkStrip.laidOutFor) bookmarkStrip.layout();
		if (l && l.session) gameView.update(t, now);
		if (now - mediaAt >= 100) {
			mediaAt = now;
			media.update(t, d, isPlaying);
		}
		if (count % 15 === 0) {
			status();
			overlay.reportScore();
			// the hit sounds read the replay's deliveries, which grow with a streamed replay's frames
			if (l && l.session && !l.framesDoneForHits && now - (l.hitsAt || 0) > 2000) {
				l.hitsAt = now;
				const s = JSON.parse(player.replay_status());
				hitSounds.refreshTimes(false, String(s.framesReceived));
				if (s.framesComplete) l.framesDoneForHits = true;
			}
		}
		// the page's own per-frame work: the rAF callback minus Player.frame
		entry.ui = performance.now() - loopStart - (b - a);
		if (diag && count % 30 === 0) {
			const n = Math.min(120, f.length);
			const cpu = f.slice(-n).reduce((s, x) => s + x.cpu, 0) / n;
			const li = l && l.info;
			const title = li ? `${li.song || ''}${li.player ? ' · ' + li.player : ''}` : '';
			hud.textContent = `${bsr.env || ''}${title ? ' · ' + title : ''} · frame cpu ${cpu.toFixed(3)} ms`;
		}
		requestAnimationFrame(loop);
	};
	requestAnimationFrame(loop);
}

main();
