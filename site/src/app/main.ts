// The page's startup (./boot.ts imports it): the player, the song, the chrome and the page's modules, then the load the
// URL names. The page's concerns are in ./page/: state.ts (the URL's switches, the settings, the services, the load),
// loads.ts (a load and its playback), navigation.ts (what opens, the URL and history), map-view.ts, preview.ts,
// live-view.ts, embed.ts (the embedder's API), errors.ts, canvas.ts, environment.ts, input.ts and loop.ts.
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
//   ?overlay=1[&overlayMode=collapsed]  the BeatLeader website's overlay player (../islands/chrome/overlay.svelte.ts)
//   ?zen=1 ?zenWalls= ?hide= ?hud= ?stream=1   the view (query.ts viewOf)
// Playback starts on a click / space unless "Autoplay on load" is on or ?time= is given.
import ICON_PATHS from '../../../shared/icons.json' with {type: 'json'};
import {Bookmarks, EffectsToggle, MapTools, SeekSteps} from '../islands/chrome/map-tools.svelte.ts';
import {MapLeaderboard} from '../islands/chrome/leaderboard.svelte.ts';
import {Overlay} from '../islands/chrome/overlay.svelte.ts';
import {PreviewUi} from '../islands/chrome/preview.svelte.ts';
import {Ui} from '../islands/chrome/ui.svelte.ts';
import {mountHitScores} from '../islands/hitscores/mount.ts';
import {LoadingBackground} from '../islands/page/loading-background.svelte.ts';
import {mountPageTexts, PageView} from '../islands/page/page-view.svelte.ts';
import {LazyPlaylist} from '../islands/playlist/lazy.ts';
import {mountReeSabers} from '../islands/reesabers/mount.ts';
import {LazyStartPage} from '../islands/start/lazy.ts';
import {Cinema} from './cinema.ts';
import {CustomModel, customModels} from './custom-models.svelte.ts';
import {CustomLevels, type DirEntry} from './customlevels.ts';
import {audioContext, earlyPack, envOverride, objects as objectsFile, packOf, sceneOfPack, wasm} from './early.ts';
import {startupConfig, type Config} from './embed.ts';
import {randomShot, showShot} from './env-shots.ts';
import {MediaSession, Pauser} from './extras.ts';
import {HitScoreConfigs} from './hit-score-configs.svelte.ts';
import {HitScores} from './hit-scores.ts';
import {HitSounds} from './hitsounds.ts';
import {Hud} from './hud.ts';
import {prefetchScore, READY_AHEAD} from './loader.ts';
import {MapSettings} from './map-settings.ts';
import {MapsFolder} from './maps-folder.svelte.ts';
import {fetchWithLogin, getApiUrl, net} from './net.ts';
import {Player} from './pkg/bsr_web.js';
import {difficultyName} from './preview.ts';
import {trendingRules} from './start-lists.ts';
import {loadOf, parseMapQuery, parsePlaylistId, parseReplayQuery} from './query.ts';
import {ReeSabers} from './reesabers.svelte.ts';
import {Song} from './song.ts';
import {SongSpectrum} from './spectrum.ts';
import {ViewerSettings} from './viewer.ts';
import {mountCinemaLayer, mountMapSettingsBanner, mountSideViews, reactive} from './views.svelte.ts';
import {canvas, firefoxFastCanvas, fitCanvas, webKit} from './page/canvas.ts';
import {startEmbed} from './page/embed.ts';
import {loadEnvironment, mapScene} from './page/environment.ts';
import {deviceLostNow, fail, guardPlayer, hideStartGuard} from './page/errors.ts';
import {listenToInput} from './page/input.ts';
import {startLive} from './page/live-view.ts';
import {newLoad, restart, seek, togglePlay} from './page/loads.ts';
import {startLoop} from './page/loop.ts';
import {backToMapPreview, inMapView, mapViewOf, mapViewScore, mapViewStep, mapViewWheel, mapScoreUrl, openFromLeaderboard, openMapScore, previewTarget, showLocalMaps, startLocalWatch} from './page/map-view.ts';
import {appLinksOffered, copyUrl, goHome, openFiles, openFromHost, closeFromHost, openInApp, openPlaylist, openPreview, openQuery, openReplay, openScore, previewDifficulty} from './page/navigation.ts';
import {previewNotesChoice, setPreviewNotes, setPreviewPassThrough, updateHiddenPill, zenReload, zenWallsCode} from './page/preview.ts';
import {bsr, CAPTURE_FROZEN_FRAMES, benchFps, currentTime, diag, duration, gameSettings, held, mark, page, params, settings, timeParam, view} from './page/state.ts';

