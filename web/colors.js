// The Colors tab: the game's color override (ColorSchemesSettings: All / Notes only, the scheme editor), the JS
// player's own colors (background-event colors, bombs, the page background, the TD trail colors) and the replay
// player's BeatLeader profile scheme. Chroma's per-object and per-event colors still win over all of them.
// With "Apply player's settings" every profile key the player set wins over the map's and the viewer's colors (never
// in the game's view). Profile edits apply to the replay playing only, unless the logged-in viewer watches their own
// replay: then each key is saved to their profile (PATCH /user) after SAVE_DELAY without changes of that key.
import {DEFAULT_COLORS, DEFAULT_SCHEME} from './settings.js';
import {currentUser, fetchWithLogin, getApiUrl} from './net.js';

const $ = id => document.getElementById(id);
const SCHEME_KEYS = Object.keys(DEFAULT_SCHEME);
const INPUT_KEYS = [...SCHEME_KEYS, 'redBGColor', 'blueBGColor', 'bombColor', 'backgroundColor', 'goodTdColor', 'badTdColor'];
// = the inputs' ids and the PATCH parameters
export const PROFILE_KEYS = ['leftSaberColor', 'rightSaberColor', 'environmentColor0', 'environmentColor1', 'environmentColorW', 'environmentColor0Boost', 'environmentColor1Boost', 'environmentColorWBoost', 'obstaclesColor'];
const UNSET_SHOWS = {
	leftSaberColor: '#bf2121',
	rightSaberColor: '#335aff',
	environmentColor0: DEFAULT_SCHEME.redEventColor,
	environmentColor1: DEFAULT_SCHEME.blueEventColor,
	environmentColorW: '#ffffff',
	environmentColor0Boost: DEFAULT_SCHEME.environment0BoostColor,
	environmentColor1Boost: DEFAULT_SCHEME.environment1BoostColor,
	environmentColorWBoost: '#ffffff',
	obstaclesColor: DEFAULT_SCHEME.wallColor,
};
// the server's role gate for profile colors (and the selected hit score config)
export const PROFILE_ROLES = ['tipper', 'supporter', 'sponsor', 'creator', 'rankedteam', 'qualityteam', 'juniorrankedteam', 'admin'];
const SAVE_DELAY = 1000;

export function hasProfileRole(role) {
	const roles = String(role || '')
		.split(',')
		.map(r => r.trim().toLowerCase());
	return PROFILE_ROLES.some(r => roles.includes(r));
}

// '#rrggbb' or '#rrggbbaa' (the server's form) as the inputs' '#rrggbb'; anything else: not set
function profileColor(v) {
	if (typeof v !== 'string') return null;
	const m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(v.trim());
	return m ? '#' + m[1].toLowerCase() : null;
}

function hexToHSL(hex) {
	let r = parseInt(hex.slice(1, 3), 16) / 255;
	let g = parseInt(hex.slice(3, 5), 16) / 255;
	let b = parseInt(hex.slice(5, 7), 16) / 255;
	const max = Math.max(r, g, b);
	const min = Math.min(r, g, b);
	let h;
	let s;
	const l = (max + min) / 2;
	if (max === min) {
		h = s = 0;
	} else {
		const d = max - min;
		s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
		switch (max) {
			case r:
				h = (g - b) / d + (g < b ? 6 : 0);
				break;
			case g:
				h = (b - r) / d + 2;
				break;
			default:
				h = (r - g) / d + 4;
		}
		h /= 6;
	}
	return [h, s, l];
}

function hslToHex(h, s, l) {
	let r;
	let g;
	let b;
	if (s === 0) {
		r = g = b = l;
	} else {
		const hue2rgb = (p, q, t) => {
			if (t < 0) t += 1;
			if (t > 1) t -= 1;
			if (t < 1 / 6) return p + (q - p) * 6 * t;
			if (t < 1 / 2) return q;
			if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
			return p;
		};
		const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
		const p = 2 * l - q;
		r = hue2rgb(p, q, h + 1 / 3);
		g = hue2rgb(p, q, h);
		b = hue2rgb(p, q, h - 1 / 3);
	}
	return '#' + [r, g, b].map(x => Math.round(x * 255).toString(16).padStart(2, '0')).join('');
}

