// A map's settings request (Heck's SettingsSetter: the difficulty's `_settings`) as a layer over the user's settings
// that the stored config never keeps. "Map settings overrides" applies or ignores requests; the panel's banner reverts or
// applies the playing load's request. Settings a Vivify map's own content controls are marked and locked (the trail type
// only annotated: None still hides every trail).

import {VOLUME_KEYS, clamp01, pct} from './volume.js';

// EnvironmentEffectsFilterPreset (Enum.Parse of the request's string) -> environmentEffects
const PRESETS = {AllEffects: 'all', StrobeFilter: 'strobeFilter', NoEffects: 'none'};
// QualitySettings.MirrorQuality Off, Low, Medium, High -> mirrorQuality (Low: Medium, as settings.js migrates it)
const MIRROR = ['off', 'medium', 'medium', 'high'];

class Invalid extends Error {}

// Convert.ChangeType as Heck applies it: a number is a bool when non-zero; strings only where Heck parses them
// (`strings`: the graphics group's IConvertible path).
function asBool(v, strings = false) {
	if (typeof v === 'boolean') return v;
	if (typeof v === 'number' && isFinite(v)) return v !== 0;
	if (strings && typeof v === 'string') {
		const s = v.trim().toLowerCase();
		if (s === 'true' || s === 'false') return s === 'true';
	}
	throw new Invalid();
}

// Convert.ToInt32: a double rounds half to even
function asInt(v, strings = false) {
	if (typeof v === 'boolean') return v ? 1 : 0;
	if (typeof v === 'number' && isFinite(v)) {
		const r = Math.round(v);
		return Math.abs(v % 1) === 0.5 ? 2 * Math.round(v / 2) : r;
	}
	if (strings && typeof v === 'string' && /^\s*[+-]?\d+\s*$/.test(v)) return parseInt(v, 10);
	throw new Invalid();
}

function asFloat(v) {
	if (typeof v === 'boolean') return v ? 1 : 0;
	if (typeof v === 'number' && isFinite(v)) return v;
	throw new Invalid();
}

// SettableSetting<bool>.SetTemporary casts the raw value: a bool only
function strictBool(v) {
	if (typeof v === 'boolean') return v;
	throw new Invalid();
}

function preset(v) {
	if (typeof v === 'string' && v in PRESETS) return PRESETS[v];
	throw new Invalid();
}

const isExpertPlus = d => String(d || '').toLowerCase() === 'expertplus';

// read: the request's value -> the setting's (undefined: nothing to apply); when(difficulty); missing: the value a group
// without the field requests (Get<bool>'s default).
export const APPLIED = [
	{group: '_playerOptions', field: '_reduceDebris', key: 'reducedDebris', read: v => asBool(v)},
	{group: '_playerOptions', field: '_noTextsAndHuds', key: 'showHud', read: v => !asBool(v)},
	{group: '_playerOptions', field: '_saberTrailIntensity', key: 'saberTrailIntensity', read: v => Math.max(0, Math.min(1, asFloat(v)))},
	{group: '_playerOptions', field: '_hideNoteSpawnEffect', key: 'hideNoteSpawnEffect', read: v => asBool(v)},
	// sfxVolume is the SFX channel's level under the main volume: the viewer's hit sound part
	{group: '_playerOptions', field: '_sfxVolume', key: 'hitSoundMix', read: v => Math.max(0, Math.min(1, asFloat(v)))},
	// the viewer's one preset: the played difficulty's (the game keeps one below Expert+ and one for Expert+)
	{group: '_playerOptions', field: '_environmentEffectsFilterDefaultPreset', key: 'environmentEffects', read: preset, when: d => !isExpertPlus(d)},
	{group: '_playerOptions', field: '_environmentEffectsFilterExpertPlusPreset', key: 'environmentEffects', read: preset, when: isExpertPlus},
	// false: the map's own environment (the viewer's Classic stage is its override); true has no viewer equivalent
	{group: '_environments', field: '_overrideEnvironments', key: 'environment', read: v => (asBool(v) ? undefined : 'map'), missing: false},
	{group: '_colors', field: '_overrideDefaultColors', key: 'colorOverride', read: v => asBool(v), missing: false},
	{group: '_graphics', field: '_mirrorGraphicsSettings', key: 'mirrorQuality', read: v => MIRROR[Math.max(0, Math.min(3, asInt(v, true)))]},
	{group: '_graphics', field: '_mainEffectGraphicsSettings', key: 'mainEffect', read: v => asInt(v, true) !== 0},
	{group: '_graphics', field: '_smokeGraphicsSettings', key: 'smokeGraphics', read: v => asBool(v, true)},
	{group: '_graphics', field: '_screenDisplacementEffectsEnabled', key: 'screenDisplacementEffects', read: v => asBool(v, true)},
	// the viewer's options: none or the ring
	{group: '_graphics', field: '_maxShockwaveParticles', key: 'maxShockwaveParticles', read: v => (asInt(v, true) > 0 ? '1' : '0')},
	{group: '_chroma', field: '_disableChromaEvents', key: 'chromaEventsDisabled', read: strictBool},
	{group: '_chroma', field: '_disableEnvironmentEnhancements', key: 'chromaEnvironmentDisabled', read: strictBool},
	{group: '_chroma', field: '_disableNoteColoring', key: 'chromaNoteColorsDisabled', read: strictBool},
	// only the map preview plays Zen Mode
	{group: '_chroma', field: '_forceZenModeWalls', key: 'zenWalls', read: v => (strictBool(v) ? 'all' : 'none')},
];

