// The settings that are engine or game switches, applied to the player as they change; the Environment tab's parts
// and the game's environment names.

import {NoteStyle} from './notes.js';
import {OBJECT_KINDS, hiddenMask} from './query.js';

const KEYS = ['reducedDebris', 'saberWidth', 'trailType', 'trailLength', 'gameTrailLength', 'trailWidth', 'tipTrail', 'goodTdColor', 'badTdColor', 'showHitboxes', 'showSaberAxes', 'headsetOpacity', 'showEyeTracking', 'eyeTrackingSmoothing'];
const GAME_KEYS = ['hideNoteSpawnEffect', 'arcVisibility', 'saberTrailIntensity', 'smokeGraphics', 'screenDisplacementEffects', 'maxShockwaveParticles', 'mirrorQuality', 'mainEffect'];
const SIDE_VIEWS = ['Back', 'Right', 'Top'];
// The JS player's trail styles drawn by the overlay; 'bright' is the game's trail (SaberTrail), 'none' none.
const TRAIL_STYLES = {dim: 1, timeDependence: 2, slim: 3};
// SliderIntensityEffect.InitData: ArcVisibilityType -> sliderColorIntensity
const ARC_INTENSITY = {none: 0, low: 0.5, standard: 1, high: 1.5};
// QualitySettings.MirrorQuality as offered (the game's Low is not)
const MIRROR = {off: 0, medium: 1, high: 2};
// EnvironmentEffectsFilterPreset: All effects, Strobe filter, No effects
const EFFECTS = {all: 0, strobeFilter: 1, none: 2, off: 3};
// Player.set_chroma's order
const CHROMA_KEYS = ['chromaEventsDisabled', 'chromaEnvironmentDisabled', 'chromaNoteColorsDisabled'];

function rgb(hex) {
	const s = String(hex || '').replace('#', '');
	return [0, 2, 4].map(i => parseInt(s.slice(i, i + 2), 16) / 255 || 0);
}

export class ViewerSwitches {
	// hooks: {chromaMap(on): show the Chroma tab, objects(mask), mapScene()}
	constructor(player, settings, cameras, hooks = {}) {
		this.player = player;
		this.settings = settings;
		this.cameras = cameras;
		this.hooks = hooks;
		this.headsetRequested = false;
		this.hiddenObjects = 0;
		this.parts = new EnvParts(player, settings);
		settings.onChange((s, key) => {
			if (key === null || KEYS.includes(key)) this.apply();
			if (key === null || GAME_KEYS.includes(key)) this.applyGame();
			if (key === null || key === 'antiAliasing') this.applyAntiAliasing();
			if (key === null || key === 'environmentEffects') this.applyEffects();
			if (key === null || key === 'envParts' || key === 'hidePlatform') this.applyParts();
			if (key === null || (key && key.startsWith('orthographic'))) this.applySideViews();
			if (key === null || CHROMA_KEYS.includes(key)) this.applyChroma();
			if (key === null || key === 'lightshowMode' || OBJECT_KINDS.some(k => k[1] === key)) this.applyObjects();
		});
		this.apply();
		this.applyGame();
		this.applyAntiAliasing();
		this.applyEffects();
		this.applyParts();
		this.applySideViews();
		this.applyChroma();
		this.applyObjects();
		this.notes = new NoteStyle(player, settings);
	}

	applyParts() {
		this.parts.apply();
		this.parts.render();
	}

	// An environment was loaded: `pack` ('thefirst', 'classic' ...), `scene`: the map's (null before a map).
	environment(pack, scene) {
		this.parts.environment(pack);
		environmentLabel(scene);
	}

	applyObjects() {
		const mask = hiddenMask(k => this.settings.get(k));
		if (mask === this.hiddenObjects) return;
		this.hiddenObjects = mask;
		this.player.set_hidden_objects(mask);
		if (this.hooks.objects) this.hooks.objects(mask);
	}

