// Settings, stored as the JS player stores them (localStorage 'settings', one JSON object, its keys and defaults, its
// settings files) plus the game's options a replay viewer can apply. An input whose id is a setting's key is bound by
// its type (checkbox, range + `<key>Label`, select).
// Layers: `user` (the stored config, the only one saved), over it an applied map settings request, over both the page's
// own values (GAME_SETTINGS in the game's view, the object switches and the URL's view: never saved). `settings` is the
// effective object every module reads; a write to it lands in its key's layer (absorb()).

// The JS player's own colors (a value at its default is no override); its "bright" variants are kept for its settings
// files.
export const DEFAULT_COLORS = {
	blueBrightEventColor: '#87c2ff',
	redBrightEventColor: '#ff70b5',
	blueBGColor: '#2851b8',
	blueBrightBGColor: '#58bbed',
	redBGColor: '#ff1f81',
	redBrightBGColor: '#ff6bb0',
	bombColor: '#000000',
	backgroundColor: '#000000',
};

// The Notes tab's highlights: per effect (Decal = the arrow / dot) and category (BadCut includes bomb hits) a mode
// ('off' | 'color' | 'gradient'), a color and a gradient (cyclic '#rrggbb' stops). The misses' decal is grey: white is
// the game's own arrow, black vanishes on dark notes.
export const RAINBOW = '#ff0000,#ffff00,#00ff00,#00ffff,#0000ff,#ff00ff';
export const HIGHLIGHT_EFFECTS = ['Outline', 'Decal', 'Tint'];
export const HIGHLIGHT_CATEGORIES = ['Miss', 'BadCut', '115'];
const HIGHLIGHT_COLORS = {Miss: '#ffffff', BadCut: '#ffff00', 115: '#ffffff'};
export const HIGHLIGHT_DEFAULTS = Object.fromEntries(
	HIGHLIGHT_EFFECTS.flatMap(e =>
		HIGHLIGHT_CATEGORIES.flatMap(c => [
			[`hl${e}${c}`, e !== 'Outline' ? 'off' : c === '115' ? 'gradient' : 'color'],
			[`hl${e}${c}Color`, e === 'Decal' && c === 'Miss' ? '#808080' : HIGHLIGHT_COLORS[c]],
			[`hl${e}${c}Gradient`, RAINBOW],
		])
	)
);

// TheFirstEnvironmentInfo's DefaultColorScheme (gamma); it has no boost colors, so the boosts repeat environment 0 / 1.
// The JS player's redEventColor / blueEventColor / wallColor keys are its environment 0 / 1 and obstacles.
export const DEFAULT_SCHEME = {saberAColor: '#c81414', saberBColor: '#288ed2', wallColor: '#ff3030', redEventColor: '#d91616', blueEventColor: '#30acff', environment0BoostColor: '#d91616', environment1BoostColor: '#30acff'};

// The game's view for comparisons with game captures and benchmarks (a stored choice must not change a comparison):
// applied over the stored settings for the page's life, never saved.
export const GAME_SETTINGS = {
	headsetOpacity: 0,
	reducedDebris: false,
	showTreecks: false,
	showEyeTracking: false,
	noteJumpType: 'replay',
	hideNoteSpawnEffect: false,
	arcVisibility: 'standard',
	// the capture harness's PlayerData and graphics settings (BeatLeader's replayer copies only left-handed and the
	// height from the replay)
	saberTrailIntensity: 0.5,
	environmentEffects: 'all',
	mirrorQuality: 'high',
	smokeGraphics: true,
	screenDisplacementEffects: true,
	maxShockwaveParticles: '1',
	mainEffect: true,
	antiAliasing: '4',
	envParts: {},
	gameTrailLength: 24,
	trailWidth: 100,
	tipTrail: false,
	orthographicBackEnabled: false,
	orthographicRightEnabled: false,
	orthographicTopEnabled: false,
	environment: 'map',
	// game captures run without the Cinema mod
	cinemaVideos: false,
	cinemaQuality: '720',
	cinemaOverrideEnvironment: true,
	cinemaEnvironmentOverrides: true,
	cinemaCurvedScreen: true,
	cinemaTransparency: true,
	cinemaCornerRoundness: 0,
	cinemaOffsets: {},
	chromaEventsDisabled: false,
	chromaEnvironmentDisabled: false,
	chromaNoteColorsDisabled: false,
	zenWalls: 'none',
	colorOverride: false,
	// the captures hide the flying effects
	applyPlayerSettings: false,
	hitScores: false,
	// BeatLeader's replayer interpolates the recorded frames
	interpolateFrames: true,
	noteScale: 100,
	highlightErrors: false,
	highlight115s: false,
};