const RECORDED = 'recorded in the replay';
const JUMP = "the replay's jump distance applies (Note jump: Recorded)";
const OWN_SOUNDS = "the viewer's hit sounds are its own mix";
// Why a field does not apply to a replay ('group.*': the whole group).
export const NOT_APPLIED = {
	'_playerOptions._leftHanded': RECORDED,
	'_playerOptions._playerHeight': RECORDED,
	'_playerOptions._automaticPlayerHeight': RECORDED,
	'_playerOptions._noteJumpDurationTypeSettings': JUMP,
	'_playerOptions._noteJumpFixedDuration': JUMP,
	'_playerOptions._noteJumpStartBeatOffset': JUMP,
	'_playerOptions._adaptiveSfx': OWN_SOUNDS,
	'_playerOptions._noFailEffects': 'no viewer setting (the MISS / X effects belong to Hit scores)',
	'_playerOptions._advancedHud': "the viewer's HUD is its own",
	'_playerOptions._autoRestart': 'gameplay only',
	'_modifiers.*': RECORDED + ' (its modifiers)',
	'_environments._overrideEnvironments': 'true: the viewer keeps no override environments',
	'_graphics._burnMarkTrailsEnabled': 'the viewer draws no saber burn marks',
	'_chroma._useCustomEnvironment': 'needs your own saved environments',
	'_countersPlus.*': "Counters+ is not part of the viewer's HUD",
	'_uiTweaks.*': "UITweaks is not part of the viewer's HUD",
	'_noteTweaks.*': 'NoteTweaks is not part of the viewer',
};

// The names Heck's prompt shows (SettingsSetterSettableSettings.json `_name`, Chroma's SettableSetting names).
const GROUP_NAMES = {_playerOptions: 'Player Options', _modifiers: 'Modifiers', _environments: 'Environments', _colors: 'Colors', _graphics: 'Graphics', _chroma: 'Chroma', _countersPlus: 'Counters+', _uiTweaks: 'UITweaks', _noteTweaks: 'NoteTweaks'};
const FIELD_NAMES = {
	_leftHanded: 'Left Handed Mode',
	_playerHeight: 'Player Height',
	_automaticPlayerHeight: 'Automatic Player Height',
	_sfxVolume: 'SFX Volume',
	_noFailEffects: 'No Fail Effects',
	_advancedHud: 'Advanced HUD',
	_autoRestart: 'Auto Restart on Fail',
	_noteJumpDurationTypeSettings: 'Jump Duration Type',
	_noteJumpFixedDuration: 'Jump Duration',
	_noteJumpStartBeatOffset: 'Note Jump Offset',
	_adaptiveSfx: 'Adaptive SFX',
	_energyType: 'Energy Type',
	_noFailOn0Energy: 'No Fail',
	_instaFail: '1 Life',
	_failOnSaberClash: 'Fail on Saber Clash',
	_enabledObstacleType: 'Enabled Obstacles',
	_fastNotes: 'Fast Notes',
	_strictAngles: 'Strict Angles',
	_disappearingArrows: 'Disappearing Arrows',
	_ghostNotes: 'Ghost Notes',
	_noBombs: 'No Bombs',
	_songSpeed: 'Song Speed',
	_noArrows: 'No Arrows',
	_proMode: 'Pro Mode',
	_zenMode: 'Zen Mode',
	_smallCubes: 'Small Notes',
	_overrideEnvironments: 'Override Default Environments',
	_burnMarkTrailsEnabled: 'Burn Mark Trails',
	_forceZenModeWalls: 'Force Zen Mode Walls',
	_useCustomEnvironment: 'Use Custom Environment',
};
const MOD_GROUPS = ['_countersPlus', '_uiTweaks', '_noteTweaks'];

