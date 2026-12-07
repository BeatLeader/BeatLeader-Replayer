// The Colors tab: the game's color override (ColorSchemesSettings: All / Notes only, the scheme editor), the JS
// player's own colors (background-event colors, bombs, the page background, the TD trail colors) and the replay
// player's BeatLeader profile scheme. Chroma's per-object and per-event colors still win over all of them. The colors
// the player gets are crates/bsr-shell-play's (./viewer.ts's shell); here the tab's inputs, the presets and the profile.
// With "Apply player's settings" every profile key the player set wins over the map's and the viewer's colors (never
// in the game's view). Profile edits apply to the replay playing only, unless the logged-in viewer watches their own
// replay: then each key is saved to their profile (PATCH /user) after SAVE_DELAY without changes of that key.
import {asIs, type Reactive} from './customlevels.ts';
import {currentUser, fetchWithLogin, getApiUrl} from './net.ts';
import {bright_color, colors_reset, profile_keys, profile_role, profile_unset_color, scheme_keys, type ViewerSettings as Shell} from './pkg/bsr_web.js';

const SAVE_DELAY = 1000;
const PRESETS_URL = 'assets/color-schemes.json';

// the keys a change of which changes what the tab shows
const SHOWN_KEYS = ['redBGColor', 'blueBGColor', 'bombColor', 'backgroundColor', 'colorOverride', 'colorOverrideType', 'colorPreset', 'applyPlayerSettings'];

export interface ColorSettings {
	settings: Record<string, unknown>;
	get(key: string): unknown;
	sync(key?: string | null): void;
	onChange(listener: (settings: unknown, key: string | null) => void): void;
}

// The settings panel (../islands/panel/lazy.ts) as the tab's classes and note need it.
export interface ColorsPanel {
	setClass(id: string, name: string, on: boolean): void;
	setHint(id: string, hint: {text?: string; hidden?: boolean}): void;
}

// [id, name, title]
export type PresetOption = [string, string, string];

// The Colors tab: the replay player's profile colors, the scheme presets, Reset colors.
export interface ColorsView {
	// the profile colors' keys (the inputs' ids); by them the color set (null: not set) and what an unset one shows
	keys: string[];
	profile: (string | null)[];
	unset: string[];
	presets: PresetOption[];
	preset: string;
	resetShown: boolean;
}

interface Preset {
	id: string;
	name: string;
	also?: string[];
	[key: string]: unknown;
}

interface ReplayPlayer {
	id: string | number;
	profileSettings?: Record<string, unknown> | null;
}

// the server's role gate for profile colors (and the selected hit score config)
export const hasProfileRole = (role: unknown): boolean => profile_role(String(role || ''));

let keys: {profile: string[]; scheme: string[]} | null = null;

// the profile colors' keys (the inputs' ids and the PATCH parameters) and the scheme editor's
function colorKeys(): {profile: string[]; scheme: string[]} {
	return (keys ??= {profile: JSON.parse(profile_keys()), scheme: JSON.parse(scheme_keys())});
}

export class Colors {
	readonly view: ColorsView;
	// a page without the tab (the compositor's players)
	readonly #headless: boolean;
	readonly #shell: Shell;
	readonly #settings: ColorSettings;
	readonly #run: (result: string) => void;
	readonly #panel: ColorsPanel | null;
	#replayPlayerId: string | null = null;
	// set only when the viewer's role shows profile colors
	#currentPlayerId: string | null = null;
	// a pending save timer per key
	#saves: Record<string, ReturnType<typeof setTimeout>> = {};
	#presets: Preset[] | null = null;
	#presetsLoading: Promise<void> | null = null;
	// tests and the hit score configs' selection replace this
	patchUser = (query: string) => fetchWithLogin(`${getApiUrl()}/user?${query}`, {method: 'PATCH'});

	// `shell`: the viewer settings' (its game's view applies no profile colors)
	constructor(shell: Shell, settings: ColorSettings, run: (result: string) => void, {headless = false, panel = null, reactive = asIs}: {headless?: boolean; panel?: ColorsPanel | null; reactive?: Reactive} = {}) {
		this.#shell = shell;
		this.#settings = settings;
		this.#run = run;
		this.#panel = panel;
		this.#headless = headless;
		const presets: PresetOption[] = [['custom', 'Custom', '']];
		if (headless) {
			this.view = {keys: [], profile: [], unset: [], presets, preset: 'custom', resetShown: false};
			return;
		}
		const keys = colorKeys().profile;
		this.view = reactive({keys, profile: [], unset: keys.map((_, i) => profile_unset_color(i)), presets, preset: 'custom', resetShown: false});
		currentUser().then((data: {player?: {id: string; role?: string}} | null) => {
			if (data && data.player && hasProfileRole(data.player.role)) this.#currentPlayerId = data.player.id;
			this.#refreshProfile();
		});
		// key null: an import or another tab's change replaced the settings object
		settings.onChange((_, key) => {
			if (key === null || key === 'applyPlayerSettings') this.#refreshProfile();
			if (key === null || colorKeys().scheme.includes(key) || SHOWN_KEYS.includes(key)) this.#refreshShown();
			if (key === null || key === 'colorPreset') this.#refreshPreset();
		});
		this.#refreshPreset();
		this.#refreshProfile();
		this.#refreshShown();
	}