	applyChroma() {
		const [events, environment, noteColors] = CHROMA_KEYS.map(k => !!this.settings.get(k));
		this.player.set_chroma(events, environment, noteColors);
		if (this.chromaCapability) this.chromaCapability = JSON.parse(this.player.map_chroma_capability() || 'null');
		this.chromaStatus();
	}

	// A new load: the Chroma tab hidden until the next session tells.
	reset() {
		this.chromaCapability = null;
		if (this.hooks.chromaMap) this.hooks.chromaMap(false);
	}

	chromaStatus() {
		const el = document.getElementById('chromaStatus');
		const c = this.chromaCapability;
		if (!el || !c) return;
		let text;
		if (c.required) text = 'This difficulty requires Chroma, so Disable Chroma events doesn’t change it.';
		else if (c.suggested) text = c.active ? 'This difficulty suggests Chroma.' : 'This difficulty suggests Chroma; Disable Chroma events turns it off.';
		else text = c.active ? 'This difficulty uses Chroma’s legacy lighting events.' : 'This difficulty uses Chroma’s legacy lighting events; Disable Chroma events turns them off.';
		el.textContent = text;
	}

	apply() {
		const s = this.settings;
		const p = this.player;
		const trail = s.get('trailType');
		const width = s.num('saberWidth');
		p.set_switches(!s.get('reducedDebris'), isNaN(width) ? 1 : width / 100, trail === 'bright');
		const style = TRAIL_STYLES[trail];
		// lengths in frames at 60 FPS (the game's trail: 24 f = its 0.4 s)
		const length = s.num('trailLength');
		const gameLength = s.num('gameTrailLength');
		const trailWidth = s.num('trailWidth');
		const cover = isNaN(trailWidth) ? 1 : Math.max(1, Math.min(100, trailWidth)) / 100;
		const tip = !!s.get('tipTrail');
		p.set_game_trail(isNaN(gameLength) ? 24 : gameLength, cover);
		// the tip trail's strips: the active type's length
		const tipLength = trail === 'bright' ? (isNaN(gameLength) ? 24 : gameLength) : isNaN(length) ? 20 : length;
		if (style) p.set_trail_style(style, isNaN(length) ? 20 : length, rgb(s.get('goodTdColor')), rgb(s.get('badTdColor')), cover, tip);
		else p.set_trail_style(0, tipLength, [0, 0, 0], [0, 0, 0], cover, tip);
		this.trailRows(trail);
		const headset = (s.num('headsetOpacity') || 0) / 100;
		if (headset > 0 && !this.headsetRequested) {
			this.headsetRequested = true;
			fetch('assets/models/quest.obj')
				.then(r => (r.ok ? r.text() : Promise.reject(r.status)))
				.then(text => p.set_headset_model(text), e => console.warn('headset model', e));
		}
		p.set_debug_views(!!s.get('showHitboxes'), !!s.get('showSaberAxes'), headset, !!s.get('showEyeTracking'), s.num('eyeTrackingSmoothing') || 0);
	}

	// The Sabers tab shows the trail rows that apply to the type.
	trailRows(trail) {
		const show = (sel, on) => document.querySelectorAll(sel).forEach(el => (el.hidden = !on));
		show('.trailGame', trail === 'bright');
		show('.trailStyled', !!TRAIL_STYLES[trail]);
		show('.trailAny', trail !== 'none');
	}

	applyGame() {
		const s = this.settings;
		const arc = ARC_INTENSITY[s.get('arcVisibility')];
		const trail = s.num('saberTrailIntensity');
		const mirror = MIRROR[s.get('mirrorQuality')];
		this.player.set_game_options(
			!!s.get('hideNoteSpawnEffect'),
			arc === undefined ? 1 : arc,
			isNaN(trail) ? 0.5 : trail,
			s.get('smokeGraphics') !== false,
			s.get('screenDisplacementEffects') !== false,
			s.num('maxShockwaveParticles') > 0,
			mirror === undefined ? MIRROR.high : mirror,
			s.get('mainEffect') !== false
		);
	}

