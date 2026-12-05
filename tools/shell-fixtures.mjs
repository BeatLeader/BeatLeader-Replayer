// The fixtures of the bsr-shell-* crates' tests and bsr-app's deeplink tests (the JS stays the reference): what the
// page's own modules compute, written to crates/<crate>/tests/fixtures/js*.json for the Rust ports to match.
//   node tools/shell-fixtures.mjs            (writes the fixtures)
//   node tools/shell-fixtures.mjs --check    (exit 1 when a fixture differs from what the JS computes now)
// Module-private code is taken from the files' source text and evaluated as it is.
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.join(HERE, '..');
const fixtures = crate => path.join(ROOT, 'crates', crate, 'tests', 'fixtures');
const OUT_NET = path.join(fixtures('bsr-shell-core'), 'js-net.json');
const OUT_HITSOUNDS = path.join(fixtures('bsr-shell-play'), 'js-hitsounds.json');
const OUT_SHELL = path.join(fixtures('bsr-shell-play'), 'js-shell.json');
const OUT_MAPVIEW = path.join(fixtures('bsr-shell-play'), 'js-mapview.json');
const OUT_MAPSETTINGS = path.join(fixtures('bsr-shell-play'), 'js-mapsettings.json');
const OUT_CINEMA = path.join(fixtures('bsr-shell-play'), 'js-cinema.json');
const OUT_HUD = path.join(fixtures('bsr-shell-hud'), 'js-hud.json');
const OUT_HSV = path.join(fixtures('bsr-shell-hud'), 'js-hsv.json');
const OUT_PLAYLIST = path.join(fixtures('bsr-shell-library'), 'js-playlist.json');
const OUT_MAPSFOLDER = path.join(fixtures('bsr-shell-library'), 'js-mapsfolder.json');
const OUT_REESABERS = path.join(fixtures('bsr-shell-reesabers'), 'js-reesabers.json');
const OUT_DEEPLINK = path.join(fixtures('bsr-app'), 'js-deeplink.json');

// net.js, with a stand-in `location` per site host
globalThis.location = {hostname: 'replayx.beatleader.com', host: 'replayx.beatleader.com', href: 'https://replayx.beatleader.com/', origin: 'https://replayx.beatleader.com'};
const net = await import(pathToFileURL(path.join(ROOT, 'web', 'net.js')).href);
const hosts = ['replayx.beatleader.com', 'replay.beatleader.xyz', 'replay.beatleader.net', 'localhost:3020', 'example.com'];
const urls = ['https://cdn.replays.beatleader.xyz/1-2-ExpertPlus-Standard-ABC.bsor', 'https://cdn.assets.beatleader.xyz/a.png', 'https://beatsaver.com/x'];
const links = [
	'https://cdn.discordapp.com/attachments/1/2/replay.bsor?ex=1',
	'https://api.beatleader.com/replay/1',
	'https://api.beatleader.xyz/replay/2',
	'https://api.beatleader.net/replay/3',
	'https://example.com/a.bsor',
];
const netCases = [];
for (const host of hosts) {
	globalThis.location.host = host;
	globalThis.location.hostname = host.split(':')[0];
	const api = net.getApiUrl();
	netCases.push({host, api, cdn: urls.map(u => net.replaceCdnUrl(u)), links: links.map(l => net.normalizeLink(l))});
}

// hitsounds.js's module-private draw / Picker / missCurve, with the constants they read
const src =fs.readFileSync(path.join(ROOT, 'web', 'hitsounds.js'), 'utf8').replace(/\r\n/g, '\n');
const take = start => {
	const i = src.indexOf(start);
	if (i < 0) throw new Error(`hitsounds.js: no ${start}`);
	const j = src.indexOf('\n}\n', i);
	return src.slice(i, j + 2);
};
const constant = name => {
	const m = new RegExp(`^const ${name} = ([^;]+);`, 'm').exec(src);
	if (!m) throw new Error(`hitsounds.js: no const ${name}`);
	return `const ${name} = ${m[1]};`;
};
const code = [constant('MISS_FADE'), constant('FOLLOW_RATE'), take('function draw('), take('class Picker {'), take('function missCurve(')].join('\n');
const {draw, Picker, missCurve} = new Function(`${code}\nreturn {draw, Picker, missCurve};`)();
const times = [0, 0.5, 1.25, 3.7555556, 17.003, 61.25, 133.333, 599.98, -0.25];
const draws = [];
for (const [k, t] of times.entries()) {
	const f = Math.fround(t);
	// bits: the draw x 2^32, an exact integer, so a JSON reader need not round a double's decimal text correctly
	for (const salt of [0, 1, 2]) draws.push({time: f, i: k * 7 + salt, salt, value: draw(f, k * 7 + salt, salt), bits: draw(f, k * 7 + salt, salt) * 4294967296});
}
const picks = [];
for (const n of [1, 2, 4, 10]) {
	const p = new Picker(n);
	const seq = [];
	for (let k = 0; k < 40; k++) seq.push(p.pick(draw(Math.fround(k * 0.37), k, 1)));
	picks.push({n, sequence: seq});
}
const curves = [0.05, 0.7, 1.5].map(d => ({duration: d, values: Array.from(missCurve(d))}));

const {shell, counts} = await shellFixtures();
const {hud, hudCounts} = await hudFixtures();
const {mapview, mapviewCounts, mapsfolder, mapsfolderCounts} = await mapViewFixtures();
const {mapsettings, mapsettingsCounts} = await mapSettingsFixtures();
const {hsvEdit, hsvEditCounts} = await hsvEditFixtures();
const {playlist, playlistCounts} = await playlistFixtures();
const {cinema, cinemaCounts} = await cinemaFixtures();
const {deeplink, deeplinkCounts} = await deeplinkFixtures();
const {reesabers, reesabersCounts} = await reesabersFixtures();
const outputs = [
	[OUT_NET, JSON.stringify({net: netCases}, null, 1) + '\n', `${netCases.length} hosts`],
	[OUT_HITSOUNDS, JSON.stringify({draws, picks, curves}, null, 1) + '\n', `${draws.length} draws, ${picks.length} pickers, ${curves.length} curves`],
	[OUT_SHELL, compact(shell) + '\n', counts],
	[OUT_HUD, compact(hud) + '\n', hudCounts],
	[OUT_MAPVIEW, compact(mapview) + '\n', mapviewCounts],
	[OUT_MAPSFOLDER, compact(mapsfolder) + '\n', mapsfolderCounts],
	[OUT_MAPSETTINGS, compact(mapsettings) + '\n', mapsettingsCounts],
	[OUT_HSV, compact(hsvEdit) + '\n', hsvEditCounts],
	[OUT_PLAYLIST, compact(playlist) + '\n', playlistCounts],
	[OUT_CINEMA, compact(cinema) + '\n', cinemaCounts],
	[OUT_DEEPLINK, compact(deeplink) + '\n', deeplinkCounts],
	[OUT_REESABERS, compact(reesabers) + '\n', reesabersCounts],
];
if (process.argv.includes('--check')) {
	let stale = false;
	for (const [file, text] of outputs) {
		const old = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
		if (old !== text) {
			console.log(`shell-fixtures: ${path.basename(file)} differs from what the JS computes now: run node tools/shell-fixtures.mjs`);
			stale = true;
		}
	}
	if (stale) process.exit(1);
	console.log('shell-fixtures: up to date');
} else {
	for (const [file, text, what] of outputs) {
		fs.mkdirSync(path.dirname(file), {recursive: true});
		fs.writeFileSync(file, text);
		console.log(`shell-fixtures: wrote ${file}: ${what}`);
	}
}

// JSON with one entry per line at the top two levels and arrays of plain values on one line (readable diffs, small).
function compact(v, depth = 0) {
	const pad = ' '.repeat(depth);
	if (Array.isArray(v)) {
		if (v.every(x => x === null || typeof x !== 'object') || depth > 3) return JSON.stringify(v);
		return '[\n' + v.map(x => pad + ' ' + compact(x, depth + 1)).join(',\n') + '\n' + pad + ']';
	}
	if (v && typeof v === 'object') {
		if (depth > 3) return JSON.stringify(v);
		// JSON.stringify's rule: a key whose value is undefined is left out
		const keys = Object.keys(v).filter(k => v[k] !== undefined);
		if (!keys.length) return '{}';
		return '{\n' + keys.map(k => pad + ' ' + JSON.stringify(k) + ': ' + compact(v[k], depth + 1)).join(',\n') + '\n' + pad + '}';
	}
	return JSON.stringify(v);
}