if (view.stream) document.documentElement.classList.add('stream');
if (['1', 'true'].includes(params.get('hideUI')!)) document.documentElement.classList.add('embed-hide-ui');
page.view = new PageView();

// The chrome, the panels and the page's modules over the player; the scene's song and its spectrogram.
function setUp(player: Player) {
	// ReeSabers presets: ?reesaber= / ?reesetup=, the replay player's setup or the viewer's own. Uploaded sabers or notes
	// draw instead of their presets; a note model with its own bomb, instead of the bombs' too.
	const uploads = () => {
		const m = bsr.customModels as ReturnType<typeof customModels> | undefined;
		return m ? CustomModel.uploads(m.saber, m.note) : [];
	};
	const reesabersUi = new ReeSabers(player, settings, {gameView: gameSettings, params, onApplied: r => (bsr.reesabers = r), uploads, autoSubTab: (tab, sub) => page.ui.settingsPanel.autoSubTab(tab, sub)});
	mountReeSabers(reesabersUi, ICON_PATHS);
	bsr.reesabersUi = reesabersUi;
	bsr.customModels = customModels(player, settings, {onActiveChange: kind => kind !== 'wall' && reesabersUi.changed()});
	// the map's environment pack goes into the player while the page sets its UI up
	earlyPack.then(env => {
		if (!page.loadedEnv && !page.envLoading) loadEnvironment(env).catch(e => console.warn('environment', e));
	});
	objectsFile.then(bytes => {
		if (bytes) {
			try {
				bsr.objectStats = player.load_objects(bytes);
			} catch (e) {
				console.warn('objects', e);
			}
		}
		page.objectsLoaded = true;
		mark('objects');
		if (page.load) page.load.maybeStart();
	});
	const song = new Song(audioContext);
	page.song = song;
	bsr.song = song;
	// the song's channel 0 for the game's spectrogram bands, and the map view's timeline spectrogram
	const songSpectrum = new SongSpectrum(
		(spectrum: HTMLCanvasElement) => inMapView() && page.ui.timeline.setSpectrum(spectrum),
		(s: unknown) => (bsr.spectrumStats = s),
	);
	page.songSpectrum = songSpectrum;
	song.onSpectrum = {
		append: (pcm: Float32Array, rate: number, from: number, complete: boolean) => {
			if (pcm.length) player.append_song_pcm(pcm, rate, from);
			if (inMapView()) songSpectrum.append(pcm, rate, from, complete);
		},
		// channel 1 only when the difficulty requires AudioLink (its analysis reads both channels)
		set: (pcm: Float32Array, rate: number, complete: boolean, right: Float32Array | undefined) => {
			player.set_song_pcm(pcm, rate, complete, right && player.audio_link_wanted() ? right : undefined);
			if (inMapView()) songSpectrum.song(pcm, rate);
		},
	};
	const loaded = () => !!(page.load && page.load.session);
	const playing = () => !!(page.load && page.load.started && song.playing && held === null);
	const ui = new Ui(
		player,
		settings,
		{
			loaded,
			playing,
			finished: () => !!(page.load && page.load.finished),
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
			previous: () => page.playlist.previous(),
			next: () => page.playlist.next(),
			// not after a map preview, a replay in the map view or a live load; in the overlay the host picks the replays
			openScore,
			randomLoaded: () => loaded() && !page.load!.preview && !page.load!.mapView && !page.load!.live,
			playlistActive: () => page.playlist.active || page.overlay.enabled,
			backToPreview: backToMapPreview,
			home: goHome,
		},
		ICON_PATHS,
	);
	page.ui = ui;
	bsr.ui = ui;
	// the settings as the player's calls: the camera, the note jump, the colors, the switches
	const switches = new ViewerSettings(player, settings, {gameView: gameSettings, notify: ui.notify, hooks: {chromaMap: on => ui.setChromaMap(on), objects: () => updateHiddenPill(), mapScene}, panel: ui.settingsPanel, reactive});
	page.switches = switches;
	mountSideViews(document.getElementById('stage')!, switches);
	page.cameras = switches.camera!;
	ui.camera = switches.camera;
	bsr.cameras = switches.camera;
	const pitch = () => song.setPitchCompensation(settings.get('pitchCompensation'), settings.num('pitchCompensationTreshold'));
	pitch();
	settings.onChange((s, key) => (key === null || /^pitchCompensation/.test(key)) && pitch());
	// the Environment setting moves the replay playing to the chosen pack
	settings.onChange((s, key) => {
		const l = page.load;
		if ((key !== null && key !== 'environment') || !l || l.scene === undefined) return;
		const env = envOverride(settings) || packOf(l.scene);
		if (env === page.loadedEnv || (page.envLoading && page.envLoading.env === env)) return;
		l.env = env;
		loadEnvironment(env).catch(e => console.warn('environment', e));
	});
	page.gameView = switches.jump!;
	bsr.gameView = switches.jump;
	page.colors = switches.colors;
	bsr.colors = switches.colors;
	updateHiddenPill();
	bsr.switches = switches;
	if (page.loadedEnv) switches.environment(page.loadedEnv, mapScene());
	// a map's settings request (Heck's SettingsSetter) over the user's settings, never saved
	const mapSettings = new MapSettings(player, settings, {gameView: gameSettings, panel: ui.settingsPanel, markVolume: marks => (ui.volume.marks = marks), reactive});
	page.mapSettings = mapSettings;
	mountMapSettingsBanner(mapSettings);
	bsr.mapSettings = mapSettings;
	// the music's own song time, without the scene's sound delay
	const hitSounds = new HitSounds(player, settings, song.context, {time: () => song.currentTime(), speed: () => song.speed, playing, contextTimeAt: (t: number) => song.contextTimeAt(t), voice: () => song.source});
	page.hitSounds = hitSounds;
	bsr.hitSounds = hitSounds;
	const customLevels = new CustomLevels(settings, {reactive});
	page.customLevels = customLevels;
	ui.settingsPanel.views.customLevels = customLevels;
	bsr.customLevels = customLevels;
	// Cinema's environment override plays the replay in another scene's pack unless the viewer chose the pack
	const cinema = new Cinema(player, settings, {
		reactive,
		hooks: {
			environment: scene => {
				const l = page.load;
				if (!l || l.scene === undefined || envOverride(settings)) return false;
				l.cinemaScene = scene;
				const env = packOf(scene || l.scene);
				if (env !== page.loadedEnv && !(page.envLoading && page.envLoading.env === env)) {
					l.env = env;
					loadEnvironment(env).catch(e => console.warn('environment', e));
				}
				return true;
			},
			loadedScene: () => {
				const l = page.load;
				const scene = l && (l.cinemaScene || l.scene);
				if (scene && packOf(scene) === (page.envLoading ? page.envLoading.env : page.loadedEnv)) return scene;
				return page.loadedEnv ? sceneOfPack(page.loadedEnv) : null;
			},
			cinemaMap: on => ui.setCinemaMap(on),
			status: text => ui.settingsPanel.setHint('cinemaStatus', {text}),
		},
	});
	page.cinema = cinema;
	ui.settingsPanel.views.cinema = cinema;
	mountCinemaLayer(document.getElementById('stage')!, cinema);
	const playlist = new LazyPlaylist(
		settings,
		{
			openReplay,
			openPlaylist,
			source: () => page.currentSource,
			finished: () => !!(page.load && page.load.finished),
			notify: ui.notify,
			// not the replay playing: its load took the prefetch already
			prefetch: id => {
				const source = page.currentSource;
				if (source && String(source.scoreId) === String(id)) return;
				prefetchScore(id, {whole: params.get('whole') === '1' || !!settings.get('downloadFilesFirst'), song: held === null});
			},
		},
		{icons: ICON_PATHS, fetchWithLogin, apiUrl: getApiUrl},
		{panel: document.getElementById('playlistPanel')!, picker: document.getElementById('playlistPicker')!, bar: {previous: document.getElementById('barPrevious') as HTMLButtonElement, next: document.getElementById('barNext') as HTMLButtonElement}},
	);
	page.playlist = playlist;
	bsr.playlist = playlist;
	ui.playlistMenu = {available: () => playlist.canAddReplay(), open: () => playlist.openPicker()};
	ui.settingsPanel.views.playlists = {
		open: text => {
			const id = parsePlaylistId(text);
			if (!id) return 'Not a playlist id or link.';
			openPlaylist(id);
			return null;
		},
		openFile: file => playlist.openFile(file),
	};
	const huds = new Hud(player, settings);
	huds.restart = restart;
	page.huds = huds;
	bsr.hud = huds;
	const info = ui.info;
	page.info = info;
	// the score's contexts for the golf inversion
	const hitScores = new HitScores(player, settings, {gameView: gameSettings, context: () => info.data && info.data.validContexts});
	page.hitScores = hitScores;
	bsr.hitScores = hitScores;
	const hitScoresUi = new HitScoreConfigs(hitScores, settings, {gameView: gameSettings});
	page.hitScoresUi = hitScoresUi;
	mountHitScores(hitScoresUi, ICON_PATHS);
	bsr.hitScoresUi = hitScoresUi;
	const overlay = new Overlay(ui, {open: openFromHost, close: closeFromHost, source: () => page.currentSource, summary: () => info.summary(), barHeight: () => ui.els.controls.offsetHeight || 70});
	page.overlay = overlay;
	bsr.overlay = overlay;
	info.navigate = url => overlay.navigate(url);
	if (!appLinksOffered()) {
		ui.setAppLinks(false);
		ui.settingsPanel.setShown('appRow', false);
	}
	// the replay player's BeatLeader profile (its saber colors, ReeSabers setup), null between replays
	info.onPlayer = p => (page.colors.replayPlayer(p), hitScoresUi.replayPlayer(p), reesabersUi.replayPlayer(p));
	page.introSkip = ui.introSkip;
	page.pauser = new Pauser(settings, {
		playing,
		pause: () => song.pause(),
		seek,
		currentTime,
		duration,
		failTime: () => (page.load && page.load.replayInfo ? page.load.replayInfo.failTime || 0 : 0),
		finish: () => {
			page.load!.finished = true;
			song.pause();
			playlist.startCountdown();
		},
	});
	page.random = ui.random;
	const mapsFolder = new MapsFolder(customLevels, local => openPreview({local}, {gesture: true}));
	const startPage = new LazyStartPage(
		document.getElementById('startPage')!,
		{
			openQuery: query => openQuery(query),
			openPreview: (source, options) => openPreview(source, {...options, gesture: true}),
			openFiles: files => openFiles(files),
			random: () => page.random.fetch(true),
			mapsFolder,
		},
		{icons: ICON_PATHS, parseReplayQuery, parseMapQuery, apiUrl: getApiUrl, net, difficultyName, trending: trendingRules, randomShot, showShot},
	);
	page.startPage = startPage;
	bsr.startPage = startPage;
	bsr.mapsFolder = mapsFolder;
	// tests: a directory handle opened as a local map
	bsr.openLocal = (dir: DirEntry, watch = true) => openPreview({local: {dir, folder: dir.name, kind: 'test', watch}}, {gesture: true});
	ui.settingsPanel.views.openLocalMaps = showLocalMaps;
	settings.onChange((s, key) => {
		if (key !== null && key !== 'mapHotReload') return;
		const l = page.load;
		if (l && l.session && l.previewSource && l.previewSource.local) startLocalWatch(l);
	});
	page.loadBg = new LoadingBackground(document.getElementById('stage')!, document.getElementById('hudLayer'));
	// tests
	bsr.previewPassThrough = (on: boolean) => setPreviewPassThrough(on);
	bsr.previewNotes = (choice: string) => setPreviewNotes(choice);
	page.previewUi = new PreviewUi(ui, {difficulty: previewDifficulty, notes: setPreviewNotes, notesChoice: previewNotesChoice}, {stream: view.stream});
	// Zen Mode's walls changed while a Zen preview plays with others: its session again (a staged one staged again)
	settings.onChange((s, key) => {
		const l = page.pending && page.pending.preview ? page.pending : page.load;
		if (key !== 'zenWalls' || !l || !l.preview || !page.previewZen) return;
		if (l === page.pending) return zenReload();
		const walls = player.preview_zen();
		if (walls !== undefined && walls !== zenWallsCode()) zenReload();
	});
	const mapTools = new MapTools(new SeekSteps(mapViewStep), new Bookmarks(() => ui.timeline.element, {seek: t => ui.seek(t), duration}), new EffectsToggle(settings, () => ui.openSettings('environment')));
	page.mapTools = mapTools;
	ui.mapTools = mapTools;
	page.mapLeaderboard = new MapLeaderboard(ui, {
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
	ui.sceneWheel = mapViewWheel;
	ui.timeline.extraLabel = x => mapTools.bookmarks.near(x);
	settings.onChange((s, key) => (key === null || key === 'mapBookmarks') && inMapView() && page.load!.session && mapTools.bookmarks.set((bsr.bookmarks as never[]) || [], !!settings.get('mapBookmarks')));
	// previous / next track: the playlist's, else back / forward in this page's replay history, else the start / a random
	// replay
	page.media = new MediaSession({
		togglePlay,
		seek,
		currentTime,
		duration,
		speed: () => song.speed,
		skipSeconds: () => settings.num('skipSeconds'),
		next: () => {
			if (playlist.active) playlist.next();
			else if (page.historyIndex < page.historyLength - 1) history.forward();
			else page.random.fetch(true);
		},
		previous: async () => {
			if (playlist.active) {
				if (await playlist.previous()) return;
			} else if (page.historyIndex > 0) {
				history.back();
				return;
			}
			if (page.load && page.load.session) seek(0);
		},
	});
	const speed = params.get('speed');
	if (speed && parseFloat(speed) >= 0 && parseFloat(speed) <= 200) {
		page.speedFromUrl = true;
		ui.speedHandler(parseFloat(speed) / 100);
	}
	listenToInput();
}

// The load the URL names (an embedder's ?config= names its own).
function openFirst(configPath: string | null, configError: string | null) {
	const startTime = timeParam || 0;
	const playlistId = parsePlaylistId(params.get('playlist') || '');
	const state = history.state || {};
	if (!configPath && (params.get('scoreId') || params.get('link'))) {
		page.currentSource = {scoreId: params.get('scoreId') || undefined, link: params.get('link') || undefined, playlistId: playlistId || undefined, playlistItemId: state.playlistItemId, playlistEntry: state.playlistEntry};
	}
	// with a playlist only, the playlist opens its first replay
	if (playlistId && !configPath) page.playlist.open(playlistId);
	const target = loadOf(params);
	if (!configPath) page.embeddedSource = target as typeof page.embeddedSource;
	if (configPath) {
		if (!page.load && !page.liveView && !configError) page.startPage.show();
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
		newLoad(loader => loader.loadUrls(params.get('map')!, params.get('bsor')!), {startTime});
	} else if (target && target.kind === 'playerScore') {
		newLoad(loader => loader.loadPlayerScore(target, {countWatch: !gameSettings}), {startTime});
	} else if (target && target.kind === 'preview') {
		openPreview(target.source, {difficulty: target.difficulty, mode: target.mode, updateUrl: false});
		if (startTime > 0) page.load!.startTime = startTime;
	} else {
		const env = params.get('env');
		if (env) loadEnvironment(env).then(() => mark('envLoaded'), e => fail(String(e)));
		// the empty page: the start page (not in the overlay, nor under a playlist opening its first replay)
		else if (!playlistId && !page.overlay.enabled) page.startPage.show();
	}
}

async function main() {
	const configPath = params.get('config');
	let initialConfig: Config | null = null;
	let configError: string | null = null;
	if (configPath) {
		try {
			initialConfig = await startupConfig(configPath, location.href);
			if (initialConfig.settings) settings.setPage(initialConfig.settings);
		} catch (e) {
			configError = `configuration: ${(e as Error).message || e}`;
		}
	}
	if (!navigator.gpu) {
		fail('This player needs WebGPU, which this browser does not provide.');
		return;
	}
	const hud = document.getElementById('hud')!;
	mountPageTexts(page.view, document.getElementById('loading')!, hud);
	if (diag) hud.style.display = 'block';
	const exports = await wasm;
	mark('wasm');
	bsr.wasmMemoryMB = () => Math.round(exports.memory.buffer.byteLength / 1048576);
	fitCanvas();
	let player: Player;
	try {
		// ?gpuLimits=default: the device at WebGPU's default limits (a test switch). The canvas format is chosen at creation:
		// a firefoxCanvas change applies on reload.
		const created = await Player.create(canvas, params.get('gpuLimits') === 'default', firefoxFastCanvas());
		// the device's loss as soon as it happens, not at the next frame's gpu_status
		const device = created.gpu_device();
		if (device && device.lost) device.lost.then((info: GPUDeviceLostInfo) => deviceLostNow(String((info && info.reason) || 'unknown') + (info && info.message ? ': ' + info.message : '')));
		player = guardPlayer(created);
		page.player = player;
		// index.html's start guard: its box, if a slow start showed it, goes
		(window as unknown as {__bsrReady: boolean}).__bsrReady = true;
		hideStartGuard();
	} catch (e) {
		fail(String(e));
		return;
	}
	bsr.player = player;
	try {
		bsr.limits = JSON.parse(player.device_limits());
	} catch {}
	// WebKit loses its GPU process on render bundles carrying the scene's draws: it encodes them every frame. ?bundles=0|1
	// overrides.
	const drawBundles = params.has('bundles') ? params.get('bundles') !== '0' : !webKit();
	bsr.drawBundles = drawBundles;
	player.set_draw_bundles(drawBundles);
	// the game's view: the game's per-run and per-frame randoms fixed, so one URL draws the same held frame on every load
	if (gameSettings) player.set_comparison(true);
	// ?t= (not ?bench): the held frame is a game capture's freeze, its frozen frames before the shot
	if (held !== null && benchFps === null) player.set_capture_freeze(CAPTURE_FROZEN_FRAMES);
	bsr.adapter = player.adapter_info();
	setUp(player);
	// what setUp's callbacks on settled promises (the early pack, the objects) start comes before the embed's start
	await Promise.resolve();

	const control = startEmbed(initialConfig);
	await control.queue;
	if (configError) {
		fail(configError);
		control.emit({type: 'replayx:error', error: configError});
	}
	openFirst(configPath, configError);
	startLoop();
}

main();