	// QualitySettings.antiAliasing as offered: 0 (Off) or 4 (4x)
	applyAntiAliasing() {
		const level = parseInt(this.settings.get('antiAliasing'), 10);
		this.player.set_anti_aliasing(isNaN(level) ? 4 : level);
	}

	// the one preset, for every difficulty (the game's two, below Expert+ and on Expert+, are not mirrored)
	applyEffects() {
		const v = EFFECTS[this.settings.get('environmentEffects')];
		this.player.set_effects_filter(v === undefined ? 0 : v);
	}

	applySideViews() {
		const s = this.settings;
		SIDE_VIEWS.forEach((name, i) => {
			const k = 'orthographic' + name;
			this.player.set_side_view(i, !!s.get(k + 'Enabled'), s.num(k + 'Frustum'), s.num(k + 'Far'), s.num(k + 'PanX') || 0, s.num(k + 'PanY') || 0);
		});
		this.applyFullscreen();
	}

	// A button per enabled side view (and Main while a side view is fullscreen) toggles which camera fills the canvas; a
	// fullscreen view that turns off gives it back to Main.
	applyFullscreen() {
		const s = this.settings;
		if (!this.fullscreenButtons) {
			this.fullscreen = 'Main';
			this.fullscreenButtons = {};
			SIDE_VIEWS.concat('Main').forEach(key => {
				const el = document.getElementById('orthographic' + key + 'Fullscreen');
				if (!el) return;
				this.fullscreenButtons[key] = el;
				el.addEventListener('click', () => {
					this.fullscreen = this.fullscreen === key ? 'Main' : key;
					this.applyFullscreen();
				});
			});
		}
		if (this.fullscreen !== 'Main' && !s.get('orthographic' + this.fullscreen + 'Enabled')) this.fullscreen = 'Main';
		Object.entries(this.fullscreenButtons).forEach(([key, el]) => {
			el.classList.toggle('available', key === 'Main' ? this.fullscreen !== 'Main' : !!s.get('orthographic' + key + 'Enabled'));
			el.classList.toggle('inFullscreen', this.fullscreen === key);
		});
		this.player.set_side_view_fullscreen(SIDE_VIEWS.indexOf(this.fullscreen));
	}

	// A session started (and again when its custom data came in): the custom data rows the replay has data for.
	session() {
		const show = (id, on) => {
			const el = document.getElementById(id);
			if (el) el.style.display = on ? '' : 'none';
			return on;
		};
		const any = [show('EyeTracking', this.player.has_eye_tracking()), show('reesabers:tricks-replay', this.player.has_tricks())].some(Boolean);
		const extras = document.getElementById('replayExtras');
		if (extras) extras.style.display = any ? '' : 'none';
		// the Chroma tab: the difficulty requires or suggests Chroma or names its legacy lighting (the tab stays while
		// Disable Chroma events turns it off, to turn it on again)
		const c = JSON.parse(this.player.map_chroma_capability() || 'null');
		this.chromaCapability = c && (c.required || c.suggested || c.legacy) ? c : null;
		if (this.hooks.chromaMap) this.hooks.chromaMap(!!this.chromaCapability);
		this.chromaStatus();
		// a Chroma map's geometry joins the parts once its light show is bound
		this.parts.refresh();
		if (this.hooks.mapScene) environmentLabel(this.hooks.mapScene());
	}
}

// The Environment tab's parts (Player.env_parts: [{key, name, group, count}]), a switch each and one per group. Hidden
// keys are kept per pack in envParts ({<pack>: [keys]}); keys the environment lacks now stay stored.
const PART_GROUPS = [
	['lights', 'Lights', 'The environment’s light groups. A hidden group’s lights are gone; the light show plays on.'],
	['objects', 'Objects', 'The environment’s buildings, floor and platform. Lights mounted on a hidden object keep shining.'],
	['atmosphere', 'Atmosphere', 'Smoke, dust, the sky’s glow and the light on surfaces.'],
];

