// The chrome island in jsdom: +page.svelte rendered on the server as SvelteKit renders it, its modules built for the
// browser (Svelte's production or development compile), the Ui hydrating the server's markup over a stand-in page.
import '#lib/node-boot.ts';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {after, before, test} from 'node:test';
import {fileURLToPath} from 'node:url';
import {svelte} from '@sveltejs/vite-plugin-svelte';
import {JSDOM} from 'jsdom';
import {build, createServer} from 'vite';
import type {Ui as UiClass, UiActions} from './ui.svelte.ts';
import type {PreviewUi as PreviewClass} from './preview.svelte.ts';
import type {MapLeaderboard as LeaderboardClass} from './leaderboard.svelte.ts';

type Mode = 'production' | 'development';
interface Modules {
	Ui: typeof UiClass;
	PreviewUi: typeof PreviewClass;
	MapLeaderboard: typeof LeaderboardClass;
	Settings: new () => {settings: Record<string, unknown>; get(key: string): unknown; set(key: string, value: unknown): void};
	// the engine's speed view at 1x and the server's copy of it (server.ts)
	speedView: () => string;
	serverSpeed: unknown;
	// the boot package's volume view at the defaults and the server's copy of it
	volumeView: () => unknown;
	serverVolume: unknown;
}

const site = fileURLToPath(new URL('../../../', import.meta.url));
const cache = new URL('../../../node_modules/.cache/bsr-islands-test/chrome/', import.meta.url);
const icons: Record<string, string> = JSON.parse(fs.readFileSync(new URL('../../../../shared/icons.json', import.meta.url), 'utf8'));

const pages = {} as Record<Mode, string>;
const modules = {} as Record<Mode, Modules>;
let dom: JSDOM;

async function renderPage(mode: Mode): Promise<string> {
	const env = process.env.NODE_ENV;
	process.env.NODE_ENV = mode;
	const cacheDir = fileURLToPath(new URL(`vite-${mode}`, cache));
	const server = await createServer({configFile: false, root: site, cacheDir, logLevel: 'error', plugins: [svelte()], server: {middlewareMode: true, hmr: false}, appType: 'custom'});
	try {
		const {render} = await server.ssrLoadModule('svelte/server');
		const route = await server.ssrLoadModule('/src/routes/+page.server.ts');
		const {default: page} = await server.ssrLoadModule('/src/routes/+page.svelte');
		return render(page, {props: {data: await route.load({})}}).body;
	} finally {
		await server.close();
		process.env.NODE_ENV = env;
	}
}

// The chrome's modules and settings.ts, bundled for the browser as the page's build compiles them
async function buildModules(mode: Mode): Promise<Modules> {
	const env = process.env.NODE_ENV;
	process.env.NODE_ENV = mode;
	try {
		const result = await build({
			configFile: false,
			root: site,
			logLevel: 'error',
			mode,
			plugins: [svelte({compilerOptions: {dev: mode === 'development'}})],
			resolve: {conditions: mode === 'development' ? ['development', 'browser'] : ['browser']},
			build: {
				write: false,
				minify: false,
				modulePreload: false,
				target: 'esnext',
				rolldownOptions: {
					input: {
						ui: 'src/islands/chrome/ui.svelte.ts',
						preview: 'src/islands/chrome/preview.svelte.ts',
						leaderboard: 'src/islands/chrome/leaderboard.svelte.ts',
						settings: 'src/app/settings.ts',
						server: 'src/islands/chrome/server.ts',
						boot: 'src/app/boot-pkg.ts',
						// the engine package the bar's map view rules run in (src/app/map-view.ts), started as early.js starts it
						engine: 'src/app/pkg/bsr_web.js',
					},
					preserveEntrySignatures: 'allow-extension',
					output: {entryFileNames: '[name].js', chunkFileNames: 'chunks/[name]-[hash].js'},
				},
			},
		});
		const dir = new URL(`${mode}/`, cache);
		for (const file of (Array.isArray(result) ? result : 'output' in result ? [result] : []).flatMap(o => o.output)) {
			if (file.type !== 'chunk') continue;
			const target = new URL(file.fileName, dir);
			fs.mkdirSync(new URL('.', target), {recursive: true});
			fs.writeFileSync(target, file.code);
		}
		const load = (name: string) => import(new URL(`${name}.js`, dir).href);
		const [ui, preview, leaderboard, settings, engine, server, boot] = await Promise.all([load('ui'), load('preview'), load('leaderboard'), load('settings'), load('engine'), load('server'), load('boot')]);
		engine.initSync({module: fs.readFileSync(new URL('../../app/pkg/bsr_web_bg.wasm', import.meta.url))});
		const volumeView = () => {
			const v = JSON.parse(boot.volume_levels(JSON.stringify({volume: '0.3', musicMix: '1', hitSoundMix: '0.5'})));
			const labels = {volume: boot.volume_label(v.master), musicMix: boot.volume_label(v.music), hitSoundMix: boot.volume_label(v.hits)};
			return {master: v.master, music: v.music, hits: v.hits, icon: boot.volume_icon(v.master), labels, delayLabel: boot.delay_label(0)};
		};
		return {Ui: ui.Ui, PreviewUi: preview.PreviewUi, MapLeaderboard: leaderboard.MapLeaderboard, Settings: settings.Settings, speedView: () => new engine.SpeedState().view(), serverSpeed: server.SERVER_SPEED, volumeView, serverVolume: server.SERVER_VOLUME};
	} finally {
		process.env.NODE_ENV = env;
	}
}

