// Tests of a map's settings request: crates/bsr-shell-play's mapsettings in the engine package (Heck's SettingsSetter
// fields as the web settings' values; requests from surveyed maps), the settings layer of site/src/app/settings/settings.ts
// (apply / revert / ignore restore the user's values exactly; only the user's own values are ever saved), the
// MapSettings controller (site/src/app/settings/map-settings.ts) and its banner's state, and Map settings overrides (the viewer
// settings' apply_map, site/src/app/settings/viewer.ts).
//   node tools/map-settings-tests.mjs [modules dir]   (default site/src/app/; its pkg must be built)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {bootFrom} from './boot-pkg.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app'));
bootFrom(WEB);
let passed = 0;
let failed = 0;
function check(name, ok, detail = '') {
	if (ok) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}${detail ? ': ' + detail : ''}`);
	}
}
const eq = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// a stub DOM (elements by id on demand), localStorage counting every write
const elements = {};
function stubElement(id) {
	const listeners = {};
	return {
		id,
		hidden: false,
		disabled: false,
		textContent: '',
		title: '',
		children: [],
		classList: {toggle() {}, add() {}, remove() {}},
		addEventListener: (type, fn) => (listeners[type] = listeners[type] || []).push(fn),
		click: () => (listeners.click || []).forEach(fn => fn()),
		appendChild(c) {
			this.children.push(c);
		},
		closest: () => null,
		querySelector: () => null,
		querySelectorAll: () => [],
	};
}
globalThis.document = {
	body: {clientWidth: 1200},
	getElementById: id => (elements[id] = elements[id] || stubElement(id)),
	querySelectorAll: () => [],
	createElement: () => Object.assign(stubElement(''), {append() {}, set className(v) {}}),
};
const store = new Map();
let writes = 0;
globalThis.localStorage = {
	getItem: k => (store.has(k) ? store.get(k) : null),
	setItem: (k, v) => {
		writes++;
		store.set(k, String(v));
	},
};
const saved = () => JSON.parse(store.get('settings') || 'null');

globalThis.location = new URL('http://localhost/');
const load = name => import(pathToFileURL(path.join(WEB, name)).href);
const engine = await load('pkg/bsr_web.js');
engine.initSync({module: fs.readFileSync(path.join(WEB, 'pkg', 'bsr_web_bg.wasm'))});
const {Settings, defaults} = await load('settings/settings.ts');
const {MapSettings} = await load('settings/map-settings.ts');
const {ViewerSettings} = await load('settings/viewer.ts');
// the request as map-settings.ts reads it (none: no values)
const mapRequest = (settings, difficulty) => JSON.parse(engine.map_settings_request(JSON.stringify({settings, difficulty}))) ?? {values: {}, sources: {}, lines: [], invalid: []};
// {key: {text, lock}}
const vivifyMarks = controlled => Object.fromEntries(JSON.parse(engine.map_settings_vivify_marks(JSON.stringify(controlled))).map(([key, text, lock]) => [key, {text, lock}]));
// the settings the viewer applies, headless: its player calls go nowhere
const viewer = s => new ViewerSettings(new Proxy({}, {get: () => () => ''}), s, {headless: true});

// 1. mapRequest on surveyed requests
{
	// 4f82e (Vivify, Standard ExpertPlus)
	const r = mapRequest(
		{
			_chroma: {_disableChromaEvents: false, _disableEnvironmentEnhancements: false, _disableNoteColoring: false},
			_colors: {_overrideDefaultColors: false},
			_environments: {_overrideEnvironments: false},
			_graphics: {_maxShockwaveParticles: 0, _mirrorGraphicsSettings: 3},
			_playerOptions: {_environmentEffectsFilterDefaultPreset: 'AllEffects', _hideNoteSpawnEffect: true},
		},
		'ExpertPlus'
	);
	check('4f82e values', eq(r.values, {hideNoteSpawnEffect: true, environment: 'map', colorOverride: false, mirrorQuality: 'high', maxShockwaveParticles: '0', chromaEventsDisabled: false, chromaEnvironmentDisabled: false, chromaNoteColorsDisabled: false}), JSON.stringify(r.values));
	// on Expert+ the default preset is the other difficulties': not applied, not listed
	check('4f82e E+ ignores the default preset', !('environmentEffects' in r.values) && !r.lines.some(([label]) => /Preset/.test(label)));
	check('4f82e sources', r.sources.mirrorQuality === '_graphics._mirrorGraphicsSettings: 3', r.sources.mirrorQuality);
	const hard = mapRequest({_playerOptions: {_environmentEffectsFilterDefaultPreset: 'AllEffects', _environmentEffectsFilterExpertPlusPreset: 'NoEffects'}}, 'Hard');
	check('presets: below Expert+ the default one', hard.values.environmentEffects === 'all');
	const ep = mapRequest({_playerOptions: {_environmentEffectsFilterDefaultPreset: 'AllEffects', _environmentEffectsFilterExpertPlusPreset: 'NoEffects'}}, 'ExpertPlus');
	check('presets: Expert+ its own', ep.values.environmentEffects === 'none');
	check('presets: StrobeFilter', mapRequest({_playerOptions: {_environmentEffectsFilterDefaultPreset: 'StrobeFilter'}}, 'Expert').values.environmentEffects === 'strobeFilter');

	// 43a1f (Vivify, Normal)
	const y = mapRequest(
		{
			_chroma: {_disableEnvironmentEnhancements: false},
			_graphics: {_mainEffectGraphicsSettings: 1, _maxShockwaveParticles: 0, _screenDisplacementEffectsEnabled: true},
			_modifiers: {_noFailOn0Energy: true},
			_playerOptions: {_leftHanded: false, _noteJumpDurationTypeSettings: 'Dynamic', _reduceDebris: false},
		},
		'Normal'
	);
	check('43a1f values', eq(y.values, {reducedDebris: false, mainEffect: true, screenDisplacementEffects: true, maxShockwaveParticles: '0', chromaEnvironmentDisabled: false}), JSON.stringify(y.values));
	const skipped = Object.fromEntries(y.lines.map(([label, , reason]) => [label, reason]));
	check('43a1f skipped', eq(Object.keys(skipped).sort(), ['[Modifiers] No Fail', '[Player Options] Jump Duration Type', '[Player Options] Left Handed Mode']), JSON.stringify(skipped));
	check('43a1f reasons', /replay/.test(skipped['[Modifiers] No Fail']) && /replay/.test(skipped['[Player Options] Left Handed Mode']));

	// 43a4b: smoke off written as 0; 4d66f: sfx 0 = the hit sounds muted (the game's SFX volume is the hit sounds' part
	// of the master: hitSoundMix)
	check('43a4b smoke 0', mapRequest({_graphics: {_smokeGraphicsSettings: 0}}, 'Expert').values.smokeGraphics === false);
	const c = mapRequest({_colors: {_overrideDefaultColors: true}, _playerOptions: {_noTextsAndHuds: true, _sfxVolume: 0, _saberTrailIntensity: 0}}, 'Easy');
	check('colors true, HUD off, trail intensity 0, sfx 0', c.values.colorOverride === true && c.values.showHud === false && c.values.saberTrailIntensity === 0 && c.values.hitSoundMix === 0);
	check('sfx volume applied, not listed as skipped', !c.lines.some(([label]) => label === '[Player Options] SFX Volume'));
	check('sfx volume clamped to 0..1', mapRequest({_playerOptions: {_sfxVolume: 1.4}}, 'Easy').values.hitSoundMix === 1);
	check('sfx volume: the hit sounds\' part, not the master', eq(Object.keys(mapRequest({_playerOptions: {_sfxVolume: 0.7}}, 'Easy').values), ['hitSoundMix']) && mapRequest({_playerOptions: {_sfxVolume: 0.7}}, 'Easy').values.hitSoundMix === 0.7);

	// 23f6b "Nothing Else": the misspelt field leaves `_environments` without `_overrideEnvironments`: Get<bool> = false
	const n = mapRequest({_environments: {_overrideEnvironmenrts: false}, _graphics: {_mainEffectGraphicsSetting: 1}}, 'ExpertPlus');
	check('typo: environments object requests false', n.values.environment === 'map' && /absent/.test(n.sources.environment), JSON.stringify(n));
	check('typo: misspelt graphics field ignored', !('mainEffect' in n.values));
	check('colors object without the field: false', mapRequest({_colors: {}}, 'Hard').values.colorOverride === false);
	check('override environments true: not applied', !('environment' in mapRequest({_environments: {_overrideEnvironments: true}}, 'Hard').values));
}

// 2. conversions (Convert.ChangeType as Heck applies it)
{
	const g = v => mapRequest({_graphics: v}, 'Hard');
	check('main effect true -> on (12 surveyed difficulties write a bool)', g({_mainEffectGraphicsSettings: true}).values.mainEffect === true);
	check('main effect 0 -> off', g({_mainEffectGraphicsSettings: 0}).values.mainEffect === false);
	check('graphics strings parse', g({_mirrorGraphicsSettings: '0', _smokeGraphicsSettings: 'True'}).values.mirrorQuality === 'off' && g({_smokeGraphicsSettings: 'True'}).values.smokeGraphics === true);
	check('mirror Low -> medium', g({_mirrorGraphicsSettings: 1}).values.mirrorQuality === 'medium');
	check('mirror Medium -> medium', g({_mirrorGraphicsSettings: 2}).values.mirrorQuality === 'medium');
	check('mirror 2.5 rounds half to even (Medium)', g({_mirrorGraphicsSettings: 2.5}).values.mirrorQuality === 'medium');
	check('shockwaves 2 -> the ring', g({_maxShockwaveParticles: 2}).values.maxShockwaveParticles === '1');
	check('shockwaves 0', g({_maxShockwaveParticles: 0}).values.maxShockwaveParticles === '0');
	check('screen displacement 0 -> off', g({_screenDisplacementEffectsEnabled: 0}).values.screenDisplacementEffects === false);
	const bad = mapRequest({_playerOptions: {_reduceDebris: 'true', _hideNoteSpawnEffect: true}, _chroma: {_disableNoteColoring: 1}, _graphics: {_mirrorGraphicsSettings: 'high'}}, 'Hard');
	check('invalid values left out, the rest applied', bad.values.hideNoteSpawnEffect === true && !('reducedDebris' in bad.values) && !('chromaNoteColorsDisabled' in bad.values) && !('mirrorQuality' in bad.values));
	check('invalid listed', eq(bad.invalid.map(i => i.path).sort(), ['_chroma._disableNoteColoring', '_graphics._mirrorGraphicsSettings', '_playerOptions._reduceDebris']));
	check('numeric preset invalid', mapRequest({_playerOptions: {_environmentEffectsFilterDefaultPreset: 1}}, 'Hard').invalid.length === 1);
	check('trail intensity clamped', mapRequest({_playerOptions: {_saberTrailIntensity: 3}}, 'Hard').values.saberTrailIntensity === 1);
	check('null / non-object request', eq(mapRequest(null, 'Hard').values, {}) && eq(mapRequest({_graphics: 5}, 'Hard').values, {}));
	check('mod groups listed as not applied', mapRequest({_countersPlus: {_mainEnabled: false}, _uiTweaks: {_comboEnabled: false}, _chroma: {_useCustomEnvironment: true}}, 'Hard').lines.length === 3);
	// Chroma's Force Zen Mode Walls (the map preview's Zen Mode) is a SettableSetting<bool>: a bool only
	const zen = mapRequest({_chroma: {_forceZenModeWalls: true}}, 'Hard');
	check('force zen walls applied: Zen Mode keeps every wall', zen.values.zenWalls === 'all' && zen.lines.length === 0 && zen.sources.zenWalls === '_chroma._forceZenModeWalls: true', JSON.stringify(zen));
	check('force zen walls false: the game\'s Zen Mode', mapRequest({_chroma: {_forceZenModeWalls: false}}, 'Hard').values.zenWalls === 'none');
	check('force zen walls: a number is invalid', mapRequest({_chroma: {_forceZenModeWalls: 1}}, 'Hard').invalid.length === 1);
	const lines = mapRequest({_uiTweaks: {_comboEnabled: false, _energyEnabled: false}, _modifiers: {_noFailOn0Energy: true}, _playerOptions: {_leftHanded: false}}, 'Hard').lines;
	check('skipped lines: Heck names, a mod group in one line', eq(lines.map(l => l[0]), ['[Modifiers] No Fail', '[Player Options] Left Handed Mode', '[UITweaks] 2 settings']), JSON.stringify(lines));
}

// 3. the settings layer: apply / revert / ignore, nothing of a map's saved
{
	store.clear();
	store.set('settings', JSON.stringify({mirrorQuality: 'medium', smokeGraphics: true, showHud: true, volume: '0.5', chromaEventsDisabled: true}));
	const s = new Settings();
	const user0 = JSON.parse(JSON.stringify(s.user));
	const fired = [];
	s.onChange((all, key) => fired.push(key));
	let layered = 0;
	s.onLayers(() => layered++);
	writes = 0;
	const req = mapRequest({_graphics: {_mirrorGraphicsSettings: 0, _smokeGraphicsSettings: 1}, _playerOptions: {_noTextsAndHuds: true}, _chroma: {_disableChromaEvents: false}}, 'Hard');
	const changed = s.setMap(req, true);
	check('applied: the map values', s.get('mirrorQuality') === 'off' && s.get('showHud') === false && s.get('chromaEventsDisabled') === false && s.get('smokeGraphics') === true);
	check('applied: listeners for the changed keys only', eq(changed.sort(), ['chromaEventsDisabled', 'mirrorQuality', 'showHud']) && eq(fired.sort(), ['chromaEventsDisabled', 'mirrorQuality', 'showHud']), JSON.stringify(fired));
	check('applied: layer listeners told', layered === 1);
	check('applied: nothing written', writes === 0);
	check('applied: holder', s.holder('mirrorQuality') === 'map' && s.holder('volume') === null);
	check('applied: user values untouched', eq(s.user, user0));
	s.set('volume', '0.7');
	check('save while applied: user values', saved().mirrorQuality === 'medium' && saved().showHud === true && saved().chromaEventsDisabled === true && saved().volume === '0.7');
	check('save while applied: every key the user value', eq(saved(), Object.assign({}, user0, {volume: '0.7'})));
	s.settings.mirrorQuality = 'high';
	s.sync('mirrorQuality');
	check('write to a held key: the map value shown', s.get('mirrorQuality') === 'off');
	check('write to a held key: saved as the user value', saved().mirrorQuality === 'high' && s.userValue('mirrorQuality') === 'high');
	fired.length = 0;
	writes = 0;
	s.applyMap(false);
	const user1 = Object.assign({}, user0, {volume: '0.7', mirrorQuality: 'high'});
	check('revert: the user values exactly', eq(s.settings, user1), JSON.stringify(Object.keys(s.settings).filter(k => s.settings[k] !== user1[k])));
	check('revert: nothing written', writes === 0);
	check('revert: holder none', s.holder('mirrorQuality') === null);
	check('revert: listeners for the changed keys', eq(fired.sort(), ['chromaEventsDisabled', 'mirrorQuality', 'showHud']));
	s.applyMap(true);
	check('apply again', s.get('mirrorQuality') === 'off');
	s.setMap(null);
	check('no request: the user values', eq(s.settings, user1) && s.map === null);
	check('an empty request is none', s.setMap({values: {}, sources: {}}, true).length === 0 && s.map === null);
	s.setMap(req, false);
	check('ignored: the user values', eq(s.settings, user1));
	check('still nothing written by the layer', writes === 0);
	const s2 = new Settings();
	check('reload: the user values', eq(s2.settings, user1));
	s.applyMap(true);
	s.importText = s.importText.bind(s);
	globalThis.alert = () => {};
	s.importText(JSON.stringify(Object.assign(defaults(), {headsetOpacity: 50, reducedDebris: false, mirrorQuality: 'medium'})));
	check('import while applied: held key shows the map', s.get('mirrorQuality') === 'off' && s.get('headsetOpacity') === 50);
	check('import while applied: saved the imported user values', saved().mirrorQuality === 'medium' && saved().headsetOpacity === 50 && saved().showHud === true);
}

// 4. the page layer (the game's view) over the map's
{
	store.clear();
	store.set('settings', JSON.stringify({mirrorQuality: 'medium'}));
	const s = new Settings({mirrorQuality: 'high', reducedDebris: false});
	s.setMap(mapRequest({_graphics: {_mirrorGraphicsSettings: 0}, _playerOptions: {_noTextsAndHuds: true}}, 'Hard'), true);
	check('page over map', s.get('mirrorQuality') === 'high' && s.get('showHud') === false && s.holder('mirrorQuality') === 'page');
	s.set('reducedDebris', true);
	check('page key write: kept for the page, not saved', s.get('reducedDebris') === true && saved().reducedDebris === defaults().reducedDebris && saved().mirrorQuality === 'medium');
}

// 5. the controller: the setting, the per-load choice, the game's view
{
	store.clear();
	const s = new Settings();
	let raw = {difficulty: 'ExpertPlus', settings: {_graphics: {_mirrorGraphicsSettings: 0}, _modifiers: {_noFailOn0Energy: true}}};
	let controlled = null;
	const player = {map_settings: () => JSON.stringify(raw), vivify_controlled: () => JSON.stringify(controlled)};
	viewer(s);
	const m = new MapSettings(player, s);
	const banner = m.banner;
	const toggleText = () => (banner.applied ? 'Revert' : 'Apply');
	writes = 0;
	m.newLoad();
	m.load();
	check('load: applied by default', s.get('mirrorQuality') === 'off' && banner.title === 'Map settings override applied' && toggleText() === 'Revert' && banner.shown);
	check('load: detail', /sets 1 setting \(1 differs from yours\)/.test(banner.detail), banner.detail);
	check('load: the lines (the request, what it leaves out)', eq(banner.lines, [{label: 'Mirror', value: 'High → Off', title: '_graphics._mirrorGraphicsSettings: 0', kind: ''}, {label: '[Modifiers] No Fail', value: 'true, not applied', title: 'Not applied: recorded in the replay (its modifiers)', kind: 'skipped'}]), JSON.stringify(banner.lines));
	m.toggle();
	check('Revert: the user value, banner offers Apply', s.get('mirrorQuality') === 'high' && banner.title === 'Map settings override available' && toggleText() === 'Apply');
	m.load();
	check('the same request again (the session): the choice kept', s.get('mirrorQuality') === 'high');
	check('Revert writes nothing', writes === 0);
	m.newLoad();
	m.load();
	check('next load: applied again', s.get('mirrorQuality') === 'off');
	s.set('mapSettingsOverrides', 'ignore');
	check('Ignore: reverted now', s.get('mirrorQuality') === 'high' && toggleText() === 'Apply');
	check('Ignore: the one saved change', saved().mapSettingsOverrides === 'ignore' && saved().mirrorQuality === 'high');
	m.newLoad();
	m.load();
	check('Ignore: a new load starts ignored', s.get('mirrorQuality') === 'high' && banner.shown);
	m.toggle();
	check('Apply under Ignore: this load', s.get('mirrorQuality') === 'off');
	s.set('mapSettingsOverrides', 'apply');
	raw = {difficulty: 'Hard', settings: null};
	m.newLoad();
	m.load();
	check('a map without a request: no layer, no banner', s.map === null && !banner.shown && s.get('mirrorQuality') === 'high');
	raw = null;
	m.newLoad();
	m.load();
	check('no info (a failed load): no layer', s.map === null);
	controlled = {trails: true, sabers: false, notes: true, settings: ['trailType', 'trailLength', 'gameTrailLength', 'trailWidth', 'tipTrail', 'goodTdColor', 'badTdColor', 'notes']};
	m.vivify();
	check('Vivify only: banner, no toggle', banner.shown && !banner.toggleShown && banner.title === 'Settings set by this Vivify map');
	const marks = vivifyMarks(controlled);
	check('Vivify marks: trail type annotated, the rest locked', marks.trailType.lock === false && marks.trailLength.lock && marks.notes.lock && !marks.saberWidth);
	check('Vivify marks: sabers', vivifyMarks({settings: ['saberWidth']}).saberWidth.lock === true && eq(vivifyMarks(null), {}));
	const gs = new Settings({mirrorQuality: 'high'});
	const g = new MapSettings(player, gs, {gameView: true});
	raw = {difficulty: 'Hard', settings: {_playerOptions: {_noTextsAndHuds: true}}};
	g.newLoad();
	g.load();
	check("game's view: not applied", gs.get('showHud') === true && gs.map && gs.map.applied === false);
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
