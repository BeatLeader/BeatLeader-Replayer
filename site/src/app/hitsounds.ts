// Hit sounds: the game's cut sounds (NoteCutSoundEffectManager / NoteCutSoundEffect, under BeatLeader's replayer) with
// the JS player's options (the sound choice, a custom upload, realHitsounds). The plan is crates/bsr-shell-play's hitplan
// in the engine package (each sound's pitch and clips, the miss fade, the windows, realHitsounds' timing); here the
// WebAudio scheduler.
// - static (the game's): Player.cut_sounds' sounds. Each plays at its pitch and starts hit / pitch before its note, so
//   its hit lands on the note time. The game's clips: the before-cut volume of NoteCutSoundEffect.OnLateUpdate
//   (Player.cut_sound_envelopes) and a good cut's level from BeatLeader's delivery on. Other sounds: full level until the
//   cut; a miss fades after the note time. A bad cut: 'none' stops the sound at the delivery; 'game' swaps it there for
//   a BadCut clip.
// - realHitsounds (the JS player's option): a sound per good / bad cut the scene delivers, its hit a fixed lead after it.
// A 10 ms interval (it keeps running in a hidden tab, which gets no animation frames) starts every sound due within the
// lookahead at its exact context time from the song clock; a sound not started yet is re-planned when the clock moves
// under it. Passed sounds follow the JS player's rules (a window; a seek silences the notes before it). The song's
// AudioContext is shared (a second one's constructor blocks the main thread 85-310 ms).
// The sounds and the output gain are read at construction, which may come before the engine package is initialized
// (the compositor's); the engine is asked once a session's sounds are planned.

import {hit_miss_curve, hit_plan_real, hit_plan_static, hit_real_start, hit_sound_rules, type HitSoundRules} from './pkg/bsr_web.js';
import {decodeAudio} from './song.ts';
import {inflateAll} from './pack.ts';
import {dataUrl} from './net.ts';
import DATA from '../../../shared/data.json' with {type: 'json'};
import * as boot from './boot-pkg.ts';
import {volumeLevels} from './volume.ts';

// NoteCutSoundEffectManager._audioSamplesBeatAlignOffset: the hit of the game's clips (and of custom sounds made for
// the game)
const HIT = 0.185;
// hit: the attack as the game's clips have it (the first sample reaching -20 dB of the peak, s); db: the gain giving the
// Click's loudness as browsers play it (BS.1770 momentary maximum over playback rates 0.9-1.2). hitplan::SOUNDS has them
// for the app.
const SOUNDS: Record<string, {url: string; hit: number; db: number}> = {
	click: {url: 'assets/sounds/defaulthitsound.ogg', hit: 0.17993, db: 0},
	'attack-snap': {url: 'assets/sounds/attack-snap.ogg', hit: 0.18002, db: 12.14},
	'ios-keyboard-click': {url: 'assets/sounds/ios-keyboard-click.ogg', hit: 0.18125, db: 9.59},
	'phonk-cowbell': {url: 'assets/sounds/phonk-cowbell.ogg', hit: 0.00009, db: 7.49},
	'quiet-hihat': {url: 'assets/sounds/quiet-hihat.ogg', hit: 0.18043, db: 15.59},
	tick: {url: 'assets/sounds/tick.ogg', hit: 0.18007, db: 34.84},
	'tongue-click': {url: 'assets/sounds/tongue-click.ogg', hit: 0.17921, db: 9.41},
};
// the game's clips over the Click's level (matches the recorded game's hit / music balance)
const GAME_GAIN = 1;
// beat-hit-sound.js setVolume
const GAIN = 0.3;
const POLL_MS = 10;
// s of real time planned ahead; Chrome may fire a hidden tab's timers only once a second when no audio is heard
const LOOKAHEAD = 0.3;
const LOOKAHEAD_HIDDEN = 1.6;
const MOVE_TOLERANCE = 0.0002;
// a sound this close to its start is left alone (the audio thread may be rendering it already)
const MIN_AHEAD = 0.015;
// diagnostics: the last sounds started
const LOG_SIZE = 400;