const PLATFORM_PART = 'obj:platform';

export class EnvParts {
	constructor(player, settings) {
		this.player = player;
		this.settings = settings;
		this.pack = null;
		this.list = [];
		this.root = document.getElementById('envParts');
		// ViewerSwitches applies and renders on every envParts change
		const all = hide => this.setHidden(hide ? [...this.hidden(), ...this.list.map(p => p.key)] : []);
		const show = document.getElementById('envPartsShowAll');
		const hide = document.getElementById('envPartsHideAll');
		if (show) show.addEventListener('click', () => all(false));
		if (hide) hide.addEventListener('click', () => all(true));
		if (this.root) {
			this.root.addEventListener('change', e => {
				const input = e.target.closest('input[type=checkbox]');
				if (!input) return;
				const hidden = this.hidden();
				const keys = input.dataset.group ? this.list.filter(p => p.group === input.dataset.group).map(p => p.key) : [input.dataset.part];
				keys.forEach(k => (input.checked ? hidden.delete(k) : hidden.add(k)));
				this.setHidden([...hidden]);
			});
		}
	}

	apply() {
		const stored = this.settings.get('envParts');
		const map = {...(stored && typeof stored === 'object' ? stored : {})};
		if (this.settings.get('hidePlatform') && this.pack) map[this.pack] = [...new Set([...(map[this.pack] || []), PLATFORM_PART])];
		this.player.set_env_parts(JSON.stringify(map));
	}

	environment(pack) {
		this.pack = pack || null;
		// hidePlatform names the part by pack, known only now
		if (this.settings.get('hidePlatform')) this.apply();
		this.refresh();
	}

	refresh() {
		try {
			this.list = this.pack ? JSON.parse(this.player.env_parts() || '[]') : [];
		} catch (e) {
			this.list = [];
		}
		this.render();
	}

	hidden() {
		const map = this.settings.get('envParts') || {};
		return new Set(this.pack && Array.isArray(map[this.pack]) ? map[this.pack] : []);
	}

	setHidden(keys) {
		if (!this.pack) return;
		const map = Object.assign({}, this.settings.get('envParts') || {});
		const list = [...new Set(keys)].sort();
		if (list.length) map[this.pack] = list;
		else delete map[this.pack];
		this.settings.set('envParts', map);
	}