// The JS player's "bright" variant, kept in the settings for export / import only (the game flashes by the switch's
// highlight multiplier).
function brighten(hex) {
	let [h, s, l] = hexToHSL(hex);
	h = Math.max(0, h - 0.2);
	s = Math.min(1, s + 0.1);
	return hslToHex(h, s, l);
}

const same = (a, b) => String(a || '').toLowerCase() === String(b || '').toLowerCase();

export class Colors {
	// gameView: the profile colors are not applied
	constructor(player, settings, {gameView = false, headless = false} = {}) {
		this.player = player;
		this.settings = settings;
		this.gameView = gameView;
		this.headless = headless;
		if (headless) {
			this.profile = Object.fromEntries(PROFILE_KEYS.map(k => [k, null]));
			settings.onChange(() => this.apply());
			this.apply();
			return;
		}
		this.reset = $('resetColors');
		this.presets = null;
		this.preset = $('colorPreset');
		// null: not set
		this.profile = Object.fromEntries(PROFILE_KEYS.map(k => [k, null]));
		this.replayPlayerId = null;
		// set only when the viewer's role shows profile colors
		this.currentPlayerId = null;
		// a pending save timer per key
		this.saves = {};
		// tests and the hit score configs' selection replace this
		this.patchUser = query => fetchWithLogin(`${getApiUrl()}/user?${query}`, {method: 'PATCH'});
		const s = settings.settings;
		PROFILE_KEYS.forEach(key => {
			$(key).addEventListener('input', e => {
				this.profile[key] = e.target.value;
				this.refreshProfile();
				this.apply();
				this.changeColor(key, e.target.value);
			});
			const clear = document.querySelector(`[data-clear="${key}"]`);
			if (clear)
				clear.addEventListener('click', () => {
					if (this.profile[key] === null) return;
					this.profile[key] = null;
					this.refreshProfile();
					this.apply();
					this.changeColor(key, '');
				});
		});
		currentUser().then(data => {
			if (data && data.player && hasProfileRole(data.player.role)) this.currentPlayerId = data.player.id;
			this.refreshProfile();
		});
		INPUT_KEYS.forEach(key =>
			$(key).addEventListener('input', e => {
				s[key] = e.target.value;
				if (key === 'redBGColor' || key === 'blueBGColor') s[key.replace('BG', 'BrightBG')] = brighten(s[key]);
				if (key === 'redEventColor' || key === 'blueEventColor') s[key.replace('Event', 'BrightEvent')] = brighten(s[key]);
				if (SCHEME_KEYS.includes(key)) s.colorPreset = 'custom';
				settings.sync(key);
				this.refreshPreset();
			})
		);
		this.preset.addEventListener('change', () => this.usePreset(this.preset.value));
		// the presets load when the select is first used
		['pointerdown', 'focus', 'keydown'].forEach(ev => this.preset.addEventListener(ev, () => this.loadPresets(), {once: true}));
		this.reset.addEventListener('click', () => {
			Object.assign(s, DEFAULT_COLORS, DEFAULT_SCHEME, {colorPreset: 'thefirst'});
			PROFILE_KEYS.forEach(key => {
				if (this.profile[key] === null) return;
				this.profile[key] = null;
				this.changeColor(key, '');
			});
			this.refreshProfile();
			settings.sync();
		});
		// key null: an import or another tab's change replaced the settings object
		const colorKeys = [...SCHEME_KEYS, 'redBGColor', 'blueBGColor', 'bombColor', 'backgroundColor', 'colorOverride', 'colorOverrideType', 'colorPreset', 'applyPlayerSettings'];
		settings.onChange((st, key) => {
			if (key === null) this.refreshInputs();
			if (key === null || key === 'trailType') this.tdPickers();
			if (key === null || key === 'applyPlayerSettings') this.refreshProfile();
			if (key === null || colorKeys.includes(key)) this.apply();
		});
		this.refreshInputs();
		this.refreshProfile();
		this.tdPickers();
		this.apply();
	}

