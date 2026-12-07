// The volume settings as the bar's popover and the Audio tab show them: the master, the music's and hit sounds' parts of
// it, the sound delay and the popover's Simple | Mixer switch. The song follows the effective levels on every change.
// The rules are the boot package's (passed in: the server renders the start's view without them).
import {VOLUME_KEYS, volumeLevels, type VolumeKey, type VolumeRules} from '../../app/volume.ts';
import type {VolumeMute} from '../../app/pkg-boot/bsr_boot_web.js';
import type {ChromeSettings} from './types.ts';

// the levels with the bar's icon and the rows' labels
export interface VolumeView {
	master: number;
	music: number;
	hits: number;
	icon: string;
	labels: Record<VolumeKey, string>;
	// the sound delay's
	delayLabel: string;
}

export class Volume {
	master = $state(0);
	music = $state(0);
	hits = $state(0);
	icon = $state('');
	labels = $state<Record<VolumeKey, string>>({volume: '', musicMix: '', hitSoundMix: ''});
	delay = $state(0);
	mixed = $state(false);
	// the levels a map's settings request holds (src/app/map-settings.ts): a tag on the row, locked
	marks = $state<Partial<Record<VolumeKey, {tag: string; title: string; lock: boolean}>>>({});

	readonly delayLabel = $derived.by(() => (this.#rules ? this.#rules.delay_label(this.delay) : this.#serverDelayLabel));
	readonly values: Record<VolumeKey, number> = $derived({volume: this.master, musicMix: this.music, hitSoundMix: this.hits});

	readonly #settings: ChromeSettings;
	readonly #setVolume: (song: number) => void;
	readonly #rules: VolumeRules | null;
	// the master before M muted it
	readonly #mute: VolumeMute | null;
	readonly #serverDelayLabel: string;

	// setVolume(song level): the song's volume; `rules` null: `view` only (the server's)
	constructor(settings: ChromeSettings, setVolume: (song: number) => void, rules: VolumeRules | null, view: VolumeView | null = null) {
		this.#settings = settings;
		this.#setVolume = setVolume;
		this.#rules = rules;
		this.#serverDelayLabel = view ? view.delayLabel : '';
		this.#mute = rules && new rules.VolumeMute();
		settings.onChange((s, key) => {
			if (key === null || (VOLUME_KEYS as readonly string[]).includes(key)) this.#show();
		});
		this.setDelay(settings.get('soundDelay') as string);
		this.mixed = !!settings.get('volumeMixed');
		// an imported settings file
		settings.onChange((s, key) => {
			if (key !== null) return;
			this.mixed = !!settings.get('volumeMixed');
			this.delay = parseFloat(String(settings.get('soundDelay'))) || 0;
		});
		if (view) this.#showView(view);
		else this.#show();
	}

	#showView(view: Omit<VolumeView, 'delayLabel'>) {
		this.master = view.master;
		this.music = view.music;
		this.hits = view.hits;
		this.icon = view.icon;
		this.labels = view.labels;
	}

	#show() {
		const rules = this.#rules;
		if (!rules) return;
		const v = volumeLevels(rules, key => this.#settings.get(key));
		this.#showView({
			master: v.master,
			music: v.music,
			hits: v.hits,
			icon: rules.volume_icon(v.master),
			labels: {volume: rules.volume_label(v.master), musicMix: rules.volume_label(v.music), hitSoundMix: rules.volume_label(v.hits)},
		});
		this.#setVolume(v.song);
	}

	// stored as a range stores it: a string
	set(key: VolumeKey, v: number): void {
		this.#settings.settings[key] = this.#rules!.stored_volume(v);
		this.#settings.sync(key);
	}

	// the wheel over a popover slider (unless a map's request holds it)
	wheel(key: VolumeKey, up: boolean): void {
		this.set(key, this.#rules!.step_volume(this.values[key], up, false));
	}

	setDelay(value: number | string): void {
		const v = parseFloat(String(value)) || 0;
		this.#settings.set('soundDelay', v);
		this.delay = v;
	}

	setMixed(on: boolean): void {
		this.#settings.set('volumeMixed', on);
		this.mixed = on;
	}

	// ↑ / ↓: the master; the new level
	step(up: boolean, fine: boolean): number {
		const v = this.#rules!.step_volume(this.master, up, fine);
		this.set('volume', v);
		return v;
	}

	// M: true when it muted
	toggleMute(): boolean {
		this.set('volume', this.#mute!.toggle(this.master));
		return this.#mute!.muted;
	}
}