	render() {
		const root = this.root;
		if (!root) return;
		const hidden = this.hidden();
		const head = document.getElementById('envPartsHead');
		if (head) head.classList.toggle('partsHidden', this.list.some(p => hidden.has(p.key)));
		const buttons = ['envPartsShowAll', 'envPartsHideAll'].map(id => document.getElementById(id)).filter(Boolean);
		buttons.forEach(b => (b.hidden = !this.list.length));
		if (!this.list.length) {
			root.innerHTML = '<p class="hint">The loaded environment’s parts show here.</p>';
			return;
		}
		const esc = s => String(s).replace(/[&<>"]/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'})[c]);
		const row = (cls, label, title, data, checked, extra = '') =>
			`<div class="row ${cls}" title="${esc(title)}"><span class="rowLabel">${label}${extra}</span><label class="switch"><input type="checkbox" ${data} aria-label="${esc(title)}"${checked ? ' checked' : ''} /><span class="slider"></span></label></div>`;
		let html = '';
		for (const [group, name, title] of PART_GROUPS) {
			const parts = this.list.filter(p => p.group === group);
			if (!parts.length) continue;
			const shown = parts.filter(p => !hidden.has(p.key)).length;
			const mixed = shown > 0 && shown < parts.length ? '<span class="envPartsMixed">some hidden</span>' : '';
			html += `<div class="envPartGroup">${row('envPartGroupRow', `<b>${name}</b>`, title, `data-group="${group}"`, shown > 0, mixed)}`;
			for (const p of parts) html += row('envPartRow', esc(p.name), `${p.name}: show or hide`, `data-part="${esc(p.key)}"`, !hidden.has(p.key));
			html += '</div>';
		}
		root.innerHTML = html;
	}
}

// EnvironmentInfoSO._environmentName by scene; others (Prism) take environmentName's rule.
const ENV_NAMES = {
	BTSEnvironment: 'BTS',
	BigMirrorEnvironment: 'Big Mirror',
	BillieEnvironment: 'Billie',
	BritneyEnvironment: 'Britney Spears',
	ColdplayEnvironment: 'Coldplay',
	ColliderEnvironment: 'Collider',
	CrabRaveEnvironment: 'Crab Rave',
	DaftPunkEnvironment: 'Daft Punk',
	DefaultEnvironment: 'The First',
	Dragons2Environment: 'Dragons 2.0',
	DragonsEnvironment: 'Dragons',
	EDMEnvironment: 'EDM',
	FitBeatEnvironment: 'Fit Beat',
	GagaEnvironment: 'Gaga',
	GlassDesertEnvironment: 'Glass Desert',
	GreenDayEnvironment: 'Green Day',
	GreenDayGrenadeEnvironment: 'Green Day Grenade',
	GridEnvironment: 'Cube',
	Halloween2026Environment: 'Ghastly',
	Halloween2Environment: 'Spoooky',
	HalloweenEnvironment: 'Spooky',
	HipHopEnvironment: 'Hip Hop Mixtape',
	HipHopMixtape2Environment: 'Hip Hop Mixtape 2',
	InterscopeEnvironment: 'Interscope',
	KDAEnvironment: 'KDA',
	KaleidoscopeEnvironment: 'Kaleidoscope',
	LatticeEnvironment: 'Lattice',
	LinkinPark2Environment: 'Linkin Park 2.0',
	LinkinParkEnvironment: 'Linkin Park',
	LizzoEnvironment: 'Lizzo',
	MetallicaEnvironment: 'Metallica',
	Monstercat2Environment: 'Monstercat 2.0',
	MonstercatEnvironment: 'Monstercat',
	MultiplayerEnvironment: 'Multiplayer',
	NiceEnvironment: 'Nice',
	OriginsEnvironment: 'Origins',
	Panic2Environment: 'Panic 2.0',
	PanicEnvironment: 'Panic',
	ProdigyEnvironment: 'Prodigy',
	PyroEnvironment: 'Fall Out Boy',
	QueenEnvironment: 'Queen',
	RockMixtapeEnvironment: 'Rock Mixtape',
	RocketEnvironment: 'Rocket',
	SkrillexEnvironment: 'Skrillex',
	TheRollingStonesEnvironment: 'The Rolling Stones',
	TheSecondEnvironment: 'The Second',
	TheWeekndEnvironment: 'The Weeknd',
	TimbalandEnvironment: 'Timbaland',
	TriangleEnvironment: 'Triangle',
	TutorialEnvironment: 'Tutorial',
	WeaveEnvironment: 'Weave',
};

// The Environment row's "map" option names the scene actually loaded (an override's too).
export function environmentLabel(scene) {
	const option = document.querySelector('#environment option[value="map"]');
	if (!option) return;
	const name = environmentName(scene);
	option.textContent = name || 'Map’s environment';
	const row = option.closest('.row');
	if (row) row.title = name ? `The map’s environment (${name}), or Classic: a light stage that loads fast.` : 'The map’s environment, or Classic: a light stage that loads fast.';
}

// As the game shows it: else the scene name without "Environment", camel case split ("Hip Hop Mixtape 2").
export function environmentName(scene) {
	if (!scene) return null;
	if (ENV_NAMES[scene]) return ENV_NAMES[scene];
	return String(scene).replace(/Environment$/, '').replace(/(?<=[a-z])(?=[A-Z0-9])|(?<=[A-Z])(?=[A-Z][a-z])/g, ' ').trim() || null;
}