class Observer {
	observe() {}
	disconnect() {}
}

// the chrome's intervals (the controls' activity, the random replay's watch) do not keep the test process alive
const setRepeating = globalThis.setInterval;
globalThis.setInterval = ((handler: () => void, ms?: number) => setRepeating(handler, ms).unref()) as typeof setInterval;

before(async () => {
	pages.production = await renderPage('production');
	pages.development = await renderPage('development');
	dom = new JSDOM('<!doctype html><html><head></head><body id="body" class="showControls"></body></html>', {url: 'https://replays.example/?scoreId=1', pretendToBeVisual: true});
	const window = dom.window;
	for (const name of ['Node', 'Element', 'HTMLElement', 'HTMLInputElement', 'HTMLSelectElement', 'HTMLCanvasElement', 'HTMLMediaElement', 'Text', 'Comment', 'Event', 'MouseEvent', 'KeyboardEvent', 'MutationObserver', 'Image']) {
		Object.defineProperty(globalThis, name, {value: window[name as keyof typeof window], configurable: true, writable: true});
	}
	// jsdom draws nothing and lays nothing out
	window.HTMLCanvasElement.prototype.getContext = (() => new Proxy({}, {get: () => () => {}})) as never;
	const globals = {
		window,
		document: window.document,
		customElements: window.customElements,
		location: window.location,
		navigator: window.navigator,
		localStorage: window.localStorage,
		getComputedStyle: window.getComputedStyle.bind(window),
		requestAnimationFrame: window.requestAnimationFrame.bind(window),
		ResizeObserver: Observer,
		matchMedia: () => ({matches: false, addEventListener() {}}),
		fetch: () => new Promise(() => {}),
	};
	for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, {value, configurable: true, writable: true});
	Object.assign(window, {ResizeObserver: Observer, matchMedia: globals.matchMedia});
	modules.production = await buildModules('production');
	modules.development = await buildModules('development');
});

after(() => dom?.window.close());

const $ = (selector: string) => dom.window.document.querySelector(selector) as HTMLElement;

interface Page {
	ui: UiClass;
	calls: unknown[][];
	settings: InstanceType<Modules['Settings']>;
}

// main.js's startup over the server's markup: the Ui hydrates the chrome's roots
function startup(mode: Mode, fresh = true, stored: Record<string, unknown> = {}): Page {
	const document = dom.window.document;
	if (fresh) document.body.innerHTML = pages[mode];
	localStorage.setItem('settings', JSON.stringify(stored));
	const calls: unknown[][] = [];
	const log =
		(name: string, value?: unknown) =>
		(...args: unknown[]) => {
			calls.push([name, ...args]);
			return value;
		};
	const {Ui, Settings} = modules[mode];
	const settings = new Settings();
	const player = {replay_status: () => '{"framesReceived":1}', timeline: () => '{}', time_to_beat: (t: number) => t * 2, beat_to_time: (b: number) => b / 2, object_span: () => new Float32Array([10, 100])};
	const actions: UiActions = {
		loaded: () => true,
		playing: () => false,
		finished: () => false,
		togglePlay: log('togglePlay'),
		restart: log('restart'),
		seek: log('seek'),
		currentTime: () => 12,
		duration: () => 120,
		setSpeed: log('setSpeed'),
		setVolume: log('setVolume'),
		openFiles: log('openFiles'),
		copyUrl: log('copyUrl', 'https://replays.example/?scoreId=1') as UiActions['copyUrl'],
		openInApp: log('openInApp'),
		previous: log('previous'),
		next: log('next'),
		openScore: log('openScore'),
		randomLoaded: () => false,
		playlistActive: () => false,
		backToPreview: log('backToPreview'),
		home: log('home'),
	};
	const ui = new Ui(player as never, settings as never, actions, icons);
	return {ui, calls, settings};
}