// hit_plan_static's floats per sound and their places
const PLANNED = 9;
const TIME = 0;
const LEAD = 1;
const PITCH = 2;
const MULTIPLIER = 3;
const SHORT = 4;
const RESULT = 5;
const DELIVERED = 6;
const CLIP = 7;
const BAD_CLIP = 8;
// results
const GOOD = 1;
const BAD = 2;
const MISS = 3;

export interface HitSoundsPlayer {
	cut_sounds(): Float32Array | undefined;
	hit_times(real: boolean): Float32Array | undefined;
	cut_sound_envelopes(): Float32Array | undefined;
}

interface HitSoundsSettings {
	settings: Record<string, unknown>;
	get(key: string): unknown;
	set(key: string, value: unknown): void;
	num(key: string): number;
	onChange(listener: (settings: unknown, key: string | null) => void): void;
}

// The song clock: the music's song time (no sound delay), its speed, whether it plays, the context time the music
// reaches a song time at (null while the clock does not run on the context), its voice (a switch re-plans).
export interface HitSoundsClock {
	time(): number;
	speed(): number;
	playing(): boolean;
	contextTimeAt(songTime: number): number | null;
	voice(): unknown;
}

interface Clip {
	name: string;
	buffer: AudioBuffer;
}

type GameClips = Record<'long' | 'short' | 'bad', Clip[]>;

// the game's before-cut volume per replay frame (song times)
interface Envelope {
	t: Float32Array;
	v: Float32Array;
}

interface Pending {
	i: number;
	t: number;
	h: number;
	when: number;
	nodes: AudioNode[];
}

const $ = (id: string) => document.getElementById(id);

function base64ToBytes(text: string): Uint8Array {
	const s = atob(text);
	const out = new Uint8Array(s.length);
	for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
	return out;
}

function bytesToBase64(bytes: Uint8Array): string {
	let s = '';
	for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	return btoa(s);
}

function stopNodes(nodes: AudioNode[]) {
	for (const node of nodes) {
		try {
			(node as AudioScheduledSourceNode).stop?.();
		} catch (e) {}
		node.disconnect();
	}
}

// The game's clips (gameclips.bssfx.gz): b"BSSFX1\0\0", u32 header length, the JSON header, the int16 samples.
function parseClips(context: BaseAudioContext, bytes: Uint8Array): GameClips {
	const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	const magic = String.fromCharCode(...bytes.subarray(0, 6));
	if (magic !== 'BSSFX1') throw new Error('not a game clips file');
	const n = view.getUint32(8, true);
	const header: {rate: number; clips: {name: string; set: keyof GameClips; samples: number; offset: number}[]} = JSON.parse(new TextDecoder().decode(bytes.subarray(12, 12 + n)));
	const base = 12 + n;
	const sets: GameClips = {long: [], short: [], bad: []};
	for (const c of header.clips) {
		const buffer = context.createBuffer(1, c.samples, header.rate);
		const ch = buffer.getChannelData(0);
		for (let k = 0; k < c.samples; k++) ch[k] = view.getInt16(base + c.offset + 2 * k, true) / 32768;
		sets[c.set].push({name: c.name, buffer});
	}
	return sets;
}

// Per sound: the count of frames, then (time, volume) per frame.
function readEnvelopes(e: Float32Array, n: number): (Envelope | null)[] {
	const envelopes: (Envelope | null)[] = new Array(n).fill(null);
	let at = 0;
	for (let i = 0; i < n && at < e.length; i++) {
		const m = e[at++];
		if (m > 0) {
			const env = {t: new Float32Array(m), v: new Float32Array(m)};
			for (let k = 0; k < m; k++) {
				env.t[k] = e[at + 2 * k];
				env.v[k] = e[at + 2 * k + 1];
			}
			envelopes[i] = env;
		}
		at += 2 * m;
	}
	return envelopes;
}

