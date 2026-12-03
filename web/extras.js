// Playback extras: intro / outro skip, finish or loop at the end, the random replay at the end, media session.

import {currentUser, fetchWithLogin, getApiUrl} from './net.js';

const $ = id => document.getElementById(id);
const SEEK_COOLDOWN = 1000;

export class IntroSkip {
	// actions: {seek(t), currentTime(), playing(), duration()}; notify(text, icon)
	constructor(player, settings, actions, notify) {
		this.player = player;
		this.settings = settings;
		this.actions = actions;
		this.button = $('skipIntro');
		this.cooldownUntil = 0;
		this.kind = '';
		const skip = () => {
			if (this.kind === 'intro') this.seek(this.introSkipTime);
			else if (this.kind === 'outro') this.seek(this.outroSkipTime);
			this.show('');
		};
		this.button.addEventListener('click', skip);
		document.addEventListener('keydown', e => {
			// i
			if (e.keyCode !== 73) return;
			if (this.kind) notify(this.kind === 'intro' ? 'Skip Intro' : 'Skip Outro', 'forward-fast');
			skip();
		});
		this.reset();
	}

	reset() {
		this.introSkipTime = this.outroSkipTime = this.lastObjectSkipTime = undefined;
		this.duration = 0;
		this.show('');
	}

	seek(t) {
		this.actions.seek(t);
		this.cooldownUntil = Date.now() + SEEK_COOLDOWN;
	}

	// object_span: notes, and walls other than the one-wide outer ones
	readMap(duration) {
		this.duration = duration;
		const span = this.player.object_span();
		if (span.length < 2) return;
		const [first, last] = span;
		this.introSkipTime = first > 5 ? first - 2 : undefined;
		if (duration - last >= 5) {
			this.outroSkipTime = duration - 1.5;
			this.lastObjectSkipTime = last + 0.5;
		} else {
			this.outroSkipTime = this.lastObjectSkipTime = undefined;
		}
	}

	show(kind) {
		if (kind === this.kind) return;
		this.kind = kind;
		this.button.style.display = kind ? 'block' : 'none';
		if (kind) this.button.textContent = kind === 'intro' ? 'Skip intro (i)' : 'Skip outro (i)';
	}

	tick(t, duration) {
		if (duration > 0 && duration !== this.duration) this.readMap(duration);
		if (this.cooldownUntil && Date.now() < this.cooldownUntil) return;
		const playing = this.actions.playing();
		const s = this.settings.settings;
		if (this.introSkipTime && playing && t <= this.introSkipTime && t > 0.5) {
			if (s.autoSkipIntro) this.seek(this.introSkipTime);
			else this.show('intro');
		} else if (this.lastObjectSkipTime && playing && t >= this.lastObjectSkipTime && t < this.outroSkipTime) {
			if (s.autoSkipOutro) this.seek(this.outroSkipTime);
			else this.show('outro');
		} else {
			this.show('');
		}
	}
}

// At the song's end or the recorded fail time, loop or finish; pause when the tab hides. Checked by a 10 ms interval,
// not per animation frame: a hidden tab runs no frames and its replay must still end there.
export class Pauser {
	// actions: {playing(), pause(), seek(t), finish(), currentTime(), duration(), failTime()}
	constructor(settings, actions) {
		this.settings = settings;
		this.actions = actions;
		document.addEventListener('visibilitychange', () => {
			if (settings.get('pauseOnUnfocus') && document.visibilityState === 'hidden' && actions.playing()) actions.pause();
		});
		setInterval(() => this.check(), 10);
	}

	check() {
		const a = this.actions;
		const duration = a.duration();
		if (!a.playing() || !(duration > 0)) return;
		const t = a.currentTime();
		const failTime = a.failTime();
		if (t >= duration || (failTime > 0 && t >= failTime)) {
			if (this.settings.shouldLoopReplays()) a.seek(0);
			else a.finish();
		}
	}
}

// When a replay ends (no loop), a random score with a 10 s countdown; cancel, reroll, or click to play now. The source
// (all, friends, me) can be picked only when logged in; a failing source falls back to everyone.
const RANDOM_SOURCES = {all: 'general', friends: 'friends', me: 'self'};

