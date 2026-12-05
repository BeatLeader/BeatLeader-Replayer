// Hit sounds: the game's cut sounds (NoteCutSoundEffectManager / NoteCutSoundEffect, under BeatLeader's replayer) with
// the JS player's options (the sound choice, a custom upload, realHitsounds).
// - static (the game's): Player.cut_sounds' sounds. Each plays at a random pitch (a fixed draw per sound) and starts
//   hit / pitch before its note, so its hit lands on the note time. The game's clips: RandomObjectPicker per set, the
//   before-cut volume of NoteCutSoundEffect.OnLateUpdate (Player.cut_sound_envelopes) and a good cut's level from
//   BeatLeader's delivery on. Other sounds: full level until the cut; a miss fades after the note time. A bad cut:
//   'none' stops the sound at the delivery; 'game' swaps it there for a BadCut clip.
// - realHitsounds (the JS player's option): a sound per good / bad cut the scene delivers, its hit REAL_LEAD after it.
// A 10 ms interval (it keeps running in a hidden tab, which gets no animation frames) starts every sound due within the
// lookahead at its exact context time from the song clock; a sound not started yet is re-planned when the clock moves
// under it. Passed sounds follow the JS player's rules (STATIC_WINDOW / REAL_WINDOW; a seek silences the notes before
// it). The song's AudioContext is shared (a second one's constructor blocks the main thread 85-310 ms).

import {decodeAudio} from './song.js';
import {inflateAll} from './pack.js';
import {dataUrl} from './net.js';
import {DATA} from './data.js';
import {volumeLevels} from './volume.js';

const POLL_MS = 10;
// NoteCutSoundEffectManager._audioSamplesBeatAlignOffset: the hit of the game's clips (and of custom sounds made for
// the game)
const HIT = 0.185;
// hit: the attack as the game's clips have it (the first sample reaching -20 dB of the peak, s); db: the gain giving the
// Click's loudness as browsers play it (BS.1770 momentary maximum over playback rates 0.9-1.2).
const SOUNDS = {
	click: {url: 'assets/sounds/defaulthitsound.ogg', hit: 0.17993, db: 0},
	'attack-snap': {url: 'assets/sounds/attack-snap.ogg', hit: 0.18002, db: 12.14},
	'ios-keyboard-click': {url: 'assets/sounds/ios-keyboard-click.ogg', hit: 0.18125, db: 9.59},
	'phonk-cowbell': {url: 'assets/sounds/phonk-cowbell.ogg', hit: 0.00009, db: 7.49},
	'quiet-hihat': {url: 'assets/sounds/quiet-hihat.ogg', hit: 0.18043, db: 15.59},
	tick: {url: 'assets/sounds/tick.ogg', hit: 0.18007, db: 34.84},
	'tongue-click': {url: 'assets/sounds/tongue-click.ogg', hit: 0.17921, db: 9.41},
};
// NoteCutSoundEffect._goodCutVolume / _badCutVolume
const BAD_GAIN = 0.9 / 0.5;
// the game's clips over the Click's level (matches the recorded game's hit / music balance)
const GAME_GAIN = 1;
// The bad-cut swap and the before-cut volume steps reach the output one mixer update after the frame (measured in the
// recorded game).
const SWAP_LATENCY = 0.0105;
// RandomObjectPicker(_badCutSoundEffectAudioClips, 0.01f): a pick within 10 ms of the last returns none
const BAD_PICK_INTERVAL = 0.01;
// NoteCutSoundEffect.Init: _pitch = Random.Range(0.9f, 1.2f)
const PITCH_MIN = 0.9;
const PITCH_MAX = 1.2;
// OnLateUpdate before a cut: the volume target falls to 0 over _noteMissedTimeOffset after the note time, the volume
// follows it down by Lerp(v, target, deltaTime · 4)
const MISS_FADE = 0.15;
const FOLLOW_RATE = 4;
// checkStaticHitsound: a passed note within this · speed of its time still sounds (at once)
const STATIC_WINDOW = 0.01;
// postScoreEvent: |timeToScore| < 0.1
const REAL_WINDOW = 0.1;
// postScoreEvent plays the Click from 0.15 s (its hit 29.9 ms after the delivery); every sound's hit lands as late.
const REAL_OFFSET = 0.15;
const REAL_LEAD = SOUNDS.click.hit - REAL_OFFSET;
// beat-hit-sound.js setVolume
const GAIN = 0.3;
// Player.cut_sounds: [time, colour, short set, multiplier, result (0 none, 1 good, 2 bad, 3 miss), delivery]
const STRIDE = 6;
const BAD = 2;
const MISS = 3;
// s of real time planned ahead; Chrome may fire a hidden tab's timers only once a second when no audio is heard
const LOOKAHEAD = 0.3;
const LOOKAHEAD_HIDDEN = 1.6;
const MOVE_TOLERANCE = 0.0002;
// a sound this close to its start is left alone (the audio thread may be rendering it already)
const MIN_AHEAD = 0.015;
// diagnostics: the last sounds started
const LOG_SIZE = 400;