const click = (el: Element, init: MouseEventInit = {}) => el.dispatchEvent(new dom.window.MouseEvent('click', {bubbles: true, cancelable: true, button: 0, ...init}));
const key = (keyCode: number, init: KeyboardEventInit = {}) => dom.window.document.dispatchEvent(new dom.window.KeyboardEvent('keydown', {bubbles: true, keyCode, ...init} as KeyboardEventInit));
// an icon's last path, as markup or as the DOM serializes it
const lastPath = (markup: string) => [...markup.matchAll(/ d="([^"]+)"/g)].at(-1)![1];
const settle = () => new Promise(resolve => setTimeout(resolve, 0));

test('the server renders the chrome where the page had it, the chips in the corner', () => {
	const document = new JSDOM(pages.production).window.document;
	const ids = [...document.body.children].map(el => el.id);
	assert.deepEqual(ids.slice(0, 6), ['stage', 'hud', 'loading', 'chromeBar', 'settingsContainer', 'playlistPanel']);
	assert.deepEqual([...document.getElementById('chromeBar')!.children].map(el => el.id), ['skipIntro', 'corner', 'controls']);
	assert.deepEqual([...document.getElementById('chromeMenus')!.children].map(el => el.id), ['randomReplay', 'ctxMenu']);
	assert.deepEqual([...document.getElementById('details')!.children].map(el => el.id), ['songChip', 'playerChip']);
	assert.deepEqual([...document.getElementById('barRight')!.children].map(el => el.id || el.className), ['hiddenObjects', 'speedControl', 'volumeControl', 'effectsToggle', 'settingsButton', 'povswitch barButton', 'controlsFullscreen barButton', 'overlayCollapse', 'overlayClose']);
	// as the page painted them: empty chips not yet hidden, no Font Awesome placeholders left
	assert.equal(document.getElementById('songChip')!.className, 'chip');
	assert.equal(document.querySelector('#chromeBar i, #chromeMenus i'), null);
	assert.equal(document.getElementById('songTime')!.textContent, '0:00 / -:--');
	assert.equal(document.getElementById('miniChrome'), null);
	assert.equal(document.getElementById('volumeSlider')!.getAttribute('value'), '0.3');
	assert.equal(document.querySelector('.volumeMasterLabel')!.textContent, '30%');
});

for (const mode of ['production', 'development'] as const) {
	test(`hydration keeps the ${mode} markup's elements`, () => {
		dom.window.document.body.innerHTML = pages[mode];
		const before = [...$('#chromeBar').querySelectorAll('*'), ...$('#chromeMenus').querySelectorAll('*')];
		const warnings: unknown[] = [];
		const {warn, error} = console;
		console.warn = console.error = (...args: unknown[]) => void warnings.push(args);
		let page: Page;
		try {
			page = startup(mode, false);
		} finally {
			Object.assign(console, {warn, error});
		}
		assert.deepEqual(warnings, []);
		// the chips moved to the bar (a wide screen); everything else is the server's
		const kept = before.filter(el => !el.closest('#songChip, #playerChip'));
		assert.ok(kept.every(el => el.isConnected), kept.filter(el => !el.isConnected).map(el => el.outerHTML.slice(0, 80)).join('\n'));
		assert.deepEqual([...$('#infoChips').children].map(el => el.id), ['backToPreview', 'songChip', 'playerChip']);
		assert.equal($('#songChip').className, 'chip empty');
		assert.equal(page!.ui.els.barMid.parentElement!.id, 'barLeft');
	});
}

test("the server's speed view is the engine's at 1x", () => {
	const {speedView, serverSpeed} = modules.production;
	assert.deepEqual(JSON.parse(speedView()), serverSpeed);
});

test("the server's volume view is the boot package's at the defaults", () => {
	const {volumeView, serverVolume} = modules.production;
	assert.deepEqual(volumeView(), serverVolume);
});