// [label, value, reason] per field, a mod's group in one line.
export function skippedLines(skipped) {
	const lines = [];
	const groups = {};
	for (const s of skipped) {
		const [g, f] = s.path.split('.');
		if (MOD_GROUPS.includes(g)) {
			(groups[g] = groups[g] || []).push(s);
			continue;
		}
		lines.push([`[${GROUP_NAMES[g] || g}] ${FIELD_NAMES[f] || f}`, JSON.stringify(s.value), s.reason]);
	}
	for (const [g, list] of Object.entries(groups)) lines.push([`[${GROUP_NAMES[g]}] ${list.length} setting${list.length > 1 ? 's' : ''}`, '', list[0].reason]);
	return lines;
}

const isObject = v => v !== null && typeof v === 'object' && !Array.isArray(v);

// -> {values: {key: value}, sources: {key: 'group.field: raw'}, skipped: [{path, value, reason}], invalid: [{path,
// value}]}. Heck drops the whole prompt on a value it cannot convert (a mod bug): here only that field is left out.
export function mapRequest(settings, difficulty) {
	const out = {values: {}, sources: {}, skipped: [], invalid: []};
	if (!isObject(settings)) return out;
	for (const f of APPLIED) {
		const group = settings[f.group];
		if (!isObject(group) || (f.when && !f.when(difficulty))) continue;
		const has = f.field in group && group[f.field] !== null;
		if (!has && f.missing === undefined) continue;
		const raw = has ? group[f.field] : f.missing;
		const path = `${f.group}.${f.field}`;
		let value;
		try {
			value = f.read(raw);
		} catch (e) {
			if (!(e instanceof Invalid)) throw e;
			out.invalid.push({path, value: raw});
			continue;
		}
		if (value === undefined) {
			out.skipped.push({path, value: raw, reason: NOT_APPLIED[path] || 'no viewer setting'});
			continue;
		}
		out.values[f.key] = value;
		out.sources[f.key] = `${path}: ${has ? JSON.stringify(raw) : 'absent (false)'}`;
	}
	const applied = new Set(APPLIED.map(f => `${f.group}.${f.field}`));
	for (const [g, group] of Object.entries(settings)) {
		if (!isObject(group)) continue;
		for (const [field, value] of Object.entries(group)) {
			const path = `${g}.${field}`;
			if (applied.has(path) || value === null) continue;
			const reason = NOT_APPLIED[path] || NOT_APPLIED[g + '.*'];
			if (reason) out.skipped.push({path, value, reason});
		}
	}
	return out;
}

const $ = id => document.getElementById(id);

const VIVIFY_TEXT = {
	trails: "Set by this Vivify map: it draws its own saber trails, at the game's length and width, whatever the trail style, length, width or tip trail.",
	trailType: "This Vivify map draws its own saber trails: every trail type shows them; None hides all trails.",
	sabers: 'Set by this Vivify map: its own sabers are drawn at their own size.',
	notes: "Set by this Vivify map: its own notes, bombs and chains are drawn instead of the game's; the note size and highlights do not apply to them.",
};
const TRAIL_KEYS = ['trailType', 'trailLength', 'gameTrailLength', 'trailWidth', 'tipTrail', 'goodTdColor', 'badTdColor'];