const $ = id => document.getElementById(id);

function base64ToBytes(text) {
	const s = atob(text);
	const out = new Uint8Array(s.length);
	for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
	return out;
}

function bytesToBase64(bytes) {
	let s = '';
	for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
	return btoa(s);
}

// A fixed uniform draw in [0, 1) per sound (`salt`: another stream): the same after a seek or a re-plan.
function draw(time, i, salt = 0) {
	let h = (Math.fround(time) * 1000003) ^ Math.imul(i + 1, 0x9e3779b1) ^ Math.imul(salt, 0x85ebca77);
	h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
	h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
	return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

// RandomObjectPicker.PickRandomObject: index Random.Range(0, n - 1) of the current order (never the last pick, kept at
// the end), swapped with the last.
class Picker {
	constructor(n) {
		this.order = Array.from({length: n}, (_, k) => k);
	}

	pick(u) {
		const n = this.order.length;
		if (n === 1) return this.order[0];
		const k = Math.min(n - 2, Math.floor(u * (n - 1)));
		const v = this.order[k];
		this.order[k] = this.order[n - 1];
		this.order[n - 1] = v;
		return v;
	}
}

// The miss fade from the note time: v(0) = 1, dv/dt = FOLLOW_RATE · (target - v), target = max(0, 1 - t / MISS_FADE)
// (the per-frame Lerp's continuous form).
function missCurve(duration) {
	const n = Math.max(2, Math.ceil(duration * 200));
	const out = new Float32Array(n);
	const k = FOLLOW_RATE;
	const atFade = 1 / (MISS_FADE * k) * (1 - Math.exp(-k * MISS_FADE));
	for (let j = 0; j < n; j++) {
		const t = (j / (n - 1)) * duration;
		out[j] = t <= MISS_FADE ? 1 - t / MISS_FADE + (1 / (MISS_FADE * k)) * (1 - Math.exp(-k * t)) : atFade * Math.exp(-k * (t - MISS_FADE));
	}
	return out;
}

function stopNodes(nodes) {
	for (const node of nodes) {
		try {
			node.stop();
		} catch (e) {}
		node.disconnect();
	}
}

// The game's clips (gameclips.bssfx.gz): b"BSSFX1\0\0", u32 header length, the JSON header, the int16 samples.
function parseClips(context, bytes) {
	const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	const magic = String.fromCharCode(...bytes.subarray(0, 6));
	if (magic !== 'BSSFX1') throw new Error('not a game clips file');
	const n = view.getUint32(8, true);
	const header = JSON.parse(new TextDecoder().decode(bytes.subarray(12, 12 + n)));
	const base = 12 + n;
	const sets = {long: [], short: [], bad: []};
	for (const c of header.clips) {
		const buffer = context.createBuffer(1, c.samples, header.rate);
		const ch = buffer.getChannelData(0);
		for (let k = 0; k < c.samples; k++) ch[k] = view.getInt16(base + c.offset + 2 * k, true) / 32768;
		sets[c.set].push({name: c.name, buffer});
	}
	return sets;
}

export class HitSounds {
	// clock: {time() (the music's song time, no sound delay), speed(), playing(), contextTimeAt(songTime) (null while the
	// clock does not run), voice() (a switch re-plans)}
	constructor(player, settings, context, clock) {
		this.player = player;
		this.settings = settings;
		this.context = context;
		this.clock = clock;
		this.gain = context.createGain();
		this.gain.connect(context.destination);
		this.choice = 'click';
		this.buffer = null;
		this.hit = SOUNDS.click.hit;
		this.level = 1;
		this.game = null;
		this.gameLoad = null;
		this.times = null;
		// static: per `times` entry; realHitsounds: realClips per time
		this.sounds = null;
		this.realClips = null;
		this.real = false;
		this.timesKey = '';
		// pending: planned, not started [{i, t, h, when, nodes}]; done: the `times` entry of the last sound started or
		// skipped (a re-plan resumes after it)
		this.next = 0;
		this.pending = [];
		this.done = -Infinity;
		// speed | sound delay the plan was made under
		this.under = null;
		this.seekReset = true;
		this.log = [];
		const volume = () => settings.get('lightshowMode') === 'full-lightshow' ? 0 : volumeLevels(k => settings.get(k)).hit;
		this.setVolume(volume());
		settings.onChange((s, key) => {
			if (key === null || key === 'volume' || key === 'hitSoundMix' || key === 'lightshowMode') this.setVolume(volume());
			if (key === null || key === 'realHitsounds') this.refreshTimes(true);
			if (key === null || key === 'hitSoundChoice' || key === 'hitSound' || key === 'badCutSound') this.refreshBuffer();
		});
		this.refreshBuffer();
		this.setupPicker();
		setInterval(() => this.plan(), POLL_MS);
		// a tab going hidden: planned at once with the hidden lookahead (its next timer may come a second later)
		document.addEventListener('visibilitychange', () => this.plan());
	}

	setVolume(v) {
		this.gain.gain.value = v * GAIN;
	}

	loadGame() {
		if (!this.gameLoad) {
			this.gameLoad = inflateAll(dataUrl(DATA.sfx))
				.then(bytes => (this.game = parseClips(this.context, bytes)))
				.catch(e => {
					console.warn('game clips', e);
					this.gameLoad = null;
					return null;
				});
		}
		return this.gameLoad;
	}

	// A custom choice without a stored file plays nothing until one is chosen.
	async refreshBuffer() {
		const choice = this.settings.get('hitSoundChoice') || 'click';
		const custom = this.settings.get('hitSound');
		const serial = (this.bufferSerial = (this.bufferSerial || 0) + 1);
		try {
			let buffer = null;
			let hit = HIT;
			let level = choice === 'game' ? GAME_GAIN : 1;
			if (choice === 'game' || this.settings.get('badCutSound') === 'game') await this.loadGame();
			if (choice === 'custom') {
				if (custom) buffer = await decodeAudio(this.context, base64ToBytes(custom));
			} else if (choice !== 'game') {
				const sound = SOUNDS[choice] || SOUNDS.click;
				buffer = await decodeAudio(this.context, new Uint8Array(await (await fetch(sound.url)).arrayBuffer()));
				hit = sound.hit;
				level = 10 ** (sound.db / 20);
			}
			if (serial === this.bufferSerial) {
				this.choice = choice;
				this.buffer = buffer;
				this.hit = hit;
				this.level = level;
				this.refreshTimes(true);
			}
		} catch (e) {
			console.warn('hit sound', e);
			// an undecodable custom sound is dropped (the choice stays: the picker asks for another)
			if (choice === 'custom' && custom && serial === this.bufferSerial) this.settings.set('hitSound', '');
		}
	}

	// Choosing 'custom' without a stored file opens the file dialog; a cancelled one goes back to the previous choice.
	setupPicker() {
		const select = $('hitSoundChoice');
		if (!select) return;
		const row = $('customHitSoundRow');
		const button = $('hitsoundsButton');
		const picker = $('hitSoundPicker');
		let previous = this.settings.get('hitSoundChoice') || 'click';
		const show = () => {
			const name = this.settings.get('hitsoundName') || '';
			button.textContent = name.length && this.settings.get('hitSound') ? name : 'Choose file';
			row.style.display = select.value === 'custom' ? '' : 'none';
		};
		button.addEventListener('click', () => picker.click());
		picker.addEventListener('cancel', () => {
			if (!this.settings.get('hitSound') && this.settings.get('hitSoundChoice') === 'custom') {
				this.settings.set('hitSoundChoice', previous);
				select.value = previous;
				show();
			}
		});
		picker.addEventListener('input', async () => {
			const file = picker.files[0];
			picker.value = '';
			if (!file) return;
			const bytes = new Uint8Array(await file.arrayBuffer());
			this.settings.settings.hitsoundName = file.name;
			this.settings.set('hitSound', bytesToBase64(bytes));
			show();
		});
		select.addEventListener('change', () => {
			const choice = select.value;
			if (choice === 'custom' && !this.settings.get('hitSound')) picker.click();
			if (choice !== 'custom') previous = choice;
			show();
		});
		show();
	}

	reset() {
		this.cancel();
		this.times = null;
		this.sounds = null;
		this.realClips = null;
		this.timesKey = '';
		this.next = 0;
		this.done = -Infinity;
		this.seekReset = true;
	}

	// `key`: frames received (a streamed replay's deliveries grow with its frames).
	refreshTimes(force, key = this.timesKey) {
		const real = !!this.settings.get('realHitsounds');
		if (!force && real === this.real && key === this.timesKey && this.times) return;
		const changed = real !== this.real || !this.times;
		this.real = real;
		this.timesKey = key;
		const game = this.choice === 'game';
		const badGame = this.settings.get('badCutSound') === 'game';
		// the guarded player answers undefined once the device is lost
		const fresh = real ? this.player.hit_times(true) : this.player.cut_sounds();
		if (!fresh) {
			this.times = null;
			return;
		}
		if (real) {
			this.times = fresh;
			this.sounds = null;
			// the game's long set, picked per delivery in order
			const picker = new Picker(10);
			this.realClips = Array.from(this.times, (t, i) => picker.pick(draw(t, i, 1)));
		} else {
			const c = fresh;
			const n = Math.floor(c.length / STRIDE);
			const times = new Float32Array(n);
			const sounds = new Array(n);
			const pickers = {long: new Picker(10), short: new Picker(10)};
			const bad = new Picker(4);
			let lastBad = -Infinity;
			for (let i = 0; i < n; i++) {
				const t = c[i * STRIDE];
				const set = c[i * STRIDE + 2] ? 'short' : 'long';
				const s = {pitch: PITCH_MIN + (PITCH_MAX - PITCH_MIN) * draw(t, i), mult: c[i * STRIDE + 3], set, result: c[i * STRIDE + 4], delivered: c[i * STRIDE + 5], clip: -1, bad: -1, env: null};
				if (game) s.clip = pickers[set].pick(draw(t, i, 1));
				if (badGame && s.result === BAD && isFinite(s.delivered) && s.delivered - lastBad >= BAD_PICK_INTERVAL) {
					s.bad = bad.pick(draw(t, i, 2));
					lastBad = s.delivered;
				}
				times[i] = t;
				sounds[i] = s;
			}
			if (game) {
				const e = this.player.cut_sound_envelopes() || [];
				let at = 0;
				for (let i = 0; i < n && at < e.length; i++) {
					const m = e[at++];
					if (m > 0) {
						const env = {t: new Float32Array(m), v: new Float32Array(m)};
						for (let k = 0; k < m; k++) {
							env.t[k] = e[at + 2 * k];
							env.v[k] = e[at + 2 * k + 1];
						}
						sounds[i].env = env;
					}
					at += 2 * m;
				}
			}
			this.times = times;
			this.sounds = sounds;
			this.realClips = null;
		}
		this.replan();
		if (changed) this.resync();
	}

	// beatSeekReset (a seek or restart): the notes passed before it stay silent.
	resync() {
		this.seekReset = true;
	}

	hitPoint() {
		return this.choice === 'game' ? HIT : this.hit;
	}

	ready() {
		const badGame = this.settings.get('badCutSound') === 'game';
		if ((this.choice === 'game' || badGame) && !this.game) return false;
		return this.choice === 'game' || !!this.buffer;
	}

	// The music's song time sound i starts at.
	soundTime(i, speed) {
		const t = this.times[i];
		return this.real ? t - (this.settings.num('soundDelay') || 0) : t - (this.hitPoint() / this.sounds[i].pitch) * speed;
	}

	// The first entry of `times` at or after `t` (strictly after when `after`).
	firstAfter(t, after = false) {
		const times = this.times;
		let lo = 0;
		let hi = times.length;
		while (lo < hi) {
			const mid = (lo + hi) >> 1;
			if (after ? times[mid] <= t : times[mid] < t) lo = mid + 1;
			else hi = mid;
		}
		return lo;
	}

	// Stops the planned sounds not started (those within MIN_AHEAD of their start play) and moves the plan back to the
	// first of them.
	cancel() {
		const now = this.context.currentTime;
		let from = null;
		for (const p of this.pending) {
			if (p.when > now + MIN_AHEAD) {
				stopNodes(p.nodes);
				if (from === null || p.i < from) from = p.i;
			} else {
				this.done = Math.max(this.done, p.t);
			}
		}
		this.pending = [];
		if (from !== null) this.next = Math.min(this.next, from);
	}

	// Plans again after the last sound started, or (none since the last reset) as a seek reset does.
	replan() {
		this.cancel();
		if (!this.times) return;
		if (isFinite(this.done)) this.next = this.firstAfter(this.done, true);
		else this.seekReset = true;
	}

	// checkStaticHitsound + postScoreEvent, every POLL_MS.
	plan() {
		const times = this.times;
		if (!times || !this.ready()) return;
		if (!this.clock.playing()) {
			// the resume plans them on its clock
			if (this.pending.length) this.cancel();
			this.under = null;
			return;
		}
		const now = this.clock.time();
		const speed = this.clock.speed();
		const ctxNow = this.context.currentTime;
		const window = this.real ? REAL_WINDOW : STATIC_WINDOW * speed;
		let skipPassed = false;
		if (this.seekReset) {
			this.seekReset = false;
			this.cancel();
			// the notes before now stay silent (a note within the window still sounds); realHitsounds: the deliveries from
			// now + the sound delay on
			this.next = this.firstAfter(this.real ? now + (this.settings.num('soundDelay') || 0) : now - window + (this.hitPoint() / PITCH_MAX) * speed);
			this.done = -Infinity;
			skipPassed = true;
		}
		const under = `${speed}|${this.real ? this.settings.num('soundDelay') || 0 : 0}`;
		const voice = this.clock.voice();
		if (under !== this.under || voice !== this.voice) {
			this.under = under;
			this.voice = voice;
			this.replan();
		}
		const keep = [];
		for (const p of this.pending) {
			if (p.when <= ctxNow + MIN_AHEAD) {
				this.done = Math.max(this.done, p.t);
				continue;
			}
			const w = this.clock.contextTimeAt(p.h);
			if (w !== null && Math.abs(w - p.when) <= MOVE_TOLERANCE) {
				keep.push(p);
				continue;
			}
			stopNodes(p.nodes);
			this.next = Math.min(this.next, p.i);
		}
		this.pending = keep;
		const horizon = ctxNow + (document.hidden ? LOOKAHEAD_HIDDEN : LOOKAHEAD);
		for (let i = this.next; i < times.length; i++) {
			if (this.pending.some(p => p.i === i)) {
				this.next = i + 1;
				continue;
			}
			const h = this.soundTime(i, speed);
			const when = this.clock.contextTimeAt(h);
			// the clock does not run on the context now (a hold): planned when it does
			if (when === null) break;
			if (when > horizon) break;
			this.next = i + 1;
			if (when >= ctxNow) {
				this.start(i, h, when, ctxNow, 0);
				continue;
			}
			// its time has passed (a late poll, a resume, a seek): the JS player's rules
			const late = now - h;
			if (late < window) {
				this.start(i, h, ctxNow, ctxNow, late);
			} else if (!this.real && !skipPassed) {
				skipPassed = true;
				this.start(i, h, ctxNow, ctxNow, late);
			} else {
				this.done = Math.max(this.done, times[i]);
			}
		}
	}

	// [buffer, game clip name]
	clipOf(i) {
		if (this.choice !== 'game') return [this.buffer, ''];
		const c = this.real ? {set: 'long', clip: this.realClips[i]} : this.sounds[i];
		const clip = this.game[c.set][c.clip];
		return [clip.buffer, clip.name];
	}

	// playSound at context time `when`.
	start(i, h, when, ctxNow, late) {
		const [buffer, clipName] = this.clipOf(i);
		if (!buffer) return;
		const node = this.context.createBufferSource();
		node.buffer = buffer;
		const s = this.real ? null : this.sounds[i];
		const nodes = [node];
		let out = this.gain;
		let stopAt = null;
		let badName = '';
		if (s) {
			const game = this.choice === 'game';
			const base = s.mult * this.level;
			node.playbackRate.value = s.pitch;
			const g = this.context.createGain();
			g.gain.value = base;
			g.connect(this.gain);
			out = g;
			// the hit's context time (a late sound starts whole, as in the JS player)
			const noteAt = when + this.hitPoint() / s.pitch;
			if (game && s.env) {
				// the before-cut volume per replay frame (one mixer update late), then a good cut's level from the delivery
				const at = t => this.clock.contextTimeAt(t);
				let first = true;
				for (let k = 0; k < s.env.t.length; k++) {
					const c = at(s.env.t[k]);
					if (c === null) continue;
					const v = base * s.env.v[k];
					if (first || c + SWAP_LATENCY <= when) {
						g.gain.setValueAtTime(v, Math.max(ctxNow, when));
						first = false;
					} else {
						g.gain.setValueAtTime(v, c + SWAP_LATENCY);
					}
				}
				if ((s.result === 1 || s.result === BAD) && isFinite(s.delivered)) {
					const c = at(s.delivered);
					if (c !== null) g.gain.setValueAtTime(base, Math.max(ctxNow, c + SWAP_LATENCY));
				}
			} else if (s.result === MISS) {
				const length = (buffer.duration - this.hitPoint()) / s.pitch;
				if (length > 0.01) {
					try {
						g.gain.setValueCurveAtTime(missCurve(length).map(v => v * base), Math.max(noteAt, ctxNow), length);
					} catch (e) {}
				}
			}
			if (s.result === BAD && isFinite(s.delivered)) {
				const at = this.clock.contextTimeAt(s.delivered);
				if (at !== null) {
					if (this.settings.get('badCutSound') === 'game') {
						// the hit stops, a BadCut clip starts at the sound's pitch
						const swap = Math.max(at + SWAP_LATENCY, ctxNow);
						stopAt = Math.max(swap, when);
						if (s.bad >= 0 && this.game) {
							const clip = this.game.bad[s.bad];
							const b = this.context.createBufferSource();
							b.buffer = clip.buffer;
							b.playbackRate.value = s.pitch;
							const bg = this.context.createGain();
							bg.gain.value = BAD_GAIN * GAME_GAIN;
							b.connect(bg);
							bg.connect(this.gain);
							b.start(swap);
							b.onended = () => (b.disconnect(), bg.disconnect());
							nodes.push(b);
							badName = clip.name;
						}
					} else {
						stopAt = Math.max(at, when);
					}
				}
			}
			node.onended = () => g.disconnect();
		} else if (this.level !== 1) {
			const g = this.context.createGain();
			g.gain.value = this.level;
			g.connect(this.gain);
			out = g;
		}
		node.connect(out);
		// realHitsounds: the hit REAL_LEAD after `when` (a hit nearer the file's start starts the sound later)
		let at = when;
		let offset = 0;
		if (this.real) {
			offset = this.hitPoint() - REAL_LEAD;
			if (offset < 0) {
				at = when - offset;
				offset = 0;
			}
		}
		node.start(at, offset);
		// stop() only after start()
		if (stopAt !== null) node.stop(stopAt);
		if (!s) node.onended = () => (node.disconnect(), out !== this.gain && out.disconnect());
		const t = this.times[i];
		if (when > ctxNow + MIN_AHEAD) this.pending.push({i, t, h, when, nodes: out !== this.gain ? nodes.concat([out]) : nodes});
		else this.done = Math.max(this.done, t);
		this.log.push([i, +h.toFixed(4), +when.toFixed(5), +ctxNow.toFixed(5), +late.toFixed(4), this.real, s ? +s.pitch.toFixed(4) : 1, s ? s.mult : 1, clipName, badName]);
		if (this.log.length > LOG_SIZE) this.log.shift();
	}
}
