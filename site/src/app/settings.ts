// Settings, stored as the JS player stores them (localStorage 'settings', one JSON object, its keys and defaults, its
// settings files) plus the game's options a replay viewer can apply: crates/bsr-shell-core's settings through the boot
// package (./boot-pkg.ts), the native app's too.
// Layers: `user` (the stored config, the only one saved), over it an applied map settings request, over both the page's
// own values (GAME_SETTINGS in the game's view, the object switches and the URL's view: never saved). `settings` is the
// effective object every module reads; a write to it lands in its key's layer (absorb()).
import * as boot from './boot-pkg.ts';

export type Values = Record<string, unknown>;
export type Listener = (settings: Values, key: string | null) => void;

export interface MapRequest {
	values: Values;
	sources: Record<string, string>;
}

interface MapLayer extends MapRequest {
	applied: boolean;
}

// How the effective object changes: its keys in their new order, the values that change.
interface Difference {
	keys: string[];
	set: [string, unknown][];
}

const TABLES: {game: Values; unsupported: Record<string, string>} = JSON.parse(boot.settings_tables());

// The game's view for comparisons with game captures and benchmarks (a stored choice must not change a comparison):
// applied over the stored settings for the page's life, never saved.
export const GAME_SETTINGS: Values = TABLES.game;

// Settings without a feature yet: what each needs (their inputs are disabled with it as the tooltip).
export const UNSUPPORTED: Record<string, string> = TABLES.unsupported;

// the Back view shows by default on a page wider than a phone's
const wide = () => typeof document !== 'undefined' && (document.body?.clientWidth || 0) > 600;

// A fresh copy.
export function defaults(): Values {
	return JSON.parse(boot.settings_defaults(wide()));
}

// A range's value as its label shows it.
export function rangeLabel(key: string, value: unknown): string {
	return String(value) + boot.setting_unit(key);
}

export class Settings {
	// the effective values; always the same object: modules keep `settings.settings`
	readonly settings: Values = {};
	readonly #layers: boot.SettingsStore;
	readonly #listeners: Listener[] = [];
	readonly #layerListeners: ((settings: Settings) => void)[] = [];