export class HitSounds {
	readonly player: HitSoundsPlayer;
	readonly settings: HitSoundsSettings;
	readonly context: AudioContext;
	readonly clock: HitSoundsClock;
	readonly gain: GainNode;
	// diagnostics: [i, h, when, ctxNow, late, real, pitch, multiplier, clip, bad clip] per sound started
	readonly log: unknown[][] = [];
	#choice = 'click';
	#buffer: AudioBuffer | null = null;
	// the sound's hit (s into its file) and level
	#hit = SOUNDS.click.hit;
	#level = 1;
	#rules: HitSoundRules | null = null;
	#bufferSerial = 0;
	#game: GameClips | null = null;
	#gameLoad: Promise<GameClips | null> | null = null;
	// note times (static) or deliveries (realHitsounds)
	#times: Float32Array | null = null;
	// static: hit_plan_static's; realHitsounds: the long-set clip per delivery
	#plan: Float64Array | null = null;
	#envelopes: (Envelope | null)[] = [];
	#realClips: Uint32Array | null = null;
	#real = false;
	#timesKey: unknown = '';
	// pending: planned, not started; done: the `times` entry of the last sound started or skipped (a re-plan resumes
	// after it)
	#next = 0;
	#pending: Pending[] = [];
	#done = -Infinity;
	// speed | sound delay the plan was made under
	#under: string | null = null;
	#voice: unknown = null;
	#seekReset = true;