export class RandomReplay {
	// actions: {openScore(id, countWatch), loaded(), currentTime(), duration(), playlistActive()}
	constructor(settings, actions) {
		this.settings = settings;
		this.actions = actions;
		this.el = $('randomReplay');
		this.image = $('randomReplayImage');
		this.next = $('randomReplayNext');
		this.playerName = $('randomReplayPlayerName');
		this.songName = $('randomReplaySongName');
		this.score = null;
		this.canceled = false;
		this.loading = false;
		this.interval = null;
		$('randomReplayReroll').onclick = () => {
			this.score = null;
			this.seconds = 10;
			this.fetch();
		};
		$('randomReplayCancel').onclick = () => {
			this.canceled = true;
			this.stopCountdown();
		};
		this.next.addEventListener('click', e => {
			if (!this.score || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
			e.preventDefault();
			this.play(this.score, true);
		});
		setInterval(() => this.tick(), 100);
		const source = $('randomScoreSource');
		source.disabled = true;
		currentUser().then(data => {
			if (data && data.player) {
				source.disabled = false;
				return;
			}
			if (settings.get('randomScoreSource') !== 'all') {
				source.value = 'all';
				settings.set('randomScoreSource', 'all');
			}
		});
	}

	reset() {
		this.canceled = false;
		this.score = null;
		this.stopCountdown();
	}

	stopCountdown() {
		clearInterval(this.interval);
		this.interval = null;
		if (this.el.style.display !== 'none') this.el.style.display = 'none';
	}

	tick() {
		const s = this.settings.settings;
		const a = this.actions;
		const atEnd = a.loaded() && a.duration() > 0 && Math.abs(a.currentTime() - a.duration()) < 0.1;
		// a playlist plays its own next replay
		if (!this.canceled && !a.playlistActive() && s.autoplayRandomScore && !this.settings.shouldLoopReplays() && atEnd) {
			this.fetch();
		} else if (this.el.style.display !== 'none') {
			this.stopCountdown();
		}
	}

	// countWatch only when the viewer picked it (not the countdown or the media keys' next)
	play(score, countWatch = false) {
		this.score = null;
		this.stopCountdown();
		this.actions.openScore(String(score.id), countWatch);
	}

	fetch(instant) {
		if (this.score) {
			if (instant) return this.play(this.score);
			this.el.style.display = 'flex';
			if (!this.interval) {
				this.seconds = 10;
				this.interval = setInterval(() => {
					this.next.textContent = 'Next in ' + this.seconds + ' sec...';
					this.seconds--;
					if (this.seconds == 0) this.play(this.score);
				}, 1000);
			}
		} else if (!this.loading) {
			this.loading = true;
			const random = apiSource => fetchWithLogin(`${getApiUrl()}/score/random?scoreSource=${apiSource}`).then(r => (r.ok ? r.json() : Promise.reject()));
			random(RANDOM_SOURCES[this.settings.get('randomScoreSource') || 'all'] || 'general')
				.catch(() => random('general'))
				.then(score => {
					this.score = score;
					this.loading = false;
					this.el.style.display = 'flex';
					this.image.src = score.song.cover;
					this.playerName.textContent = score.player.name;
					this.songName.textContent = score.song.name;
					this.next.href = `${location.pathname}?scoreId=${score.id}`;
					if (instant) this.play(score);
				})
				.catch(() => setTimeout(() => (this.loading = false), 10000));
		}
	}
}

export class MediaSession {
	// actions: {togglePlay(), seek(t), currentTime(), duration(), speed(), skipSeconds() (the arrow keys' step at 1x),
	// next(), previous()}
	constructor(actions) {
		this.actions = actions;
		if (!('mediaSession' in navigator)) return;
		const ms = navigator.mediaSession;
		const set = (name, fn) => {
			try {
				ms.setActionHandler(name, fn);
			} catch (e) {}
		};
		// the arrow keys' step times the speed
		const step = () => Math.max(0.01, actions.speed() * Math.max(0, actions.skipSeconds() || 0));
		set('play', () => actions.togglePlay());
		set('pause', () => actions.togglePlay());
		set('seekbackward', () => actions.seek(actions.currentTime() - step()));
		set('seekforward', () => actions.seek(actions.currentTime() + step()));
		set('previoustrack', () => actions.previous());
		set('nexttrack', () => actions.next());
		set('seekto', e => actions.seek(e.seekTime));
	}

	update(t, duration, playing) {
		if (!('mediaSession' in navigator)) return;
		const state = playing ? 'playing' : 'paused';
		if (navigator.mediaSession.playbackState !== state) navigator.mediaSession.playbackState = state;
		const speed = this.actions.speed();
		if (playing && speed > 0 && duration > 0) {
			try {
				navigator.mediaSession.setPositionState({duration, playbackRate: speed, position: Math.max(0, Math.min(t, duration))});
			} catch (e) {}
		}
	}
}