	// The colors applied again (a page that set them up anew).
	apply() {
		this.#run(this.#shell.colors());
		this.#refreshShown();
	}

	// Recorded colors are the base scheme; explicit viewer overrides and BeatLeader profile settings still win.
	recordedColors(colors: unknown = null) {
		this.#run(this.#shell.recorded_colors(colors ? JSON.stringify(colors) : undefined));
	}

	// The replay's player with its profileSettings, or null when the replay unloads.
	replayPlayer(p: ReplayPlayer | null) {
		if (!p) {
			this.#replayPlayerId = null;
			this.#run(this.#shell.replay_player(undefined));
		} else {
			if (!p.profileSettings) return;
			this.#run(this.#shell.replay_player(JSON.stringify(p.profileSettings)));
			this.#replayPlayerId = String(p.id);
		}
		this.#refreshProfile();
		this.#refreshShown();
	}

	#own(): boolean {
		return !!(this.#currentPlayerId && this.#replayPlayerId && String(this.#currentPlayerId) === String(this.#replayPlayerId));
	}

	#profile(): (string | null)[] {
		return JSON.parse(this.#shell.profile());
	}

	// a color input's change: the setting (with its JS player's bright variant), a scheme key makes the preset Custom
	input(key: string, value: string) {
		const s = this.#settings.settings;
		s[key] = value;
		if (key === 'redBGColor' || key === 'blueBGColor') s[key.replace('BG', 'BrightBG')] = bright_color(value);
		if (key === 'redEventColor' || key === 'blueEventColor') s[key.replace('Event', 'BrightEvent')] = bright_color(value);
		if (colorKeys().scheme.includes(key)) s.colorPreset = 'custom';
		this.#settings.sync(key);
		this.#refreshPreset();
	}

	// a profile color edited (null: cleared)
	setProfile(index: number, value: string | null) {
		if (value === null && this.#profile()[index] === null) return;
		this.#run(this.#shell.set_profile_color(index, value ?? undefined));
		this.#refreshProfile();
		this.#refreshShown();
		this.#changeColor(colorKeys().profile[index], value ?? '');
	}

	// An unset key shows its default, dimmed.
	#refreshProfile() {
		const view = this.view;
		if (this.#headless) return;
		view.profile = this.#profile();
		this.#panel?.setClass('profileColors', 'notApplied', !this.#shell.profile_applies());
		this.#panel?.setHint('profileColorsNote', {text: this.#shell.profile_note(this.#own())});
	}

	// Debounced per key (the JS player's single timer lost the first of two quick changes). The server does not store
	// pure black.
	#changeColor(key: string, color: string) {
		if (!this.#own()) return;
		if (color && /^#0{6}(0{2})?$/i.test(color)) return;
		clearTimeout(this.#saves[key]);
		this.#saves[key] = setTimeout(() => {
			delete this.#saves[key];
			this.patchUser(`${key}=${encodeURIComponent(color)}`).catch(() => {});
		}, SAVE_DELAY);
	}

	// the preset select's first use
	loadPresets() {
		this.#presetsLoading ??= (async () => {
			try {
				const r = await fetch(PRESETS_URL);
				this.#presets = r.ok ? await r.json() : [];
			} catch {
				this.#presets = [];
			}
			this.#refreshPreset();
		})();
	}

	usePreset(id: string) {
		const preset = (this.#presets || []).find(p => p.id === id);
		if (!preset) return;
		const s = this.#settings.settings;
		colorKeys().scheme.forEach(k => (s[k] = preset[k]));
		s.redBrightEventColor = bright_color(String(s.redEventColor));
		s.blueBrightEventColor = bright_color(String(s.blueEventColor));
		s.colorPreset = id;
		this.#settings.sync('colorPreset');
	}

	reset() {
		const s = this.#settings.settings;
		Object.assign(s, JSON.parse(colors_reset()));
		this.#profile().forEach((color, i) => {
			if (color === null) return;
			this.#run(this.#shell.set_profile_color(i, undefined));
			this.#changeColor(colorKeys().profile[i], '');
		});
		this.#refreshProfile();
		this.#settings.sync();
	}

	// Before the presets load, the select holds only the saved preset's name.
	#refreshPreset() {
		const view = this.view;
		if (this.#headless) return;
		const saved = String(this.#settings.get('colorPreset') || 'custom');
		const options: PresetOption[] = [['custom', 'Custom', '']];
		if (this.#presets) for (const p of this.#presets) options.push([p.id, p.name, p.also ? 'Also: ' + p.also.join(', ') : '']);
		else if (saved !== 'custom') options.push([saved, saved === 'thefirst' ? 'The First' : saved, '']);
		view.presets = options;
		view.preset = options.some(([id]) => id === saved) ? saved : 'custom';
	}

	// The page background, the override's details and Reset colors.
	#refreshShown() {
		const s = this.#settings;
		if (this.#headless) return;
		// the overlay mode keeps the page transparent over the website
		if (!document.documentElement.classList.contains('overlay')) document.body.style.backgroundColor = String(s.get('backgroundColor') || '#000000');
		this.#panel?.setClass('colorOverrideDetails', 'off', !s.get('colorOverride'));
		this.#panel?.setClass('colorOverrideDetails', 'notesOnly', s.get('colorOverrideType') === 'notes');
		this.view.resetShown = this.#shell.colors_changed();
	}
}