// settings.js, the setting modules, camera.js, song.js's clock -> js-shell.json. The page's own modules run against
// stand-ins: inert DOM elements (each records its listeners, so the fixture can fire the page's own handlers), a
// recording Player, a localStorage, an AudioContext clock and performance.now the scripts set. What the modules call is
// what the Rust ports must call.
async function shellFixtures() {
	const inert = name => {
		const el = {
			id: name,
			listeners: {},
			style: {},
			dataset: {},
			hidden: false,
			disabled: false,
			value: '',
			textContent: '',
			title: '',
			innerHTML: '',
			clientWidth: 0,
			clientHeight: 0,
			paused: false,
			ended: false,
			readyState: 4,
			playbackRate: 1,
			classList: {toggle() {}, add() {}, remove() {}, contains: () => false},
			addEventListener(type, fn) {
				(el.listeners[type] ||= []).push(fn);
			},
			removeEventListener() {},
			closest: () => el,
			querySelector: () => inert('child'),
			querySelectorAll: () => [],
			appendChild() {},
			prepend() {},
			after() {},
			setAttribute() {},
			getAttribute: () => null,
			removeAttribute() {},
			dispatchEvent() {},
			pause() {},
			play: () => Promise.resolve(),
			load() {},
		};
		return el;
	};
	const elements = new Map();
	const document = inert('document');
	document.getElementById = id => {
		if (!elements.has(id)) elements.set(id, inert(id));
		return elements.get(id);
	};
	document.createElement = tag => inert(tag);
	document.body = inert('body');
	document.body.clientWidth = 1280;
	document.documentElement = inert('html');
	document.activeElement = document.body;
	globalThis.document = document;
	const window = inert('window');
	globalThis.window = window;
	window.parent = window;
	globalThis.location.search = '';
	window.location = globalThis.location;
	globalThis.HTMLMediaElement = {HAVE_FUTURE_DATA: 3};
	globalThis.AudioBufferSourceNode = class {};
	const store = {};
	Object.defineProperty(globalThis, 'localStorage', {value: {getItem: k => (k in store ? store[k] : null), setItem: (k, v) => (store[k] = String(v))}, configurable: true, writable: true});
	let calls = [];
	const take = () => calls.splice(0);
	const plain = a => (a instanceof Float32Array ? Array.from(a) : Array.isArray(a) ? a.slice() : a);
	// reads are not recorded; no session: an empty jump_info
	const READS = {jump_info: () => [], map_chroma_capability: () => 'null', has_eye_tracking: () => false, has_tricks: () => false, env_parts: () => '[]'};
	const player = new Proxy({}, {get: (t, name) => (typeof name === 'symbol' ? undefined : READS[name] || ((...args) => void calls.push([name, args.map(plain)])))});
	globalThis.fetch = url => {
		if (String(url).includes('quest.obj')) calls.push(['fetch', [url]]);
		return new Promise(() => {});
	};
	let alerts = [];
	globalThis.alert = msg => alerts.push(msg);
	// GameView's 120 ms jump timer: queued, flushed after each step (its timer stays set until its callback ran)
	let timers = [];
	globalThis.setTimeout = fn => (timers.push(fn), timers.length);
	globalThis.clearTimeout = () => {};
	const flush = () => {
		while (timers.length) timers.shift()();
	};
	let perfNow = 0;
	Object.defineProperty(globalThis, 'performance', {value: {now: () => perfNow}, configurable: true, writable: true});

	const web = name => import(pathToFileURL(path.join(ROOT, 'web', name)).href);
	const S = await web('settings.js');
	const {Cameras} = await web('camera.js');
	const {GameView} = await web('gameplay.js');
	const {Colors} = await web('colors.js');
	const {ViewerSwitches} = await web('viewer.js');
	const {Song} = await web('song.js');

	const defaultsWide = S.defaults();
	document.body.clientWidth = 500;
	const defaultsNarrow = S.defaults();
	document.body.clientWidth = 1280;
	const storedCases = [
		null,
		'{}',
		'{"volume":0.5,"unknownKey":"x","colorScores":false,"hitScoreConfig":"master","antiAliasing":"8","mirrorQuality":"low","environmentEffectsExpertPlus":"all"}',
		'{"hitSound":"data:audio/ogg;base64,T2dnUw","hitsoundName":"x.ogg"}',
		'{"hitSound":"data:abc","hitSoundChoice":"tick"}',
		'{"randomScoreSource":"","randomScoreFromFriends":true}',
		'{"randomScoreFromFriends":true}',
		'{"antiAliasing":0,"pixelRatio":"1.5","camera":{"px":1,"py":2,"pz":3,"rx":0.5,"ry":-0.25}}',
		'{"antiAliasing":"0","colorScores":true}',
		// the old absolute hit level: dropped, the master kept, the parts' defaults
		'{"volume":"0.6","hitSoundVolume":"0.8","volumeMixed":true,"soundDelay":"0.1"}',
		'not json',
		'[1,2]',
		'"ab"',
		'5',
		'0',
		'null',
	];
	const stored = storedCases.map(text => {
		if (text === null) delete store.settings;
		else store.settings = text;
		const s = new S.Settings({});
		return {stored: text, user: JSON.stringify(s.user), effective: JSON.stringify(s.settings)};
	});
	delete store.settings;
	// every run from the defaults: each save writes the stand-in localStorage
	const fresh = page => {
		delete store.settings;
		return new S.Settings(page);
	};
	const layerRun = (page, steps) => {
		const s = fresh(page);
		return steps.map(step => {
			let changed = null;
			if (step.op === 'map') changed = s.setMap(step.request, step.applied);
			else if (step.op === 'apply') changed = s.applyMap(step.on);
			else if (step.op === 'set') s.set(step.key, step.value);
			else if (step.op === 'write') {
				s.settings[step.key] = step.value;
				s.sync(step.key);
			}
			return {...step, changed, user: JSON.stringify(s.user), effective: JSON.stringify(s.settings), page: JSON.stringify(s.page), holders: ['showHud', 'noteJumpType', 'headsetOpacity', 'volume'].map(k => s.holder(k))};
		});
	};
	const request = {values: {noteJumpType: 'static', noteJumpFixedDuration: 0.7, showHud: false, brandNewKey: 3}, sources: {noteJumpType: 'Player options', showHud: 'UI'}};
	const layerSteps = [
		{op: 'map', request, applied: true},
		{op: 'set', key: 'showHud', value: true},
		{op: 'set', key: 'volume', value: 0.8},
		{op: 'apply', on: false},
		{op: 'apply', on: false},
		{op: 'apply', on: true},
		{op: 'write', key: 'noteJumpType', value: 'dynamic'},
		{op: 'map', request: {values: {}, sources: {}}, applied: true},
		{op: 'map', request, applied: false},
		{op: 'map', request: null, applied: false},
		{op: 'set', key: 'headsetOpacity', value: 50},
	];
	const layers = {user: layerRun({}, layerSteps), game: layerRun(S.GAME_SETTINGS, layerSteps)};
	const imports = [
		'{"headsetOpacity":20,"reducedDebris":false,"hitSound":"abc","mirrorQuality":"low","extra":[1,{"a":null}]}',
		'{"headsetOpacity":20}',
		'[1]',
	].map(text => {
		alerts = [];
		const s = fresh({});
		s.importText(text);
		return {text, alerts, user: JSON.stringify(s.user), effective: JSON.stringify(s.settings)};
	});
	// num() is parseFloat of the value
	const numValues = ['12.5px', ' 3', true, null, [1, 2], {}, '', 'Infinity', '-Infinity', '1e3', '.5', 0, -0.4, '0x10', '1.5e', [], 'abc'];
	const nums = numValues.map(v => {
		const s = fresh({});
		s.settings.volume = v;
		return {value: v, num: String(s.num('volume'))};
	});
	// volume.js: the levels as the settings hold them (a range's string, a number, garbage), the hotkeys' / wheel's steps
	const V = await web('volume.js');
	const volumeSets = [{}, {volume: '0.6'}, {volume: '0.5', musicMix: '0.4', hitSoundMix: '0.8'}, {volume: 1.4, musicMix: -1, hitSoundMix: 'abc'}, {volume: null, musicMix: '1', hitSoundMix: '0.25'}, {volume: '0.123', musicMix: '0.777', hitSoundMix: '0.333'}];
	const volume = {
		levels: volumeSets.map(values => {
			const s = fresh({});
			Object.assign(s.settings, values);
			return {values, levels: V.volumeLevels(k => s.get(k))};
		}),
		steps: [0, 0.3, 0.325, 0.97, 1, 0.1 + 0.2, -0.5, NaN].flatMap(v => [true, false].flatMap(up => [true, false].map(fine => ({value: v, up, fine, step: V.stepVolume(v, up, fine)})))),
	};

	// the setting modules, in main.js's order
	const notices = [];
	const notify = (text, icon) => notices.push([text, icon]);
	const ALT = {noteJumpType: 'static', noteJumpStartBeatOffset: '0.5', arcVisibility: 'high', environmentEffects: 'strobeFilter', mirrorQuality: 'medium', maxShockwaveParticles: '0', antiAliasing: '0', environment: 'classic', lightshowMode: 'full-lightshow', cinemaQuality: '480', colorOverrideType: 'notes', colorPreset: 'custom', settingsTab: 'colors', hitScoreConfig: 'game', mapSettingsOverrides: 'ignore', uiAnimations: 'never', hitSoundChoice: 'tick', badCutSound: 'game', trailType: 'dim', randomScoreSource: 'friends', playlistPick: 'all'};
	const alt = (key, v) => {
		if (key in ALT) return ALT[key];
		if (typeof v === 'boolean') return !v;
		if (typeof v === 'number') return v + 1.5;
		if (typeof v === 'string') {
			if (/^#[0-9a-f]{6}$/i.test(v)) return '#123456';
			if (/Gradient$/.test(key)) return '#ff0000,#00ff00,#0000ff';
			if (v === 'off') return 'gradient';
			if (v === 'color') return 'off';
			if (v === 'gradient') return 'color';
			return v + 'x';
		}
		if (Array.isArray(v)) return [{id: 'a'}];
		return {abc: 100};
	};
	const sweep = Object.entries(S.defaults()).flatMap(([key, v]) => [
		{op: 'set', key, value: alt(key, v)},
		{op: 'set', key, value: v},
	]);
	const extra = [
		{op: 'set', key: 'colorOverride', value: true},
		{op: 'set', key: 'saberAColor', value: '#ABCDEF'},
		{op: 'set', key: 'redBGColor', value: '#FF1F81'},
		{op: 'set', key: 'redBGColor', value: '#ff0000'},
		{op: 'set', key: 'bombColor', value: '#112233'},
		{op: 'set', key: 'colorOverrideType', value: 'notes'},
		{op: 'profile', value: {id: 5, profileSettings: {leftSaberColor: '#AABBCCDD', environmentColor0Boost: '#010203', environmentColorW: 'bad', obstaclesColor: ' #00ff00 ', environmentColor1: '#123456'}}},
		{op: 'set', key: 'colorOverrideType', value: 'all'},
		{op: 'set', key: 'applyPlayerSettings', value: false},
		{op: 'set', key: 'applyPlayerSettings', value: true},
		{op: 'profile', value: null},
		{op: 'set', key: 'trailType', value: 'timeDependence'},
		{op: 'set', key: 'goodTdColor', value: 'zz1122'},
		{op: 'set', key: 'trailLength', value: '30'},
		{op: 'set', key: 'trailType', value: 'slim'},
		{op: 'set', key: 'trailType', value: 'none'},
		{op: 'set', key: 'trailWidth', value: '250'},
		{op: 'set', key: 'trailType', value: 'bright'},
		{op: 'set', key: 'orthographicRightEnabled', value: true},
		{op: 'fullscreen', view: 'Right'},
		{op: 'fullscreen', view: 'Back'},
		{op: 'fullscreen', view: 'Back'},
		{op: 'fullscreen', view: 'Right'},
		{op: 'set', key: 'orthographicRightEnabled', value: false},
		{op: 'session', on: true, slider: 17.5},
		{op: 'set', key: 'noteJumpType', value: 'static'},
		{op: 'set', key: 'noteJumpFixedDuration', value: '0.8'},
		{op: 'set', key: 'noteJumpType', value: 'distance'},
		{op: 'set', key: 'noteJumpType', value: 'dynamic'},
		{op: 'set', key: 'noteJumpStartBeatOffset', value: '-0.25'},
		{op: 'reset', first: false},
		{op: 'set', key: 'noteJumpType', value: 'distance'},
		{op: 'reset', first: true},
		{op: 'set', key: 'highlightErrors', value: true},
		{op: 'preview', on: true},
		{op: 'preview', on: true},
		{op: 'preview', on: false},
		{op: 'set', key: 'headsetOpacity', value: 0},
		{op: 'set', key: 'headsetOpacity', value: 50},
		{op: 'set', key: 'hlOutlineMiss', value: 'gradient'},
		{op: 'set', key: 'hlOutlineMissGradient', value: 'nonsense,#ff0000'},
		{op: 'set', key: 'hlTintBadCut', value: 'color'},
		{op: 'set', key: 'hlTintBadCutColor', value: 'not-hex'},
		{op: 'set', key: 'noteScale', value: 'abc'},
		{op: 'set', key: 'saberWidth', value: ''},
		{op: 'set', key: 'antiAliasing', value: '4.7'},
		{op: 'set', key: 'arcVisibility', value: 'toString'},
		{op: 'sync'},
	];
	// each run's modules alone: drop the listeners earlier runs' modules added
	const clearListeners = () => {
		for (const el of [...elements.values(), document, window]) el.listeners = {};
	};
	const applyRun = (pageName, page, steps) => {
		take();
		clearListeners();
		const s = fresh(page);
		const cameras = new Cameras(player, s, notify);
		const cameraInit = take();
		const gv = new GameView(player, s);
		const colors = new Colors(player, s, {gameView: pageName === 'game'});
		const switches = new ViewerSwitches(player, s, cameras, {});
		const init = take();
		const out = steps.map(step => {
			if (step.op === 'set') s.set(step.key, step.value);
			else if (step.op === 'sync') s.sync();
			else if (step.op === 'profile') colors.replayPlayer(step.value);
			else if (step.op === 'fullscreen') document.getElementById('orthographic' + step.view + 'Fullscreen').listeners.click.forEach(fn => fn());
			else if (step.op === 'session') {
				gv.session = step.on;
				gv.slider.valueAsNumber = step.slider;
			} else if (step.op === 'reset') gv.reset(step.first);
			else if (step.op === 'preview') gv.setPreview(step.on);
			else if (step.op === 'environment') switches.environment(step.pack, null);
			flush();
			return {...step, calls: take()};
		});
		return {page: pageName, cameraInit, init, steps: out};
	};
	// the object switches over a URL's view (query.js viewPage: page values), as viewer.js applies them
	const Q = await web('query.js');
	const viewQuery = 'hide=bombs,decor&hud=0&zenWalls=all';
	const objectSteps = [
		{op: 'set', key: 'showNotes', value: false},
		{op: 'set', key: 'showNotes', value: true},
		{op: 'set', key: 'showDecorWalls', value: true},
		{op: 'set', key: 'showSabers', value: false},
		{op: 'set', key: 'showHeadset', value: false},
		{op: 'set', key: 'showBombs', value: true},
		{op: 'sync'},
		{op: 'set', key: 'showSabers', value: true},
		{op: 'set', key: 'showHeadset', value: true},
		{op: 'set', key: 'zenWalls', value: 'decor'},
		{op: 'set', key: 'showHud', value: true},
		{op: 'set', key: 'showWalls', value: false},
		// lightshowMode: the gameplay objects and every interactable wall hidden
		{op: 'set', key: 'lightshowMode', value: 'full-lightshow'},
		{op: 'set', key: 'showNotes', value: false},
		{op: 'set', key: 'showDecorWalls', value: false},
		{op: 'set', key: 'lightshowMode', value: 'Full-Lightshow'},
		{op: 'set', key: 'showNotes', value: true},
		{op: 'set', key: 'lightshowMode', value: 'full'},
		{op: 'set', key: 'showDecorWalls', value: true},
	];
	// the loaded environment's pack names hidePlatform's part (viewer.js EnvParts)
	const envSteps = [
		{op: 'environment', pack: 'thefirst'},
		{op: 'set', key: 'hidePlatform', value: true},
		{op: 'environment', pack: 'nice'},
		{op: 'set', key: 'envParts', value: {nice: ['lights:a', 'obj:platform'], thefirst: ['b']}},
		{op: 'set', key: 'envParts', value: {nice: ['c', 'c'], '7': ['d']}},
		{op: 'set', key: 'envParts', value: {nice: 'x'}},
		{op: 'environment', pack: '7'},
		{op: 'environment', pack: ''},
		{op: 'set', key: 'hidePlatform', value: false},
		{op: 'environment', pack: 'thefirst'},
		{op: 'set', key: 'environmentEffects', value: 'off'},
		{op: 'sync'},
	];
	const viewRun = {...applyRun('view', Q.viewPage(Q.viewOf(new URLSearchParams(viewQuery))), objectSteps), query: viewQuery};
	const apply = [applyRun('user', {}, [...sweep, ...extra, ...objectSteps, ...envSteps]), applyRun('game', S.GAME_SETTINGS, extra), viewRun];

	const view =document.getElementById('view');
	view.clientWidth = 1280;
	view.clientHeight = 720;
	const fire = (target, type, ev) => (target.listeners[type] || []).forEach(fn => fn(ev));
	const cameraRun = (search, storedText, steps) => {
		take();
		notices.length = 0;
		location.search = search;
		if (storedText === null) delete store.settings;
		else store.settings = storedText;
		clearListeners();
		const s = new S.Settings({});
		delete store.settings;
		const c = new Cameras(player, s, notify);
		const state = () => [...c.position, c.pitch, c.yaw, ...c.velocity, c.zoom, c.pov, c.previewPov];
		const init = {calls: take(), state: state(), fpvCameraIsOn: s.get('fpvCameraIsOn')};
		const out = steps.map(step => {
			let query = null;
			if (step.op === 'key') {
				const ev = {code: step.code, keyCode: step.keyCode || 0, shiftKey: !!step.shift, metaKey: !!step.meta};
				document.activeElement = step.focus === false ? inert('input') : document.body;
				fire(document, step.down ? 'keydown' : 'keyup', ev);
				document.activeElement = document.body;
			} else if (step.op === 'blur') fire(window, 'blur', {});
			else if (step.op === 'mouse') {
				const ev = {button: step.button || 0, clientX: step.x, clientY: step.y};
				if (step.type === 'down') fire(view, 'mousedown', ev);
				else fire(window, step.type === 'move' ? 'mousemove' : 'mouseup', ev);
			} else if (step.op === 'touch') {
				const touches = (step.points || []).map(([x, y]) => ({pageX: x, pageY: y}));
				if (step.type === 'start') fire(view, 'touchstart', {targetTouches: touches});
				else fire(window, step.type === 'move' ? 'touchmove' : 'touchend', {touches});
			} else if (step.op === 'update') c.update(step.dt);
			else if (step.op === 'preset') c.preset(step.which);
			else if (step.op === 'save') document.getElementById('cameraSave').listeners.click.forEach(fn => fn());
			else if (step.op === 'restore') c.restoreFromSettings();
			else if (step.op === 'query') query = c.positionQuery();
			else if (step.op === 'preview') c.setPreview(step.on);
			else if (step.op === 'toHead') c.toHead();
			else if (step.op === 'snap') c.snap();
			return {...step, calls: take(), state: state(), notices: notices.splice(0), query, camera: JSON.stringify(s.get('camera') ?? null), fpvCameraIsOn: s.get('fpvCameraIsOn')};
		});
		return {search, stored: storedText, init, steps: out};
	};
	const dt = 1 / 60;
	const ups = (n, d = dt) => Array.from({length: n}, () => ({op: 'update', dt: d}));
	const cameraSteps = [
		...ups(1),
		{op: 'key', down: true, code: 'KeyW', keyCode: 87},
		{op: 'key', down: true, code: 'KeyW', keyCode: 87},
		...ups(5),
		{op: 'key', down: false, code: 'KeyW'},
		...ups(3),
		{op: 'key', down: true, code: 'KeyD', keyCode: 68},
		{op: 'key', down: true, code: 'KeyC', keyCode: 67},
		...ups(4, 0.021),
		{op: 'blur'},
		...ups(2),
		{op: 'mouse', type: 'down', button: 0, x: 100, y: 100},
		{op: 'mouse', type: 'move', x: 130, y: 90},
		{op: 'mouse', type: 'move', x: 80, y: 1600},
		{op: 'mouse', type: 'up', x: 80, y: 1600},
		{op: 'mouse', type: 'move', x: 0, y: 0},
		{op: 'mouse', type: 'down', button: 2, x: 0, y: 0},
		{op: 'mouse', type: 'move', x: 50, y: 50},
		...ups(1),
		{op: 'key', down: true, code: 'KeyS', keyCode: 83},
		...ups(1, 0.25),
		...ups(1),
		{op: 'key', down: false, code: 'KeyS'},
		{op: 'touch', type: 'start', points: [[10, 10]]},
		{op: 'touch', type: 'move', points: [[50, 30]]},
		{op: 'touch', type: 'move', points: [[60, 20]]},
		{op: 'touch', type: 'end', points: []},
		{op: 'touch', type: 'move', points: [[0, 0]]},
		{op: 'touch', type: 'start', points: [[0, 0], [100, 0]]},
		{op: 'touch', type: 'move', points: [[0, 0], [150, 0]]},
		...ups(3),
		{op: 'touch', type: 'move', points: [[0, 0]]},
		{op: 'touch', type: 'end', points: []},
		...ups(2),
		{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
		...ups(1),
		{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
		{op: 'key', down: true, code: 'KeyQ', keyCode: 81, shift: true},
		...ups(1),
		{op: 'key', down: true, code: 'KeyE', keyCode: 69, shift: true},
		{op: 'key', down: true, code: 'KeyR', keyCode: 82, shift: true},
		{op: 'query'},
		{op: 'mouse', type: 'down', button: 0, x: 0, y: 0},
		{op: 'mouse', type: 'move', x: -31.25, y: 125},
		{op: 'mouse', type: 'up', x: 0, y: 0},
		{op: 'query'},
		{op: 'save'},
		{op: 'preset', which: 'left'},
		{op: 'restore'},
		...ups(1),
		{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
		{op: 'preset', which: 'right'},
		{op: 'preview', on: true},
		{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
		{op: 'preview', on: true},
		{op: 'preview', on: false},
		{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
		{op: 'toHead'},
		...ups(1),
		{op: 'key', down: true, code: 'KeyA', keyCode: 65, focus: false},
		{op: 'key', down: true, code: 'KeyS', keyCode: 83, meta: true},
		{op: 'key', down: true, code: 'KeyX', keyCode: 88},
		...ups(2),
		{op: 'query'},
		{op: 'snap'},
	];
	const camera = [
		cameraRun('', null, cameraSteps),
		cameraRun('?cpx=1.5&cpy=&cpz=abc&crx=0.1', null, [...ups(1), {op: 'query'}]),
		cameraRun('?forceFpv=true', null, ups(1)),
		cameraRun('?rawHead=1', null, [{op: 'preview', on: true}, ...ups(1)]),
		cameraRun('', '{"saveFpvToggle":false,"fpvCameraIsOn":true}', ups(1)),
		cameraRun('', '{"saveFpvToggle":true,"fpvCameraIsOn":true}', [...ups(1), {op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true}]),
		// first person into a map preview (the free camera there), the preview's own player camera, back to a replay (first
		// person again, the stored choice untouched); a preset ends the preview's player camera
		cameraRun('', '{"saveFpvToggle":true,"fpvCameraIsOn":true}', [
			...ups(1),
			{op: 'preview', on: true},
			...ups(1),
			{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
			...ups(1),
			{op: 'preview', on: true},
			{op: 'preview', on: false},
			...ups(1),
			{op: 'preview', on: true},
			{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
			{op: 'preset', which: 'left'},
			...ups(1),
			{op: 'preview', on: false},
			{op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true},
			{op: 'preview', on: true},
			{op: 'preview', on: false},
		]),
		cameraRun('?rawHead=1', null, [{op: 'preview', on: true}, {op: 'key', down: true, code: 'KeyF', keyCode: 70, shift: true}, {op: 'preview', on: false}, {op: 'preview', on: true}]),
		cameraRun('', '{"savedCameraDefault":true,"camera":{"px":1,"py":2,"pz":3,"rx":0.5,"ry":-0.25}}', [...ups(1), {op: 'query'}]),
	];
	location.search = '';

	// song.js's clock. A buffer source node records its start and holds the copy's stall (stalledAt, takeResume); the
	// element records a start as its currentTime set. syncToMedia / checkMedia are off: not native (the voice is ours).
	const clockRun = (setup, steps) => {
		const events = [];
		const context = {
			currentTime: 0,
			state: 'running',
			sampleRate: 48000,
			destination: {},
			createGain: () => ({gain: {value: 1, cancelScheduledValues() {}}, connect() {}, disconnect() {}}),
			createBufferSource: () => {
				const node = {
					buffer: null,
					playbackRate: {value: 1},
					stalledAt: null,
					resumed: null,
					connect() {},
					disconnect() {},
					start: (when, offset) => events.push(['start', 'copy', when, offset, node.playbackRate.value]),
					stop: () => events.push(['stop']),
					takeResume: () => {
						const r = node.resumed;
						node.resumed = null;
						return r;
					},
				};
				return node;
			},
			addEventListener() {},
			suspend: () => {
				context.state = 'suspended';
				events.push(['suspend']);
				return Promise.resolve();
			},
			resume: () => {
				context.state = 'running';
				events.push(['resume']);
				return Promise.resolve();
			},
		};
		const song = new Song(context);
		song.syncToMedia = current => current;
		song.checkMedia = () => {};
		if (setup.silent) song.noSong();
		if (setup.copy) {
			song.buffer = {duration: 200, length: 200 * 48000, numberOfChannels: 2, getChannelData: () => new Float32Array(0)};
			song.copyReady = true;
		}
		if (setup.media) {
			const audio = inert('song');
			let position = 0;
			Object.defineProperty(audio, 'currentTime', {
				get: () => position,
				// the element follows a copy voice too, muted: a start only while it is the voice
				set: v => {
					position = v;
					if (song.isMediaSource()) events.push(['start', 'media', context.currentTime, v, song.speed]);
				},
			});
			audio.duration = 200;
			const node = {connect() {}, disconnect() {}};
			song.media = {src: 'song', audio, node, loaded: true};
			song.audio = audio;
		}
		events.length = 0;
		const out = steps.map(step => {
			let value = null;
			if (step.op === 'ctx') context.currentTime = step.t;
			else if (step.op === 'now') perfNow = step.t * 1000;
			else if (step.op === 'read') value = song.currentTime();
			else if (step.op === 'start') song.start(step.t);
			else if (step.op === 'pause') song.pause();
			else if (step.op === 'resume') song.resume();
			else if (step.op === 'seek') song.seek(step.t);
			else if (step.op === 'speed') song.setSpeed(step.rate);
			else if (step.op === 'pitch') song.setPitchCompensation(step.enabled, step.threshold);
			else if (step.op === 'stall') song.source.stalledAt = step.at;
			else if (step.op === 'unstall') {
				song.source.stalledAt = null;
				song.source.resumed = {position: step.position, time: step.time};
			} else if (step.op === 'at') value = song.contextTimeAt(step.t);
			else if (step.op === 'state') value = [song.playing, song.pendingSeek, song.picksMedia(), song.wantsBufferSource(), song.isMediaSource()];
			return {...step, value, events: events.splice(0).filter(e => e[0] !== 'stop')};
		});
		return {setup, steps: out};
	};
	const at = (ctx, now) => [{op: 'ctx', t: ctx}, {op: 'now', t: now}];
	const read = (ctx, now) => [...at(ctx, now), {op: 'read'}];
	const clock = [
		clockRun({silent: true}, [
			...read(1, 10),
			...at(1, 10),
			{op: 'start', t: 5},
			...read(1, 10),
			...read(1, 10.75),
			{op: 'pause'},
			...read(1, 12),
			{op: 'seek', t: 20},
			...read(1, 12.5),
			{op: 'resume'},
			...read(1, 13.25),
			{op: 'speed', rate: 2},
			...read(1, 14),
			{op: 'speed', rate: 0},
			...read(1, 15),
			{op: 'speed', rate: 0.005},
			...read(1, 15.5),
			{op: 'speed', rate: 1.5},
			{op: 'seek', t: -3},
			...read(1, 16),
			{op: 'state'},
			{op: 'at', t: 4},
		]),
		clockRun({copy: true}, [
			...at(1, 100),
			{op: 'start', t: 10},
			...read(1, 100),
			...read(1.02, 100.02),
			...read(1.04, 100.04),
			...read(1.5, 100.5),
			// the context clock stands still between render quanta: the frame time carries it, at most MAX_CLOCK_LEAD
			...read(1.5, 100.52),
			...read(1.5, 100.7),
			...read(1.52, 100.71),
			{op: 'at', t: 11},
			{op: 'pause'},
			...read(1.53, 100.8),
			...read(1.53, 101.5),
			{op: 'resume'},
			...read(1.53, 101.6),
			...read(1.6, 101.67),
			{op: 'seek', t: 30},
			...read(1.6, 101.7),
			...read(1.7, 101.8),
			{op: 'speed', rate: 0.05},
			...read(1.9, 102),
			{op: 'state'},
			{op: 'speed', rate: 1.25},
			...read(2.1, 102.2),
			{op: 'stall', at: 30.5},
			...read(2.2, 102.3),
			{op: 'at', t: 31},
			...read(2.4, 102.5),
			{op: 'unstall', position: 30.5, time: 2.45},
			...read(2.5, 102.6),
			...read(2.6, 102.7),
			{op: 'at', t: 31},
			{op: 'pitch', enabled: false, threshold: 0.1},
			...read(2.7, 102.8),
			{op: 'pause'},
			{op: 'speed', rate: 0.5},
			...read(2.8, 102.9),
			{op: 'state'},
			{op: 'resume'},
			...read(2.8, 103),
			...read(2.9, 103.1),
			{op: 'speed', rate: 0},
			...read(3, 103.2),
			...read(3.5, 103.7),
		]),
		clockRun({copy: true, media: true}, [
			...at(2, 50),
			{op: 'state'},
			{op: 'start', t: 10},
			...read(2, 50),
			...read(2.25, 50.25),
			{op: 'speed', rate: 0.05},
			...read(2.5, 50.5),
			...read(3.5, 51.5),
			{op: 'state'},
			{op: 'speed', rate: 1},
			...read(3.75, 51.75),
			{op: 'pause'},
			...read(4, 52),
			{op: 'speed', rate: 0.05},
			{op: 'state'},
			...read(4, 52.5),
			{op: 'resume'},
			...read(4, 52.6),
			...read(4.5, 53.1),
			{op: 'pitch', enabled: false, threshold: 0.1},
			...read(4.75, 53.35),
			{op: 'speed', rate: 2},
			...read(5, 53.6),
			{op: 'state'},
			{op: 'pitch', enabled: true, threshold: 0},
			...read(5.25, 53.85),
			{op: 'state'},
			{op: 'pause'},
			{op: 'pitch', enabled: true, threshold: 3},
			{op: 'state'},
			{op: 'seek', t: 40},
			{op: 'resume'},
			...read(5.5, 54.1),
			{op: 'at', t: 41},
			{op: 'state'},
		]),
	];
	const shell = {defaults: {wide: defaultsWide, narrow: defaultsNarrow}, game: S.GAME_SETTINGS, stored, layers, imports, nums, volume, apply, camera, clock};
	const n = arr => arr.reduce((a, r) => a + r.steps.length, 0);
	return {shell, counts: `${stored.length} stored configs, ${layerSteps.length * 2} layer steps, ${imports.length} imports, ${n(apply)} apply steps, ${n(camera)} camera steps, ${n(clock)} clock steps`};
}

// The in-world HUD and the hit scores -> js-hud.json: tmp-text.js, hsv-config.js, arrow-glyphs.js, hit-scores.js and
// hud.js over stand-ins (over shellFixtures'): hud.js's wasm import stubbed (msdf_alpha only paints the loading texts'
// DOM copy of the atlas), files read from web/ by their URLs, image sizes from the PNG headers, 2D contexts that draw
// nothing (the app decodes the atlas pixels from the same PNGs).
async function hudFixtures() {
	const {registerHooks} = await import('node:module');
	registerHooks({
		resolve(specifier, context, next) {
			if (specifier === './pkg/bsr_web.js' && String(context.parentURL || '').endsWith('/hud.js')) return {url: 'data:text/javascript,export function msdf_alpha() {}', shortCircuit: true};
			return next(specifier, context);
		},
	});
	const WEB = path.join(ROOT, 'web');
	const fileOf = url => path.join(WEB, String(url).split('?')[0]);
	const pngSize = f => {
		const b = fs.readFileSync(f);
		return {width: b.readUInt32BE(16), height: b.readUInt32BE(20)};
	};
	globalThis.fetch = async url => ({ok: true, status: 200, json: async () => JSON.parse(fs.readFileSync(fileOf(url), 'utf8')), blob: async () => ({file: fileOf(url)})});
	globalThis.createImageBitmap = async blob => pngSize(blob.file);
	const ctx2d = () => new Proxy({}, {get: (t, k) => (k === 'getImageData' ? (x, y, w, h) => ({data: new Uint8ClampedArray(w * h * 4)}) : k in t ? t[k] : () => {}), set: (t, k, v) => ((t[k] = v), true)});
	globalThis.OffscreenCanvas = class {
		constructor(w, h) {
			this.width = w;
			this.height = h;
		}
		getContext() {
			return ctx2d();
		}
	};
	globalThis.Image = class {
		set src(u) {
			Object.assign(this, pngSize(fileOf(u)));
			Promise.resolve().then(() => this.onload());
		}
	};
	globalThis.requestAnimationFrame = () => 0;
	document.createElement = () => ({width: 0, height: 0, style: {}, classList: {add() {}, toggle() {}, remove() {}}, addEventListener() {}, getContext: () => ctx2d()});
	let now = 0;
	Object.defineProperty(globalThis, 'performance', {value: {now: () => now}, configurable: true, writable: true});
	const mod = name => import(pathToFileURL(path.join(WEB, name)).href);
	const T = await mod('tmp-text.js');
	const H = await mod('hsv-config.js');
	const {addArrowGlyphs} = await mod('arrow-glyphs.js');
	const HS = await mod('hit-scores.js');
	const {Hud} = await mod('hud.js');

	// tmp-text.js layouts: the font placed as hit-scores.js load places it, with the arrows
	const font = new T.TmpFont(JSON.parse(fs.readFileSync(path.join(WEB, 'assets', 'hitscores', 'teko-medium-sdf.json'), 'utf8')));
	font.atlasX = 0;
	font.atlasY = 512;
	const arrows = addArrowGlyphs(font);
	let fnv = 0x811c9dc5;
	for (const v of arrows.alpha) fnv = Math.imul(fnv ^ v, 16777619) >>> 0;
	const arrowFixture = {glyphs: [0x2190, 0x2191, 0x2192, 0x2193, 0x2196, 0x2197, 0x2198, 0x2199].map(c => [c, ...Object.values(font.glyphs.get(c))]), band: [arrows.x, arrows.y, arrows.w, arrows.h], fnv, sum: arrows.alpha.reduce((a, v) => a + v, 0)};
	const texts = [
		'115', '0', '1234567890', ' 42 ', 'MISS', 'X', '%s', 'trail ', '\n', '', '  ', 'tab\there', 'Ünïcödé ß', 'emoji 😀 x', '😀<b>b</b>😀😀<size=50%>s<br>n', '<color=#f00 😀>x',
		'<size=150%><u>115</u></size>', '<color=#ff4f4f> - </color>', '<alpha=#80><size=80%>20', '<alpha=#4C>110',
		'a<b>b</b>c<i>i</i><i angle=30>j</i><i angle=500>k', '<b><i>bi</i></b>', '<b>never closed', 'unclosed <b and >',
		'<u color=#00ff00>under</u> <s>strike</s> <s color=#f00a>s2</s>', '<color=#ff000080><u>u</u></color>',
		'<mark=#ff000080 padding=1,2,3,4>hi</mark> <mark color=#00f>x</mark><mark>y</mark>', '<size=50%><mark>m</mark></size>',
		'H<sub>2</sub>O x<sup>2</sup>', '<size=+5>a<size=-2>b</size><size=2em>c</size>d',
		'<cspace=0.5em>sp</cspace>ace <mspace=0.6em>1.1:2,3</mspace> <mspace=10 duospace=1>1.1:2</mspace>',
		'<indent=10%>ind\nline2</indent> <line-indent=2em>li</line-indent>', '<line-height=50%>a\nb</line-height>\nc',
		'<align=left>L\n<align=right>R</align>\nC', '<pos=50%>p<pos=1em>q <space=2em>r <voffset=1em>v</voffset>w', '<width=50%>w\nx</width>',
		'<rotate=45>r</rotate><scale=2>s</scale>', '<lowercase>ABC</lowercase> <uppercase>abc</uppercase> <allcaps>x</allcaps> <smallcaps>Small Caps</smallcaps>',
		'a<br>b\\nc', '<noparse><b>bold?</b></noparse><b>bold</b>', '<#00ff00>green</color> <color=red>red</color> <color="blue">b</color> <color=nope>n</color> <#12>bad',
		'<unknown>tag <font=x>f</font> <sprite=1> <a href=x>link</a> <link=1>l</link> <page><nobr>n</nobr>', '<margin=5>m</margin> <font-weight=700>fw</font-weight> <align=justified>j',
		'↑↗→↘↓↙←↖ arrows', '<size=80%>%B</u>x\n<u>y</u>z',
	];
	const optsSets = {score: HS.SCORE_TEXT, hsv: HS.HSV_TEXT, scoreRich: {...HS.SCORE_TEXT, richText: true, style: 2}, scoreRich0: {...HS.SCORE_TEXT, richText: true, style: 0}};
	const plainQuad = q => ({pts: q.pts, uv: q.uv || null, bold: !!q.bold, color: q.color || null, alpha: q.alpha === undefined ? null : q.alpha, solid: !!q.solid});
	const layouts = [];
	for (const [name, o] of Object.entries(optsSets)) for (const text of texts) layouts.push({opts: name, text, quads: T.textQuads(T.layoutText(text, font, o)).map(plainQuad)});

	// hsv-config.js: loading, judging, picks
	const loadInputs = [
		H.writeConfig(H.hsvDefaultConfig()),
		H.writeConfig(H.hsvVanillaConfig()),
		H.writeConfig(H.masterConfig()),
		'{"majorVersion": 3, "minorVersion": 7, "patchVersion": 4, // c\n "judgments": [{"threshold": 100, "text": "%s", "color": [1, 0.5, 0, 1],},], "chainHeadJudgments": [{"threshold": 0, "text": "%s"}] /* x */}',
		'{"majorVersion": 2, "minorVersion": 0, "patchVersion": 0, "judgments": [{"threshold": 110, "text": "a", "color": [1,1,1,1]}, {"threshold": 0, "text": "b", "color": [1,0,0,1]}], "accuracyJudgments": [{"threshold": 10, "text": "x"}], "useFixedPos": true, "fixedPosX": 1, "fixedPosY": 2, "fixedPosZ": 3}',
		'{"majorVersion": 3, "minorVersion": 2, "patchVersion": 0, "judgments": [{"threshold": 0, "text": "z"}, {"threshold": 100, "text": "a"}], "timeDependenceJudgments": [{"threshold": 0.1, "text": "a"}, {"threshold": 0.5, "text": "b"}]}',
		'{"majorVersion": 4}',
		'{}',
		'nope',
		'[1]',
		{majorVersion: 3, minorVersion: 7, patchVersion: 4, judgments: [{threshold: 1, text: 'a'}, {threshold: 5, text: 'b', fade: true}, {threshold: 5}], chainHeadJudgments: [{threshold: 0, fade: true}], timeDependenceDecimalPrecision: 200, beforeCutAngleJudgments: [{threshold: 1}, {threshold: 1}]},
		{majorVersion: 3, minorVersion: 7, patchVersion: 4, judgments: [null], chainHeadJudgments: []},
		{majorVersion: 3, minorVersion: 7, patchVersion: 4, displayMode: 'bogus', judgments: [], chainHeadJudgments: []},
		{majorVersion: 3, minorVersion: 7, patchVersion: 4, judgments: [{threshold: '1.5'}], chainHeadJudgments: []},
		{MajorVersion: '3', minorversion: 7, PATCHVERSION: 4, displayMode: 3, doIntermediateUpdates: 'TRUE', assumeMaxPostSwing: 1, judgments: [{threshold: ' 7 ', text: 5, color: '[1, 2, 3, 4]'}, {threshold: 2, color: [1e-7, 1, 1, 1]}, {threshold: 1, color: [-1, 0, 0, 1]}, {threshold: 0, color: {r: 1}}], chainHeadJudgments: [{threshold: 0, color: [[1, 1, 1, 1]]}], fixedPosition: {x: 1, Y: '2'}, targetPositionOffset: {z: 3}, chainLinkDisplay: {text: null, color: [0.5, 0.5, 0.5, 1]}, badCutDisplays: [{text: 'a', type: 1}, {text: 'b', type: 'bomb'}, {text: 'c'}], missDisplays: [{text: 'm', color: [1, 0, 0, 1]}]},
		{majorVersion: 3, minorVersion: 7, patchVersion: 4, judgments: {}, chainHeadJudgments: []},
		{majorVersion: -1},
		{majorVersion: 3, minorVersion: 7, patchVersion: 4, judgments: [], chainHeadJudgments: [], timeDependenceDecimalOffset: 39, timeDependenceJudgments: [{threshold: 0.5}, {threshold: 0.4999999}]},
	];
	const loads = loadInputs.map(input => {
		const r = H.loadConfig(input);
		return {input, state: r.state, usable: r.usable, warnings: r.warnings, migrated: r.migrated, error: !!r.error, config: r.config ? H.writeConfig(r.config) : null};
	});
	const custom = H.loadConfig({
		majorVersion: 3,
		minorVersion: 7,
		patchVersion: 4,
		displayMode: 'format',
		judgments: [
			{threshold: 113, text: '%b|%c|%a|%t|%B|%C|%A|%T|%d|%s|%p|%%|%n|%x|%', color: [1, 1, 1, 1]},
			{threshold: 100, text: '<color=yellow>%s</color> %d', color: [0, 1, 0, 1], fade: true},
			{threshold: 50, text: '%s<size=50%>%p%</size>', color: [1, 0, 0, 1], fade: true},
			{threshold: 0, text: '%s', color: [0.2, 0.2, 0.2, 1]},
		],
		chainHeadJudgments: [{threshold: 80, text: 'H%s', color: [0, 0, 1, 1]}, {threshold: 0, text: 'h%s', color: [0, 1, 1, 1], fade: true}],
		chainLinkDisplay: {text: 'L%s', color: [1, 0, 1, 1]},
		beforeCutAngleJudgments: [{threshold: 70, text: '+'}, {threshold: 0, text: '-'}],
		accuracyJudgments: [{threshold: 15, text: '<u>'}, {threshold: 10, text: '~'}],
		afterCutAngleJudgments: [{threshold: 30, text: '+'}],
		timeDependenceDecimalPrecision: 3,
		timeDependenceDecimalOffset: 1,
		timeDependenceJudgments: [{threshold: 0.5, text: 'hi %t %% %n %q'}, {threshold: 0, text: 'lo %t'}],
		randomizeBadCutDisplays: false,
		badCutDisplays: [{text: 'WD', color: [1, 1, 0, 1], type: 'WrongDirection'}, {text: 'WC', color: [1, 0, 1, 1], type: 'WrongColor'}, {text: 'B', color: [0, 1, 1, 1], type: 'Bomb'}, {text: 'A<b>!</b>', color: [1, 1, 1, 1], type: 'All'}],
		randomizeMissDisplays: true,
		missDisplays: [{text: 'MISS 1', color: [1, 0, 0, 1]}, {text: 'MISS 2', color: [1, 0.5, 0, 1]}, {text: '<i>m3</i>', color: [1, 1, 1, 1]}],
		fixedPosition: null,
		targetPositionOffset: {x: 0.5, y: 0.25, z: -1},
	}).config;
	const configs = {
		default: H.loadConfig(H.writeConfig(H.hsvDefaultConfig())).config,
		vanilla: H.loadConfig(H.writeConfig(H.hsvVanillaConfig())).config,
		custom,
		scoreOnTop: {...custom, displayMode: 'scoreOnTop'},
		directions: {...custom, displayMode: 'directions'},
		textOnly: {...custom, displayMode: 'textOnly'},
		none: {...custom, displayMode: 'none'},
		numeric: {...custom, displayMode: 'numeric'},
	};
	const detailCases = [];
	for (const gameplay of ['normal', 'chainHead', 'chainLink', 'bomb']) {
		for (const [before, center, after, nz] of [[70, 15, 30, 0.05], [70, 14, 29, 0.3333], [55, 10, 12, 0.75], [0, 0, 0, 0], [70, 15, 0, 1], [30, 13, 30, 0.123456]]) {
			const max = gameplay === 'chainHead' ? 85 : gameplay === 'chainLink' ? 20 : 115;
			const total = gameplay === 'chainLink' ? 20 : gameplay === 'chainHead' ? before + center : before + center + after;
			detailCases.push({gameplay, before, center, after, total, max, cutNormal: [Math.sqrt(1 - nz * nz) * 0.6, Math.sqrt(1 - nz * nz) * -0.8, nz], notePosition: [0.3, 1.2, 0], cutPoint: [0.1, 1.25, 0.05]});
		}
	}
	const judgeds = [];
	for (const [name, c] of Object.entries(configs)) for (const d of detailCases) judgeds.push({config: name, details: d, ...H.judge(c, d)});
	const offs = [];
	for (const n of [[0, 1, 0], [1, 0, 0], [0.7, 0.7, 0], [-0.7, 0.7, 0], [0.3, -0.9, 0.3], [0, 0, 1]]) for (const p of [[0.5, 1, 0], [-0.5, 1, 0]]) offs.push({n, p, arrow: H.offDirection(n, p, [0, 1, 0])});
	const pickCases = [];
	for (const kind of ['miss', 'bad', 'bomb']) for (const ok of [true, false]) for (const ordinal of [0, 1, 5]) for (const random of [0, 0.4, 0.999]) {
		const d = H.pickDisplay(custom, kind, ok, ordinal, random);
		pickCases.push({kind, ok, ordinal, random, text: d ? d.text : null});
	}

	// hit-scores.js: the quads of frames with synthetic effect records, per look
	const KIND = {good: 0, bad: 1, miss: 2, bomb: 3};
	const GP = {normal: 0, chainHead: 1, chainLink: 2, bomb: 3};
	const rec = o => {
		const a = new Array(HS.REC).fill(0);
		a[0] = KIND[o.kind];
		a[1] = GP[o.gameplay || 'normal'];
		a[2] = o.event;
		a[3] = o.spawn;
		a[4] = o.anim;
		[a[5], a[6], a[7]] = o.pos;
		[a[8], a[9], a[10], a[11]] = o.rot || [0, 0, 0, 1];
		a[12] = o.before ?? 70;
		a[13] = o.center ?? 15;
		a[14] = o.after ?? 30;
		a[15] = o.afterSpawn ?? 10;
		a[16] = o.afterFinal ?? 30;
		a[17] = o.finished ? 1 : 0;
		a[18] = o.finishedSpawn ? 1 : 0;
		(o.def || [15, 0, 70, 0, 30, 0]).forEach((v, i) => (a[19 + i] = v));
		(o.cutNormal || [0.6, -0.79, 0.12]).forEach((v, i) => (a[25 + i] = v));
		(o.notePosition || [0.3, 1.2, 1.5]).forEach((v, i) => (a[28 + i] = v));
		(o.cutPoint || [0.25, 1.22, 1.5]).forEach((v, i) => (a[31 + i] = v));
		a[34] = o.ok === false ? 0 : 1;
		a[38] = 0;
		a[39] = o.spawn;
		a[41] = o.late ? 1 : 0;
		a[42] = o.ordinal || 0;
		a[43] = o.spawn;
		return a;
	};
	const r45 = [0, Math.sin(Math.PI / 8), 0, Math.cos(Math.PI / 8)];
	const effects = [
		rec({kind: 'good', event: 1, spawn: 10, anim: 10.01, pos: [-0.9, 1.1, 1.6], finished: true, finishedSpawn: false}),
		rec({kind: 'good', event: 2, spawn: 10.1, anim: 10.12, pos: [0.3, 0.6, 1.5], before: 70, center: 15, after: 30, afterSpawn: 30, finished: true, finishedSpawn: true}),
		rec({kind: 'good', event: 3, spawn: 10.2, anim: 10.2, pos: [0.9, 1.6, 1.6], before: 40, center: 9, after: 12, afterSpawn: 5, afterFinal: 20, rot: r45}),
		rec({kind: 'good', gameplay: 'chainHead', event: 4, spawn: 10.25, anim: 10.26, pos: [-0.3, 0.6, 1.5], def: [15, 0, 70, 0, 0, 0], after: 0, afterSpawn: 0, afterFinal: 0, finished: true}),
		rec({kind: 'good', gameplay: 'chainLink', event: 5, spawn: 10.3, anim: 10.3, pos: [0.3, 1.1, 1.5], def: [0, 0, 0, 0, 0, 20], before: 0, center: 0, after: 0, afterSpawn: 0, afterFinal: 0, finished: true, finishedSpawn: true}),
		rec({kind: 'bad', event: 6, spawn: 10.05, anim: 10.06, pos: [-0.5, 1.0, 1.5], ok: true, ordinal: 0}),
		rec({kind: 'bad', event: 7, spawn: 10.15, anim: 10.16, pos: [0.5, 1.0, 1.5], ok: false, ordinal: 1}),
		rec({kind: 'bad', event: 8, spawn: 10.15, anim: 10.16, pos: [0.5, 0.5, 1.5], late: true}),
		rec({kind: 'miss', event: 9, spawn: 10.0, anim: 10.0, pos: [0.8, 0.4, 0.6], ordinal: 0}),
		rec({kind: 'miss', event: 10, spawn: 10.35, anim: 10.35, pos: [-0.8, 1.4, 0.6], ordinal: 1, rot: r45}),
		rec({kind: 'bomb', event: 11, spawn: 10.2, anim: 10.21, pos: [0, 0.9, 1.5]}),
		rec({kind: 'good', event: 12, spawn: 10.4, anim: 10.4, pos: [0, 1.0, 1.5], before: 20, center: 3, after: 0, afterSpawn: 0, afterFinal: 0}),
	];
	const recs = new Float32Array([...effects.flat(), 1.25]);
	let ft = 1;
	let ctx = null;
	const hsPlayer = {floor_type: () => ft, hit_scores: () => recs, set_hit_score_quads: a => (hsOut = Array.from(a)), set_hud_atlas() {}};
	let hsOut = null;
	const hsSettings = {values: {hitScores: true}, get: k => hsSettings.values[k]};
	const hs = new HS.HitScores(hsPlayer, hsSettings, {gameView: false, context: () => ctx});
	await hs.load();
	const looks = [
		{name: 'game', entry: {kind: 'game', config: null}},
		{name: 'master', entry: {kind: 'master', config: H.masterConfig()}},
		{name: 'masterGolf', entry: {kind: 'master', config: H.masterConfig()}, ctx: 16 + 1},
		{name: 'hsv-default', entry: {kind: 'hsv', config: configs.default}, ft: 0},
		{name: 'hsv-vanilla', entry: {kind: 'hsv', config: configs.vanilla}, italics: false},
		{name: 'custom', entry: {kind: 'hsv', config: custom}},
	];
	const hitFrames = [];
	// every text the looks lay out, with its options, becomes a layout case of its own
	const seenTexts = new Map();
	const layoutOf = hs.text.bind(hs);
	hs.text = (text, opts) => {
		seenTexts.set(JSON.stringify([text, opts]), {text, opts});
		return layoutOf(text, opts);
	};
	for (const look of looks) {
		hs.setEntry(look.entry);
		ft = look.ft ?? 1;
		ctx = look.ctx ?? null;
		hsSettings.values.hitScoreItalics = look.italics ?? true;
		for (const t of [9.99, 10.1, 10.3, 10.55, 10.9, 11.5]) {
			hsOut = null;
			hs.shown = true;
			hs.frame(t, true);
			hitFrames.push({look: look.name, time: t, floorType: ft, context: ctx, italicsOff: look.italics === false, quads: hsOut});
		}
	}
	for (const {text, opts} of seenTexts.values()) layouts.push({opts: null, inline: {fontSize: opts.fontSize, style: opts.style, richText: !!opts.richText, parseCtrl: !!opts.parseCtrl, hsv: opts.rect[0] === 20}, text, quads: T.textQuads(T.layoutText(text, font, opts)).map(plainQuad)});
	const sprites = Object.fromEntries(Object.entries(hs.sprites).map(([k, s]) => [k, [s.x, s.y, s.w, s.h, ...s.size]]));
	// the Rust side reads the records back as f32
	const hitScores = {recs: Array.from(recs), sprites, frames: hitFrames, builtins: {default: H.writeConfig(configs.default), vanilla: H.writeConfig(configs.vanilla)}};

	// hud.js: the in-world quads per update
	let cur = {hud: [], cam: [0, 1.7, 0, 0, 0, 0, 1, 60, 0]};
	let emitted = [];
	const hudPlayer = {score_hud: () => new Float32Array(cur.hud), camera_state: () => new Float32Array(cur.cam), set_hud: a => emitted.push(Array.from(a)), set_hud_atlas() {}};
	const hudSettings = {settings: {showHud: true, showFps: false}};
	const hud = new Hud(hudPlayer, hudSettings);
	await hud.load;
	const S0 = [123456, 200000, 2, 0.5, 17, 40, 0, 0.951234, 0.5, 0.97];
	const hudSteps = [
		{now: 0, ui: {session: false}},
		{now: 16, ui: {session: true}, hud: S0},
		{now: 120, ui: {session: true}, hud: S0},
		{now: 300, ui: {session: true}, hud: S0},
		{now: 600, ui: {session: true}, hud: [123789, 200000, 4, 0.25, 18, 40, 0, 0.95, 0.52, 0.97]},
		{now: 640, ui: {session: true}, hud: [123789, 200000, 4, 0.25, 18, 40, 0, 0.95, 0.52, 0.97]},
		{now: 700, ui: {session: true}, hud: [124500, 200000, 8, 0, 30, 40, 3, 0.9012, 0.0004, 0.9566]},
		{now: 760, ui: {session: true}, hud: [124500, 200000, 8, 0, 30, 40, 3, 0.9012, 0.0, 0.9566]},
		{now: 1400, ui: {session: true}, hud: [1000000, 1100000, 1, 1, 0, 400, 12, 0.88, 1, 0.9]},
		{now: 1500, ui: {session: true, fps: 60, replayFps: 90}, hud: [1000000, 1100000, 1, 1, 0, 400, 12, 0.88, 1, 0.9], settings: {showHud: true, showFps: true}},
		{now: 1600, ui: {session: true, paused: true, fps: 59, replayFps: 90}, hud: [1000000, 1100000, 1, 1, 0, 400, 12, 0.88, 1, 0.9], settings: {showHud: true, showFps: true}},
		{now: 1700, ui: {session: true, finished: true}, hud: [1000000, 1100000, 1, 1, 0, 400, 12, 0.88, 1, 0.9]},
		{now: 1800, ui: {session: true, finished: true}, hud: [1000000, 1100000, 1, 1, 0, 400, 12, 0.88, 1, 0.9], hover: true},
		{now: 1900, ui: {session: true}, hud: S0, cam: [0, 1.7, 0, 0, 0, 0, 1, 60, 90]},
		{now: 2000, ui: {session: true}, hud: S0, cam: [0, 1.7, 0, 0, 0, 0, 1, 60, -37.5]},
		{now: 2100, ui: {session: true}, hud: S0, settings: {showHud: false, showFps: false}},
		{now: 2200, ui: {session: true, preview: true, fps: 75}, hud: S0, settings: {showHud: true, showFps: true}},
		{now: 2300, ui: {session: false}},
		{now: 2400, ui: {session: true}, hud: []},
		// lightshowMode 'full-lightshow': no scores, title or restart button; the FPS stays
		{now: 2500, ui: {session: true, fps: 60, replayFps: 90}, hud: S0, settings: {showHud: true, showFps: true, lightshowMode: 'full-lightshow'}},
		{now: 2600, ui: {session: true, paused: true}, hud: S0, settings: {showHud: true, showFps: false, lightshowMode: 'full-lightshow'}},
		{now: 2700, ui: {session: true, finished: true}, hud: S0, settings: {showHud: true, showFps: false, lightshowMode: 'full-lightshow'}},
		{now: 2800, ui: {session: true, finished: true}, hud: S0, settings: {showHud: true, showFps: false, lightshowMode: 'full'}},
	];
	const hudOut = hudSteps.map(step => {
		now = step.now;
		cur = {hud: step.hud || [], cam: step.cam || [0, 1.7, 0, 0, 0, 0, 1, 60, 0]};
		hudSettings.settings = step.settings || {showHud: true, showFps: false};
		hud.restartButton.hover = !!step.hover;
		emitted = [];
		hud.update({session: false, preview: false, paused: false, finished: false, gesture: false, loadingText: '', fps: 0, replayFps: 0, ...step.ui});
		return {...step, cam: cur.cam, quads: emitted.length ? emitted[emitted.length - 1] : null};
	});

	const out = {layouts, arrows: arrowFixture, loads, judgeds, offs, picks: pickCases, hitScores, hud: hudOut};
	return {hud: out, hudCounts: `${layouts.length} layouts, ${loads.length} config loads, ${judgeds.length} judgments, ${pickCases.length} picks, ${hitFrames.length} hit score frames, ${hudOut.length} HUD updates`};
}

// map-view.js's tools and maps-folder.js's listing -> js-mapview.json. Infinity (placeLabels' minWidth) is written as
// null.
async function mapViewFixtures() {
	const M = await import(pathToFileURL(path.join(ROOT, 'web', 'map-view.js')).href);
	const F = await import(pathToFileURL(path.join(ROOT, 'web', 'maps-folder.js')).href);
	const clamp = [0, 1, 1.4, 1.5, 2.5, 7, 63.49, 63.5, 64, 65, 1000, -3, '', ' ', '7', ' 12 ', '64', '99', '3.5', '0'].map(v => [v, M.clampValue(v)]);
	const scale = [];
	for (let v = 1; v <= 64; v++) scale.push([v, M.scaleValue(v, true), M.scaleValue(v, false), M.nudgeValue(v, true), M.nudgeValue(v, false)]);
	const stored = [null, '', 'x', '[[1,4],[4,64]]', '[[2,9],[1,64]]', '[[2,9],[1,65]]', '[[0,9],[1,6]]', '[["2",9],[1,6]]', '[[2.5,9],[1,6]]', '[[2,9]]', '[[2,9,3],[1,6]]', '{"a":1}', '[[64,64],[1,1]]', ' [[3, 7], [5, 16]] '].map(t => [t, M.parsePrecision(t)]);
	const origins = [[0], [0, 16], [0, 7.25, 33.5], [0, 0.5, 1], [0, 100.3333]];
	const beats = [0, 0.001, 0.3, 0.5, 1, 3.9995, 7.25, 7.2505, 15.99, 16, 16.0004, 33.4, 33.5, 40, 100.3333, 105];
	const stepSizes = [1 / 4, 1 / 3, 4 / 64, 2 / 9, 1, 3, 5 / 7, 1 / 64, 0];
	const steps = [];
	for (const o of origins) for (const b of beats) for (const s of stepSizes) for (const d of [1, -1]) steps.push([o, b, s, d, M.stepBeat(b, s, d, o)]);
	// wheel event runs (each a fresh WheelSteps): [deltaY, deltaX, shiftKey, deltaMode, now] -> steps
	const runs = [
		[[-100, 0, false, 0, 0], [100, 0, false, 0, 50], [-120, 0, false, 0, 100], [-50, 0, false, 0, 150], [49, 0, false, 0, 200]],
		[[-3, 0, false, 1, 0], [1, 0, false, 1, 10], [-1, 0, false, 2, 20], [0.5, 0, false, 1, 30]],
		Array.from({length: 14}, (_, i) => [-10, 0, false, 0, i * 16]),
		[[-30, 0, false, 0, 0], [-30, 0, false, 0, 100], [-30, 0, false, 0, 600], [-30, 0, false, 0, 700], [-30, 0, false, 0, 800], [-30, 0, false, 0, 900]],
		[[0, -100, true, 0, 0], [0, 100, true, 0, 10], [0, -100, false, 0, 20], [0, 0, true, 0, 30], [20, 0, false, 0, 40], [-25, 0, false, 0, 50], [60, 0, false, 0, 60]],
		[[33, 0, false, 0, 0], [33, 0, false, 0, 1], [33, 0, false, 0, 2], [-33, 0, false, 0, 3]],
	];
	const wheel = runs.map(run => {
		const w = new M.WheelSteps();
		return run.map(([deltaY, deltaX, shiftKey, deltaMode, now]) => [deltaY, deltaX, shiftKey, deltaMode, now, w.take({deltaY, deltaX, shiftKey, deltaMode}, now)]);
	});
	const marks = [{time: 1}, {time: 5}, {time: 5.005}, {time: 20.2857}, {time: 60}];
	const lookups = [];
	for (const t of [-1, 0.99, 1, 1.005, 1.02, 5, 5.3, 5.41, 20, 20.29, 20.6, 59.99, 60, 61]) for (const tol of [0.01, 0.4]) lookups.push([t, tol, marks.indexOf(M.bookmarkAfter(marks, t)), marks.indexOf(M.bookmarkBefore(marks, t, tol))]);
	// label rows: deterministic tracks of bookmarks (an LCG)
	let seed = 12345;
	const rnd = () => ((seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) / 4294967296);
	const labels = [];
	for (const track of [354, 599, 600, 1404, 2400]) {
		for (let k = 0; k < 6; k++) {
			const n = 3 + Math.floor(rnd() * 34);
			const xs = Array.from({length: n}, () => Math.round(rnd() * track * 10) / 10).sort((a, b) => a - b);
			const items = xs.map(x => ({x, width: rnd() < 0.1 ? 0 : Math.min(180, 20 + Math.ceil(rnd() * 160))}));
			for (const minWidth of [40, Infinity]) labels.push({track, minWidth: minWidth === Infinity ? null : minWidth, items: items.map(i => [i.x, i.width]), placed: M.placeLabels(items, track, {minWidth}).map(p => [p.row, p.left, p.width])});
		}
	}
	const colors = [null, [1, 1, 1, 1], [0, 0, 0, 1], [0.5, 0.5, 0.5, 1], [1.2, -0.1, 0.3, 1], [0.62, 0.62, 0.66, 1], [0.1, 0.9, 0.2, 1], [0.7, 0.6, 0.2], [0.002, 0.998, 0.5, 0.4]].map(c => [c, M.bookmarkCss(c)]);
	const kinds = [
		['MyMap', ['Info.dat', 'song.ogg', 'ExpertPlusStandard.dat']],
		['Beat Saber', ['Beat Saber_Data', 'Beat Saber.exe']],
		['Beat Saber_Data', ['CustomLevels', 'Managed']],
		['data', ['customwiplevels']],
		['CustomWIPLevels', ['a', 'b']],
		['customwiplevels', []],
		['CustomLevels', ['1a2b (Song - Mapper)']],
		['x', ['INFO.DAT']],
	].map(([name, children]) => [name, children, F.classifyFolder(name, children)]);
	const v2 = {_version: '2.1.0', _songName: 'Song', _songSubName: 'Sub', _songAuthorName: 'Artist', _levelAuthorName: 'Mapper', _beatsPerMinute: 128, _coverImageFilename: 'cover.jpg', _songFilename: 'song.egg', _environmentName: 'BTSEnvironment', _difficultyBeatmapSets: [{_beatmapCharacteristicName: 'Standard', _difficultyBeatmaps: [{_difficulty: 'ExpertPlus', _customData: {_difficultyLabel: 'Pain'}}, {_difficulty: 'Easy'}, {_difficulty: 'Hard'}]}, {_beatmapCharacteristicName: 'Lawless', _difficultyBeatmaps: [{_difficulty: 'Expert'}]}]};
	const v4 = {version: '4.0.1', song: {title: 'Title 4', subTitle: '', author: 'Band'}, audio: {songFilename: 'song.ogg', bpm: 174}, coverImageFilename: 'c.png', environmentNames: ['WeaveEnvironment', 'BTSEnvironment'], difficultyBeatmaps: [{characteristic: 'OneSaber', difficulty: 'Normal', beatmapAuthors: {mappers: ['A', 'B']}}, {characteristic: 'Standard', difficulty: 'Expert', beatmapAuthors: {mappers: ['B', 'C']}, customData: {difficultyLabel: 'X'}}, {difficulty: 'Easy'}]};
	const infoTexts = [
		JSON.stringify(v2),
		JSON.stringify(v4),
		'﻿' + JSON.stringify(v2),
		'garbage{' + JSON.stringify(v4).slice(1),
		'\u0000' + JSON.stringify({_difficultyBeatmapSets: [{_difficultyBeatmaps: [{_difficulty: 'Normal'}]}]}),
		JSON.stringify({difficultyBeatmaps: []}),
		JSON.stringify({_difficultyBeatmapSets: []}),
		'{"broken": ',
		'[1, 2]',
		'"text"',
		'null',
		JSON.stringify({something: 1}),
	];
	const infos = infoTexts.map(text => {
		const info = F.parseInfo(text);
		return [text, info, info ? F.badges(info) : null];
	});
	const cards = [
		{folder: '1a2b (Song - Mapper)', info: F.parseInfo(JSON.stringify(v2))},
		{folder: 'WIP thing', info: F.parseInfo(JSON.stringify(v4))},
		{folder: 'empty', info: null},
	];
	const queries = ['', '  ', 'song', 'SONG mapper', 'band c', 'title 4', 'wip', 'pain', 'artist zzz', '1a2b', 'sub artist'];
	const filters = queries.map(q => [q, cards.map(c => F.matchesFilter(c, q))]);
	const now = Date.UTC(2026, 10, 21, 12, 0, 0);
	const agos = [0, 1000, 59999, 60000, 3599999, 3600000, 86399999, 86400000, 86400000 * 59, 86400000 * 60, 86400000 * 400, -5000].map(d => [now - d, now, F.ago(now - d, now)]);
	return {
		mapview: {clamp, scale, stored, steps, wheel, lookups, labels, colors},
		mapviewCounts: `${clamp.length} values, ${steps.length} beat steps, ${wheel.length} wheel runs, ${lookups.length} bookmark lookups, ${labels.length} label rows`,
		mapsfolder: {kinds, infos, cards, filters, agos},
		mapsfolderCounts: `${infos.length} Info.dat summaries, ${filters.length} filters`,
	};
}

// map-settings.js -> js-mapsettings.json: mapRequest on map-settings-tests.mjs's requests and more, each on several
// difficulties; skippedLines; vivifyMarks.
async function mapSettingsFixtures() {
	const S = await import(pathToFileURL(path.join(ROOT, 'web', 'map-settings.js')).href);
	const requests = [
		{_chroma: {_disableChromaEvents: false, _disableEnvironmentEnhancements: false, _disableNoteColoring: false}, _colors: {_overrideDefaultColors: false}, _environments: {_overrideEnvironments: false}, _graphics: {_maxShockwaveParticles: 0, _mirrorGraphicsSettings: 3}, _playerOptions: {_environmentEffectsFilterDefaultPreset: 'AllEffects', _hideNoteSpawnEffect: true}},
		{_playerOptions: {_environmentEffectsFilterDefaultPreset: 'AllEffects', _environmentEffectsFilterExpertPlusPreset: 'NoEffects'}},
		{_playerOptions: {_environmentEffectsFilterDefaultPreset: 'StrobeFilter'}},
		{_chroma: {_disableEnvironmentEnhancements: false}, _graphics: {_mainEffectGraphicsSettings: 1, _maxShockwaveParticles: 0, _screenDisplacementEffectsEnabled: true}, _modifiers: {_noFailOn0Energy: true}, _playerOptions: {_leftHanded: false, _noteJumpDurationTypeSettings: 'Dynamic', _reduceDebris: false}},
		{_graphics: {_smokeGraphicsSettings: 0}},
		{_colors: {_overrideDefaultColors: true}, _playerOptions: {_noTextsAndHuds: true, _sfxVolume: 0, _saberTrailIntensity: 0}},
		{_playerOptions: {_sfxVolume: 1.4}},
		{_environments: {_overrideEnvironmenrts: false}, _graphics: {_mainEffectGraphicsSetting: 1}},
		{_colors: {}},
		{_environments: {_overrideEnvironments: true}},
		{_graphics: {_mainEffectGraphicsSettings: true}},
		{_graphics: {_mainEffectGraphicsSettings: 0}},
		{_graphics: {_mirrorGraphicsSettings: '0', _smokeGraphicsSettings: 'True'}},
		{_graphics: {_mirrorGraphicsSettings: 1}},
		{_graphics: {_mirrorGraphicsSettings: 2}},
		{_graphics: {_mirrorGraphicsSettings: 2.5}},
		{_graphics: {_mirrorGraphicsSettings: 3.5, _maxShockwaveParticles: -0.5}},
		{_graphics: {_mirrorGraphicsSettings: ' +2 ', _mainEffectGraphicsSettings: '-1', _smokeGraphicsSettings: ' false '}},
		{_graphics: {_maxShockwaveParticles: 2}},
		{_graphics: {_maxShockwaveParticles: 0}},
		{_graphics: {_screenDisplacementEffectsEnabled: 0}},
		{_playerOptions: {_reduceDebris: 'true', _hideNoteSpawnEffect: true}, _chroma: {_disableNoteColoring: 1}, _graphics: {_mirrorGraphicsSettings: 'high'}},
		{_playerOptions: {_environmentEffectsFilterDefaultPreset: 1}},
		{_playerOptions: {_saberTrailIntensity: 3}},
		{_playerOptions: {_saberTrailIntensity: true, _reduceDebris: 0.5, _noTextsAndHuds: null}},
		null,
		{_graphics: 5},
		[],
		{_countersPlus: {_mainEnabled: false}, _uiTweaks: {_comboEnabled: false}, _chroma: {_forceZenModeWalls: true}},
		{_uiTweaks: {_comboEnabled: false, _energyEnabled: false}, _modifiers: {_noFailOn0Energy: true, _songSpeed: 'Faster'}, _playerOptions: {_leftHanded: false, _playerHeight: 1.8, _adaptiveSfx: 2}, _noteTweaks: {_x: 1}, _graphics: {_burnMarkTrailsEnabled: true}},
		{_playerOptions: {_unknownField: 1}, _somethingElse: {_a: 1}, _environments: {_overrideEnvironments: 1}},
	];
	const difficulties = ['Easy', 'Hard', 'ExpertPlus', 'expertplus', ''];
	const requestsOut = [];
	for (const r of requests) for (const d of difficulties) {
		const m = S.mapRequest(r, d);
		requestsOut.push([r, d, m, S.skippedLines(m.skipped)]);
	}
	const controlled = [null, {}, {settings: []}, {settings: ['notes']}, {settings: ['trailType', 'trailLength', 'tipTrail', 'saberWidth', 'noteScale']}, {settings: ['goodTdColor', 'badTdColor', 'gameTrailLength', 'trailWidth', 'notes', 'trailType']}];
	const marks = controlled.map(c => [c, S.vivifyMarks(c)]);
	return {mapsettings: {requests: requestsOut, marks}, mapsettingsCounts: `${requestsOut.length} requests, ${marks.length} Vivify sets`};
}

// The app's links (beatleader-replays://open?<query>) -> js-deeplink.json. They carry the replay page's query as it is
// (the website's and the old player's link forms, map previews, the page's own copyUrl). For each: query.js loadOf and
// URLSearchParams.get of the viewer's per-link values, which the app's whitelist must take unchanged.
async function deeplinkFixtures() {
	const Q = await import(pathToFileURL(path.join(ROOT, 'web', 'query.js')).href);
	const rs = await import(pathToFileURL(path.join(ROOT, 'web', 'reesabers-setup.js')).href);
	const setup = rs.encodeSetup({equipped: {leftSabers: [rs.newGroup(5, 7)], rightSabers: [rs.newGroup(5, 7)], bombs: [{presetId: 6, fileId: 8, tweaks: {scaleMultiplier: 0.5}}]}});
	const hash = 'abcdef0123456789abcdef0123456789abcdef01';
	const queries = [
		'scoreId=4863480',
		'scoreId=4863480&playlist=96124',
		'link=https%3A%2F%2Fcdn.otherreplays.beatleader.com%2F123-76561198000000000-ExpertPlus-Standard-ABCDEF.bsortemp',
		'link=https://cdn.replays.beatleader.xyz/1-2-ExpertPlus-Standard-AB.bsor&playlist=0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e',
		'link=https%3A%2F%2Fcdn.discordapp.com%2Fattachments%2F1%2F2%2Freplay.bsor%3Fex%3D1%26is%3D2',
		'playlist=96124',
		'playlist=0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e&scoreId=9',
		'map=https%3A%2F%2Fr2cdn.beatsaver.com%2Fabc.zip&bsor=https%3A%2F%2Fcdn.replays.beatleader.com%2Fx.bsor',
		'id=3f2a1&playerID=76561198012345678&difficulty=Expert&mode=Standard&context=general',
		`hash=${hash.toUpperCase()}&playerID=7&difficulty=ExpertPlus&mode=Standard`,
		'id=3f2a1&difficulty=ExpertPlus&mode=Standard',
		`hash=${hash}&difficulty=Hard&mode=OneSaber`,
		'mapLink=https%3A%2F%2Fcdn.songs.beatleader.xyz%2Fx.zip',
		`hash=${hash}&difficulty=ExpertPlus&mode=Standard&scoreId=35116810`,
		'scoreId=7794006&jd=18.5&cpx=0.000&cpy=1.750&cpz=2.000&crx=0.000&cry=0.000&time=61250&speed=150',
		'scoreId=1&env=bts&forceFpv=true&whole=1&mirror=0&hsvConfig=12',
		'scoreId=1&time=0&speed=0',
		'time=5000',
		'',
		// the view: Zen Mode and its walls, hidden kinds, the HUD, the stream view
		`hash=${hash}&difficulty=ExpertPlus&mode=Standard&zen=1&stream=1&time=211000`,
		'scoreId=35119148&hide=notes,bombs,chains,arcs,walls,sabers&hud=0&stream=1&time=211000',
		'id=3f2a1&zen=true&zenWalls=decor',
		'scoreId=1&hide=all&hud=1',
		`hash=${hash}&zen=on&zenWalls=ALL&hide=decor,headset,unknown`,
		'id=3f2a1&zen=1&zenWalls=nonInteractable',
		`hash=${hash}&zen=1&zenWalls=NONINTERACTABLE`,
		// other players' names and a lone map (its hash, key or zip)
		'scoreIdBL=4863480',
		'replayUrl=https%3A%2F%2Fcdn.replays.beatleader.com%2Fx.bsor',
		`map=${hash.toUpperCase()}&difficulty=Hard&characteristic=OneSaber`,
		'map=3F2A1',
		'map=https%3A%2F%2Fr2cdn.beatsaver.com%2Fabc.zip',
		// ReeSabers: the presets portal's links and the page's "Copy link"
		'scoreId=4863480&reesaber=5.7,6',
		'scoreId=4863480&reesaber=5%2C6.8&reesetup=player',
		`scoreId=4863480&time=61250&reesetup=${setup}`,
		`hash=${hash}&difficulty=ExpertPlus&mode=Standard&reesetup=none`,
	];
	const viewer = ['time', 'speed', 'jd', 'cpx', 'cpy', 'cpz', 'crx', 'cry', 'env', 'forceFpv', 'whole', 'mirror', 'hsvConfig', 'playlist', 'zen', 'zenWalls', 'hide', 'hud', 'stream', 'reesaber', 'reesetup'];
	const cases = queries.map(q => {
		const p = new URLSearchParams(q);
		return [q, Q.loadOf(p), Object.fromEntries(viewer.map(k => [k, p.get(k)]))];
	});
	// viewOf / viewPage / hiddenMask / hiddenNames on the links' queries and odd forms
	const viewQueries = [
		...queries,
		'zen=0&zenWalls=x&hide=&hud=',
		'zen=YES&hud=false&hide= Notes , ARCS ,,walls&stream=true',
		'hud=maybe&stream=0&zenWalls= decor ',
		'hide=all,notes&zen=1&zen=0',
	];
	const views = viewQueries.map(q => {
		const v = Q.viewOf(new URLSearchParams(q));
		const page = Q.viewPage(v);
		const get = k => page[k];
		return [q, v, page, Q.hiddenMask(get), Q.hiddenNames(get)];
	});
	return {deeplink: {cases, views}, deeplinkCounts: `${cases.length} link queries, ${views.length} views`};
}

// reesabers-setup.js; ext.js's module-private tables and loadSetup on a recording player (the slots equipped, their
// settings, unequipped, the files sent and dropped); reesabers-ui.js's mine / source / effective / readUrl, taken from
// its source text -> js-reesabers.json. Inputs go through JSON first: the Rust side reads exactly what the JS ran on.
async function reesabersFixtures() {
	const rs = await import(pathToFileURL(path.join(ROOT, 'web', 'reesabers-setup.js')).href);
	const ext = await import(pathToFileURL(path.join(ROOT, 'web', 'ext.js')).href);
	const viaJson = v => JSON.parse(JSON.stringify(v));
	const str = v => (v === null || v === undefined ? null : JSON.stringify(v));
	const ch = code => String.fromCharCode(code);

	const extSrc = fs.readFileSync(path.join(ROOT, 'web', 'ext.js'), 'utf8').replace(/\r\n/g, '\n');
	const extConst = name => {
		const m = new RegExp(`^const ${name} = ([\\s\\S]*?);\\n`, 'm').exec(extSrc);
		if (!m) throw new Error(`ext.js: no const ${name}`);
		return new Function(`return ${m[1]};`)();
	};
	const tables = {
		VERSION: rs.VERSION,
		MAX_GROUPS: rs.MAX_GROUPS,
		UNREADABLE_LINK: rs.UNREADABLE_LINK,
		CATEGORIES: rs.CATEGORIES,
		LISTS: rs.LISTS,
		PARTS: rs.PARTS,
		TAGS: rs.TAGS,
		ROOT_NAMES: rs.ROOT_NAMES,
		COLOR_TYPES: rs.COLOR_TYPES,
		COLOR_SOURCES: rs.COLOR_SOURCES,
		COLOR_INPUTS: rs.COLOR_INPUTS,
		NOTES_COLOR: rs.NOTES_COLOR,
		TWEAKS: rs.TWEAKS,
		TWEAK_MAX: rs.TWEAK_MAX,
		TWEAK_INPUTS: rs.TWEAK_INPUTS,
		VISIBILITY_FLAGS: rs.VISIBILITY_FLAGS,
		ext: {SETUP_LISTS: extConst('SETUP_LISTS'), MAX_GROUPS: extConst('MAX_GROUPS'), DRAWN_CATEGORIES: [...extConst('DRAWN_CATEGORIES')]},
	};

	// what a server or a link may hold where a number, a flag or an object belongs
	const values = viaJson([null, true, false, 0, 1, -1, 0.5, 2.5, 3, 4, 10, 11, -11, 1e300, -0.25, 1.5, 31, 32, 7.5, '', ' ', '0.5', ' 2 ', '7', '0x10', '0X1f', '0b11', '0o7', '-0x10', '1e1', '.5', '5.', '1.e1', '+3', 'Infinity', '-Infinity', 'infinity', 'abc', '1,5', '1_0', `${ch(0xa0)}5${ch(0xa0)}`, `${ch(0xfeff)}3`, `${ch(0x2028)}3`, `${ch(0x85)}3`, [], [2], [1, 2], [[3]], [null], {}, {a: 1}]);
	const groupInputs = [...values];
	const colorKeys = ['type', 'hue', 'saturation', 'value', 'hueShiftPerSecond', 'fakeGlowMultiplier', 'colorSource'];
	const visKeys = ['mode', 'hmd', 'desktop', 'reflections', 'layerOverride', 'inGame', 'inMenu', 'inVR', 'inFPFC'];
	for (const v of values) {
		groupInputs.push(
			{presetId: v, fileId: 3},
			{presetId: 2, fileId: v},
			{presetId: 1, fileId: 1, colorSettings: Object.fromEntries(colorKeys.map(k => [k, v]))},
			{presetId: 1, fileId: 1, tweaks: Object.fromEntries(rs.TWEAKS.map(([k]) => [k, v]))},
			{presetId: 1, fileId: 1, visibility: Object.fromEntries(visKeys.map(k => [k, v]))},
			{presetId: 1, fileId: 1, ignoreSmoothing: v, colorSettings: v, tweaks: v, visibility: v}
		);
	}
	groupInputs.push(
		{presetId: 4, fileId: 9, colorSettings: {type: 2, hue: -0.75, saturation: 3.25, value: 0.125, hueShiftPerSecond: -1.5, fakeGlowMultiplier: 0.3, colorSource: 2}, tweaks: {blurMultiplier: 0.1, trailWidthMultiplier: 2.25}, ignoreSmoothing: true, visibility: {mode: 1, layerOverride: 12, reflections: false, inFPFC: false}},
		{presetId: 0.1 + 0.2, fileId: 1},
		{presetId: 9007199254740993, fileId: 1}
	);
	const groups = viaJson(groupInputs).map(g => [g, str(rs.normalizeGroup(g))]);
	const newGroups = values.flatMap(v => [[v, 3, str(rs.newGroup(v, 3))], [2, v, str(rs.newGroup(2, v))]]);

	const g = (p, f, extra = {}) => ({presetId: p, fileId: f, ...extra});
	const full = Object.fromEntries(
		rs.LISTS.map((l, k) => [
			l.key,
			[0, 1, 2, 3].map(i =>
				g(k * 10 + i + 1, k * 100 + i + 1, {
					colorSettings: {type: (k + i) % 4, hue: (i - 1) * 0.25, saturation: 1 + k * 0.5, hueShiftPerSecond: i ? 0 : 0.5, colorSource: i % 4},
					tweaks: Object.fromEntries(rs.TWEAKS.map(([t], j) => [t, j === k % 7 ? 0.5 + i : 1])),
					ignoreSmoothing: i === 2,
					visibility: i === 3 ? {mode: 1, layerOverride: k} : {hmd: i !== 1, inMenu: false},
				})
			),
		])
	);
	const docs = viaJson([
		null,
		0,
		'x',
		[],
		{},
		{equipped: null},
		{equipped: []},
		{equipped: 'x'},
		{equipped: {}},
		{version: 7, equipped: {leftSabers: 'x', rightSabers: {}, bogus: [g(1, 1)]}},
		{equipped: {leftSabers: [null, 5, 'x', [], {}, g(0, 1), g(1, 0), g(1, 1), g(2, 2), g(3, 3), g(4, 4), g(5, 5)]}},
		{equipped: {headset: [g('9', '10', {colorSettings: {type: '3', hue: '-0.5'}})], platform: [g(1, 2, {visibility: {mode: 1, layerOverride: '12', inVR: false}})], bombs: [g(7, 8, {ignoreSmoothing: true, tweaks: {scaleMultiplier: 0.5, distortionMultiplier: 12}})]}},
		{equipped: {leftSabers: [g(5, 7, {colorSettings: {type: 3}})], rightSabers: [g(5, 7, {colorSettings: {type: 3}})]}},
		{equipped: {leftNotes: [g(8, 80)], rightControllers: [g(9, 90)], leftMenu: [g(9, 91)]}},
		{equipped: {rightSabers: [g(1e300, 2)], leftNotes: [g(1, 2, {colorSettings: {hue: 1e-7, saturation: 1e21}})]}},
		{equipped: full},
	]);
	const normalized = docs.map(d => [d, JSON.stringify(rs.normalizeSetup(d))]);
	const encodings = docs.map(d => [d, rs.encodeSetup(d)]);

	const bin = s => String.fromCharCode(...new TextEncoder().encode(s));
	const url64 = s => btoa(bin(s)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
	const decodeTexts = [
		...encodings.map(e => e[1]),
		'', 'player', 'e30', 'e30=', 'e30==', 'e30===', ' e 3 0 ', 'e30\n', '%%%', 'a', 'ab', 'abc', 'abcde', ch(0xe9),
		// the version: 1 only
		url64('{"equipped":{}}'),
		url64('{"version":1,"equipped":{}}'),
		url64('{"version":1.0,"equipped":{"leftSabers":[{"presetId":1,"fileId":2}]}}'),
		url64('{"version":2,"equipped":{"leftSabers":[{"presetId":1,"fileId":2}]}}'),
		url64('{"version":"1","equipped":{"leftSabers":[{"presetId":1,"fileId":2}]}}'),
		url64('{"version":null,"equipped":{}}'),
		url64('{"version":1,"equipped":[]}'),
		url64('[]'),
		url64('null'),
		url64('"x"'),
		url64(`${ch(0xfeff)}{"version":1,"equipped":{"bombs":[{"presetId":3,"fileId":4}]}}`),
		url64('{"version":1,"equipped":{"bombs":[{"presetId":3,"fileId":4,"tweaks":{"blurMultiplier":1e400}}]}}'),
		url64('{"version":1,"equipped":{"bombs":[{"presetId":1,"fileId":2}],"bombs":[{"presetId":3,"fileId":4}]}}'),
		url64('{"version":1,"equipped":{"leftSabers":[{"presetId":1,"fileId":2}]}} '),
		url64('{"version":1,"equipped":{"leftSabers":[{"presetId":1,"fileId":2}]},}'),
		url64('{"version":1,"equipped":{"rightSabers":[{"presetId":-0,"fileId":2},{"presetId":5,"fileId":6,"colorSettings":{"hue":-0}}]}}'),
		url64('{"version":1,"equipped":{"rightSabers":[{"presetId":9007199254740991,"fileId":2},{"presetId":9007199254740992,"fileId":6}]}}'),
		btoa(bin('{"version":1,"equipped":{"rightSabers":[{"presetId":12,"fileId":34}]}}')),
		btoa('\xff\xfe{"version":1,"equipped":{}}'),
		btoa('{"version":1,"equipped":{},"x":"\xff\xc3"}'),
		url64('{"version":1,"equipped":{"leftSabers":[{"presetId":12,"fileId":34}]}}').slice(0, -1),
		url64('{"version":1,"equipped":{"leftSabers":[{"presetId":12,"fileId":34}]}}').slice(0, -6),
		url64('{"version":1,"equipped":{"leftSabers":[{"presetId":12,"fileId":34}]}}') + 'A',
		'e3=0',
	];
	const decodes = decodeTexts.map(t => [t, str(rs.decodeSetup(t))]);

	const reesaberTexts = ['5', '5.7', '5,6.8', ' 5 , 6 ', '0', '0.5', '5.0', '05.007', 'a,5', '5.', '.5', '5..6', '5.7.8', '1e3', '', null, ch(0x661) + ch(0x662), '99999999999999999999', '5,5', ',,5,,', '+5', '-5', '5 .7', '5' + ch(0xa0), ch(0x2028) + '5', '1' + '0'.repeat(400), '7.0', '9007199254740991', '9007199254740992', '5.9007199254740991', '5.9007199254740993', '0.0', '3.0,4'];
	const reesaberParams = reesaberTexts.map(t => [t, rs.parseReesaberParam(t)]);
	const reesetupTexts = ['player', 'mine', 'none', ' mine ', 'Player', 'NONE', '', null, 'garbage', 'e30', `${ch(0xa0)}player${ch(0xa0)}`, encodings[12][1], ` ${encodings[11][1]} `, encodings[1][1]];
	const reesetups = reesetupTexts.map(t => {
		const r = rs.parseReesetupParam(t);
		return [t, r === null ? null : r.source ? {source: r.source} : r.setup ? {setup: JSON.stringify(r.setup)} : r];
	});

	const record = viaJson({id: 5, name: 'Five', files: [{id: 1, rootType: 0}, {id: 2, rootType: '7'}, {id: 3, rootType: null}, {id: 4}, {id: 5, rootType: 12}, {id: 6, rootType: 3}, {id: 7, rootType: true}, {id: 8, rootType: [13]}, {id: 9, rootType: 99}, {id: 10, rootType: ' 2 '}, {id: 11, rootType: '0x4'}, {id: 12, rootType: 6.0}, {id: 13, rootType: '1e1'}, 'x', 5]});
	const listKeys = [...rs.LISTS.map(l => l.key), 'bogus'];
	const filesFor = [record, viaJson({files: 'x'}), viaJson({files: null}), viaJson({}), null].flatMap(r => listKeys.map(k => [r, k, JSON.stringify(rs.filesFor(r, k))]));
	const roots = values.concat(viaJson([2, 5, 6, 8, 9, 11, 13, 14, -0, '12', ' 3 '])).map(v => [v, (rs.categoryOfRoot(v) || {id: null}).id]);
	// records as the portal sends them: the presets list's cards, /reepreset/<id>/viewer, a setup answer's `presets`
	const rawRecords = viaJson([
		record,
		{id: '24', name: 'P', author: 'A', extra: 1, coverLink: 'c', files: [{id: '5', name: 'f', rootType: '7', link: 'l', more: 2}, {id: 6, rootType: 99}, {id: 7}, {id: 'x', rootType: 0}, {id: 0, rootType: 0}, {id: 2 ** 53, rootType: 0}, {id: 9007199254740991, rootType: '1e1'}, null, 'f', [8]]},
		{id: 3},
		{id: 3, files: 'x', name: null},
		{id: 1.5, files: []},
		{id: '0x10', files: [{id: ' 2 ', rootType: 3.0}]},
		{id: -4},
		{id: true},
		[],
		null,
		'x',
		{},
	]);
	const records = rawRecords.map(r => [r, str(rs.normalizeRecord(r))]);
	const ids = values.concat(viaJson([9007199254740991, 9007199254740992, '9007199254740991', '9007199254740993'])).map(v => [v, rs.idOf(v)]);

	const recs = viaJson([
		[5, {id: 5, name: 'Five', author: 'A', files: [{id: 51, rootType: 0}, {id: 52, rootType: 7}, {id: 53, rootType: 12}, {id: 54, rootType: 3}, {id: 55, rootType: 0}]}],
		[6, {id: 6, files: [{id: 61, rootType: 9}, {id: 62, rootType: 4}, {id: 63, rootType: 99}, {id: 64, rootType: '2'}]}],
		[7, {id: 7, files: 'x'}],
		[8, {id: 8}],
		[9, {id: '9', files: [{id: 91, rootType: 1}]}],
		[10, {id: 10, files: [{id: '101', rootType: 2}, {id: 102, rootType: 13}]}],
		[11, 0],
	]);
	const entryLists = [
		[{presetId: 5, fileId: null}],
		[{presetId: 5, fileId: 51}],
		[{presetId: 5, fileId: 52}, {presetId: 5, fileId: null}],
		[{presetId: 6, fileId: null}, {presetId: 5, fileId: null}],
		[{presetId: 7, fileId: null}, {presetId: 8, fileId: null}, {presetId: 99, fileId: null}, {presetId: 11, fileId: null}],
		[{presetId: 9, fileId: null}],
		[{presetId: 10, fileId: 101}],
		[{presetId: 10, fileId: null}],
		[{presetId: 5, fileId: 55}, {presetId: 5, fileId: 51}],
		[],
	];
	// as given, and as they come in (normalizeRecord)
	const normalizedRecs = recs.map(([id, r]) => [id, rs.normalizeRecord(r)]);
	const fromPresets = entryLists.map(e => [e, JSON.stringify(rs.setupFromPresets(e, new Map(recs))), JSON.stringify(rs.setupFromPresets(e, new Map(normalizedRecs)))]);

	const setups = docs.map(d => rs.normalizeSetup(d));
	const misc = docs.map((d, k) => [d, rs.isEmpty(setups[k]), rs.groupCount(setups[k]), rs.hasSabers(setups[k]), rs.notDrawn(setups[k]), rs.presetIds(setups[k])]);
	const messages = ['', null, 'Unsupported setup version', 'Too many groups in leftSabers', 'Preset 5 is not published', 'File removed', 'taken down', 'Root type mismatch', 'Preset not found', 'Wrong tab', 'root', 'Category', 'List', 'Supporters only', 'You are banned', 'BAN', 'something else', 'VERSION group', 'Kategorie', ch(0xff36) + 'ersion'];
	const hints = messages.map(m => [m, rs.saveHint(m)]);

	// reesabers-ui.js: the methods that decide which setup shows, on stand-in state
	const uiSrc = fs.readFileSync(path.join(ROOT, 'web', 'reesabers-ui.js'), 'utf8').replace(/\r\n/g, '\n');
	const method = name => {
		const i = uiSrc.indexOf(`\n\t${name}(`);
		if (i < 0) throw new Error(`reesabers-ui.js: no ${name}()`);
		return uiSrc.slice(i + 1, uiSrc.indexOf('\n\t}\n', i) + 3);
	};
	const sourcesConst = /^const SOURCES = [\s\S]*?\n\];/m.exec(uiSrc);
	if (!sourcesConst) throw new Error('reesabers-ui.js: no SOURCES');
	const Ui = new Function('rs', `${sourcesConst[0]}\nreturn class {\n${['mine', 'source', 'effective', 'readUrl'].map(method).join('\n')}\n};`)(rs);
	const linkSetup = setups[12];
	const playerSetup = setups[13];
	const urls = [null, {setup: linkSetup, text: 'a shared setup'}, {setup: rs.emptySetup(), text: 'a shared setup'}, {pending: true, text: '?reesaber=5'}, {source: 'player', text: '?reesetup=player'}, {source: 'mine', text: '?reesetup=mine'}, {source: 'none', text: '?reesetup=none'}];
	const players = [null, {playerId: '1', name: 'P', loading: true}, {playerId: '1', name: 'P', setup: playerSetup, shown: true}, {playerId: '1', name: 'P', none: true}];
	const mines = viaJson([null, {}, docs[11], {equipped: {leftSabers: [null]}}]);
	const sourceSettings = [null, 'player', 'mine', 'none', 'x', 5];
	const effective = [];
	for (const [u, url] of urls.entries())
		for (const [p, ps] of players.entries())
			for (const [m, mine] of mines.entries())
				for (const s of sourceSettings)
					for (const gameView of [false, true]) {
						const ui = Object.assign(new Ui(), {url, playerSetup: ps, gameView, settings: {get: k => (k === 'reesabersSetup' ? mine : k === 'reesabersSource' ? s : undefined)}});
						// `from` names the setup: the link's, the player's, or mine normalized
						const e = ui.effective();
						const which = {link: url && url.setup, player: ps && ps.setup, mine: e && e.from === 'mine' && rs.normalizeSetup(mine)};
						if (e && e.setup && JSON.stringify(e.setup) !== JSON.stringify(which[e.from])) throw new Error(`effective: ${e.from} is another setup`);
						effective.push([u, p, m, s, gameView, ui.source(), e === null ? null : e.wait ? 'wait' : e.from]);
					}

	// the page's timers are stand-ins by now (shellFixtures): node's own
	const {setImmediate: tick} = await import('node:timers/promises');
	// the records as the page keeps them (remember: normalizeRecord)
	const urlRecords = new Map(normalizedRecs.filter(([id]) => id === 5 || id === 6 || id === 10));
	const good = encodings[12][1];
	const version2 = url64('{"version":2,"equipped":{"leftSabers":[{"presetId":5,"fileId":51}]}}');
	const urlCases = [[null, null], ['player', null], ['mine', null], ['none', null], ['bogus', null], [good, null], [null, '5'], [null, '5.52'], [null, '7'], [null, '99'], [null, 'abc'], ['mine', '5'], [good, '5'], ['bogus', '6,5.51'], [null, '5.999'], ['', ''], [null, '6,10.102'], [good.slice(0, -3), null], [version2, null], [version2, '5.51'], [good.slice(0, -3), 'player'], [null, `1${'0'.repeat(400)}`], [null, '9007199254740992,6'], [' ', '5.0']];
	const readUrls = [];
	for (const [reesetup, reesaber] of urlCases) {
		const params = new URLSearchParams();
		if (reesetup !== null) params.set('reesetup', reesetup);
		if (reesaber !== null) params.set('reesaber', reesaber);
		const ui = Object.assign(new Ui(), {presets: new Map(), applyError: '', render() {}, scheduleApply() {}});
		ui.preset = async id => {
			if (!urlRecords.has(id)) throw new Error(`preset ${id}: 404`);
			ui.presets.set(id, urlRecords.get(id));
			return urlRecords.get(id);
		};
		const url = ui.readUrl(params);
		const pending = !!(url && url.pending);
		await tick();
		readUrls.push([reesetup, reesaber, pending, url && {setup: url.setup ? JSON.stringify(url.setup) : null, source: url.source || null, text: url.text, pending: !!url.pending}, ui.applyError, ui.linkError]);
	}

	// ext.js loadSetup on a recording player: a module "loads" from a stand-in fetch; the records given are as the page
	// keeps them (normalizeRecord), 104 comes from the stand-in portal with its ids as text, any other preset is a 404
	const fetched = viaJson([[104, {id: '104', name: 'Delta', files: [{id: '4001', name: 'Delta saber', rootType: '0'}, {id: 4002, name: 'Delta odd', rootType: 'x'}]}]]);
	const planRecords = viaJson([
		[101, {id: 101, name: 'Alpha', author: 'Ann', files: [{id: 1001, name: 'Alpha saber', rootType: 0}, {id: 1002, name: 'Alpha note', rootType: 7}, {id: 1003, name: 'Alpha bomb', rootType: 12}]}],
		[102, {id: 102, name: 'Beta', files: [{id: 2001, name: 'Beta saber', rootType: 0}, {id: 2002, name: 'Beta headset', rootType: 3}, {id: 2003, name: 'Beta platform', rootType: 2}, {id: 2004, name: 'Beta pointer', rootType: 4}, {id: 2005, name: 'Beta controller', rootType: 1}]}],
		[103, {id: 103, name: 'Gamma', author: 'Gil', files: [{id: '3001', name: 'Gamma saber', rootType: 0}, {id: 3002, rootType: 12}]}],
	]);
	const S = equipped => ({version: 1, equipped});
	const grp = (p, f, extra = {}) => ({presetId: p, fileId: f, colorSettings: {type: 3}, ...extra});
	const mixed = S({leftSabers: [grp(999, 1), grp(102, 2001)], rightSabers: [grp(101, 9999)], headset: [grp(102, 2002)], platform: [grp(102, 2003)], leftMenu: [grp(102, 2004)], rightControllers: [grp(102, 2005)]});
	const steps = viaJson([
		{setup: S({})},
		{setup: S({leftSabers: [grp(101, 1001)], rightSabers: [grp(101, 1001)]})},
		{setup: S({leftSabers: [grp(101, 1001)], rightSabers: [grp(101, 1001)]})},
		{setup: S({leftSabers: [grp(101, 1001)], rightSabers: [grp(101, 1001, {colorSettings: {type: 1, hue: 0.25}})]})},
		{setup: S({leftSabers: [grp(101, 1001)], rightSabers: [grp(102, 2001)]})},
		{setup: S({leftSabers: [grp(101, 1001), grp(102, 2001)], rightSabers: [grp(102, 2001)], leftNotes: [grp(101, 1002)], rightNotes: [grp(101, 1002)], bombs: [grp(101, 1003)]})},
		{setup: S({leftSabers: [grp(102, 2001)], rightSabers: [grp(102, 2001)], leftNotes: [grp(101, 1002)], rightNotes: [grp(101, 1002)], bombs: [grp(101, 1003)]})},
		{setup: mixed},
		{status: '{"failed":"trap"}', setup: mixed},
		{status: 'not json', setup: S({leftSabers: [grp(103, 3001)]})},
		{setup: S({leftSabers: [grp(103, 3001)], rightSabers: [grp(103, 3001, {ignoreSmoothing: true})], bombs: [grp(103, 3002)]})},
		{setup: S({})},
		{setup: S({})},
		{setup: S({bombs: [grp(101, 1003)]})},
		{status: '{"failed":"x"}', setup: S({})},
		{setup: S({rightSabers: [grp(101, 1001), grp(101, 1001), grp(102, 2001), grp(101, 1002)], leftSabers: [grp(999, 5)]})},
		{status: 'null', setup: S({rightSabers: [grp(101, 1001)]})},
		{setup: S({rightSabers: [grp(101, 1001, {visibility: {inGame: false}})], leftSabers: [grp(101, 1001)]})},
		{setup: S({rightSabers: [grp(104, 4001)], leftSabers: [grp(104, 4002)], headset: [grp(103, 3001)]})},
		// files that fail: `missing` downloads that fail, `unreadable` files whose Asset answer logs an error (fileId ->
		// the module's error line); their groups are left out with the error
		{setup: S({leftSabers: [grp(101, 1001)], rightSabers: [grp(102, 2001)], platform: [grp(102, 2003)]}), missing: [2001], unreadable: {2003: 'Beta platform: Corrupted zip archive'}},
		{setup: S({leftSabers: [grp(101, 1001)], rightSabers: [grp(102, 2001)], platform: [grp(102, 2003)], headset: [grp(102, 2002)]}), unreadable: {2003: 'Beta platform: Corrupted zip archive'}},
		{setup: S({platform: [grp(102, 2003)]})},
		{setup: S({leftSabers: [grp(101, 1001)], platform: [grp(102, 2003)]})},
		{setup: S({leftSabers: [grp(103, 3001)], rightSabers: [grp(101, 1001)]}), missing: [3001, 1001]},
	]);
	const player = {calls: [], status: '{"failed":null}'};
	Object.assign(player, {
		set_extension: fn => ((player.fn = fn), player.calls.push(['set_extension', fn ? 'module' : null]), fn ? 'reesabers' : null),
		extension_status: () => player.status,
		extension_asset: (id, name) => {
			player.calls.push(['asset', id, name === undefined ? null : name]);
			if (player.unreadable.has(id)) player.fn.errors = [player.unreadable.get(id)];
		},
		extension_equip: (c, h, i, a, s) => player.calls.push(['equip', c, h, i, a, s]),
		extension_settings: (c, h, i, s) => player.calls.push(['settings', c, h, i, s]),
		extension_unequip: (c, h, i) => player.calls.push(['unequip', c, h, i]),
		extension_drop_asset: id => player.calls.push(['drop', id]),
	});
	const realFetch = globalThis.fetch;
	globalThis.fetch = async url => {
		const u = String(url);
		const served = fetched.find(([id]) => u.includes(`/reepreset/${id}/viewer`));
		if (served) return {ok: true, status: 200, json: async () => served[1]};
		if (u.includes('/reepreset/')) return {ok: false, status: 404, json: async () => ({})};
		return {ok: true, status: 200, arrayBuffer: async () => new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]).buffer};
	};
	const kept = planRecords.map(([id, r]) => [id, rs.normalizeRecord(r)]);
	const plans = [];
	try {
		for (const step of steps) {
			player.status = step.status || '{"failed":null}';
			const missing = new Set(step.missing || []);
			player.unreadable = new Map(Object.entries(step.unreadable || {}).map(([k, v]) => [Number(k), v]));
			const fetchFile = async f => {
				if (missing.has(f.id)) throw new Error(`${f.name}: 404`);
				return new ArrayBuffer(1);
			};
			const result = await ext.loadSetup(player, rs.normalizeSetup(step.setup), new Map(kept), {fetchFile});
			const failures = step.missing || step.unreadable ? {missing: step.missing || [], unreadable: step.unreadable || {}} : {};
			plans.push({setup: step.setup, status: player.status, ...failures, calls: player.calls.splice(0), result: result && {slots: result.slots, errors: result.errors}});
		}
	} finally {
		globalThis.fetch = realFetch;
	}

	return {
		reesabers: {tables, groups, newGroups, normalized, encodings, decodes, reesaber: reesaberParams, reesetup: reesetups, filesFor, roots, records, ids, fromPresets: {records: recs, cases: fromPresets}, misc, hints, effective: {urls, players, mines, cases: effective}, readUrls: {records: [...urlRecords], cases: readUrls}, plans: {records: planRecords, fetched, steps: plans}},
		reesabersCounts: `${groups.length} groups, ${normalized.length} setups, ${decodes.length} decodes, ${effective.length} effective cases, ${readUrls.length} links, ${plans.length} plan steps`,
	};
}

// playlist.js -> js-playlist.json: readBplist on .bplist / .bsorlist texts and the module-private pickScore.
async function playlistFixtures() {
	const P = await import(pathToFileURL(path.join(ROOT, 'web', 'playlist.js')).href);
	const src = fs.readFileSync(path.join(ROOT, 'web', 'playlist.js'), 'utf8').replace(/\r\n/g, '\n');
	const i = src.indexOf('function pickScore(');
	const pickScore = new Function(`${src.slice(i, src.indexOf('\n}\n', i) + 2)}\nreturn pickScore;`)();
	const songs = [
		{hash: 'ABCDEF0123456789ABCDEF0123456789ABCDEF01', key: '1a2b', songName: 'Song', levelAuthorName: 'Mapper', difficulties: [{characteristic: 'Standard', name: 'ExpertPlus'}, {name: 'Hard'}]},
		{hash: 'ffffffffffffffffffffffffffffffffffffffff'},
		{key: 'nohash', songName: 'skipped'},
		null,
		{hash: '0000000000000000000000000000000000000001', songName: 'With score', customData: {scoreId: 123}},
	];
	const texts = [
		[{playlistTitle: 'BL', customData: {syncURL: 'https://api.beatleader.com/playlist/guid/0123456789abcdef0123456789abcdef'}, songs}, 'a.bplist'],
		[{playlistTitle: 'BL2', customData: {syncUrl: 'https://api.beatleader.xyz/playlist/77'}, songs: []}, 'b.bplist'],
		[{playlistTitle: 'Other sync', customData: {syncURL: 'https://example.com/list/5'}, songs}, 'c.bplist'],
		[{playlistAuthor: 'me', playlistDescription: 'desc', image: 'base64,iVBORw0KGgo=', songs}, 'My list.bplist'],
		[{image: 'data:image/jpeg;base64,/9j/', songs: []}, 'Other.JSON'],
		[{image: 'iVBORw0KGgo=', songs: [songs[0]]}, ''],
		[{playlistTitle: '', songs: []}, 'x.txt'],
	].map(([b, name]) => {
		const r = P.readBplist(JSON.stringify(b), name);
		return [JSON.stringify(b), name, r.id ? {id: r.id} : JSON.parse(JSON.stringify(r.playlist))];
	});
	const scoreLists = [[], [{id: 1, modifiers: 'FS'}, {id: 2, modifiers: ''}, {id: 3}], [{id: 4}], [{id: 5, modifiers: 'SF'}]];
	const picks = scoreLists.flatMap(list => ['top', 'nomods', 'player'].map(pick => [list, pick, pickScore(list, pick) ?? null]));
	// .bsorlist files (beatleader-server's BuildExport: `replays`), with the ids and types the server's ParsePlaylist skips
	const hash = 'ABCDEF0123456789ABCDEF0123456789ABCDEF01';
	const full = {replayType: 'score', id: 4863480, description: 'A note', playerId: '76561198', playerName: 'Player', leaderboardId: '1a2b3c91', hash, songName: 'Song', levelAuthorName: 'Mapper', difficulty: 'expertPlus', characteristic: 'Standard', replayUrl: 'https://cdn.replays.beatleader.com/4863480-76561198-ExpertPlus-Standard-ABCDEF.bsor'};
	const replays = [
		full,
		{...full, replayType: 'attempt', id: '12', replayUrl: ' https://cdn.otherreplays.beatleader.com/12.bsortemp ', description: '   '},
		{...full, replayType: 'ATTEMPT', id: 13, replayUrl: 'http://cdn.otherreplays.beatleader.com/13.bsortemp'},
		{replayType: 'score', id: 14},
		{replayType: 'Score', id: '+15', playerName: 'Only a name', songName: '', hash: 'not a hash', difficulty: 'hard', characteristic: ''},
		{replayType: 'score', id: 1.5, hash},
		{replayType: 'score', id: 'abc', hash},
		{replayType: 'clip', id: 16, hash},
		{replayType: 'score', hash},
		null,
		7,
		'text',
		{replayType: 'score', id: 17, leaderboardId: 99, description: 'x'.repeat(600), playerId: 5, playerName: 7},
	];
	const bsorlists = [
		[{playlistTitle: 'Synced', replays, customData: {syncURL: 'https://api.beatleader.com/playlist/guid/0123456789abcdef0123456789abcdef', type: 'replays'}}, 'a.bsorlist'],
		[{playlistTitle: 'Mine', playlistAuthor: 'me', playlistDescription: 'desc', image: 'base64,iVBORw0KGgo=', replays, customData: {syncURL: 'https://example.com/x/5'}}, 'b.bsorlist'],
		[{replays: [full]}, 'My replays.BSORLIST'],
		[{replays: [], image: 'data:image/jpeg;base64,/9j/'}, 'Other.json'],
		[{replays: []}, ''],
	].map(([b, name]) => {
		const r = P.readBplist(JSON.stringify(b), name);
		return [JSON.stringify(b), name, r.id ? {id: r.id} : JSON.parse(JSON.stringify(r.playlist))];
	});
	return {playlist: {texts, picks, bsorlists}, playlistCounts: `${texts.length} bplists, ${picks.length} picks, ${bsorlists.length} bsorlists`};
}

// cinema.js -> js-cinema.json: its source text evaluated with stand-ins for its imports and the DOM; the pure parts,
// and the Cinema class's frame / sync driven over scripted video elements.
async function cinemaFixtures() {
	const src = fs.readFileSync(path.join(ROOT, 'web', 'cinema.js'), 'utf8').replace(/\r\n/g, '\n').replace(/^import .*$/gm, '').replace(/^export /gm, '');
	let now = 0;
	const tried = [];
	const node = () => ({style: {}, setAttribute() {}, appendChild() {}, addEventListener() {}, removeAttribute() {}, remove() {}, load() {}, pause() {}});
	const doc = {createElement: node, getElementById: () => null, querySelectorAll: () => []};
	const readMapFile = async (files, name) => (tried.push(name), null);
	const C = new Function('readMapFile', 'zipEntry', 'net', 'document', 'location', 'performance', 'window', 'setTimeout', 'clearTimeout', `${src}\nreturn {fileSafe, youtubeId, isMediaUrl, parseConfig, cinemaScene, screenOf, ccOf, Cinema};`)(
		readMapFile,
		null,
		null,
		doc,
		{search: '', href: 'https://replayx.beatleader.com/', origin: 'https://replayx.beatleader.com'},
		{now: () => now},
		{},
		() => 0,
		() => {}
	);
	const clone = v => JSON.parse(JSON.stringify(v === undefined ? null : v));
	const safes = ['Song: Title?', 'a/b\\c|d*e"f<g>h', 'v1.2.3', 'tab\there', 'ok'].map(s => [s, C.fileSafe(s)]);
	const urls = [
		'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
		'https://youtube.com/watch?feature=x&v=abc_DEF-123&t=10',
		'http://m.youtube.com/watch?v=a%20b+c',
		'https://youtu.be/xyz987?si=1',
		'https://youtu.be/',
		'https://www.youtube.com/embed/EMB123?start=3',
		'https://youtube.com/shorts/SH0rt/',
		'https://www.youtube.com/live/L1ve',
		'https://www.youtube.com/v/OLD',
		'https://www.youtube-nocookie.com/embed/NC1',
		'https://music.youtube.com/watch?v=MUS',
		'https://notyoutube.com/watch?v=no',
		'https://www.youtube.com/watch?v=',
		'https://www.youtube.com/user/x',
		'HTTPS://WWW.YOUTUBE.COM/watch?v=UP',
		'youtube.com/watch?v=x',
		'https://user@youtu.be:8080/PORT',
		'',
		'not a url',
	].map(u => [u, C.youtubeId(u)]);
	const media = ['https://x.com/a.mp4', 'http://x.com/a/b.WEBM?x=1', 'https://x.com/a.mov#t', 'https://x.com/a.mp4x', 'ftp://x.com/a.mp4', 'https://x.com/.mp4', 'https://x.com/a.ogv?', 'https://x.com/a', ''].map(u => [u, C.isMediaUrl(u)]);
	const enc = new TextEncoder();
	const configTexts = ['{"videoID":"abc"}', '﻿{"a":1}', '[1,2]', 'null', '5', '"s"', '{', ''].map(t => {
		try {
			return [t, clone(C.parseConfig(enc.encode(t)))];
		} catch (e) {
			return [t, 'error'];
		}
	});
	const configs = [
		{},
		{environmentName: 'BTSEnvironment'},
		{environment: [{id: 'x'}]},
		{environment: []},
		{screenPosition: {x: 1, y: 2, z: 3}},
		{screenHeight: 10},
		{screenHeight: null},
		{screenPosition: [1, 2, 3], screenRotation: {x: -5}, screenCurvature: 30, screenSubsurfaces: 12.5, curveYAxis: true, vignette: {type: 'Elliptical', radius: 0.8, softness: 2}, transparency: false, bloom: 3, additionalScreens: [{position: {x: 1}}, null, {scale: {x: 2, y: 2, z: 2}}]},
		{vignette: {type: 'rectangular'}, transparency: true, screenCurvature: null, colorCorrection: {brightness: 3, contrast: -1, hue: 400, gamma: 'x'}},
		{vignette: 5, screenSubsurfaces: -2.5, colorCorrection: {}},
		{environmentName: 0, screenHeight: 'tall', bloom: -1},
	];
	const scenes = ['WeaveEnvironment', 'BTSEnvironment', 'BillieEnvironment', 'DefaultEnvironment', 'LizzoEnvironment', ''];
	const sceneCases = [];
	for (const c of configs) for (const s of scenes) for (const [o, b] of [[true, true], [false, true], [true, false]]) sceneCases.push([c, s, o, b, C.cinemaScene(c, s, {overrides: o, bigMirror: b})]);
	const screenOpts = [{}, {curved: false}, {transparent: false}, {roundness: 0.3}, {curved: false, transparent: false, roundness: 1.5}];
	const screens = [];
	for (const c of configs) for (const s of scenes) for (const [k, o] of screenOpts.entries()) screens.push([c, s, 1.25 + k * 0.25, clone(C.ccOf(c)), {curved: o.curved !== false, transparent: o.transparent !== false, roundness: o.roundness || 0}, clone(C.screenOf(c, s, 1.25 + k * 0.25, C.ccOf(c), o))]);
	// sourceOf: the names tried beside a local map, the proxy URL at each quality, a direct file
	const srcConfigs = [{videoID: ' abc '}, {videoID: '', videoUrl: 'https://youtu.be/YT1'}, {videoUrl: 'https://cdn.x/clip.mp4'}, {videoUrl: 'https://x/page'}, {title: 'My: Song.v2', videoFile: 'own.mp4', videoID: 'id 2/x'}, {videoID: 5, videoUrl: 7}, {}];
	const sources = [];
	for (const c of srcConfigs) {
		for (const [local, quality] of [[false, '720'], [true, 1080], [false, 'best'], [false, '480']]) {
			tried.length = 0;
			const self = {params: new URLSearchParams(''), settings: {get: () => quality}};
			const s = await C.Cinema.prototype.sourceOf.call(self, c, {loader: {localFiles: local ? {} : null}});
			sources.push([c, local, quality, tried.slice(), s ? {kind: s.kind, id: s.id, url: s.url} : null]);
		}
	}
	// frame / sync: each step's inputs, and the brightness, still, screen aspect and element calls they made
	const scenarios = [
		{name: 'youtube', config: {videoID: 'abc', offset: 500}, youtube: true, hash: 'ab12', offsets: {AB12: -250}, steps: 720},
		{name: 'file loop', config: {videoUrl: 'https://x/c.mp4', loop: true, offset: -2000}, youtube: false, steps: 900, duration: 12},
		{name: 'end slow', config: {videoID: 'e', endVideoAt: 5, playbackSpeed: 0.5, duration: 30}, youtube: true, steps: 900, duration: 0},
		{name: 'no aspect', config: {videoID: 'n'}, youtube: true, steps: 300, noAspect: true, still: 'none'},
	];
	const runs = [];
	for (const sc of scenarios) {
		now = 1000;
		const rec = {};
		const player = {set_cinema_brightness: b => (rec.brightness = b), set_cinema_still_shown: s => (rec.still = s), set_cinema_screen: j => (rec.placed = j ? JSON.parse(j).width / JSON.parse(j).height : null), cinema_still_ready: () => true, set_cinema_still: () => undefined, set_cinema_video_ready: () => {}, set_cinema_env: () => {}};
		const settings = {get: k => (k === 'cinemaOffsets' ? sc.offsets || {} : undefined), num: () => 0, onChange: () => {}};
		const cin = new C.Cinema(player, settings, {stage: node(), hooks: {environment: () => false, loadedScene: () => 'WeaveEnvironment'}});
		cin.load = {replayInfo: {hash: sc.hash || null}};
		let stillReadyNow = false;
		cin.stillReady = state => (state.still && state.still.image && state.aspect ? stillReadyNow : false);
		// the element: its time advances at its rate while it plays; a seek lands 3 steps later 0.12 s past (YouTube) or
		// at its target (a file); ready after 5 steps, the aspect at 8
		const calls = [];
		let preload = 'metadata';
		const el = {kind: sc.youtube ? 'youtube' : 'file', id: sc.youtube ? 'x' : null, ready: false, aspectKnown: false, aspect: 4 / 3, failed: null, t: 0, rateV: 1, paused: true, seekLeft: 0, seekTo: 0, endedV: false};
		const source = {
			get kind() { return el.kind; },
			get id() { return el.id; },
			get ready() { return el.ready; },
			get aspectKnown() { return el.aspectKnown; },
			get aspect() { return el.aspect; },
			get failed() { return null; },
			get playing() { return !el.paused; },
			get seeking() { return el.seekLeft > 0; },
			get ended() { return el.endedV; },
			video: {get preload() { return preload; }, set preload(v) { calls.push(['preload']); preload = v; }, get playbackRate() { return el.rateV; }, readyState: 4},
			time: () => el.t,
			play: () => (calls.push(['play']), (el.paused = false)),
			pause: () => (calls.push(['pause']), (el.paused = true)),
			seek: t => (calls.push(['seek', t]), (el.seekLeft = 3), (el.seekTo = Math.max(0, t) + (sc.youtube ? 0.12 : 0))),
			rate: r => (calls.push(['rate', r]), (el.rateV = Math.min(16, Math.max(0.0625, r)))),
			duration: () => sc.duration || 0,
		};
		const state = (cin.state = {phase: 'playing', config: sc.config, l: cin.load, source, cc: null, aspect: null, startedAt: now, fade: 0, seekLag: [], lastSeek: -Infinity, prevTarget: null, prevWall: null, copied: -1, still: sc.youtube ? 'loading' : null, stillAspect: null, stillShown: false, placeScene: 'WeaveEnvironment'});
		let t = 0;
		let speed = 1;
		const steps = [];
		for (let k = 0; k < sc.steps; k++) {
			const dt = 1000 / 60;
			const playing = !(k >= 400 && k < 450);
			if (k === 300) t += 20;
			if (k === 520) t = Math.max(0, t - 15);
			if (k === 450) speed = 1.5;
			if (k === 5) el.ready = true;
			if (k === 8 && !sc.noAspect) el.aspectKnown = true;
			if (k === 4 && sc.youtube) state.still = sc.still === 'none' ? 'none' : {image: {}, aspect: 16 / 9};
			if (k === 10) stillReadyNow = true;
			if (k === 30) state.copied = 1;
			state.waiting = k >= 600 && k < 640;
			const input = {t, playing, speed, now, broken: !!state.waiting, aspect: el.aspectKnown ? el.aspect : null, still: state.still === null ? 'off' : state.still === 'loading' ? 'loading' : state.still === 'none' ? 'none' : state.still.aspect, stillReady: stillReadyNow, framed: state.copied >= 0, sourceDuration: sc.duration || 0, userMs: cin.userOffset(), element: {youtube: sc.youtube, ready: el.ready, playing: !el.paused, seeking: el.seekLeft > 0, ended: el.endedV, buffered: true, preloadAuto: preload === 'auto', time: el.t}};
			calls.length = 0;
			rec.placed = undefined;
			cin.frame(t, playing, speed);
			steps.push([input, {placed: rec.placed === undefined ? null : rec.placed, brightness: rec.brightness, stillShown: state.stillShown, acts: calls.slice()}]);
			now += dt;
			if (playing) t += (dt / 1000) * speed;
			if (el.seekLeft > 0 && --el.seekLeft === 0) el.t = el.seekTo;
			else if (!el.paused && el.seekLeft === 0) el.t += (dt / 1000) * el.rateV;
			el.endedV = sc.duration > 0 && !sc.config.loop && el.t >= sc.duration;
			if (el.endedV) el.paused = true;
		}
		runs.push({name: sc.name, config: sc.config, youtube: sc.youtube, startedAt: 1000, steps});
	}
	const out = {safes, urls, media, configTexts, sceneCases, screens, sources, runs};
	return {cinema: out, cinemaCounts: `${urls.length} URLs, ${sceneCases.length} scenes, ${screens.length} screens, ${sources.length} sources, ${runs.length} runs of ${runs.reduce((n, r) => n + r.steps.length, 0)} steps`};
}

// The HitScoreVisualizer editor's pure part -> js-hsv.json: hsv-builder.js; hsv-editor.js's module-private code
// (regionEditor / opacityControl over inert element stand-ins: the values they show, what their handlers write);
// hit-scores-ui.js's configIdOf / toHex / fromHex / importText; hsv-config.js stateDescription; notes.js's gradients;
// colors.js brighten / hexToHSL.
async function hsvEditFixtures() {
	const WEB = path.join(ROOT, 'web');
	const hsv = await import(pathToFileURL(path.join(WEB, 'hsv-config.js')).href);
	const B = await import(pathToFileURL(path.join(WEB, 'hsv-builder.js')).href);
	const clone = v => JSON.parse(JSON.stringify(v === undefined ? null : v));
	const srcOf = file => fs.readFileSync(path.join(WEB, file), 'utf8').replace(/\r\n/g, '\n');
	// a top-level declaration's text: from `start` to the line that closes it (`end`)
	const takeFrom = (src, start, end = '\n}\n') => {
		const i = src.indexOf(start);
		if (i < 0) throw new Error(`no ${start}`);
		const j = src.indexOf(end, i);
		return src.slice(i, j + end.length);
	};
	const ed = srcOf('hsv-editor.js');
	const lineOf = (src, start) => {
		const i = src.indexOf(start);
		if (i < 0) throw new Error(`no ${start}`);
		return src.slice(i, src.indexOf('\n', i) + 1);
	};
	// el() records its tag, attributes and children
	const kids = list => list.flat().filter(c => c !== null && c !== undefined && c !== false);
	const el = (tag, attrs = {}, ...children) => {
		const node = {tag, attrs, children: kids(children)};
		node.append = (...more) => node.children.push(...kids(more));
		return node;
	};
	const edCode = [lineOf(ed, 'const clamp01 = '), lineOf(ed, 'const css = '), takeFrom(ed, 'const LISTS = {', '\n};\n'), lineOf(ed, 'const fmt = '), takeFrom(ed, 'function colorAt('), takeFrom(ed, 'function viewOf('), lineOf(ed, 'const cellValue = '), takeFrom(ed, 'function regionEditor('), takeFrom(ed, 'function tdPreview('), takeFrom(ed, 'function ctxFor('), takeFrom(ed, 'function opacityControl(')].join('\n');
	const E2 = new Function('hsv', 'B', 'el', 'textBuilder', 'drawText', 'opaque', 'scoreOpts', 'toHex', 'fromHex', 'DPR', 'BG', `${edCode}\nreturn {LISTS, fmt, colorAt, viewOf, cellValue, regionEditor, tdPreview, ctxFor, opacityControl};`)(hsv, B, el, () => null, () => {}, c => c, () => ({}), () => '#000000', () => [0, 0, 0], 1, '#000');
	const ui = srcOf('hit-scores-ui.js');
	const uiCode = [lineOf(ui, 'const clamp01 = '), lineOf(ui, 'const toHex = '), lineOf(ui, 'const fromHex = '), takeFrom(ui, 'export function configIdOf(').replace('export ', ''), 'function importText' + takeFrom(ui, '\timportText(text, name) {', '\n\t}\n').replace(/^\timportText/, '')].join('\n');
	const U = new Function('hsv', `${uiCode}\nreturn {toHex, fromHex, configIdOf, importText};`)(hsv);
	const notes = await import(pathToFileURL(path.join(WEB, 'notes.js')).href);
	const ns = srcOf('notes.js');
	const N = new Function('GRADIENT_PRESETS', `${takeFrom(ns, 'function cssGradient(')}\n${takeFrom(ns, 'function presetOf(')}\nreturn {cssGradient, presetOf};`)(notes.GRADIENT_PRESETS);

	const texts =['%s', '%b + %c + %a = %s', '100%%', 'plain % text', '<size=150%>%s</size>', '<color=#ff0000>%B</color><i>%C</i>', '<alpha=#80>MISS', 'a<b', 'x < y > z', '<' + 'a'.repeat(130) + '>', '<' + 'b'.repeat(126) + '>', '%', 'end%', '%n%d%t', 'Line\nbreak', '<#ff00ff>pink</color>', '<b><b>nested</b></b>', '<size = "120%" >big</size>', '%z unknown', '<u><s>both</s></u>%p', '', '<alpha=#FF>x<alpha=#40>y', '</b>stray', '<size=80%><size=200%>a</size>b</size>', 'ö%sÜ<i>ß</i>'];
	const text = [];
	for (const t of texts)
		for (const ctx of ['format', 'td', 'plain']) {
			const items = B.parse(t, ctx);
			text.push({
				t,
				ctx,
				items: items.map(it => [it.k, it.v]),
				ser: B.serialize(items, ctx),
				labels: items.map(it => B.label(it)),
				styles: items.map((_, i) => clone(B.stylesAt(items, i))),
				partners: items.map((it, i) => (it.k === 'tag' ? B.partner(items, i) : null)),
				removes: items.map((_, i) => B.removeItem(items, i).map(it => [it.k, it.v])),
			});
		}
	const tags = ['<b>', '</b>', '<size=150%>', '<SIZE=150%>', '<#ff0000>', '<color="red">', '<color = #00ff00 >', '<alpha=#80>', '</alpha>', '<line-height=50%>', '<1abc>', '<>', '<br/>', '<mark=#ffff0080>', '<voffset=1em>', '<size=>'].map(r => [r, B.tagInfo(r)]);
	const styleCases = [];
	const styleTexts = ['%s', 'a%sb', '<b>%s</b>', '<size=150%>x</size>', '<alpha=#80>x<alpha=#FF>', 'one two'];
	const styleOps = [['b', true], ['b', null], ['i', true], ['size', 150], ['size', null], ['color', '#ff0000'], ['color', null], ['alpha', '80'], ['alpha', null], ['u', false]];
	for (const t of styleTexts) {
		const items = B.parse(t, 'format');
		const ranges = [[0, items.length - 1], [1, 1], [0, 0]].filter(([a, b]) => a <= b && b < items.length);
		for (const [a, b] of ranges)
			for (const [style, value] of styleOps) {
				styleCases.push({t, a, b, style, value, wrapped: B.wrappedBy(items, a, b, style), out: B.applyStyle(items, a, b, style, value).map(it => [it.k, it.v])});
			}
	}
	const inserts = [['ab', 0, ['text', 'x']], ['ab', 1, ['tok', 's']], ['%s%c', 2, ['tag', '<b>']]].map(([t, at, [k, v]]) => [t, at, [k, v], B.insertItem(B.parse(t, 'format'), at, {k, v}).map(it => [it.k, it.v])]);

	const def =hsv.writeConfig(hsv.hsvDefaultConfig());
	const lists = [
		def.judgments,
		[{threshold: 115, text: 'a', color: [1, 1, 1, 1]}, {threshold: 100, text: 'b', color: [0, 1, 0, 1], fade: true}, {threshold: 60, text: 'c', color: [1, 0, 0, 1], fade: true}, {threshold: 0, text: 'd', color: [0.5, 0.5, 0.5, 1]}],
		[{threshold: 50, text: 'x', color: [1, 0, 0, 1], fade: true}],
		[{threshold: 0.5, text: 'late'}, {threshold: 0.1, text: 'ok'}, {threshold: 0, text: 'early'}],
		[{threshold: 10, text: 'p'}, {threshold: 10, text: 'q'}],
		[],
	];
	const maxes = [115, 85, 1, 30];
	const values = [-1, 0, 0.05, 0.3, 0.75, 9, 10, 50, 59, 60, 99.5, 100, 114, 115, 200];
	const regionCases = lists.map(list => ({
		list,
		regions: maxes.map(m => B.regions(list, m)),
		at: values.map(v => B.regionAt(list, v)),
		split: list.flatMap((_, i) => [0.2, 12, 55, 80, 108].map(v => [i, v, B.splitRegion(list, i, v)])),
		move: list.flatMap((_, i) => [[-5, 1], [0.33, 0.01], [57.4, 1], [99, 1], [130, 1], [0.6, 0.01]].map(([v, s]) => [i, v, s, B.moveThreshold(list, i, v, s)])),
		remove: list.map((_, i) => B.removeRegion(list, i)),
		coverage: [[0, true], [0, false], [50, true]].map(([min, req]) => B.coverage(list, min, req)),
	}));

	const samples = [];
	for (const total of [115, 110, 104, 78, 0, -5, 120, 50.5, 85, 20])
		for (const g of ['normal', 'chainHead'])
			for (const td of [0.12, 0, 1.5]) samples.push([total, g, td, B.sampleAt(total, g, td)]);
	const details = B.SAMPLE_CUTS.map(s => [s, B.sampleDetails(s, 'normal', 0.06 + (115 - s.before - s.center - s.after) * 0.008)]).concat([[{before: 70, center: 15, after: 0}, B.sampleDetails({before: 70, center: 15, after: 0}, 'chainHead')], [{before: 0, center: 0, after: 0}, B.sampleDetails({before: 0, center: 0, after: 0}, 'chainLink')]]);

	const configs = [
		def,
		{},
		{judgments: []},
		{judgments: [{threshold: 10, text: 'a'}, {threshold: 10, text: 'b'}], chainHeadJudgments: [{threshold: 0, text: '%s'}]},
		{judgments: [{threshold: 10}, {threshold: 50}], chainHeadJudgments: [{threshold: 5, fade: true}, {threshold: 1}]},
		{judgments: [{threshold: 0, fade: true}], chainHeadJudgments: [{threshold: 0}], timeDependenceDecimalPrecision: -1, timeDependenceDecimalOffset: 40},
		{judgments: [{threshold: '5'}, {threshold: 'x'}, {threshold: 0}], chainHeadJudgments: [{threshold: 1}], accuracyJudgments: [{threshold: 1}, {threshold: 5}], timeDependenceDecimalPrecision: 100},
		{judgments: [{threshold: 3}], chainHeadJudgments: [], beforeCutAngleJudgments: [{threshold: 2}, {threshold: 2}], afterCutAngleJudgments: [{threshold: 1}, {threshold: 3}], timeDependenceJudgments: [{threshold: 0.2}, {threshold: 0.5}]},
		{judgments: [{threshold: 1}, {threshold: 0}], chainHeadJudgments: [{threshold: 0}], timeDependenceDecimalPrecision: null, timeDependenceDecimalOffset: '-2'},
	];
	const explains = configs.map(c => {
		const ps = B.explain(clone(c));
		return {
			config: c,
			problems: ps.map(p => [p.list, p.message, p.fix.label]),
			fixed: ps.map((_, k) => {
				const j = clone(c);
				B.explain(j)[k].fix.apply(j);
				return j;
			}),
		};
	});
	const keyCases = [
		{MajorVersion: 3, minorVersion: 7, PATCHVERSION: 4, Judgments: [{Threshold: 1, TEXT: 'x', Color: [1, 1, 1, 1], FADE: true}], displaymode: 'Format', FixedPosition: {X: 1, y: 2, Z: 3}},
		{judgments: [{threshold: 1}], JUDGMENTS: [{threshold: 2}], chainlinkdisplay: {Text: '%s', COLOR: [1, 1, 1, 1]}, missDisplays: [{Text: 'M'}], badcutdisplays: [{TYPE: 'Bomb', text: 'b'}]},
		{a: 1, TimeDependenceDecimalPrecision: 2, timedependencejudgments: [{THRESHOLD: 0.5, Text: 't'}], targetpositionoffset: {x: 0, Y: 1, z: 0}},
		[],
		{},
	].map(c => {
		const j = clone(c);
		const n = B.canonicalKeys(j);
		return [c, n, j];
	});
	const mine = {name: 'Mine', kind: 'hsv', json: {majorVersion: 3, minorVersion: 7, patchVersion: 4, judgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}], chainHeadJudgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}]}};
	const starts = [null, mine, {name: 'Game', kind: 'game', json: null}].map(cur => [cur, B.startPoints(cur).map(p => [p.id, p.name, p.note, p.make()])]);

	const specs = Object.entries(E2.LISTS).map(([key, L]) => [key, L]);
	const fmts = specs.map(([key, L]) => [key, [0, 0.5, 1.005, 59.5, 114.49, -0.5, 0.125].map(v => E2.fmt(v, L))]);
	const cutsSets = [null, [], [100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113], [60, 70, 80, 90, 100, 105, 110, 112, 113, 114, 115, 115, 115], [0.01, 0.02, 0.05, 0.1, 0.1, 0.2, 0.25, 0.3, 0.33, 0.4, 0.5]];
	const views = [];
	for (const [key, L] of specs)
		for (const list of lists)
			for (const vals of cutsSets)
				for (const zoom of [true, false]) {
					const V = E2.viewOf(L, list, vals, zoom);
					views.push([key, list, vals, zoom, V, [0, 1, 5, V.cells - 1].map(k => E2.cellValue(V, k))]);
				}
	const colors = lists.slice(0, 3).map(list => [list, values.map(v => E2.colorAt(list, v))]);
	// regionEditor: the upper end's text, whether Split is enabled and what it writes
	const find = (node, pred) => {
		if (!node || typeof node !== 'object') return null;
		if (pred(node)) return node;
		for (const c of node.children || []) {
			const f = find(c, pred);
			if (f) return f;
		}
		return null;
	};
	const editors = [];
	for (const [key, L] of specs)
		for (const list of lists.slice(0, 4))
			list.forEach((_, i) => {
				const json = {[key]: clone(list), displayMode: 'Format'};
				const E = {json, ro: false, st: {regions: {}, sel: {}}, italics: true, commit: () => {}, rerender: () => {}};
				const box = E2.regionEditor(key, i, E);
				const row = box.children[0];
				const texts = row.children.filter(c => c && c.tag === 'span').map(c => c.children.join(''));
				const split = find(row, n => n.tag === 'button' && n.children.includes('Split'));
				split.attrs.onclick();
				editors.push([key, list, i, texts[1], !split.attrs.disabled, json[key]]);
			});
	const modes = ['Format', 'format', 'None', undefined, 'FORMAT', '', 0].map(m => [m === undefined ? null : m, E2.ctxFor(m === undefined ? {} : {displayMode: m})]);
	const tdJsons = [{}, {timeDependenceDecimalOffset: 0, timeDependenceDecimalPrecision: 3}, {timeDependenceDecimalOffset: 3, timeDependenceDecimalPrecision: 0}, {timeDependenceDecimalOffset: null, timeDependenceDecimalPrecision: 25}, {timeDependenceDecimalPrecision: 2.7}];
	const tds = ['%t', 'TD %t%%', '%n%t', '%s %t', 'none'].flatMap(t => tdJsons.map(j => [t, j, E2.tdPreview(t, j)]));
	const opacities = ['MISS', '<alpha=#80>MISS', '<alpha=#zz>x', '<alpha>y', '%s', '<b>%s</b>', '<alpha=#08>'].map(t => {
		const item = {text: t};
		const label = E2.opacityControl(item, false, {commit: () => {}, rerender: () => {}});
		const input = find(label, n => n.tag === 'input');
		const value = input.attrs.value;
		const writes = [255, 128, 0, 15].map(v => {
			const it = {text: t};
			const l = E2.opacityControl(it, false, {commit: () => {}, rerender: () => {}});
			find(l, n => n.tag === 'input').attrs.oninput({target: {value: String(v)}});
			return [v, it.text];
		});
		return [t, value, writes];
	});

	const ids =['123', ' 77 ', 'abc', 'https://replayx.beatleader.com/?hsvConfig=42', 'https://x/?a=1&HSVCONFIG=9&b', 'https://api.beatleader.com/hsvconfig/15', 'https://api.beatleader.com/hsvconfig/15/', 'https://api.beatleader.com/hsvconfig/15x', 'https://api.beatleader.com/HsvConfig/8?x', '?hsvConfig=', 'hsvConfig=5', '', '12a'].map(t => [t, U.configIdOf(t)]);
	const hexes = [[1, 0, 0], [0.5, 0.25, 0.125, 1], [2, -1, NaN], [0.999, 0.001], [], [0.3, 0.3, 0.3]].map(c => [c.map(v => (Number.isNaN(v) ? null : v)), U.toHex(c)]);
	const fromHexes = ['#ff0000', '#808080', '#0a0b0c', '#zzzzzz', '#fff'].map(h => [h, U.fromHex(h)]);
	const old2 = JSON.stringify({majorVersion: 2, minorVersion: 0, patchVersion: 0, judgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}]});
	const imports = [
		[JSON.stringify(def), 'Def'],
		['{', 'Broken'],
		[old2, ''],
		[JSON.stringify({...def, majorVersion: 4}), 'Newer'],
		[JSON.stringify({...def, majorVersion: 0, minorVersion: 0, patchVersion: 0}), 'Zero'],
		[JSON.stringify({majorVersion: 3, minorVersion: 7, patchVersion: 4, judgments: [], chainHeadJudgments: []}), 'Empty'],
	].map(([t, name]) => {
		const rec = {added: null, message: null};
		const self = {addLocal: (n, json) => (rec.added = [n, json]), message: (m, warn = false) => (rec.message = [m, !!warn])};
		const ok = U.importText.call(self, t, name);
		return [t, name, ok, rec.added, rec.message];
	});
	const states = [];
	for (const s of Object.values(hsv.ConfigState)) for (const c of [null, def, {...def, majorVersion: 0, minorVersion: 0, patchVersion: 0}]) states.push([s, c ? [c.majorVersion, c.minorVersion, c.patchVersion] : null, hsv.stateDescription(s, c)]);
	const stopTexts = ['', null, '#ff0000', '#ff0000,#00ff00', ' #FF0000 , #00ff00,bad,#0000ff ', '#ff2a00,#ff8c00,#ffd000', '#a,#b', Array(10).fill('#123456').join(','), '#ff00e1,#00f0ff'];
	const gradients = stopTexts.map(t => {
		const stops = notes.parseStops(t);
		return [t, stops, N.presetOf(stops), N.cssGradient(stops)];
	});
	// hit-scores-ui.js entryOf's JSON of the built-ins
	const builtins = [['master', hsv.masterConfig()], ['hsv-default', hsv.hsvDefaultConfig()], ['hsv-vanilla', hsv.hsvVanillaConfig()]].map(([id, m]) => [id, clone(hsv.writeConfig(m))]);
	// colors.js brighten / hexToHSL on every preset's colours and malformed texts
	const cs = srcOf('colors.js');
	const CB = new Function(`${takeFrom(cs, 'function hexToHSL(')}\n${takeFrom(cs, 'function hslToHex(')}\n${takeFrom(cs, 'function brighten(')}\nreturn {hexToHSL, hslToHex, brighten};`)();
	const schemes = JSON.parse(fs.readFileSync(path.join(WEB, 'assets', 'color-schemes.json'), 'utf8'));
	const brightenIn = new Set(['#000000', '#ffffff', '#FF0000', '#00ff00', '#0000ff', '#808080', '#7f7f80', '#123', '#zzzzzz', '#1g2h3i', '', 'abc', '# 1 2 3', '#-1-2-3', '#87c2ff', '#ff70b5']);
	for (const p of schemes) for (const [k, v] of Object.entries(p)) if (k.endsWith('Color')) brightenIn.add(v);
	const brightens = [...brightenIn].map(h => [h, CB.brighten(h), CB.hexToHSL(h).map(v => (Number.isNaN(v) ? null : v))]);
	const out = {text, tags, styleCases, inserts, regionCases, samples, details, explains, keyCases, starts, builtins, fmts, views, colors, editors, modes, tds, opacities, ids, hexes, fromHexes, imports, states, presets: notes.GRADIENT_PRESETS, gradients, brightens};
	return {hsvEdit: out, hsvEditCounts: `${text.length} texts, ${styleCases.length} styles, ${regionCases.length} region lists, ${explains.length} checks, ${views.length} views, ${editors.length} region editors, ${imports.length} imports, ${gradients.length} gradients`};
}