	constructor(player: HitSoundsPlayer, settings: HitSoundsSettings, context: AudioContext, clock: HitSoundsClock) {
		this.player = player;
		this.settings = settings;
		this.context = context;
		this.clock = clock;
		this.gain = context.createGain();
		this.gain.connect(context.destination);
		const volume = () => (settings.get('lightshowMode') === 'full-lightshow' ? 0 : volumeLevels(boot, k => settings.get(k)).hit);
		this.setVolume(volume());
		settings.onChange((_, key) => {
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

	setVolume(v: number) {
		this.gain.gain.value = v * GAIN;
	}

	loadGame(): Promise<GameClips | null> {
		this.#gameLoad ??= inflateAll(dataUrl(DATA.sfx))
			.then((bytes: Uint8Array) => (this.#game = parseClips(this.context, bytes)))
			.catch((e: unknown) => {
				console.warn('game clips', e);
				this.#gameLoad = null;
				return null;
			});
		return this.#gameLoad;
	}

	// A custom choice without a stored file plays nothing until one is chosen.
	async refreshBuffer() {
		const choice = (this.settings.get('hitSoundChoice') as string) || 'click';
		const custom = this.settings.get('hitSound') as string;
		const serial = ++this.#bufferSerial;
		try {
			let buffer: AudioBuffer | null = null;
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
			if (serial === this.#bufferSerial) {
				this.#choice = choice;
				this.#buffer = buffer;
				this.#hit = hit;
				this.#level = level;
				this.refreshTimes(true);
			}
		} catch (e) {
			console.warn('hit sound', e);
			// an undecodable custom sound is dropped (the choice stays: the picker asks for another)
			if (choice === 'custom' && custom && serial === this.#bufferSerial) this.settings.set('hitSound', '');
		}
	}

	// Choosing 'custom' without a stored file opens the file dialog; a cancelled one goes back to the previous choice.
	// The elements are the settings panel island's (its customHitSound special).
	setupPicker() {
		const select = $('hitSoundChoice');
		const row = $('customHitSoundRow');
		const button = $('hitsoundsButton');
		const picker = $('hitSoundPicker') as HTMLInputElement | null;
		if (!select || !row || !button || !picker) return;
		let previous = (this.settings.get('hitSoundChoice') as string) || 'click';
		const show = () => {
			const name = (this.settings.get('hitsoundName') as string) || '';
			button.textContent = name.length && this.settings.get('hitSound') ? name : 'Choose file';
			row.style.display = this.settings.get('hitSoundChoice') === 'custom' ? '' : 'none';
		};
		button.addEventListener('click', () => picker.click());
		picker.addEventListener('cancel', () => {
			if (!this.settings.get('hitSound') && this.settings.get('hitSoundChoice') === 'custom') {
				this.settings.set('hitSoundChoice', previous);
				show();
			}
		});
		picker.addEventListener('input', async () => {
			const file = picker.files && picker.files[0];
			picker.value = '';
			if (!file) return;
			const bytes = new Uint8Array(await file.arrayBuffer());
			this.settings.settings.hitsoundName = file.name;
			this.settings.set('hitSound', bytesToBase64(bytes));
			show();
		});
		// the settings panel island has the choice in the settings before this listener runs
		select.addEventListener('change', () => {
			const choice = this.settings.get('hitSoundChoice') as string;
			if (choice === 'custom' && !this.settings.get('hitSound')) picker.click();
			if (choice !== 'custom') previous = choice;
			show();
		});
		show();
	}

	reset() {
		this.#cancel();
		this.#times = null;
		this.#plan = null;
		this.#realClips = null;
		this.#timesKey = '';
		this.#next = 0;
		this.#done = -Infinity;
		this.#seekReset = true;
	}

	// `key`: frames received (a streamed replay's deliveries grow with its frames).
	refreshTimes(force: boolean, key: unknown = this.#timesKey) {
		const real = !!this.settings.get('realHitsounds');
		if (!force && real === this.#real && key === this.#timesKey && this.#times) return;
		const changed = real !== this.#real || !this.#times;
		this.#real = real;
		this.#timesKey = key;
		const game = this.#choice === 'game';
		// the guarded player answers undefined once the device is lost
		const fresh = real ? this.player.hit_times(true) : this.player.cut_sounds();
		if (!fresh) {
			this.#times = null;
			return;
		}
		if (real) {
			this.#times = fresh;
			this.#plan = null;
			// the game's long set, picked per delivery in order
			this.#realClips = hit_plan_real(fresh);
		} else {
			const plan = hit_plan_static(fresh, this.#hit, game, this.settings.get('badCutSound') === 'game');
			const n = plan.length / PLANNED;
			this.#times = Float32Array.from({length: n}, (_, i) => plan[i * PLANNED + TIME]);
			this.#plan = plan;
			this.#envelopes = game ? readEnvelopes(this.player.cut_sound_envelopes() ?? new Float32Array(0), n) : [];
			this.#realClips = null;
		}
		this.#replan();
		if (changed) this.resync();
	}

	// beatSeekReset (a seek or restart): the notes passed before it stay silent.
	resync() {
		this.#seekReset = true;
	}

	// the engine's rules, asked once a session's sounds play
	#ruleSet(): HitSoundRules {
		this.#rules ??= hit_sound_rules();
		return this.#rules;
	}

	#ready(): boolean {
		const badGame = this.settings.get('badCutSound') === 'game';
		if ((this.#choice === 'game' || badGame) && !this.#game) return false;
		return this.#choice === 'game' || !!this.#buffer;
	}

	#soundDelay(): number {
		return this.settings.num('soundDelay') || 0;
	}

	// The music's song time sound i starts at.
	#soundTime(i: number, speed: number): number {
		const t = this.#times![i];
		return this.#real ? t - this.#soundDelay() : t - this.#plan![i * PLANNED + LEAD] * speed;
	}

	// The first entry of `times` at or after `t` (strictly after when `after`).
	#firstAfter(t: number, after = false): number {
		const times = this.#times!;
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
	#cancel() {
		const now = this.context.currentTime;
		let from: number | null = null;
		for (const p of this.#pending) {
			if (p.when > now + MIN_AHEAD) {
				stopNodes(p.nodes);
				if (from === null || p.i < from) from = p.i;
			} else {
				this.#done = Math.max(this.#done, p.t);
			}
		}
		this.#pending = [];
		if (from !== null) this.#next = Math.min(this.#next, from);
	}

	// Plans again after the last sound started, or (none since the last reset) as a seek reset does.
	#replan() {
		this.#cancel();
		if (!this.#times) return;
		if (isFinite(this.#done)) this.#next = this.#firstAfter(this.#done, true);
		else this.#seekReset = true;
	}

	// checkStaticHitsound + postScoreEvent, every POLL_MS.
	plan() {
		const times = this.#times;
		if (!times || !this.#ready()) return;
		if (!this.clock.playing()) {
			// the resume plans them on its clock
			if (this.#pending.length) this.#cancel();
			this.#under = null;
			return;
		}
		const now = this.clock.time();
		const speed = this.clock.speed();
		const ctxNow = this.context.currentTime;
		const rules = this.#ruleSet();
		const window = this.#real ? rules.real_window : rules.static_window * speed;
		let skipPassed = false;
		if (this.#seekReset) {
			this.#seekReset = false;
			this.#cancel();
			// the notes before now stay silent (a note within the window still sounds); realHitsounds: the deliveries from
			// now + the sound delay on
			this.#next = this.#firstAfter(this.#real ? now + this.#soundDelay() : now - window + (this.#hit / rules.pitch_max) * speed);
			this.#done = -Infinity;
			skipPassed = true;
		}
		const under = `${speed}|${this.#real ? this.#soundDelay() : 0}`;
		const voice = this.clock.voice();
		if (under !== this.#under || voice !== this.#voice) {
			this.#under = under;
			this.#voice = voice;
			this.#replan();
		}
		const keep: Pending[] = [];
		for (const p of this.#pending) {
			if (p.when <= ctxNow + MIN_AHEAD) {
				this.#done = Math.max(this.#done, p.t);
				continue;
			}
			const w = this.clock.contextTimeAt(p.h);
			if (w !== null && Math.abs(w - p.when) <= MOVE_TOLERANCE) {
				keep.push(p);
				continue;
			}
			stopNodes(p.nodes);
			this.#next = Math.min(this.#next, p.i);
		}
		this.#pending = keep;
		const horizon = ctxNow + (document.hidden ? LOOKAHEAD_HIDDEN : LOOKAHEAD);
		for (let i = this.#next; i < times.length; i++) {
			if (this.#pending.some(p => p.i === i)) {
				this.#next = i + 1;
				continue;
			}
			const h = this.#soundTime(i, speed);
			const when = this.clock.contextTimeAt(h);
			// the clock does not run on the context now (a hold): planned when it does
			if (when === null) break;
			if (when > horizon) break;
			this.#next = i + 1;
			if (when >= ctxNow) {
				this.#start(i, h, when, ctxNow, 0);
				continue;
			}
			// its time has passed (a late poll, a resume, a seek): the JS player's rules
			const late = now - h;
			if (late < window) {
				this.#start(i, h, ctxNow, ctxNow, late);
			} else if (!this.#real && !skipPassed) {
				skipPassed = true;
				this.#start(i, h, ctxNow, ctxNow, late);
			} else {
				this.#done = Math.max(this.#done, times[i]);
			}
		}
	}

	// [buffer, game clip name]
	#clipOf(i: number): [AudioBuffer | null, string] {
		if (this.#choice !== 'game') return [this.#buffer, ''];
		const clip = this.#real ? this.#game!.long[this.#realClips![i]] : this.#game![this.#plan![i * PLANNED + SHORT] ? 'short' : 'long'][this.#plan![i * PLANNED + CLIP]];
		return [clip.buffer, clip.name];
	}

	// playSound at context time `when`.
	#start(i: number, h: number, when: number, ctxNow: number, late: number) {
		const [buffer, clipName] = this.#clipOf(i);
		if (!buffer) return;
		const node = this.context.createBufferSource();
		node.buffer = buffer;
		const s = this.#real ? null : this.#plan!.subarray(i * PLANNED, (i + 1) * PLANNED);
		const nodes: AudioNode[] = [node];
		let out: AudioNode = this.gain;
		let stopAt: number | null = null;
		let badName = '';
		if (s) {
			const {swap_latency: swapLatency, bad_gain: badGain} = this.#ruleSet();
			const game = this.#choice === 'game';
			const base = s[MULTIPLIER] * this.#level;
			const pitch = s[PITCH];
			const result = s[RESULT];
			const delivered = s[DELIVERED];
			node.playbackRate.value = pitch;
			const g = this.context.createGain();
			g.gain.value = base;
			g.connect(this.gain);
			out = g;
			// the hit's context time (a late sound starts whole, as in the JS player)
			const noteAt = when + s[LEAD];
			const env = this.#envelopes[i];
			if (game && env) {
				// the before-cut volume per replay frame (one mixer update late), then a good cut's level from the delivery
				let first = true;
				for (let k = 0; k < env.t.length; k++) {
					const c = this.clock.contextTimeAt(env.t[k]);
					if (c === null) continue;
					const v = base * env.v[k];
					if (first || c + swapLatency <= when) {
						g.gain.setValueAtTime(v, Math.max(ctxNow, when));
						first = false;
					} else {
						g.gain.setValueAtTime(v, c + swapLatency);
					}
				}
				if ((result === GOOD || result === BAD) && isFinite(delivered)) {
					const c = this.clock.contextTimeAt(delivered);
					if (c !== null) g.gain.setValueAtTime(base, Math.max(ctxNow, c + swapLatency));
				}
			} else if (result === MISS) {
				const length = (buffer.duration - this.#hit) / pitch;
				if (length > 0.01) {
					try {
						g.gain.setValueCurveAtTime(hit_miss_curve(length).map(v => v * base), Math.max(noteAt, ctxNow), length);
					} catch (e) {}
				}
			}
			if (result === BAD && isFinite(delivered)) {
				const at = this.clock.contextTimeAt(delivered);
				if (at !== null) {
					if (this.settings.get('badCutSound') === 'game') {
						// the hit stops, a BadCut clip starts at the sound's pitch
						const swap = Math.max(at + swapLatency, ctxNow);
						stopAt = Math.max(swap, when);
						const badClip = s[BAD_CLIP];
						if (badClip >= 0 && this.#game) {
							const clip = this.#game.bad[badClip];
							const b = this.context.createBufferSource();
							b.buffer = clip.buffer;
							b.playbackRate.value = pitch;
							const bg = this.context.createGain();
							bg.gain.value = badGain;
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
		} else if (this.#level !== 1) {
			const g = this.context.createGain();
			g.gain.value = this.#level;
			g.connect(this.gain);
			out = g;
		}
		node.connect(out);
		// realHitsounds: the hit a fixed lead after `when` (a hit nearer the file's start starts the sound later)
		let at = when;
		let offset = 0;
		if (this.#real) {
			const [delay, fileOffset] = hit_real_start(this.#hit);
			at = when + delay;
			offset = fileOffset;
		}
		node.start(at, offset);
		// stop() only after start()
		if (stopAt !== null) node.stop(stopAt);
		if (!s) node.onended = () => (node.disconnect(), out !== this.gain && out.disconnect());
		const t = this.#times![i];
		if (when > ctxNow + MIN_AHEAD) this.#pending.push({i, t, h, when, nodes: out !== this.gain ? nodes.concat([out]) : nodes});
		else this.#done = Math.max(this.#done, t);
		this.log.push([i, +h.toFixed(4), +when.toFixed(5), +ctxNow.toFixed(5), +late.toFixed(4), this.#real, s ? +s[PITCH].toFixed(4) : 1, s ? s[MULTIPLIER] : 1, clipName, badName]);
		if (this.log.length > LOG_SIZE) this.log.shift();
	}
}