// Player.vivify_controlled's settings -> {key: {text, lock}}; `notes` stands for every row of the Notes tab's settings.
export function vivifyMarks(v) {
	const marks = {};
	if (!v) return marks;
	for (const key of v.settings || []) {
		if (key === 'notes') marks.notes = {text: VIVIFY_TEXT.notes, lock: true};
		else if (key === 'trailType') marks.trailType = {text: VIVIFY_TEXT.trailType, lock: false};
		else if (TRAIL_KEYS.includes(key)) marks[key] = {text: VIVIFY_TEXT.trails, lock: true};
		else if (key === 'saberWidth') marks[key] = {text: VIVIFY_TEXT.sabers, lock: true};
		else marks[key] = {text: 'Set by this Vivify map.', lock: true};
	}
	return marks;
}

// The input whose id is the key, else those naming it in data-key (the volume controls).
function controlsOf(key) {
	const el = $(key);
	return el ? [el] : [...document.querySelectorAll(`[data-key="${key}"]`)];
}

// A value as its control shows it.
function shown(key, value) {
	if (VOLUME_KEYS.includes(key)) return pct(clamp01(parseFloat(value)));
	const el = controlsOf(key)[0];
	if (!el) return String(value);
	if (el.type === 'checkbox') return value ? 'on' : 'off';
	if (el.tagName === 'SELECT') {
		const o = [...el.options].find(x => x.value === String(value));
		return o ? o.textContent.trim() : String(value);
	}
	return String(value);
}

// The row label's text without its tags and buttons.
function labelOf(key) {
	const el = controlsOf(key)[0];
	const label = el && el.closest('.row') && el.closest('.row').querySelector('.rowLabel');
	if (!label) return key;
	const first = [...label.childNodes].find(n => n.nodeType === 3 && n.textContent.trim());
	return first ? first.textContent.trim() : label.textContent.trim();
}

const norm = v => (typeof v === 'string' && v.trim() !== '' && isFinite(Number(v)) ? String(Number(v)) : String(v));

export class MapSettings {
	// gameView: requests start not applied (game captures run through BeatLeader's replayer, which never shows Heck's
	// prompt).
	constructor(player, settings, {gameView = false, headless = false} = {}) {
		this.player = player;
		this.settings = settings;
		this.gameView = gameView;
		this.headless = headless;
		this.request = null;
		this.requestKey = undefined;
		this.marks = {};
		this.locked = [];
		this.banner = $('mapSettingsBanner');
		this.title = $('mapSettingsTitle');
		this.detail = $('mapSettingsDetail');
		this.list = $('mapSettingsList');
		this.toggle = $('mapSettingsToggle');
		if (this.toggle) this.toggle.addEventListener('click', () => this.settings.applyMap(!(this.settings.map && this.settings.map.applied)));
		settings.onChange((s, key) => {
			if (key === 'mapSettingsOverrides') settings.applyMap(!this.gameView && s.mapSettingsOverrides !== 'ignore');
		});
		settings.onLayers(() => this.render());
	}

	newLoad() {
		this.requestKey = undefined;
	}

	// Called whenever the load's info may have changed; the same request again keeps the load's Revert / Apply.
	load() {
		let raw = null;
		try {
			raw = JSON.parse(this.player.map_settings() || 'null');
		} catch (e) {
			console.warn('map settings', e);
		}
		const key = JSON.stringify(raw);
		if (key === this.requestKey) return;
		this.requestKey = key;
		const req = raw && raw.settings ? mapRequest(raw.settings, raw.difficulty) : null;
		if (req && req.invalid.length) console.warn('Map settings: values Heck cannot convert, left out:', req.invalid);
		this.request = req;
		this.marks = {};
		this.settings.setMap(req, !this.gameView && this.settings.get('mapSettingsOverrides') !== 'ignore');
	}

	vivify() {
		let v = null;
		try {
			v = JSON.parse(this.player.vivify_controlled() || 'null');
		} catch (e) {
			console.warn('vivify controlled', e);
		}
		this.marks = vivifyMarks(v);
		this.render();
	}