	applies() {
		return !this.gameView && !!this.settings.get('applyPlayerSettings');
	}

	// Recorded colors are the base scheme; explicit viewer overrides and BeatLeader profile settings still win.
	recordedColors(colors = null) {
		const keys = {saberA: 'saberA', saberB: 'saberB', obstacle: 'walls', environment0: 'light0', environment1: 'light1', environmentWhite: 'lightW', environment0Boost: 'light0Boost', environment1Boost: 'light1Boost', environmentWhiteBoost: 'lightWBoost'};
		this.recorded = {};
		for (const [source, target] of Object.entries(keys)) {
			const c = colors && colors[source];
			if (c) this.recorded[target] = '#' + [c.r, c.g, c.b].map(n => Math.round(Math.max(0, Math.min(1, n)) * 255).toString(16).padStart(2, '0')).join('');
		}
		this.apply();
	}

	// The replay's player with its profileSettings, or null when the replay unloads.
	replayPlayer(p) {
		if (!p) {
			this.replayPlayerId = null;
			PROFILE_KEYS.forEach(key => (this.profile[key] = null));
		} else {
			const profile = p.profileSettings;
			if (!profile) return;
			PROFILE_KEYS.forEach(key => (this.profile[key] = profileColor(profile[key])));
			this.replayPlayerId = p.id;
		}
		this.refreshProfile();
		this.apply();
	}

	own() {
		return !!(this.currentPlayerId && this.replayPlayerId && String(this.currentPlayerId) === String(this.replayPlayerId));
	}

	// An unset key shows its default, dimmed.
	refreshProfile() {
		PROFILE_KEYS.forEach(key => {
			const input = $(key);
			input.value = this.profile[key] || UNSET_SHOWS[key];
			const cell = input.closest('.profileColor, .row');
			if (cell) cell.classList.toggle('unset', this.profile[key] === null);
		});
		const section = $('profileColors');
		if (section) section.classList.toggle('notApplied', !this.applies());
		const note = $('profileColorsNote');
		if (note) {
			const parts = [];
			if (this.gameView) parts.push("The game's view: the player's colors are not applied.");
			else if (!this.settings.get('applyPlayerSettings')) parts.push("Not applied: turn on Apply player's settings.");
			parts.push(this.own() ? 'Your replay: a change is saved to your BeatLeader profile.' : 'Changes apply to this replay only.');
			note.textContent = parts.join(' ');
		}
	}

