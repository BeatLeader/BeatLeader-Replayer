// A load from its request to its playback: the loader's hooks, the song, the environment, the staged switches (a swap in
// the map view, a live stream's next phase) and the playback controls.
import {envOverride, packOf} from '../early.ts';
import {Loader, type LoaderHooks} from '../loader.ts';
import {net} from '../net.ts';
import {previewQuery, sameMapView} from '../query.ts';
import {commitWait, stagedPlayer} from '../stage.ts';
import type {ScoreData} from '../../islands/chrome/info.svelte.ts';
import {timeline_buffered} from '../pkg/bsr_web.js';
import {canvas} from './canvas.ts';
import {embedCamera} from './embed.ts';
import {crashed, fail, failPreview, hideError, playerDead} from './errors.ts';
import {loadEnvironment, videoCover} from './environment.ts';
import {mapViewLoad, mapViewSession, startLocalWatch, stopLocalWatch} from './map-view.ts';
import {showStartPage} from './navigation.ts';
import {updateHiddenPill, zenWallsCode} from './preview.ts';
import {leaveLive} from './live-view.ts';
import {bsr, currentTime, duration, gameSettings, held, mark, page, params, settings, timeParam, vivifyOff, type Load, type LoadInfo, type MapView, type Session} from './state.ts';

// The loader's status lines over the scene.
export function status() {
	const l = page.load;
	if (!l) return;
	const lines: string[] = [];
	const t = bsr.timing;
	if (l.message) lines.push(l.message);
	if (l.session) {
		const s = JSON.parse(page.player.replay_status());
		// a live recording's frames never complete while it plays
		if (!s.framesComplete && !l.live) lines.push(`frames ${s.framesReceived}${s.frameCount ? ' / ' + s.frameCount : ''}`);
		const song = page.song;
		if (song.copyLimited && song.loadedSeconds < song.duration - 1) lines.push(`song ${song.loadedSeconds.toFixed(0)} s decoded`);
		l.loadedFrames = s.framesComplete ? Infinity : s.lastFrameTime || 0;
	} else {
		if (l.preview) {
			// no replay
		} else if (t.replayHead === undefined) lines.push('replay…');
		else if (!l.loader.replayReady) lines.push('replay frames…');
		if (!l.loader.mapReady) lines.push('map…');
		if (l.env && !l.envDone) lines.push(`environment ${l.env}…`);
	}
	page.view.loading = lines.join('\n');
}

