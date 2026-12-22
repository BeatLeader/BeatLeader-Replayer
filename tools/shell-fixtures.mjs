// The fixtures of the bsr-shell-* crates' tests and bsr-app's deeplink tests (the JS stays the reference): what the
// page's own modules compute, written to crates/<crate>/tests/fixtures/js*.json for the Rust ports to match. A module
// the page runs from Rust now leaves its sections frozen (reesabersFixtures; playlistFixtures; hudFixtures (the HUD, the
// hit scores, TextMeshPro layouts, HSV configs) and the Hit scores editor in hsvEditFixtures; the hit sounds' draws,
// pickers and miss curves; the settings, the setting modules' and song.js's clock in shellFixtures; mapViewFixtures;
// mapSettingsFixtures; cinemaFixtures; playbackFixtures: the chrome's; shareFixtures; the hosts (js-net.json), the links'
// loads and views in deeplinkFixtures and bootFixtures: the boot package's; the volume, the environment packs and the
// presets portal's browser and saved setups in leftoverFixtures; loader.ts's loads in loaderFixtures). TypeScript
// modules run as node strips their types.
//   node tools/shell-fixtures.mjs            (writes the fixtures)
//   node tools/shell-fixtures.mjs --check    (exit 1 when a fixture differs from what the JS computes now)
// Module-private code is taken from the files' source text and evaluated as it is. site/src/app/pkg, pkg-boot and
// pkg-reesabers must be built.
import './boot-pkg.mjs';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.join(HERE, '..');
const fixtures = crate => path.join(ROOT, 'crates', crate, 'tests', 'fixtures');
const OUT_NET = path.join(fixtures('bsr-shell-core'), 'js-net.json');
const OUT_BOOT = path.join(fixtures('bsr-shell-core'), 'js-boot.json');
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
// frozen: playbackFixtures
const OUT_PLAYBACK = path.join(fixtures('bsr-shell-play'), 'js-playback.json');
const OUT_BANNER = path.join(fixtures('bsr-shell-play'), 'js-banner.json');
const OUT_CARDS = path.join(fixtures('bsr-shell-library'), 'js-cards.json');
const OUT_LISTS = path.join(fixtures('bsr-shell-library'), 'js-lists.json');
const OUT_TEXTS = path.join(fixtures('bsr-shell-reesabers'), 'js-texts.json');
const OUT_CUSTOM = path.join(fixtures('bsr-shell-play'), 'js-custommodels.json');
const OUT_VIVIFYKEEP = path.join(fixtures('bsr-vivify'), 'js-vivifykeep.json');
const OUT_VOLUME = path.join(fixtures('bsr-shell-core'), 'js-volume.json');
const OUT_ENVIRONMENT = path.join(fixtures('bsr-shell-core'), 'js-environment.json');
const OUT_PORTAL = path.join(fixtures('bsr-shell-reesabers'), 'js-portal.json');
// frozen: tarfFixture
const OUT_TARF = path.join(fixtures('bsr-format'), 'js-tarf.json');
const OUT_LOADER = path.join(fixtures('bsr-shell-core'), 'js-loader.json');

// site/src/app/reesabers/reesabers-setup.ts's wasm package, instantiated from its file (the page fetches it)
const reesabersPkg = path.join(ROOT, 'site', 'src', 'app', 'pkg-reesabers');
const reesabersGlue = await import(pathToFileURL(path.join(reesabersPkg, 'bsr_reesabers_web.js')).href);
reesabersGlue.initSync({module: fs.readFileSync(path.join(reesabersPkg, 'bsr_reesabers_web_bg.wasm'))});
// the engine package (site/src/app/hud/hsv-config.ts runs in it), likewise
const enginePkg = path.join(ROOT, 'site', 'src', 'app', 'pkg');
const engineGlue = await import(pathToFileURL(path.join(enginePkg, 'bsr_web.js')).href);
engineGlue.initSync({module: fs.readFileSync(path.join(enginePkg, 'bsr_web_bg.wasm'))});

// The site's location for the page's modules (a stand-in)
globalThis.location = {hostname: 'replayer.beatleader.com', host: 'replayer.beatleader.com', href: 'https://replayer.beatleader.com/', origin: 'https://replayer.beatleader.com'};