// A fresh copy.
export function defaults() {
	return {
		// the game's Player Settings
		noteJumpType: 'replay',
		noteJumpStartBeatOffset: '0',
		noteJumpFixedDuration: 0.5,
		hideNoteSpawnEffect: false,
		arcVisibility: 'standard',
		saberTrailIntensity: 0.5,
		customSaberEnabled: false,
		customSaberUrl: '',
		customNoteEnabled: false,
		customNoteUrl: '',
		customWallEnabled: false,
		customWallUrl: '',
		// one preset for every difficulty (the game keeps one below Expert+ and one for Expert+)
		environmentEffects: 'all',
		// the game's Graphics settings
		mirrorQuality: 'high',
		smokeGraphics: true,
		screenDisplacementEffects: true,
		maxShockwaveParticles: '1',
		mainEffect: true,
		antiAliasing: '4',
		// Firefox on Windows: 'fast' = the preferred canvas format (on NVIDIA Firefox keeps every presented frame until
		// the tab closes, bug 2094407), 'safe' = rgba8unorm + the present pump, 'auto' = fast on AMD only. Applies on reload
		firefoxCanvas: 'auto',
		// 'map' or 'classic' (the JS player's own stage)
		environment: 'map',
		// hides the environment's Platform part (envParts' 'obj:platform') in every environment
		hidePlatform: false,
		// Cinema / BeatSaberTheater: the mod's PluginConfig defaults; cinemaEnvironmentOverrides is the inverse of
		// ForceDisableEnvironmentOverrides; cinemaOffsets: ms per map hash
		cinemaVideos: true,
		cinemaQuality: '720',
		cinemaOverrideEnvironment: true,
		cinemaEnvironmentOverrides: true,
		cinemaCurvedScreen: true,
		cinemaTransparency: true,
		cinemaCornerRoundness: 0,
		cinemaOffsets: {},
		// Chroma's player settings (Chroma/Settings/Config.cs)
		chromaEventsDisabled: false,
		chromaEnvironmentDisabled: false,
		chromaNoteColorsDisabled: false,
		// the walls the map preview's Zen Mode keeps: 'none' (the game's), 'decor', 'all' (Chroma's Force Zen Mode Walls)
		zenWalls: 'none',
		lightshowMode: 'full',
		colorOverride: false,
		colorOverrideType: 'all',
		colorPreset: 'thefirst',
		settingsTab: 'player',
		// the replay player's BeatLeader profile: its colors and its hit score config
		applyPlayerSettings: true,
		// hitScoreConfig: 'game', 'master', 'hsv-default', 'hsv-vanilla', 'local:<id>', 'server:<id>';
		// hitScoreConfigs: [{id, name, config (HSV JSON), updated}]; hitScoreItalics: HSV's DisableItalics, inverted
		hitScores: true,
		hitScoreConfig: 'master',
		hitScoreConfigs: [],
		hitScoreItalics: true,

		headsetOpacity: 100,
		reducedDebris: true,
		showHitboxes: false,
		// off: each recorded frame is held until the next
		interpolateFrames: true,
		// a map's settings request: 'apply' (the game's prompt accepted) or 'ignore'
		mapSettingsOverrides: 'apply',
		pixelRatio: 1,
		// 0 follows the display; browser-source captures can cap rendering while audio keeps its own clock.
		fpsLimit: 0,
		saberWidth: 100,
		showHud: true,
		showFps: false,
		showNoteModifierVisuals: true,
		savedCameraDefault: false,
		highlightErrors: false,
		highlight115s: false,
		// noteScale: % of the game's size; hlOutlineWidth: units of 6 mm; hlGradientSpeed: cycles per second
		noteScale: 100,
		...HIGHLIGHT_DEFAULTS,
		hlOutlineWidth: 3,
		hlOutlineGlow: false,
		hlGradientSpeed: 0.5,
		realHitsounds: false,
		disableJumps: false,

		// the bar's current beat: 'mapView', 'always', 'off'
		beatTime: 'mapView',
		barCenterTime: false,

		...DEFAULT_COLORS,
		...DEFAULT_SCHEME,

		cameraZPosition: 1,
		fov: 60,
		forceForwardLookDirection: false,
		cameraXRotation: 0,
		cameraPositionSmoothing: 10,
		cameraRotationSmoothing: 4,
		// with Force look upright: a tilt after the levelling, in place of cameraXRotation
		cameraUprightTilt: 0,
		orthographicBackEnabled: typeof document !== 'undefined' && (document.body?.clientWidth || 0) > 600,
		orthographicBackFrustum: 1.4,
		orthographicBackFar: 25,
		orthographicRightEnabled: false,
		orthographicRightFrustum: 2,
		orthographicRightFar: 10,
		orthographicTopEnabled: false,
		orthographicTopFrustum: 2.4,
		orthographicTopFar: 10,
		// metres along the view's right and up
		orthographicBackPanX: 0,
		orthographicBackPanY: 0,
		orthographicRightPanX: 0,
		orthographicRightPanY: 0,
		orthographicTopPanX: 0,
		orthographicTopPanY: 0,
		fpvCameraIsOn: false,
		saveFpvToggle: true,

		// the hidden parts per environment pack: {<pack>: [part keys]}; no entry when every part shows
		envParts: {},

		// volumeMixed: the volume popover shows the mixer instead of the master alone
		volume: 0.3,
		musicMix: 1,
		hitSoundMix: 0.5,
		volumeMixed: false,
		soundDelay: 0,

		// 'system' (soft fades with the system's reduced motion), 'always', 'never'
		uiAnimations: 'system',

		pauseMarkers: true,
		missMarkers: true,
		badCutMarkers: true,
		bombMarkers: true,
		wallMarkers: true,
		failMarkers: true,
		maxStreakMarkers: true,

		// hitSoundChoice: 'click' (the JS player's), 'game', a bundled sound or 'custom' (hitSound: base64, the JS
		// player's key); badCutSound: 'none' or 'game'
		hitSoundChoice: 'click',
		badCutSound: 'none',
		hitsoundName: '',
		hitSound: '',

		// trailLength: the JS styles'; gameTrailLength: frames at 60 FPS (24 = the game's 0.4 s); trailWidth: % of the
		// blade from the tip
		trailType: 'bright',
		trailLength: 20,
		gameTrailLength: 24,
		trailWidth: 100,
		tipTrail: false,
		goodTdColor: '#00FF00',
		badTdColor: '#FF0000',

		pauseOnUnfocus: false,
		autoplayOnLoad: false,
		loopReplays: false,
		pitchCompensation: true,
		pitchCompensationTreshold: 0.1,
		downloadFilesFirst: false,
		customLevelsFolderName: '',
		customLevelsFolderPath: '',

		autoplayRandomScore: true,
		randomScoreSource: 'all',

		playlistAutoplay: true,
		playlistCollapsed: false,
		playlistPick: 'nomods',
		playlistDifficulties: 'top',

		showSaberAxes: false,
		saberOffset: 0,
		movementSmoothing: 0,

		autoSkipIntro: false,
		autoSkipOutro: false,

		// the arrow keys' steps: seconds at 1x, times the speed
		skipSeconds: 5,
		skipSecondsShift: 0.5,
		wheelSeek: true,
		mapBookmarks: true,
		// a local map reloads in place when the editor saves it
		mapHotReload: true,

		// replay custom data
		showHeartrate: true,
		showTreecks: true,
		showEyeTracking: true,
		eyeTrackingSmoothing: 40,

		// slow motion on mistakes
		autoSpeedControls: false,
		speedSlow: 0.2,
		offsetSlowBeginning: -0.4,
		offsetSlowEnding: 0,

		slowOnMiss: true,
		slowOnBadCut: true,
		slowOnBomb: true,
	};
}