// Without a user gesture (no autoplay, or the browser kept the AudioContext suspended) it waits for a click / space.
export function startPlayback(l: Load) {
	const {song, hitSounds} = page;
	if (l !== page.load || l.started || !l.ready || page.embeddedTransport.playing === false) return;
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
export function userGesture() {
	const song = page.song;
	page.embeddedTransport.playing = true;
	page.hadGesture = true;
	const l = page.load;
	// a live page before its first load: the gesture unlocks the audio for the load to come
	if (!l) {
		if (page.liveView && !page.unlocked) {
			page.unlocked = true;
			song.unlock();
		}
		return;
	}
	l.gesture = true;
	if (!page.unlocked && !l.started) {
		page.unlocked = true;
		song.unlock();
	}
	// a started replay's suspended context holds the song time: a resume here ran the scene on without the music
	if (l.started) return;
	if (song.context.state !== 'running') song.resumeContext().then(() => startPlayback(l));
	startPlayback(l);
}

export interface LoadOptions {
	startTime?: number;
	preview?: boolean;
	// a local map reloaded in place; the song plays on, no loading picture
	keepSong?: boolean;
	// {source, hash, difficulty, mode} of the map view's map: a preview, or a replay opened from it
	mapView?: MapView | null;
	// a switch in the map view between its scores and its preview: the map session stays, only the replay is fetched
	swap?: boolean;
	stage?: boolean;
	// a live stream's next map or menu staged even when it is another map
	liveStage?: boolean;
	// the canvas keeps the last frame until the new session draws
	keepCanvas?: boolean;
	// the live view's descriptor of the load
	live?: ((l: Load) => Load['live']) | null;
}

// `swap`: while a session plays the swap is staged (`stage`): `load` plays on while the new replay is set up beside it,
// and commitSwap switches on one frame once its frames reach the song's time.
export function newLoad(open: (loader: Loader) => unknown, {startTime = 0, preview = false, keepSong = false, mapView = null, swap = false, stage = true, liveStage = false, keepCanvas = false, live = null}: LoadOptions = {}): Load {
	const {player, song, ui, info, previewUi, playlist, mapSettings, cinema, switches} = page;
	canvas.style.visibility = '';
	if (!live) leaveLive();
	if (page.pending) dropPending();
	const previous = page.load;
	const previousView = previous && previous.mapView;
	if (swap) keepSong = true;
	const staged = ((swap && stage) || liveStage) && stagesFrom(previous);
	// a switch made while the previous one still held the song: that one's resume carries over
	const resumeSong = !staged && swap && held === null && (song.playing || !!(previous && previous.resumeSong && !previous.started));
	if (!staged) {
		if (page.load) page.load.loader.abort();
		stopLocalWatch();
		page.startPage.hide();
		// not in the game's view, nor in the overlay's transparent page
		if (!gameSettings && !page.overlay.enabled && !keepSong && !keepCanvas) page.loadBg.show(true);
		if (!keepSong) song.release();
		if (swap && song.playing) song.pause();
	}
	page.timeBase = performance.now();
	bsr.timeBase = Math.round(page.timeBase);
	bsr.pageTiming = bsr.pageTiming || bsr.timing;
	bsr.timing = {};
	bsr.events = [];
	const first = page.loads++ === 0;
	const whole = params.get('whole') === '1' || !!settings.get('downloadFilesFirst');
	const gesture = held !== null || (first && timeParam !== null) || page.hadGesture || settings.shouldAutoplayOnLoad();
	// staged: the page's resets and the UI the hooks update wait for the switch (`later`); `gone`: a newer load or staged
	// switch replaced this one
	const l: Load = {
		// made below, over the hooks and this record
		loader: undefined as unknown as Loader,
		session: null,
		env: null,
		envDone: false,
		songReady: keepSong,
		songSource: keepSong ? {kept: true} : null,
		vivifyDone: false,
		ready: false,
		started: false,
		finished: false,
		gesture: gesture || keepSong,
		startTime,
		loadedFrames: 0,
		message: '',
		drawn: false,
		shown: false,
		preview,
		keepSong,
		mapView: mapView ? {...mapView} : null,
		swap,
		resumeSong,
		first,
		stage: staged ? 'pending' : null,
		deferred: staged ? [] : null,
		stageFresh: !!staged && liveStage && !swap,
		keepCanvas: keepCanvas && !staged,
		scoreId: !preview && page.currentSource && page.currentSource.scoreId ? String(page.currentSource.scoreId) : null,
		previousView,
		maybeStart: () => maybeStart(),
		sessionIn: () => {},
	};
	if (swap && previous) {
		// what the kept map's session had
		l.cinemaScene = previous.cinemaScene;
		l.heldPcm = previous.heldPcm;
		l.heldSeconds = previous.heldSeconds;
	}
	const later = (fn: () => void) => (l.deferred ? l.deferred.push(fn) : fn());
	const gone = () => l !== page.load && l !== page.pending;
	if (!staged) resetPage(l);
	const maybeStart = () => {
		if (l === page.load && l.session && l.envDone && !l.coverChecked) {
			l.coverChecked = true;
			videoCover(l);
		}
		// also waits for the session's first frame on screen: the GPU process compiles the new pipelines first (up to a
		// second in Chrome) and the song would run on under a frozen picture; a hidden tab draws no frame
		const shown = l.shown || (document.hidden && page.objectsLoaded);
		if (l !== page.load || l.ready || !l.session || !l.envDone || !l.songReady || !l.vivifyDone || !shown) return;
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
		if (l !== page.load) return;
		mark('songPlayable');
		l.songReady = true;
		// a committed live switch plays on a silent clock until its song can play
		if (l.live && l.started && held === null && song.playing && !song.source) song.start(song.currentTime());
		maybeStart();
	};
	const songFailed = (e: unknown) => {
		console.warn('The song does not play', e);
		if (l !== page.load) return;
		song.noSong();
		songPlayable();
	};
	// Held (nothing plays): the song decoded once for the spectrogram and AudioLink; the load waits for it, so the held
	// frame reads the song's samples. `bytes`: the file, or a promise of it (null: none).
	const heldSong = (bytes: Uint8Array | null | undefined | Promise<Uint8Array | null>) => {
		if (l !== page.load || l.heldSong) return;
		l.heldSong = true;
		Promise.resolve(bytes)
			.then(b => (b && b.length ? song.decodeHeld(b) : 0))
			.catch(e => (console.warn('The song does not load', e), 0))
			.then((seconds: number) => {
				if (l !== page.load) return;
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
		const keep = l.live && l.started ? keepClock : <T>(f: () => T) => f();
		if (bytes) {
			keep(() => song.loadBytes(bytes, {whole: true})).then(songPlayable, songFailed);
		} else {
			keep(() => song.noSong());
			songPlayable();
		}
	};
	later(() => {
		song.onTrace = (step: string, at: number) => step === 'decoded' && mark('songDecoded', at);
		song.onAudioStart = () => {
			if (l !== page.load || l.audioStarted) return;
			l.audioStarted = true;
			mark('songAudio');
			playlist.prefetchNext();
		};
	});
	const hooks: LoaderHooks = {
		status: text => (l.message = text),
		timing: mark,
		// a staged switch's frames are wanted READY_AHEAD past the song's time then (the song plays on)
		now: staged ? () => currentTime() : null,
		zenWalls: zenWallsCode,
		info: (value: unknown) => {
			const i = value as LoadInfo;
			l.info = i;
			if (i.preview) {
				later(() => {
					info.preview({name: i.song, mapper: i.mapper, hash: i.hash});
					previewUi.map(i);
				});
			}
			const replay = i.replay;
			if (replay) {
				l.replayInfo = replay;
				later(() => {
					info.replayInfo(replay);
					playlist.matchMapItem(replay.hash!);
				});
			}
			// a replay in the map view: the played difficulty where its URL named none
			if (l.mapView && !i.preview) {
				l.mapView.difficulty = l.mapView.difficulty || i.difficulty || null;
				l.mapView.mode = l.mapView.mode || i.mode || null;
			}
		},
		recorded: header =>
			later(() => {
				page.colors.recordedColors(header.colors);
				page.hitScoresUi.recordedProfile(header.hsv);
			}),
		score: (value: unknown) => {
			const data = value as ScoreData;
			later(() => info.score(data));
			// a replay in the map view: its map's hash (a ?id=<key>&scoreId= URL names only the key)
			if (l.mapView && data && data.song && data.song.hash && !l.mapView.hash) l.mapView.hash = data.song.hash.toLowerCase();
		},
		mapSource: url => later(() => info.mapSource(url)),
		difficulties: (sets, pick) => later(() => l === page.load && previewUi.difficulties(sets, pick)),
		// a BeatLeader leaderboard resolved to its map: the URL's ?hash= form
		previewResolved: s => later(() => l === page.load && s.hash && history.replaceState(history.state, '', location.pathname + '?' + previewQuery({hash: s.hash}, s.difficulty, s.mode))),
		customData: () => l === page.load && l.session && switches.session(),
		environment: scene => {
			// the map's settings request before the pack's choice (it may ask for the map's own environment) and before
			// the session (Chroma's settings)
			later(() => l === page.load && mapSettings.load());
			// a switch keeps the scene Cinema chose for the map
			const env = envOverride(settings) || packOf(l.cinemaScene || scene);
			l.scene = scene;
			l.env = env;
			mark('environment');
			// a staged live switch plays in the environment loaded; another one (the next map guessed wrong) is loaded
			// the way an unstaged switch is
			if (l.stage === 'pending' && l.live && l.live.restage && env !== page.loadedEnv) {
				mark('stageEnvMismatch');
				setTimeout(() => !gone() && l.stage === 'pending' && l.live!.restage!(), 0);
				return;
			}
			if (!l.keepSong) page.loadBg.environment(env);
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
			if (!gameSettings && !page.overlay.enabled) page.loadBg.show(true);
			song.release();
			cinema.reset();
			mapSettings.newLoad();
			mark('unswap');
		},
		// a song kept across the load: none of these
		song: {
			url: (url, songDuration) => {
				if (l.keepSong) return;
				// a staged switch's song loads at its commit; a committed live one's clock goes on through the load
				if (l.stage === 'pending') {
					l.songLater = () => hooks.song.url(url, songDuration);
					return;
				}
				l.songSource = {url: net(url)};
				if (held !== null)
					return heldSong(
						fetch(net(url), {signal: l.loader.signal})
							.then(r => (r.ok ? r.arrayBuffer() : null))
							.then(b => b && new Uint8Array(b)),
					);
				// the map view's spectrum comes from the decoded copy, unless the picture is in already
				const go = () => song.load(net(url), {duration: songDuration, whole, copyNow: !!l.mapView && !page.songSpectrum.done});
				(l.live && l.started ? keepClock(go) : go()).then(songPlayable, songFailed);
			},
			// a map zip's song entry as it inflates
			pushed: songDuration => {
				if (l.keepSong) return;
				// staged: decoded whole once the switch is made
				if (l.stage === 'pending') return;
				l.songSource = {pushed: true};
				if (held !== null || !song.canStream) return;
				const pushed: PushedSongOf = song.loadPushed(songDuration);
				l.pushed = pushed;
				if (startTime > 0) pushed.want(startTime);
				pushed.playable.then(songPlayable, songFailed);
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
		ready: (value: unknown) => {
			const session = value as Session;
			if (l.stage === 'pending') {
				l.stagedSession = session;
				mark('staged');
				return;
			}
			l.session = session;
			bsr.replay = session;
			ui.loaded();
			const replayInfo = l.replayInfo || {};
			ui.setReplaySpeed(replayInfo, page.speedFromUrl);
			if (page.embeddedTransport.rate !== undefined) ui.speedHandler(page.embeddedTransport.rate);
			embedCamera();
			info.session(session, l.loader.mode || replayInfo.mode || session.characteristic || null, l.loader.difficulty || replayInfo.difficulty || session.difficulty || null);
			info.mapCover(player.map_cover());
			if (held !== null) {
				// a zip's song entry once every map file is in (song.url / whole hand theirs on themselves)
				if (l.heldSeconds! > 0) player.set_song_length(l.heldSeconds!);
				if (!l.songSource || l.songSource.pushed)
					l.loader.mapComplete.then(() => {
						if (l === page.load) wholeSong();
					});
			} else if (l.songSource && l.songSource.pushed && !l.pushed && !l.songReady) {
				wholeSong();
			} else if (!l.songSource && !l.songReady) {
				// no song stream (yet): a zip may still bring the song entry; else the song file decoded whole
				l.loader.mapComplete.then(() => {
					if (l === page.load && !l.songSource && !l.songReady) wholeSong();
				});
			}
			l.loader.mapComplete.then(() => l === page.load && info.mapCover(player.map_cover()));
			l.loader.mapComplete.then(() => {
				if (l === page.load) cinema.open(l);
			});
			// Vivify: other difficulties load nothing of it (not even vivify.ts). Content kept by a switch stays when this
			// replay's conversion would be the same, else it is converted again.
			if (l.swap) {
				if (page.vivify && page.vivify.content && page.vivify.fits(l)) l.vivifyKept = true;
				else player.vivify_reload();
			}
			l.vivifyMap = player.vivify_request() !== 'null';
			const vivifyMap = l.vivifyMap && !vivifyOff;
			if (l.vivifyKept && !vivifyMap) page.vivify!.kept(l, () => l === page.load);
			(vivifyMap ? import('../vivify.ts').then(m => (page.vivify = page.vivify || new m.Vivify(player, {mark})).open(l, () => l === page.load)) : Promise.resolve())
				// a panic in the player's Vivify steps: the crash box
				.catch(e => crashed() || console.warn('Vivify', e))
				.finally(() => {
					if (l !== page.load) return;
					l.vivifyDone = true;
					bsr.vivify = (vivifyMap || l.vivifyKept) && page.vivify ? page.vivify.info : null;
					// marks the settings the map's Vivify content sets
					if (vivifyMap) mapSettings.vivify();
					maybeStart();
				});
			// a preview's map as the loader resolved it (its hash: the leaderboard, the spectrum's key)
			if (l.preview && l.mapView) {
				const p = l.loader.preview || ({} as Partial<NonNullable<Loader['preview']>>);
				Object.assign(l.mapView, {hash: p.hash || l.mapView.hash || null, difficulty: l.loader.difficulty || l.mapView.difficulty, mode: l.loader.mode || l.mapView.mode});
			}
			if (l.mapView) {
				page.songSpectrum.setKey(l.mapView.hash);
				mapViewSession();
			}
			// a local map's files watched for the editor's saves
			if (l.preview && l.previewSource && l.previewSource.local) startLocalWatch(l);
			if (l.reloadAt) bsr.reloadMs = Math.round(performance.now() - l.reloadAt);
			page.gameView.sessionStarted();
			switches.session();
			// once more: a replay whose map info came before its own info named the difficulty
			mapSettings.load();
			page.hitSounds.refreshTimes(true);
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
				} catch {}
			}
			fail(message);
			// a map preview's error offers the start page (its Maps field) under the message
			if (l.preview) {
				failPreview(message, () => {
					history.pushState({}, '', location.pathname);
					showStartPage();
				});
			}
			playlist.onLoadFailed();
			// the failed load's request (none before its map's info), not the previous map's
			mapSettings.load();
		},
	};
	// commitSwap hands the session in through the same hook
	l.sessionIn = hooks.ready;
	l.loader = new Loader(staged ? stagedPlayer(player, l) : player, hooks, {startTime: held !== null ? held : startTime, whole, mirror: params.get('mirror') !== '0', customLevels: page.customLevels, song: held === null, keepSong, keepMap: swap && previous ? previous.loader : null});
	if (live) l.live = live(l);
	if (staged) {
		page.pending = l;
		bsr.pending = l;
		// a live stream's next phase is no switch the viewer made
		if (!liveStage) switching(l);
	} else {
		page.load = l;
		bsr.load = l;
		updateHiddenPill();
	}
	Promise.resolve(open(l.loader)).catch(e => hooks.failed(String(e)));
	return l;
}

type PushedSongOf = NonNullable<Load['pushed']>;

// A swap stages beside `l` when its session plays (or waits for a click).
function stagesFrom(l: Load | null): boolean {
	return !!(l && l.session && params.get('swap') !== '0' && !playerDead());
}

// A song (re)load under a live load that already plays: `fn` releases the song and its clock with it, so the clock goes
// on from the time it had (silent until the new song can play). Returns fn's result.
function keepClock<T>(fn: () => T): T {
	const song = page.song;
	const t = song.currentTime();
	const playing = song.playing;
	const r = fn();
	if (playing && held === null) song.start(t);
	return r;
}

// The staged load becomes the load: the page's resets, then the UI its hooks held back.
function installStaged(l: Load) {
	resetPage(l);
	page.load = l;
	bsr.load = l;
	updateHiddenPill();
	const deferred = l.deferred || [];
	l.deferred = null;
	for (const f of deferred) f();
}

// The staged switch is made, in the loop before the frame it draws: it plays on at the song's time from this frame (the
// song never stopped), or waits for a click as the load before it did.
function commitSwap(l: Load): boolean {
	const {player, song, hitSounds} = page;
	const previous = page.load;
	const t = currentTime();
	const at = performance.now();
	const json = player.stage_commit();
	if (!json) return false;
	page.pending = null;
	bsr.pending = null;
	l.stage = 'committed';
	if (previous) previous.loader.abort();
	// a live switch starts at the new phase's own time
	l.startTime = l.live && l.live.startAt ? l.live.startAt() : t;
	installStaged(l);
	// the Notes choice changed while it was staged (Auto-cut <-> Pass-through stays in a session)
	const p = l.loader.preview;
	if (p && !p.zen && p.passThrough !== page.previewPassThrough) {
		p.passThrough = page.previewPassThrough;
		player.set_preview_pass_through(page.previewPassThrough);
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
function promote(l: Load) {
	if (page.pending !== l) return;
	const previous = page.load;
	page.pending = null;
	bsr.pending = null;
	l.stage = 'promoted';
	page.player.stage_cancel();
	if (previous) previous.loader.abort();
	stopLocalWatch();
	installStaged(l);
	switching(null);
}

// A newer load or switch replaces the staged one; the load that plays stays.
export function dropPending() {
	const l = page.pending;
	if (!l) return;
	page.pending = null;
	bsr.pending = null;
	l.stage = 'cancelled';
	l.loader.abort();
	page.player.stage_cancel();
	switching(null);
}

// `bsr.stageWait` says what the staged switch waits for.
export function tryCommit() {
	const l = page.pending;
	if (!l || l.stage !== 'pending') return;
	const t = currentTime();
	let status = null;
	if (l.stagedSession) {
		try {
			status = JSON.parse(l.loader.player.replay_status() || 'null');
		} catch {}
	}
	const wait = commitWait(l, status, t, page.objectsLoaded);
	bsr.stageWait = wait;
	if (wait !== null) return;
	try {
		commitSwap(l);
	} catch (e) {
		// the player refused the session: the switch fails as a load does
		if (crashed()) return;
		if (page.pending === l) promote(l);
		fail(String(e));
	}
}

// The bar and the leaderboard show a switch under way (no loading line over the scene).
function switching(l: Load | null) {
	document.documentElement.classList.toggle('switching', !!l);
	if (page.mapLeaderboard) page.mapLeaderboard.setPending(l ? (l.preview ? 'preview' : l.scoreId || null) : null);
}

// The page's state for load `l`; a switch keeps the map's Cinema video and its settings request.
function resetPage(l: Load) {
	bsr.error = undefined;
	hideError();
	page.ui.reset();
	page.info.reset();
	page.colors.recordedColors();
	page.hitScoresUi.recordedProfile();
	page.introSkip.reset();
	page.random.reset();
	page.gameView.reset(l.first);
	page.hitSounds.reset();
	if (!l.swap) page.cinema.reset();
	page.switches.reset();
	if (!l.swap) page.mapSettings.newLoad();
	page.previewUi.load(l.preview, !!l.mapView);
	page.gameView.setPreview(l.preview);
	page.cameras.setPreview(l.preview);
	embedCamera();
	mapViewLoad(l, l.keepSong, sameMapView(l.previousView, l.mapView));
}

// The timeline's buffered part: the prefix both the replay frames received and the song decoded reach (when only its
// decoded copy plays it: the <audio> element plays anywhere); null when everything is in.
export function buffered(l: Load, d: number): {fraction: number; title: string} | null {
	const song = page.song;
	const frames = l.loadedFrames;
	const songAt = song.copyLimited ? song.loadedSeconds : Infinity;
	const part = timeline_buffered(frames, songAt, d);
	if (!part) return null;
	const {fraction, title} = part;
	part.free();
	return {fraction, title};
}

export function seek(t: number) {
	const l = page.load;
	if (!l || !l.session) return;
	const liveView = page.liveView;
	// a live recording: not past its delay behind the newest frame (the menu has no song length)
	if (l.live && liveView) t = liveView.clampSeek(t);
	t = Math.max(0, Math.min(l.live && !(duration() > 0) ? t : duration(), t));
	if (l.live && liveView) liveView.seeked(t);
	l.finished = false;
	if (!l.started) l.startTime = t;
	else page.song.seek(t);
	page.hitSounds.resync();
	page.cameras.snap();
}

export function togglePlay() {
	const l = page.load;
	if (!l || held !== null) return;
	if (!l.started) return userGesture();
	// the live clock's hold and Go live
	if (l.live && page.liveView && page.liveView.togglePlay()) return;
	if (l.finished) return restart();
	if (page.song.playing) page.song.pause();
	else page.song.resume();
}

export function restart() {
	const l = page.load;
	if (!l || !l.started) return;
	l.finished = false;
	page.song.seek(0);
	if (!page.song.playing) page.song.resume();
	page.hitSounds.resync();
	page.cameras.snap();
}