// js-net.json is frozen: net.ts's getApiUrl, replaceCdnUrl and normalizeLink computed it per site host before the page
// ran crates/bsr-shell-core's sources through the boot package; it stays the Rust tests' reference.
const netCases = JSON.parse(fs.readFileSync(OUT_NET, 'utf8')).net;

// js-hitsounds.json is frozen: hitsounds.js's draw / Picker / missCurve computed it before the page ran
// crates/bsr-shell-play's hitplan (site/src/app/audio/hit-sounds.ts); it stays the Rust tests' reference.
const {draws, picks, curves} = JSON.parse(fs.readFileSync(OUT_HITSOUNDS, 'utf8'));

const {shell, counts} = await shellFixtures();
const {hud, hudCounts} = await hudFixtures();
const {mapview, mapviewCounts, mapsfolder, mapsfolderCounts} = await mapViewFixtures();
const {mapsettings, mapsettingsCounts} = await mapSettingsFixtures();
const {hsvEdit, hsvEditCounts} = await hsvEditFixtures();
const {playlist, playlistCounts} = await playlistFixtures();
const {cinema, cinemaCounts} = await cinemaFixtures();
const {deeplink, deeplinkCounts} = await deeplinkFixtures();
const {reesabers, reesabersCounts} = await reesabersFixtures();
const {boot, bootCounts} = bootFixtures();
const playback = playbackFixtures();
const {texts, textsCounts, custom, customCounts, vivifyKeep, vivifyKeepCounts} = shareFixtures();
const leftovers = leftoverFixtures();
const loader = loaderFixtures();
const outputs = [
	[OUT_NET, JSON.stringify({net: netCases}, null, 1) + '\n', `${netCases.length} hosts (frozen)`],
	[OUT_BOOT, compact(boot) + '\n', bootCounts],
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
	...playback,
	[OUT_TEXTS, compact(texts) + '\n', textsCounts],
	[OUT_CUSTOM, compact(custom) + '\n', customCounts],
	[OUT_VIVIFYKEEP, compact(vivifyKeep) + '\n', vivifyKeepCounts],
	...leftovers,
	tarfFixture(),
	loader,
];
if (process.argv.includes('--check')) {
	let stale = false;
	for (const [file, text] of outputs) {
		const old = fs.existsSync(file) ? fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n') : '';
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

// js-shell.json: the settings (settings.ts's defaults, GAME_SETTINGS, stored configs, layers, imports and num) frozen since
// the page runs crates/bsr-shell-core's settings through the boot package, so are the setting modules' sections (apply,
// camera) and song.js's clock. The page's own modules run against stand-ins: inert DOM elements (each records its listeners, so the fixture can fire the page's own handlers), a
// recording Player, a localStorage and performance.now at 0. What the modules call is what the Rust ports must call.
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
	Object.defineProperty(globalThis, 'performance', {value: {now: () => 0}, configurable: true, writable: true});

	// the setting modules' sections are frozen: camera.js, gameplay.js, colors.js and viewer.js computed them (their
	// calls on a recording Player) before the page ran crates/bsr-shell-play's settings_apply and camera
	// (site/src/app/settings/viewer.ts); so is the clock's: song.js's clock computed it (its element's drift correction and checks
	// off) before the page ran crates/bsr-shell-play's songclock (site/src/app/audio/song.ts)
	const {defaults, game, stored, layers, imports, nums, apply, camera, clock} = JSON.parse(fs.readFileSync(OUT_SHELL, 'utf8'));

	const shell = {defaults, game, stored, layers, imports, nums, apply, camera, clock};
	const n = arr => arr.reduce((a, r) => a + r.steps.length, 0);
	return {shell, counts: `frozen: ${stored.length} stored configs, ${layers.user.length * 2} layer steps, ${imports.length} imports, ${n(apply)} apply steps, ${n(camera)} camera steps, ${n(clock)} clock steps`};
}

// js-hud.json is frozen: tmp-text.js, hsv-config.js, arrow-glyphs.js, hit-scores.js and hud.js computed it before the
// page ran crates/bsr-shell-hud's tmp_text, hsv, hit_scores and hud (site/src/app/hud/hit-scores.ts, hud.ts, the Hit scores
// editor's previews); it stays the Rust tests' reference.
async function hudFixtures() {
	const hud = JSON.parse(fs.readFileSync(OUT_HUD, 'utf8'));
	const frames = hud.hitScores.frames.length;
	return {hud, hudCounts: `${hud.layouts.length} layouts, ${hud.loads.length} config loads, ${hud.judgeds.length} judgments, ${hud.picks.length} picks, ${frames} hit score frames, ${hud.hud.length} HUD updates (frozen)`};
}

// js-mapview.json and js-mapsfolder.json are frozen: map-view.js's tools and maps-folder.js's listing computed them
// before the page ran crates/bsr-shell-play's mapview (site/src/app/map-view/map-view.ts) and crates/bsr-shell-library's
// mapsfolder (site/src/app/library/maps-library.ts); they stay the Rust tests' reference.
async function mapViewFixtures() {
	const mapview = JSON.parse(fs.readFileSync(OUT_MAPVIEW, 'utf8'));
	const mapsfolder = JSON.parse(fs.readFileSync(OUT_MAPSFOLDER, 'utf8'));
	return {
		mapview,
		mapviewCounts: `${mapview.clamp.length} values, ${mapview.steps.length} beat steps, ${mapview.wheel.length} wheel runs, ${mapview.lookups.length} bookmark lookups, ${mapview.labels.length} label rows (frozen)`,
		mapsfolder,
		mapsfolderCounts: `${mapsfolder.infos.length} Info.dat summaries, ${mapsfolder.filters.length} filters (frozen)`,
	};
}

// js-mapsettings.json is frozen: map-settings.js's mapRequest, skippedLines and vivifyMarks computed it before the page
// ran crates/bsr-shell-play's mapsettings (site/src/app/settings/map-settings.ts); it stays the Rust tests' reference.
async function mapSettingsFixtures() {
	const mapsettings = JSON.parse(fs.readFileSync(OUT_MAPSETTINGS, 'utf8'));
	return {mapsettings, mapsettingsCounts: `${mapsettings.requests.length} requests, ${mapsettings.marks.length} Vivify sets (frozen)`};
}

// js-deeplink.json is frozen: the app's links (beatleader-replays://open?<query>, the replay page's query as it is: the
// website's and the old player's link forms, map previews, the page's own copyUrl) with query.ts's loadOf and
// URLSearchParams.get of the viewer's per-link values, which the app's whitelist must take unchanged, and viewOf /
// viewPage / hiddenMask / hiddenNames on them, computed before the page ran crates/bsr-shell-core's query through the boot
// package; it stays the Rust tests' reference.
async function deeplinkFixtures() {
	const deeplink = JSON.parse(fs.readFileSync(OUT_DEEPLINK, 'utf8'));
	return {deeplink, deeplinkCounts: `${deeplink.cases.length} link queries, ${deeplink.views.length} views (frozen)`};
}

// js-boot.json is frozen: query.ts's TARF / TA live loads, .tarf links, integrationPage and sameMapView, settings.ts's
// configured keys, iframe switches, layers over the page's own object, labels and tables, net.ts's hosts and loader.ts's
// helpers computed it before the page ran them from crates/bsr-shell-core through the boot package (site/src/app/pkg-boot);
// it stays the Rust tests' reference.
function bootFixtures() {
	const boot = JSON.parse(fs.readFileSync(OUT_BOOT, 'utf8'));
	return {boot, bootCounts: `${boot.loads.length} loads, ${boot.replayQueries.length} replay texts, ${boot.integration.length} integration queries, ${boot.sameMapView.length} map views, ${boot.frame.length} frame cases, ${boot.rangeLabels.length} labels (frozen)`};
}

// js-reesabers.json is frozen: reesabers-setup.ts's JS (tables, groups ... hints), ext.ts's tables and loadSetup (`plans`:
// a recording player's calls), reesabers-shown.ts's sourceOf / effective / readLink / resolveLink and reesabers.svelte.ts's
// profile replies, autoSub, mirrorGroup and add (`actions`) computed it before the page ran crates/bsr-shell-reesabers
// (site/src/app/pkg-reesabers); it stays the Rust tests' reference.
async function reesabersFixtures() {
	const frozen = JSON.parse(fs.readFileSync(OUT_REESABERS, 'utf8'));
	const {actions} = frozen;
	return {
		reesabers: frozen,
		reesabersCounts: `${frozen.groups.length} groups, ${frozen.normalized.length} setups, ${frozen.decodes.length} decodes, ${frozen.effective.cases.length} effective cases, ${frozen.readUrls.cases.length} links, ${frozen.plans.steps.length} plan steps, ${actions.saves.length + actions.removes.length} profile replies, ${actions.autoSub.cases.length} autoSub cases, ${actions.mirrors.length} mirrors, ${actions.adds.length} adds (frozen)`,
	};
}

// js-texts.json, js-custommodels.json and js-vivifykeep.json are frozen: site/src/islands/reesabers/texts.ts with the
// ReeSabers panes' template lines and reesabers-adapter.ts's portal errors, site/src/app/custom-models/custom-models.svelte.ts's states
// and texts (a stand-in player, worker, network and storage) and site/src/app/vivify-keep.ts computed them before the page
// ran crates/bsr-shell-reesabers' status / portal, crates/bsr-shell-play's custom_models and bsr_vivify::pack's Content;
// they stay the Rust tests' reference.
function shareFixtures() {
	const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
	const texts = read(OUT_TEXTS);
	const custom = read(OUT_CUSTOM);
	const vivifyKeep = read(OUT_VIVIFYKEEP);
	return {
		texts,
		textsCounts: `${texts.hands.length + texts.drawn.length} drawn texts, ${texts.summaries.length} summaries, ${texts.lines.length} status lines, ${texts.playerLines.length} player lines, ${texts.mineNotes.length} notes, ${texts.profileLines.length} profile lines (frozen)`,
		custom,
		customCounts: `${custom.cases.length} custom model cases of ${custom.cases.reduce((n, c) => n + c.steps.length, 0)} steps (frozen)`,
		vivifyKeep,
		vivifyKeepCounts: `${vivifyKeep.textDrawn.length} versions, ${vivifyKeep.packHasText.length} packs, ${vivifyKeep.contentFits.length} contents (frozen)`,
	};
}

// js-loader.json is frozen: loader.ts's Loader (stand-in fetch and player; its fetches and map steps recorded) computed
// it, the score's, a player's score's and a map preview's answers read, the map's sources in order, the replay's byte
// ranges and prefetches, framesUntil, readyAt and the failure texts, and volume.svelte.ts's sound delay label, before
// the page ran crates/bsr-shell-core's loading and volume through the boot and engine packages; it stays the Rust tests'
// reference.
function loaderFixtures() {
	const loader = JSON.parse(fs.readFileSync(OUT_LOADER, 'utf8'));
	const counts = Object.entries(loader).map(([key, cases]) => `${cases.length} ${key}`).join(', ');
	return [OUT_LOADER, compact(loader) + '\n', `${counts} (frozen)`];
}

// js-volume.json, js-environment.json and js-portal.json are frozen: site/src/app/audio/volume.ts (levels, steps, mute, icon,
// labels) with the chrome's stored level, early.ts's envOverride / packOf with main.ts's scene of the loaded pack, and
// reesabers.svelte.ts's browser query and page (with PresetBrowser.svelte's reads of a card), replay player's setup and
// profile GET statuses computed them before the page ran crates/bsr-shell-core's volume / environment through the boot
// package and crates/bsr-shell-reesabers' portal / profile through the ReeSabers and engine packages; they stay the
// Rust tests' reference.
function leftoverFixtures() {
	const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
	const volume = read(OUT_VOLUME);
	const environment = read(OUT_ENVIRONMENT);
	const portal = read(OUT_PORTAL);
	return [
		[OUT_VOLUME, compact(volume) + '\n', `${volume.levels.length} volume levels, ${volume.steps.length} steps, ${volume.mutes.length} mutes, ${volume.icons.length} icons, ${volume.labels.length} labels, ${volume.stored.length} stored levels (frozen)`],
		[OUT_ENVIRONMENT, compact(environment) + '\n', `${environment.overrides.length} environment overrides, ${environment.packs.length} packs, ${environment.scenesOf.length} scenes (frozen)`],
		[OUT_PORTAL, compact(portal) + '\n', `${portal.queries.length} browser queries, ${portal.browse.length} pages, ${portal.players.length} player setups, ${portal.profiles.length} profile statuses (frozen)`],
	];
}

// js-playlist.json is frozen: playlist.js's readBplist and pickScore computed it (on .bplist / .bsorlist texts and score
// lists) before the page ran crates/bsr-shell-library (site/src/app/pkg-library); it stays the Rust tests' reference.
async function playlistFixtures() {
	const frozen = JSON.parse(fs.readFileSync(OUT_PLAYLIST, 'utf8'));
	const {texts, picks, bsorlists} = frozen;
	return {playlist: frozen, playlistCounts: `${texts.length} bplists, ${picks.length} picks, ${bsorlists.length} bsorlists (frozen)`};
}

// js-cinema.json is frozen: cinema.js's pure parts and its Cinema class's frame / sync computed it before the page ran
// crates/bsr-shell-play's cinema (site/src/app/cinema/cinema.ts); it stays the Rust tests' reference.
async function cinemaFixtures() {
	const out = JSON.parse(fs.readFileSync(OUT_CINEMA, 'utf8'));
	const {urls, sceneCases, screens, sources, runs} = out;
	return {cinema: out, cinemaCounts: `${urls.length} URLs, ${sceneCases.length} scenes, ${screens.length} screens, ${sources.length} sources, ${runs.length} runs of ${runs.reduce((n, r) => n + r.steps.length, 0)} steps (frozen)`};
}

// The HitScoreVisualizer editor's pure part -> js-hsv.json: frozen (its JS is gone: crates/bsr-shell-hud's hsvedit runs
// in site/src/app/pkg-hsvedit; notes.js's gradients and colors.js's brighten / hexToHSL in the engine package). So is
// `configs`: hit-score-configs.svelte.ts's HitScoreConfigs computed it (which config plays and its line, the list's rows
// and entries, the name rules, deleting with Undo) before the page ran hsvedit's choice through the engine package.
async function hsvEditFixtures() {
	const frozen = JSON.parse(fs.readFileSync(OUT_HSV, 'utf8'));
	const {configs} = frozen;
	return {
		hsvEdit: frozen,
		hsvEditCounts: `${frozen.text.length} texts, ${frozen.views.length} views, ${frozen.gradients.length} gradients, ${configs.plays.length} config choices, ${configs.rows.length} rows, ${configs.names.length} names (frozen)`,
	};
}

// Frozen, the chrome's: js-playback.json (timeline.ts's texts and graph data, speed.svelte.ts, compositor-protocol.ts's
// replaySpeed, extras.ts's IntroSkip / Pauser / RandomReplay), js-banner.json (map-settings.ts's banner and marks,
// setting-text.ts), js-cards.json (info.ts, info.svelte.ts's chips and cards), js-lists.json (leaderboard.ts,
// trending.ts, top-replay.ts): their JS computed them before the page ran crates/bsr-shell-play's timeline, speed, skip,
// ending, hotkeys and mapsettings::banner and crates/bsr-shell-library's cards and leaderboard (the engine package);
// they stay the Rust tests' reference.
function playbackFixtures() {
	return [OUT_PLAYBACK, OUT_BANNER, OUT_CARDS, OUT_LISTS].map(file => {
		const frozen = JSON.parse(fs.readFileSync(file, 'utf8'));
		return [file, compact(frozen) + '\n', `${Object.keys(frozen).join(', ')} (frozen)`];
	});
}

// js-tarf.json is frozen: tarf.ts, packed-json.ts, replay-bytes.ts, protobuf.ts and ta-live.ts computed it (the BSOR of
// tools/fixtures/ta-captured.tarf and of hand-built recordings, edits and limits; packed JSON; TA live packets, those of
// tools/fixtures/ta-live-*.bin included) before the page ran crates/bsr-format's ta module (site/src/app/pkg-tarf); it
// stays the Rust tests' reference.
function tarfFixture() {
	const frozen = JSON.parse(fs.readFileSync(OUT_TARF, 'utf8'));
	const {files, packedJson, taLive} = frozen;
	return [OUT_TARF, compact(frozen) + '\n', `${files.length} recordings, ${packedJson.length} packed JSON, ${taLive.captured.packets.length + taLive.packets.length + 1} TA live packets (frozen)`];
}