	constructor(page: Values = {}) {
		let stored: string | null = null;
		try {
			stored = localStorage.getItem('settings');
		} catch {}
		this.#layers = new boot.SettingsStore(stored ?? undefined, JSON.stringify(page), wide());
		Object.assign(this.settings, JSON.parse(this.#layers.effective()));
	}

	// the stored config
	get user(): Values {
		return JSON.parse(this.#layers.user());
	}

	// values for this page only, over every other layer and never saved
	get page(): Values {
		return JSON.parse(this.#layers.page());
	}

	// a map's settings request
	get map(): MapLayer | null {
		return JSON.parse(this.#layers.map());
	}

	get(key: string): unknown {
		return this.settings[key];
	}

	userValue(key: string): unknown {
		const value = this.#layers.user_value(key);
		return value === undefined ? undefined : JSON.parse(value);
	}

	// Ranges store their input's string value, as the JS player does.
	num(key: string): number {
		return parseFloat(this.settings[key] as string);
	}

	onChange(listener: Listener) {
		this.#listeners.push(listener);
	}

	// listener(settings) after a map's request is set, applied or reverted.
	onLayers(listener: (settings: Settings) => void) {
		this.#layerListeners.push(listener);
	}

	// The listeners go (a compositor player's store, disposed).
	clearListeners() {
		this.#listeners.length = 0;
		this.#layerListeners.length = 0;
	}

	set(key: string, value: unknown) {
		this.settings[key] = value;
		this.sync(key);
	}

	sync(key: string | null = null) {
		this.absorb();
		this.save();
		this.#listeners.forEach(fn => fn(this.settings, key));
	}

	save() {
		try {
			localStorage.setItem('settings', this.#layers.stored_text());
		} catch {}
	}

	compose() {
		this.#apply(this.#layers.compose(this.#effective()));
	}

	// Writes to the effective object land in their key's layer. A key an applied map request holds keeps the map's value;
	// the write becomes the user's, shown once the request is reverted.
	absorb() {
		const reverted: [string, unknown][] = JSON.parse(this.#layers.absorb(this.#effective()));
		for (const [key, value] of reverted) this.settings[key] = value;
	}

	// Notifies each changed key's listeners as a change by hand. Returns the changed keys.
	relayer(): string[] {
		return this.#relayered(this.#layers.relayer(this.#effective()));
	}

	setMap(request: MapRequest | null, applied: boolean): string[] {
		return this.#relayered(this.#layers.set_map(this.#effective(), request ? JSON.stringify(request) : undefined, !!applied));
	}

	applyMap(on: boolean): string[] {
		const difference = this.#layers.apply_map(this.#effective(), !!on);
		return difference === undefined ? [] : this.#relayered(difference);
	}

	// Whose value a key shows: 'page', 'map' (an applied request) or null (the user's).
	holder(key: string): 'page' | 'map' | null {
		return (this.#layers.holder(key) as 'page' | 'map' | undefined) ?? null;
	}

	// Embedded settings are a page layer. They notify the same consumers as UI changes without saving preferences.
	setPage(values: Values): string[] {
		return this.#relayered(this.#layers.set_page(this.#effective(), JSON.stringify(values)));
	}

	// The page layer replaced by an embedder's settings (a compositor player's).
	replacePage(values: Values): string[] {
		return this.#relayered(this.#layers.replace_page(this.#effective(), JSON.stringify(values)));
	}

	// The user's values back at the defaults, unsaved (a compositor player's: the viewer's own settings stay out).
	resetUser() {
		this.#apply(this.#layers.reset_user(this.#effective(), wide()));
	}

	// Whether an embedder's configuration set the key (setPage).
	configured(key: string): boolean {
		return this.#layers.configured(key);
	}

	// An iframe's `loop` / `autoplay` params override unless the page configuration explicitly supplied one.
	shouldLoopReplays(): boolean {
		return this.#layers.frame_switch(true, !!this.settings.loopReplays, ...Settings.#frame('loop'));
	}

	shouldAutoplayOnLoad(): boolean {
		return this.#layers.frame_switch(false, !!this.settings.autoplayOnLoad, ...Settings.#frame('autoplay'));
	}

	static #frame(name: string): [boolean, string | undefined] {
		const inFrame = window.location !== window.parent.location;
		return [inFrame, inFrame ? (new URLSearchParams(location.search).get(name) ?? undefined) : undefined];
	}

	// The user's own values only (no map's or page's).
	exportFile() {
		const blob = new Blob([this.#layers.export_text()], {type: 'application/json'});
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = 'web-replays-settings.json';
		document.body.appendChild(a);
		a.click();
		document.body.removeChild(a);
		URL.revokeObjectURL(url);
	}

	importText(text: string) {
		const answer: {alert?: string; difference?: Difference; error?: string} = JSON.parse(this.#layers.import_text(this.#effective(), text, wide()));
		if (answer.error !== undefined) throw new Error(answer.error);
		if (answer.difference) {
			this.#apply(answer.difference);
			this.save();
			this.#listeners.forEach(fn => fn(this.settings, null));
		}
		alert(answer.alert);
	}

	#effective(): string {
		return JSON.stringify(this.settings);
	}

	// The effective object follows the layers: a value that does not change keeps its object.
	#apply(text: string | Difference) {
		const difference: Difference = typeof text === 'string' ? JSON.parse(text) : text;
		const e = this.settings;
		const set = new Map(difference.set);
		const keys = Object.keys(e);
		let same = 0;
		while (same < keys.length && keys[same] === difference.keys[same]) same++;
		if (same < keys.length || keys.length !== difference.keys.length) {
			const kept: Values = {...e};
			for (const key of keys.slice(same)) delete e[key];
			for (const key of difference.keys.slice(same)) e[key] = set.has(key) ? set.get(key) : kept[key];
		}
		for (const [key, value] of set) e[key] = value;
	}

	#relayered(text: string): string[] {
		const difference: Difference = JSON.parse(text);
		this.#apply(difference);
		const changed = difference.set.map(([key]) => key);
		changed.forEach(key => this.#listeners.forEach(fn => fn(this.settings, key)));
		this.#layerListeners.forEach(fn => fn(this));
		return changed;
	}
}