	render() {
		if (this.headless) return;
		const map = this.settings.map;
		const marks = Object.keys(this.marks);
		this.banner.hidden = !map && !marks.length;
		this.renderRows(map);
		if (this.banner.hidden) return;
		const applied = !!(map && map.applied);
		this.toggle.hidden = !map;
		this.toggle.textContent = applied ? 'Revert' : 'Apply';
		this.toggle.title = applied ? 'Your own settings for this replay (the next one asks again)' : "The map's settings for this replay";
		this.banner.classList.toggle('applied', applied);
		const keys = map ? Object.keys(map.values) : [];
		const differ = keys.filter(k => norm(map.values[k]) !== norm(this.settings.userValue(k)));
		this.title.textContent = map ? (applied ? 'Map settings override applied' : 'Map settings override available') : 'Settings set by this Vivify map';
		const parts = [];
		if (map) parts.push(`This map sets ${keys.length} setting${keys.length > 1 ? 's' : ''}` + (differ.length ? ` (${differ.length} differ${differ.length > 1 ? '' : 's'} from yours).` : ', all as yours.'));
		if (map && !applied && this.gameView) parts.push("Not applied in the game's view.");
		if (marks.length) parts.push('Some settings do not apply to the Vivify content: marked “Vivify”.');
		this.detail.textContent = parts.join(' ');
		this.renderList(map, keys);
	}

	renderList(map, keys) {
		const list = this.list;
		list.textContent = '';
		const item = (label, value, title, cls) => {
			const li = document.createElement('li');
			if (cls) li.className = cls;
			const a = document.createElement('span');
			a.textContent = label;
			const b = document.createElement('span');
			b.className = 'mapSettingsValue';
			b.textContent = value;
			li.append(a, b);
			if (title) li.title = title;
			list.appendChild(li);
		};
		for (const k of keys) {
			const mine = this.settings.userValue(k);
			const same = norm(map.values[k]) === norm(mine);
			item(labelOf(k), same ? shown(k, mine) : `${shown(k, mine)} → ${shown(k, map.values[k])}`, map.sources[k], same ? 'same' : '');
		}
		if (this.request)
			for (const [label, value, reason] of skippedLines(this.request.skipped)) item(label, value ? `${value}, not applied` : 'not applied', `Not applied: ${reason}`, 'skipped');
		$('mapSettingsMore').hidden = !list.children.length;
	}

	// Tags (and locks) the rows an applied request holds and the Vivify content's.
	renderRows(map) {
		this.locked.forEach(el => (el.disabled = false));
		this.locked = [];
		document.querySelectorAll('.mapTag').forEach(t => t.remove());
		document.querySelectorAll('.row.mapHeld').forEach(r => r.classList.remove('mapHeld'));
		const mark = (row, tagText, title, lock) => {
			if (!row) return;
			const label = row.querySelector('.rowLabel');
			if (label) {
				const tag = document.createElement('span');
				tag.className = 'mapTag' + (tagText === 'Vivify' ? ' vivify' : '');
				tag.textContent = tagText;
				tag.title = title;
				const reset = label.querySelector('.rowReset');
				label.insertBefore(tag, reset);
			}
			if (!lock) return;
			row.classList.add('mapHeld');
			row.querySelectorAll('input, select, button:not(.rowReset)').forEach(el => {
				if (el.disabled) return;
				el.disabled = true;
				this.locked.push(el);
			});
		};
		if (map && map.applied)
			for (const k of Object.keys(map.values)) {
				const yours = shown(k, this.settings.userValue(k));
				for (const el of controlsOf(k)) mark(el.closest('.row'), 'map', `Set by this map's settings request (${map.sources[k]}). Yours: ${yours}; back with Revert above, or with Map settings overrides: Ignore (Player tab).`, true);
			}
		for (const [k, m] of Object.entries(this.marks)) {
			if (k === 'notes') document.querySelectorAll('.settings-tab-pane[data-tab="notes"] .subTabPane[data-sub="settings"] .row').forEach(row => mark(row, 'Vivify', m.text, true));
			else {
				const el = $(k);
				mark(el && el.closest('.row'), 'Vivify', m.text, m.lock);
			}
		}
	}
}