const UNITS = {
	headsetOpacity: '%',
	cinemaCornerRoundness: '%',
	saberWidth: '%',
	noteScale: '%',
	hlOutlineWidth: '',
	hlGradientSpeed: ' /s',
	cameraZPosition: 'm',
	fov: '°',
	cameraXRotation: '°',
	cameraUprightTilt: '°',
	gameTrailLength: ' f',
	trailWidth: '%',
	orthographicBackPanX: ' m',
	orthographicBackPanY: ' m',
	orthographicRightPanX: ' m',
	orthographicRightPanY: ' m',
	orthographicTopPanX: ' m',
	orthographicTopPanY: ' m',
	movementSmoothing: ' ms',
	eyeTrackingSmoothing: ' ms',
	noteJumpFixedDuration: ' s',
	saberOffset: ' m',
	trailLength: ' f',
	skipSeconds: ' s',
	skipSecondsShift: ' s',
};

// Dropped from stored and imported settings. A stored colorScores off (the JS player's plain scores) becomes the game's
// look.
const REMOVED = ['colorScores', 'environmentEffectsExpertPlus', 'firefoxSafeCanvas', 'firefoxFastCanvas', 'playlistAllDifficulties', 'showLasers', 'showTwister', 'showAudioColumns', 'showPlatform', 'showFloor', 'showLight', 'showDust', 'timeInBeats', 'hitSoundVolume'];
// antiAliasing 2x / 8x -> '4' (WebGPU draws 1 or 4 samples); mirrorQuality 'low' (the game's FakeMirror, not ported)
// -> 'medium', the cheapest that reflects the objects as Low does. `raw`: the stored or imported object (a JS player
// settings file with a custom hitSound and no hitSoundChoice chooses 'custom').
function migrate(settings, raw = settings) {
	if (raw.hitSoundChoice === undefined && raw.hitSound) settings.hitSoundChoice = 'custom';
	if (settings.colorScores === false && settings.hitScoreConfig === 'master') settings.hitScoreConfig = 'game';
	REMOVED.forEach(key => delete settings[key]);
	if (settings.antiAliasing !== undefined && String(settings.antiAliasing) !== '0') settings.antiAliasing = '4';
	if (settings.mirrorQuality === 'low') settings.mirrorQuality = 'medium';
	return settings;
}