test('speed: presets, hotkeys, the bar and the popover', async () => {
	const {ui, calls} = startup('production');
	const presets = [...$('#speedPresets').querySelectorAll('button')];
	assert.deepEqual(
		presets.map(b => b.textContent),
		['0.5x', '0.75x', '1x', '1.25x', '1.5x', '2x'],
	);
	click(presets[3]);
	assert.equal(ui.speed.base, 1.25);
	assert.deepEqual(calls.filter(c => c[0] === 'setSpeed').at(-1), ['setSpeed', 1.25]);
	await settle();
	assert.equal($('#speedButton .songSpeedPercent').textContent, '1.25x');
	assert.equal($('#speedPopover output').textContent, '1.25x');
	assert.equal($('#speedPresets button.active')!.textContent, '1.25x');
	assert.equal(($('#speedSlider') as HTMLInputElement).value, '1.25');
	// the Player tab's speed row (phones)
	assert.equal(($('#settingsContainer .speedSlider') as HTMLInputElement).value, '1.25');
	key(189);
	await settle();
	assert.equal(ui.speed.base, 1.15);
	assert.equal($('.hotkey-notification .hotkey-text').textContent, 'Speed: 115%');
	ui.setReplaySpeed({modifiers: 'SF'}, false);
	await settle();
	// at a modifier's speed the bar's button names it
	assert.equal($('#speedButton .songSpeedPercent').textContent, 'SF');
	assert.equal($('#speedPopover output').textContent, '1.5x (SF)');
	assert.equal($('#speedButton').title, 'Replay speed: Super Fast Song, 1.5x (- / +)');
	assert.deepEqual([...$('#speedPresets').querySelectorAll('button.modifier')].map(b => b.textContent), ['SF']);
});

test('volume: the stored levels show, the popover opens, its sliders and the Mixer switch set the settings', async () => {
	const {ui, settings, calls} = startup('production', true, {volume: '0.6', soundDelay: '0.25'});
	await settle();
	assert.deepEqual([($('#volumeSlider') as HTMLInputElement).value, $('.volumeMasterLabel').textContent, ($('#masterSettingsSlider') as HTMLInputElement).value], ['0.6', '60%', '0.6']);
	assert.deepEqual([($('#delaySlider') as HTMLInputElement).value, $('#volumeSliderContainer .songDelayPercent').textContent], ['0.25', '0.25s']);
	assert.deepEqual(calls.find(c => c[0] === 'setVolume'), ['setVolume', 0.6]);
	click($('#controlsVolume'));
	await settle();
	assert.ok($('#volumeControl').classList.contains('open'));
	const master = $('#volumeSlider') as HTMLInputElement;
	master.value = '0.02';
	master.dispatchEvent(new dom.window.Event('input', {bubbles: true}));
	await settle();
	assert.equal(settings.get('volume'), '0.02');
	assert.equal($('.volumeMasterLabel').textContent, '2%');
	assert.deepEqual(calls.filter(c => c[0] === 'setVolume').at(-1), ['setVolume', 0.02]);
	assert.equal(lastPath($('#controlsVolume svg')!.innerHTML), lastPath(icons['volume-down']));
	click($('#volumeSliderContainer .volumeMode button[data-mixed="true"]'));
	await settle();
	assert.ok($('#volumeSliderContainer').classList.contains('mixed'));
	assert.equal(settings.get('volumeMixed'), true);
	// the Audio tab's rows show the same
	assert.equal(($('#masterSettingsSlider') as HTMLInputElement).value, '0.02');
	assert.equal($('#settingsContainer .volumeMode button[data-mixed="true"]').getAttribute('aria-pressed'), 'true');
	key(77);
	await settle();
	assert.equal(ui.volume.master, 0);
	key(77);
	await settle();
	assert.equal(ui.volume.master, 0.02);
	// a click elsewhere closes the popover
	click($('#hud'));
	await settle();
	assert.ok(!$('#volumeControl').classList.contains('open'));
});

test('the context menu opens on the scene and copies links; a click elsewhere closes it', async () => {
	const {calls} = startup('production');
	$('#view').dispatchEvent(new dom.window.MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: 200, clientY: 100}));
	await settle();
	assert.ok($('#ctxMenu').classList.contains('open'));
	assert.equal($('#ctxMenu').style.top, '90px');
	click($('#copyURLtime'));
	await settle();
	assert.deepEqual(calls.filter(c => c[0] === 'copyUrl'), [['copyUrl', true, false]]);
	assert.ok($('#ctxMenu').classList.contains('open'));
	assert.equal($('.hotkey-notification .hotkey-text').textContent, 'Link copied');
	click($('#hud'));
	await settle();
	assert.ok(!$('#ctxMenu').classList.contains('open'));
});

