// The frame loop: the canvas size, a staged switch, the live clock, Player.frame, the HUD, the bar and the page's
// diagnostics; timers for a hidden tab (no animation frames there).
import {fitCanvas, gpuBoundCheck, halveCanvasBudget} from './canvas.ts';
import {fail, gpuStatus, playerDead} from './errors.ts';
import {buffered, status, tryCommit} from './loads.ts';
import {benchFps, bsr, currentTime, diag, duration, held, mark, page, params, settings, type Frame} from './state.ts';

export function startLoop() {
	// a hidden tab runs no animation frames: a timer checks a load waiting to start and a staged switch
	setInterval(() => {
		if (!document.hidden) return;
		if (page.pending) tryCommit();
		if (page.load && !page.load.ready) page.load.maybeStart();
	}, 100);

	if (diag) {
		// main-thread heartbeat gaps over 50 ms (a blocked or starved main thread)
		let beat = performance.now();
		setInterval(() => {
			const n = performance.now();
			if (n - beat > 50 && bsr.events.length < 50) bsr.events.push({at: Math.round(beat - page.timeBase), main: Math.round(n - beat)});
			beat = n;
		}, 10);
	}

	const {player, song, ui, huds, cameras, cinema, hitScores, introSkip, mapTools, overlay, media, hitSounds} = page;
	const t0 = performance.now();
	let last = t0;
	let count = 0;
	// animation frames in the last second
	const frameTimes: number[] = [];
	let fpsText = {fps: 0, replayFps: 0, at: 0};
	let songLength = 0;
	let mediaAt = 0;
	let benchFrame = 0;
	let nextDraw = 0;
	let drawInterval = 0;
	const bench: object[] = [];
	if (benchFps !== null) bsr.bench = bench;
	const loop = (now: number) => {
		if (playerDead()) return;
		const cap = settings.num('fpsLimit');
		const interval = cap > 0 && benchFps === null ? 1000 / Math.min(240, cap) : 0;
		if (interval !== drawInterval) {
			nextDraw = now;
			drawInterval = interval;
		}
		if (interval && now < nextDraw - 0.5) {
			requestAnimationFrame(loop);
			return;
		}
		nextDraw = interval ? nextDraw + Math.max(1, Math.floor((now - nextDraw) / interval) + 1) * interval : now;
		// nothing drawn while the overlay's host closed it or the start page covers the stage
		if (overlay.mode === 'closed' || (!page.load && page.startPage.visible)) {
			last = now;
			requestAnimationFrame(loop);
			return;
		}
		const loopStart = performance.now();
		const [w, h] = fitCanvas(now);
		player.resize(w, h);
		gpuStatus(halveCanvasBudget);
		// a staged switch ready at the song's time is made before this frame draws
		if (page.pending) tryCommit();
		const l = page.load;
		const liveView = page.liveView;
		const started = l && l.started;
		let t = l ? currentTime() : (now - t0) / 1000;
		const benching = benchFps !== null && started && !bsr.benchDone;
		if (benching) {
			const end = parseFloat(params.get('benchEnd')!) || (l!.session && l!.session.replayEnd) || duration();
			t = held! + benchFrame / benchFps!;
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
		const isPlaying = !!(l && l.started && song.playing && held === null);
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
			bench.push({t, cpu: b - a, split: [s.game, s.lights, s.tracks, s.applyLights, s.objects, s.render]});
		}
		// the rAF after the first session frame with its environment: that frame has been presented
		if (l && l.drawn && !l.shown) {
			l.shown = true;
			page.loadBg.show(false);
			mark('firstFrame');
			l.maybeStart();
		}
		if (l && l.session && l.envDone && page.objectsLoaded && !l.drawn) l.drawn = true;
		if (l && l.shown && !l.ready) l.maybeStart();
		// load diagnostics: a session's first frames, long frames
		if (l && l.session && (l.firstFrames || (l.firstFrames = [])).length < 30) l.firstFrames.push({at: Math.round(a - page.timeBase), cpu: +(b - a).toFixed(2), dt: +(now - last).toFixed(1), t: +t.toFixed(3)});
		const f = bsr.frames;
		const entry: Frame = {dt: now - last, cpu: b - a, t, ui: 0};
		f.push(entry);
		if (now - last > 50 && bsr.events.length < 50) bsr.events.push({at: Math.round(a - page.timeBase), dt: Math.round(now - last), cpu: +(b - a).toFixed(1)});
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
		ui.update(t, {duration: d, playing: isPlaying, buffered: session ? buffered(l!, d) : null});
		// the bookmarks are placed along the song's length
		if (mapTools.bookmarks.on && d !== mapTools.bookmarks.laidOutFor) mapTools.bookmarks.layout();
		if (l && l.session) page.gameView.update(t, now);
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
			const cpu = f.slice(-n).reduce((sum, x) => sum + x.cpu, 0) / n;
			const li = l && l.info;
			const title = li ? `${li.song || ''}${li.player ? ' · ' + li.player : ''}` : '';
			page.view.diagnostics = `${bsr.env || ''}${title ? ' · ' + title : ''} · frame cpu ${cpu.toFixed(3)} ms`;
		}
		requestAnimationFrame(loop);
	};
	requestAnimationFrame(loop);
}