// Settings without a feature yet: what each needs (their inputs are disabled with it as the tooltip).
export const UNSUPPORTED = {
	showHeartrate: 'replay custom data: HeartBeatQuest heart rate',
};

export class Settings {
	// page: values for this page only, over every other layer and never saved.
	constructor(page = {}) {
		this.user = defaults();
		this.listeners = [];
		this.layerListeners = [];
		try {
			const stored = JSON.parse(localStorage.getItem('settings'));
			if (stored) {
				Object.keys(stored).forEach(key => (this.user[key] = stored[key]));
				if (!this.user.randomScoreSource && stored.hasOwnProperty('randomScoreFromFriends')) {
					this.user.randomScoreSource = stored.randomScoreFromFriends ? 'friends' : 'all';
				}
				migrate(this.user, stored);
			}
		} catch (e) {}
		this.page = Object.assign({}, page);
		this.configuredKeys = new Set();
		// {values: {key: value}, sources: {key: text}, applied}, or null
		this.map = null;
		this.settings = {};
		this.compose();
	}

	get(key) {
		return this.settings[key];
	}

	userValue(key) {
		return this.user[key];
	}

	// Ranges store their input's string value, as the JS player does.
	num(key) {
		return parseFloat(this.settings[key]);
	}

	onChange(fn) {
		this.listeners.push(fn);
	}

	// fn(settings) after a map's request is set, applied or reverted.
	onLayers(fn) {
		this.layerListeners.push(fn);
	}

	set(key, value) {
		this.settings[key] = value;
		this.sync(key);
	}

	sync(key = null) {
		this.absorb();
		this.save();
		this.listeners.forEach(fn => fn(this.settings, key));
	}

	save() {
		try {
			localStorage.setItem('settings', JSON.stringify(this.user));
		} catch (e) {}
	}

	// Always the same object: modules keep `settings.settings`.
	compose() {
		const e = this.settings;
		Object.keys(e).forEach(k => !(k in this.user) && !(k in this.page) && delete e[k]);
		Object.assign(e, this.user);
		if (this.map && this.map.applied) Object.assign(e, this.map.values);
		Object.assign(e, this.page);
	}

	// Writes to the effective object land in their key's layer. A key an applied map request holds keeps the map's value;
	// the write becomes the user's, shown once the request is reverted.
	absorb() {
		const e = this.settings;
		const held = this.map && this.map.applied ? this.map.values : {};
		Object.keys(e).forEach(k => {
			if (k in this.page) this.page[k] = e[k];
			else if (k in held) {
				if (e[k] !== held[k]) {
					this.user[k] = e[k];
					e[k] = held[k];
				}
			} else this.user[k] = e[k];
		});
	}

	// Notifies each changed key's listeners as a change by hand. Returns the changed keys.
	relayer() {
		const before = Object.assign({}, this.settings);
		this.compose();
		const changed = Object.keys(this.settings).filter(k => before[k] !== this.settings[k]);
		changed.forEach(key => this.listeners.forEach(fn => fn(this.settings, key)));
		if (typeof document !== 'undefined') this.refreshInputs();
		this.layerListeners.forEach(fn => fn(this));
		return changed;
	}

	// request: {values: {key: value}, sources: {key: text}} or null
	setMap(request, applied) {
		this.map = request && Object.keys(request.values).length ? {values: Object.assign({}, request.values), sources: Object.assign({}, request.sources), applied: !!applied} : null;
		return this.relayer();
	}