test('the context menu offers "Add to playlist" as the playlists answer, and gives way to their dialog', async () => {
	const {ui} = startup('production');
	const opened: string[] = [];
	let available = false;
	ui.playlistMenu = {available: () => available, open: () => opened.push('picker')};
	const open = async () => {
		$('#view').dispatchEvent(new dom.window.MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: 200, clientY: 100}));
		await settle();
	};
	await open();
	assert.equal($('#addToPlaylist').style.display, 'none');
	available = true;
	await open();
	assert.equal($('#addToPlaylist').style.display, '');
	click($('#addToPlaylist'));
	await settle();
	assert.deepEqual([$('#ctxMenu').classList.contains('open'), opened], [false, ['picker']]);
});

test('the chips and their cards follow the score and the map', async () => {
	const {ui} = startup('production');
	const info = ui.info;
	info.score({
		leaderboardId: 'lb1',
		song: {name: 'MOSHI', subName: 'Remix', author: 'Pegboard Nerds', mapper: 'Huh', cover: 'cover.png', hash: 'abc'},
		modifiers: 'FS,NF',
		player: {id: '7', name: 'Pandita', avatar: 'a.png', country: 'AR', rank: 1234, pp: 10000},
		difficulty: {stars: 9.5, status: 3, notes: 1000, nps: 7.5, njs: 18, bombs: 3},
		accuracy: 0.9512,
		pp: 512.3,
		missedNotes: 2,
		badCuts: 0,
		pauses: 0,
	});
	info.session({songName: 'x', bpm: 150}, 'Standard', 'ExpertPlus');
	await settle();
	assert.equal($('#songChip').className, 'chip');
	assert.equal($('#songName').textContent, 'MOSHI');
	assert.equal($('#songSubTitle').textContent, 'Remix');
	assert.equal($('#songDifficulty').textContent, 'Expert+');
	assert.equal($('#songMapper').title, 'Mapped by Huh');
	assert.equal($('#playerName').textContent, 'Pandita');
	assert.equal($('#playerSub').textContent, '95.12% · 512.30pp');
	assert.equal(($('#playerCountry') as HTMLImageElement).getAttribute('src'), 'assets/flags/ar.png');
	assert.equal($('#songCardBody').children.length, 0);
	$('#songChip').dispatchEvent(new dom.window.Event('pointerenter'));
	$('#playerChip').dispatchEvent(new dom.window.Event('focusin'));
	await settle();
	assert.equal($('#songCardBody .cardTitle a')!.getAttribute('href'), 'https://beatleader.xyz/leaderboard/global/lb1');
	assert.equal($('#songCardBody .cardSub').textContent, 'Remix · Pegboard Nerds');
	assert.deepEqual([...$('#songCardBody').querySelectorAll('.badge')].map(b => b.textContent), ['Expert+', ' 9.50', 'Ranked']);
	assert.deepEqual([...$('#songCardBody').querySelectorAll('.mapStat')].map(l => l.textContent), ['Notes: 1,000|7.50 NPS', 'BPM: 150', 'NJS: 18.00|28.80 default JD', 'Bombs: 3']);
	assert.equal($('#playerCardBody .cardSub').textContent, ' AR · #1 234 · 10000.00pp');
	assert.deepEqual([...$('#playerCardBody').querySelectorAll('.badge')].map(b => b.textContent), ['FS', 'NF']);
	assert.equal($('#playerCardBody .stat.bad b')!.textContent, '2');
	assert.equal(dom.window.document.title, 'Replay | Pandita | MOSHI');
	info.reset();
	await settle();
	assert.equal($('#songChip').className, 'chip empty');
	assert.equal($('#songCardBody').children.length, 0);
});