	// Debounced per key (the JS player's single timer lost the first of two quick changes). The server does not store
	// pure black.
	changeColor(key, color) {
		if (!this.own()) return;
		if (color && /^#0{6}(0{2})?$/i.test(color)) return;
		clearTimeout(this.saves[key]);
		this.saves[key] = setTimeout(() => {
			delete this.saves[key];
			this.patchUser(`${key}=${encodeURIComponent(color)}`).catch(() => {});
		}, SAVE_DELAY);
	}

	async loadPresets() {
		if (this.presets) return;
		try {
			const r = await fetch('assets/color-schemes.json');
			this.presets = r.ok ? await r.json() : [];
		} catch (e) {
			this.presets = [];
		}
		this.refreshPreset();
	}

	usePreset(id) {
		const p = (this.presets || []).find(x => x.id === id);
		if (!p) return;
		const s = this.settings.settings;
		SCHEME_KEYS.forEach(k => (s[k] = p[k]));
		s.redBrightEventColor = brighten(s.redEventColor);
		s.blueBrightEventColor = brighten(s.blueEventColor);
		s.colorPreset = id;
		this.settings.sync('colorPreset');
		this.refreshInputs();
	}

	// Before the presets load, the select holds only the saved preset's name.
	refreshPreset() {
		const s = this.settings.settings;
		const sel = this.preset;
		sel.textContent = '';
		const add = (value, text, title) => {
			const o = document.createElement('option');
			o.value = value;
			o.textContent = text;
			if (title) o.title = title;
			sel.appendChild(o);
		};
		add('custom', 'Custom');
		if (this.presets) this.presets.forEach(p => add(p.id, p.name, p.also ? 'Also: ' + p.also.join(', ') : ''));
		else if (s.colorPreset && s.colorPreset !== 'custom') add(s.colorPreset, s.colorPreset === 'thefirst' ? 'The First' : s.colorPreset);
		sel.value = s.colorPreset || 'custom';
		if (sel.value !== (s.colorPreset || 'custom')) sel.value = 'custom';
	}

	refreshInputs() {
		const s = this.settings.settings;
		INPUT_KEYS.forEach(k => ($(k).value = s[k]));
		this.refreshPreset();
	}

	tdPickers() {
		const on = this.settings.get('trailType') == 'timeDependence';
		['goodTdColor', 'badTdColor'].forEach(k => ($(k).closest('.row').style.display = on ? '' : 'none'));
	}

	// The override scheme when on; the JS player's background lights / bombs where they differ from their defaults; then
	// the profile scheme.
	apply() {
		const s = this.settings.settings;
		const on = !!s.colorOverride;
		const lights = on && s.colorOverrideType !== 'notes';
		const pick = (value, def) => (value && !same(value, def) ? value : null);
		const bg0 = pick(s.redBGColor, DEFAULT_COLORS.redBGColor);
		const bg1 = pick(s.blueBGColor, DEFAULT_COLORS.blueBGColor);
		const override = {
			saberA: on ? s.saberAColor : null,
			saberB: on ? s.saberBColor : null,
			walls: on ? s.wallColor : null,
			light0: lights ? s.redEventColor : null,
			light1: lights ? s.blueEventColor : null,
			light0Boost: lights ? s.environment0BoostColor : null,
			light1Boost: lights ? s.environment1BoostColor : null,
			// type-0 switches: the JS background colors when set (no boost: the JS stage has none), else the scheme's
			back0: bg0 || (lights ? s.redEventColor : null),
			back1: bg1 || (lights ? s.blueEventColor : null),
			back0Boost: bg0 ? null : lights ? s.environment0BoostColor : null,
			back1Boost: bg1 ? null : lights ? s.environment1BoostColor : null,
			lightW: null,
			lightWBoost: null,
			bombs: pick(s.bombColor, DEFAULT_COLORS.bombColor),
		};
		for (const [key, color] of Object.entries(this.recorded || {})) if (!override[key]) override[key] = color;
		if (this.applies()) {
			const p = this.profile;
			const set = (key, value) => value && (override[key] = value);
			set('saberA', p.leftSaberColor);
			set('saberB', p.rightSaberColor);
			set('walls', p.obstaclesColor);
			// the profile's scheme covers the type-0 switches too
			if (p.environmentColor0) {
				override.light0 = override.back0 = p.environmentColor0;
				override.light0Boost = override.back0Boost = p.environmentColor0Boost || null;
			} else if (p.environmentColor0Boost) {
				override.light0Boost = override.back0Boost = p.environmentColor0Boost;
			}
			if (p.environmentColor1) {
				override.light1 = override.back1 = p.environmentColor1;
				override.light1Boost = override.back1Boost = p.environmentColor1Boost || null;
			} else if (p.environmentColor1Boost) {
				override.light1Boost = override.back1Boost = p.environmentColor1Boost;
			}
			set('lightW', p.environmentColorW);
			set('lightWBoost', p.environmentColorWBoost);
		}
		try {
			this.player.set_colors(JSON.stringify(override));
		} catch (e) {
			console.warn('colors', e);
		}
		if (this.headless) return;
		// the overlay mode keeps the page transparent over the website
		if (!document.documentElement.classList.contains('overlay')) document.body.style.backgroundColor = s.backgroundColor || '#000000';
		const details = $('colorOverrideDetails');
		details.classList.toggle('off', !on);
		details.classList.toggle('notesOnly', s.colorOverrideType === 'notes');
		const changed =
			Object.keys(DEFAULT_COLORS).some(k => !same(DEFAULT_COLORS[k], s[k])) ||
			SCHEME_KEYS.some(k => !same(DEFAULT_SCHEME[k], s[k])) ||
			PROFILE_KEYS.some(k => this.profile[k] !== null);
		this.reset.style.display = changed ? '' : 'none';
	}
}