	applyMap(on) {
		if (!this.map || this.map.applied === !!on) return [];
		this.map.applied = !!on;
		return this.relayer();
	}

	// Whose value a key shows: 'page', 'map' (an applied request) or null (the user's).
	holder(key) {
		if (key in this.page) return 'page';
		if (this.map && this.map.applied && key in this.map.values) return 'map';
		return null;
	}

	// Safari hides pitch compensation: its <audio> ignores playbackRate once routed through Web Audio.
	bind(root = document) {
		const ua = navigator.userAgent.toLowerCase();
		const safari = ua.indexOf('safari') !== -1 && ua.indexOf('chrome') === -1;
		Object.keys(this.settings).forEach(key => {
			const toggle = root.getElementById ? root.getElementById(key) : document.getElementById(key);
			if (!toggle) return;
			if (safari && (key === 'pitchCompensation' || key === 'pitchCompensationTreshold')) {
				const container = document.getElementById(key + 'Container');
				if (container) container.style.display = 'none';
				return;
			}
			if (toggle.type == 'checkbox') {
				toggle.addEventListener('input', () => {
					this.settings[key] = toggle.checked;
					this.sync(key);
				});
				toggle.checked = this.settings[key];
			} else if (toggle.type == 'range') {
				const label = document.getElementById(key + 'Label');
				toggle.addEventListener('input', () => {
					this.settings[key] = toggle.value;
					if (label) label.textContent = this.settings[key] + (UNITS[key] || '');
					this.sync(key);
				});
				toggle.value = this.settings[key];
				if (label) label.textContent = this.settings[key] + (UNITS[key] || '');
			} else if (toggle.type == 'select-one') {
				toggle.addEventListener('change', () => {
					this.settings[key] = toggle.value;
					this.sync(key);
				});
				toggle.value = this.settings[key];
			}
		});
		Object.entries(UNSUPPORTED).forEach(([id, reason]) => {
			const el = document.getElementById(id);
			if (!el) return;
			el.disabled = true;
			const row = el.closest('.row, .menuitem') || el;
			row.classList.add('unsupported');
			row.title = `${row.title ? row.title + '\n' : ''}Not available yet (needs ${reason})`;
		});
	}

	refreshInputs() {
		Object.keys(this.settings).forEach(key => {
			const el = document.getElementById(key);
			if (!el) return;
			if (el.type == 'checkbox') el.checked = this.settings[key];
			else if (el.type == 'range' || el.type == 'select-one') {
				el.value = this.settings[key];
				const label = document.getElementById(key + 'Label');
				if (label && el.type == 'range') label.textContent = this.settings[key] + (UNITS[key] || '');
			}
		});
	}

	// Embedded settings are a page layer. They notify the same consumers as UI changes without saving preferences.
	setPage(values) {
		for (const key of Object.keys(values)) this.configuredKeys.add(key);
		Object.assign(this.page, values);
		return this.relayer();
	}

	// An iframe's `loop` / `autoplay` params override unless the page configuration explicitly supplied one.
	shouldLoopReplays() {
		return this.configuredKeys.has('loopReplays') ? this.settings.loopReplays : this.iframeParam('loop', this.settings.loopReplays);
	}

	shouldAutoplayOnLoad() {
		return this.configuredKeys.has('autoplayOnLoad') ? this.settings.autoplayOnLoad : this.iframeParam('autoplay', this.settings.autoplayOnLoad);
	}

	iframeParam(name, fallback) {
		if (window.location !== window.parent.location) {
			const v = new URLSearchParams(location.search).get(name);
			if (v == 'true') return true;
			if (v == 'false') return false;
		}
		return fallback;
	}

	// The user's own values only (no map's or page's).
	exportFile() {
		const blob = new Blob([JSON.stringify(this.user, null, 2)], {type: 'application/json'});
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = 'web-replays-settings.json';
		document.body.appendChild(a);
		a.click();
		document.body.removeChild(a);
		URL.revokeObjectURL(url);
	}

	importText(text) {
		const settings = JSON.parse(text);
		// keys every settings file has, the JS player's too
		const required = ['headsetOpacity', 'reducedDebris'];
		if (required.some(k => !settings.hasOwnProperty(k))) {
			alert('Error: settings file appears to be corrupted.');
			return;
		}
		this.user = migrate(Object.assign(defaults(), settings), settings);
		this.compose();
		this.refreshInputs();
		this.sync();
		alert('Settings imported successfully!');
	}
}