test('the bar: play, time, the hidden objects pill, Skip intro and the random replay', async () => {
	const {ui, calls} = startup('production');
	click($('#controlsPause'));
	assert.deepEqual(calls.at(-1), ['togglePlay']);
	ui.loaded();
	ui.update(65.4, {duration: 120, playing: true, buffered: {fraction: 0.5, title: 'Loaded: x'}});
	ui.setHiddenObjects(['notes', 'decor'], false);
	ui.introView.kind = 'outro';
	ui.randomView.shown = true;
	ui.randomView.countdown = 'Next in 9 sec...';
	// microtasks only: the random replay's own 100 ms watch hides its box again away from the end
	for (let i = 0; i < 3; i++) await Promise.resolve();
	assert.ok($('#controls').classList.contains('challengeLoaded'));
	assert.ok($('#controlsPause').classList.contains('pause'));
	assert.equal($('#songTime').textContent, '1:05 / 2:00');
	assert.equal($('#playhead').style.width, '54.5%');
	assert.equal(parseFloat($('#timelineBuffered').style.width), 50);
	assert.equal($('#timelineTrack').title, 'Loaded: x');
	assert.equal(($('#hiddenObjects') as HTMLButtonElement).hidden, false);
	assert.equal($('#hiddenObjectsText').textContent, 'Notes, decorative walls hidden');
	assert.equal($('#skipIntro').style.display, 'block');
	assert.equal($('#skipIntro').textContent, 'Skip outro (i)');
	assert.equal($('#randomReplay').style.display, 'flex');
	assert.equal($('#randomReplayNext').textContent, 'Next in 9 sec...');
	ui.showBackToPreview(true);
	await settle();
	click($('#backToPreview'));
	assert.deepEqual(calls.at(-1), ['backToPreview']);
});

test('the map preview chip, its picker and the Notes toggle; the leaderboard button', async () => {
	const {ui, calls} = startup('production');
	let choice: 'cut' | 'pass' | 'zen' = 'cut';
	const preview = new modules.production.PreviewUi(ui, {difficulty: (mode, difficulty) => calls.push(['difficulty', mode, difficulty]), notes: c => (choice = c), notesChoice: () => choice});
	const board = new modules.production.MapLeaderboard(ui, {target: () => null, open() {}, current: () => null, preview() {}, prefetch() {}, href: id => `?scoreId=${id}`});
	assert.deepEqual([...$('#infoChips').children].map(el => el.id), ['backToPreview', 'songChip', 'playerChip', 'previewChip', 'mapLeaderboard']);
	preview.load(true);
	await settle();
	// a characteristic's icon is BeatLeader's mask, the cube without one
	assert.equal(lastPath($('#previewChip .previewBadge > svg.icon')!.innerHTML), lastPath(icons.cube));
	preview.difficulties(
		[
			{characteristic: 'Standard', difficulties: [{difficulty: 'Hard'}, {difficulty: 'ExpertPlus', label: 'Hardest'}]},
			{characteristic: 'Lawless', difficulties: [{difficulty: 'ExpertPlus'}]},
		],
		{characteristic: 'Standard', difficulty: 'Hard'},
	);
	await settle();
	assert.equal(($('#previewChip') as HTMLElement).hidden, false);
	assert.equal($('#previewDifficulty').textContent, 'Hard · Standard');
	assert.equal($('#previewChip .previewBadge > .modeIcon')!.getAttribute('style'), "--icon: url('https://replays.example/assets/characteristics/standard.svg');");
	assert.equal(($('#previewPicker') as HTMLElement).hidden, false);
	assert.equal(dom.window.document.activeElement, $('#previewPicker .previewDiff.on'));
	assert.deepEqual([...$('#previewPicker').querySelectorAll('.previewDiff')].map(b => /grid-column: (\d)/.exec(b.getAttribute('style')!)![1]), ['1', '2', '2']);
	click($('#previewPicker .previewDiff[data-mode="Lawless"]'));
	await settle();
	assert.deepEqual(calls.at(-1), ['difficulty', 'Lawless', 'ExpertPlus']);
	assert.equal(($('#previewPicker') as HTMLElement).hidden, true);
	click($('#previewNotes button[data-notes="pass"]'));
	await settle();
	assert.equal(choice, 'pass');
	assert.deepEqual([...$('#previewNotes').querySelectorAll('button')].map(b => b.getAttribute('aria-pressed')), ['false', 'true', 'false']);
	board.show(true);
	await settle();
	click($('#mapLeaderboard .lbButton'));
	await settle();
	assert.ok($('#mapLeaderboard').classList.contains('open'));
	assert.equal($('#mapLeaderboard .lbEmpty').textContent, 'A map without its BeatSaver hash (a zip or your own folder) has no BeatLeader leaderboard here.');
	dom.window.document.dispatchEvent(new dom.window.MouseEvent('pointerdown', {bubbles: true}));
	await settle();
	assert.ok(!$('#mapLeaderboard').classList.contains('open'));
});
