// The settings panel island in jsdom: +page.svelte rendered on the server as SvelteKit renders it, the island's chunks
// as the page's client build makes them (vite.client.ts), loaded through ./lazy.ts over main.ts's startup (the page's
// own settings.ts store, icons and the page scripts' writes into the panel before it is in).
import '#lib/node-boot.ts';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {after, before, test} from 'node:test';
import {fileURLToPath} from 'node:url';
import {svelte} from '@sveltejs/vite-plugin-svelte';
import {JSDOM} from 'jsdom';
import {build, createServer, type Plugin} from 'vite';
import {buildClient, type ClientBuild} from '../../../vite.client.ts';
import {isolateControlKeys} from '#lib/controls.ts';
import {LazySettingsPanel} from './lazy.ts';
import type {SettingsPanel} from './settings-panel.svelte.ts';

const site = fileURLToPath(new URL('../../../', import.meta.url));
const app = new URL('../../app/', import.meta.url);
const icons: Record<string, string> = JSON.parse(fs.readFileSync(new URL('../../../../shared/icons.json', import.meta.url), 'utf8'));
const cache = new URL('../../../node_modules/.cache/bsr-islands-test/panel/', import.meta.url);

// src/app/'s modules, as main.js and ui.js use them
interface Store {
	settings: Record<string, unknown>;
	get(key: string): unknown;
	userValue(key: string): unknown;
	holder(key: string): string | null;
	set(key: string, value: unknown): void;
	setPage(values: Record<string, unknown>): string[];
	setMap(request: {values: Record<string, unknown>; sources: Record<string, string>} | null, applied: boolean): string[];
	onChange(listener: (settings: unknown, key: string | null) => void): void;
	onLayers(listener: () => void): void;
}
interface Web {
	Settings: new () => Store;
}

let client: ClientBuild;
// the islands' chunks (theirs and the packages')
let bundle: string;
let panelChunk: string;
type Islands = typeof import('./mount.ts');

let islands: Islands;
// as a dev server serves them: compiled for development, with the HMR wrappers its markup's anchors are for
let devIslands: Islands;
let modules: Web;
let dom: JSDOM;
// .tab-container's content as the server renders it: in production, and in a dev server's HMR compile
let firstPaint: string;
let devPaint: string;
const scrolled: Element[] = [];

// The page's body as SvelteKit renders it (see start-page.test.ts: each mode a dependency cache of its own).
async function renderPage(mode: 'production' | 'development'): Promise<string> {
	const env = process.env.NODE_ENV;
	process.env.NODE_ENV = mode;
	const cacheDir = fileURLToPath(new URL(`vite-${mode}`, cache));
	const server = await createServer({configFile: false, root: site, cacheDir, logLevel: 'error', plugins: [svelte()], server: {middlewareMode: true}, appType: 'custom'});
	try {
		const {render} = await server.ssrLoadModule('svelte/server');
		const route = await server.ssrLoadModule('/src/routes/+page.server.ts');
		const {default: page} = await server.ssrLoadModule('/src/routes/+page.svelte');
		return render(page, {props: {data: route.load ? await route.load({}) : {}}}).body;
	} finally {
		await server.close();
		process.env.NODE_ENV = env;
	}
}

interface ChunkFile {
	fileName: string;
	code: string;
}

// ./mount.ts as the dev server compiles it (./lazy.ts imports the source): dev and HMR, the HMR runtime a
// stand-in (a build has no import.meta.hot).
async function buildDevIslands(): Promise<ChunkFile[]> {
	const hot: Plugin = {
		name: 'bsr-hot-stand-in',
		enforce: 'post',
		transform: code => (code.includes('import.meta.hot') ? code.replaceAll('import.meta.hot', 'globalThis.__bsrHot') : undefined),
	};
	const env = process.env.NODE_ENV;
	process.env.NODE_ENV = 'development';
	try {
		const result = await build({
			configFile: false,
			root: site,
			logLevel: 'error',
			mode: 'development',
			plugins: [svelte({compilerOptions: {dev: true, hmr: true}}), hot],
			resolve: {conditions: ['development', 'browser']},
			build: {
				write: false,
				minify: false,
				modulePreload: false,
				rolldownOptions: {input: 'src/islands/panel/mount.ts', preserveEntrySignatures: 'allow-extension', output: {entryFileNames: 'islands.js', chunkFileNames: 'islands/[name]-[hash].js'}},
			},
		});
		const outputs = Array.isArray(result) ? result : 'output' in result ? [result] : [];
		return outputs.flatMap(o => o.output).flatMap(file => (file.type === 'chunk' ? [{fileName: file.fileName, code: file.code}] : []));
	} finally {
		process.env.NODE_ENV = env;
	}
}

async function importBuilt(files: ChunkFile[], dir: URL, entry: string): Promise<Islands> {
	for (const file of files) {
		const target = new URL(file.fileName, dir);
		fs.mkdirSync(new URL('.', target), {recursive: true});
		fs.writeFileSync(target, file.code);
	}
	return import(new URL(entry, dir).href);
}

const tabContainer = (html: string) => new JSDOM(html).window.document.querySelector('#settingsContainer .tab-container')!.innerHTML;

before(async () => {
	process.env.NODE_ENV = 'production';
	client = await buildClient(site, 'error');
	// the lazy ones: the page's startup graph (the chrome island and Svelte's runtime with main.ts) is not theirs, nor the
	// compositor page's
	const startup = new Set([...client.scripts.early, ...client.scripts.main, client.scripts.boot].map(url => url.slice(2)));
	bundle = client.chunks
		.filter(chunk => !startup.has(chunk.fileName) && chunk.facade !== 'src/app/compositor.ts' && chunk.modules.some(id => id.startsWith('src/islands/') || id.startsWith('node_modules/')))
		.map(chunk => chunk.code)
		.join('\n');
	panelChunk = client.chunks.find(chunk => chunk.facade === 'src/islands/panel/mount.ts')!.code;
	const production = await renderPage('production');
	devPaint = tabContainer(await renderPage('development'));
	dom = new JSDOM(`<!doctype html><html><head></head><body id="body">${production}</body></html>`, {url: 'https://replays.example/', pretendToBeVisual: true});
	const window = dom.window;
	firstPaint = window.document.querySelector('#settingsContainer .tab-container')!.innerHTML;
	for (const name of ['Node', 'Element', 'HTMLElement', 'HTMLInputElement', 'HTMLSelectElement', 'HTMLMediaElement', 'Text', 'Comment', 'Event', 'MouseEvent', 'KeyboardEvent', 'PointerEvent', 'WheelEvent', 'MutationObserver']) {
		Object.defineProperty(globalThis, name, {value: window[name as keyof typeof window], configurable: true, writable: true});
	}
	const globals = {window, document: window.document, navigator: window.navigator, customElements: window.customElements, localStorage: window.localStorage, sessionStorage: window.sessionStorage, getComputedStyle: window.getComputedStyle.bind(window), requestAnimationFrame: window.requestAnimationFrame.bind(window), cancelAnimationFrame: window.cancelAnimationFrame.bind(window)};
	for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, {value, configurable: true, writable: true});
	// jsdom lays nothing out
	window.Element.prototype.scrollIntoView = function (this: Element) {
		scrolled.push(this);
	};
	islands = await importBuilt(client.chunks, new URL('production/', cache), client.chunks.find(chunk => chunk.facade === 'src/islands/panel/mount.ts')!.fileName);
	Object.defineProperty(globalThis, '__bsrHot', {value: {data: {}, accept() {}, acceptExports() {}, dispose() {}, on() {}}, configurable: true});
	devIslands = await importBuilt(await buildDevIslands(), new URL('development/', cache), 'islands.js');
	const appModule = async (name: string) => import(new URL(name, app).href);
	const settings = await appModule('settings.ts');
	modules = {Settings: settings.Settings};
	isolateControlKeys();
});

after(() => dom?.window.close());

const $ = (selector: string, root: ParentNode = dom.window.document) => root.querySelector(selector) as HTMLElement;
const $$ = (selector: string, root: ParentNode = dom.window.document) => [...root.querySelectorAll(selector)] as HTMLElement[];
const input = (id: string) => dom.window.document.getElementById(id) as HTMLInputElement;
const select = (id: string) => dom.window.document.getElementById(id) as unknown as HTMLSelectElement;
const rowOf = (id: string) => input(id).closest('.row') as HTMLElement;
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const host = () => $('#settingsContainer .tab-container');
// a new .tab-container with the markup (an island stays where it was hydrated)
function freshHost(markup: string): HTMLElement {
	const next = host().cloneNode(false) as HTMLElement;
	next.innerHTML = markup;
	host().replaceWith(next);
	return next;
}
const container = () => $('#settingsContainer');

function fire(el: EventTarget, type: string, init: Record<string, unknown> = {}) {
	const Kind = type.startsWith('pointer') ? dom.window.PointerEvent : type.startsWith('key') ? dom.window.KeyboardEvent : type === 'wheel' ? dom.window.WheelEvent : type.includes('click') ? dom.window.MouseEvent : dom.window.Event;
	const event = new Kind(type, {bubbles: true, cancelable: true, ...init});
	el.dispatchEvent(event);
	return event;
}

// What the page's scripts write into the panel at startup, before the island is in (each is legacy-owned).
function scriptWrites() {
	const document = dom.window.document;
	const text = (id: string, value: string) => (document.getElementById(id)!.textContent = value);
	text('hsvActive', 'Playing: Classic');
	text('hsvMessage', 'Saved.');
	document.getElementById('hsvMessage')!.classList.add('error');
	const rsRoot = document.createElement('div');
	rsRoot.className = 'rsRoot';
	$('.settings-tab-pane[data-tab="sabers"] .subTabPane[data-sub="reesabers"]').append(rsRoot);
	document.getElementById('hsvConfigs')!.innerHTML = '<div id="hsvList" class="hsvList"><button class="hsvItem selected">Classic</button></div>';
	document.getElementById('hsvServer')!.innerHTML = '<p class="hint">Log in on BeatLeader to keep your configs in your profile.</p>';
	document.getElementById('hsvEditor')!.innerHTML = '<p class="hint">Loading...</p>';
	const toggle = document.createElement('div');
	toggle.id = 'previewNotes';
	document.getElementById('mapViewNotesRow')!.append(toggle);
	select('randomScoreSource').disabled = true;
	document.getElementById('customHitSoundRow')!.style.display = 'none';
	input('masterSettingsSlider').value = '0.5';
	$('.volumeMasterLabel', host()).textContent = '50%';
	$('.volumeMode button[data-mixed="true"]', host()).classList.add('active');
	input('noteScale').style.setProperty('--fill', '50%');
}

interface Page {
	lazy: LazySettingsPanel;
	settings: Store;
	panel: SettingsPanel;
}

// main.ts's startup over the server's markup: the store made, the page scripts' writes; then the island
// through ./lazy.ts.
async function startup(markup = firstPaint, {stored = {}, writes = true}: {stored?: Record<string, unknown>; writes?: boolean} = {}): Promise<Page> {
	const document = dom.window.document;
	freshHost(markup);
	container().className = 'panel';
	document.body.className = '';
	localStorage.setItem('settings', JSON.stringify(stored));
	const settings = new modules.Settings();
	if (writes) scriptWrites();
	const lazy = new LazySettingsPanel(host(), settings, icons, async () => islands);
	await lazy.load();
	return {lazy, settings, panel: lazy.page!};
}

let main: Page;

test('the islands’ chunks hold no page module', () => {
	// settings.ts, lib/SelectMenu.svelte, query.ts, viewer.ts, colors.ts, map-settings.ts texts
	for (const text of ['web-replays-settings.json', 'Settings imported successfully', 'selectMenuOption', 'Paste a score id or a link.', 'assets/models/quest.obj', 'assets/color-schemes.json', "Set by this map's settings request"]) assert.ok(!bundle.includes(text), text);
	// the panel is a chunk of its own on Svelte's runtime chunk, apart from the start page's
	const panel = client.chunks.find(chunk => chunk.code === panelChunk)!;
	const runtime = client.chunks.find(chunk => chunk.modules.every(id => id.startsWith('node_modules/')) && chunk.modules.some(id => id.startsWith('node_modules/svelte/')))!;
	assert.ok(panel.imports.includes(runtime.fileName));
	assert.deepEqual(panel.modules.filter(id => !id.startsWith('src/islands/panel/') && id !== '../shared/settings-panel.json'), []);
	assert.ok(!client.chunks.find(chunk => chunk.facade === 'src/islands/start/mount.ts')!.code.includes('settings-tab-pane'));
});

test('the server markup is the island’s, whole in .tab-container; the dev markup a dev server’s', () => {
	const paint = new JSDOM(`<div>${firstPaint}</div>`).window.document;
	assert.deepEqual([...paint.body.firstElementChild!.children].map(el => el.className), ['tab-buttons', 'tab-content']);
	assert.equal(paint.querySelectorAll('.settings-tab-pane').length, 16);
	assert.match(devPaint, /<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><!--[0-9a-z]+-->/);
	assert.doesNotMatch(firstPaint, /<!--[0-9a-z]+-->/);
	// no reset buttons, labels, values or toast before the island is in
	assert.equal(paint.querySelector('.rowReset, .sectionReset, .panelToast, [aria-labelledby]'), null);
});

for (const mode of ['production', 'development'] as const) {
	test(`hydration keeps the ${mode} markup's elements and what the page's scripts wrote`, async () => {
		const document = dom.window.document;
		freshHost(mode === 'production' ? firstPaint : devPaint);
		localStorage.setItem('settings', JSON.stringify({}));
		scriptWrites();
		const elements = $$('*', host());
		const snapshot = () => ({
			texts: ['hsvActive', 'hsvMessage', 'hsvConfigs', 'hsvServer', 'hsvEditor'].map(id => document.getElementById(id)!.innerHTML),
			attributes: ['hsvMessage', 'customHitSoundRow'].map(id => document.getElementById(id)!.outerHTML.replace(/>[\s\S]*$/, '>')),
			values: ['masterSettingsSlider'].map(id => input(id).value),
			disabled: [select('randomScoreSource').disabled],
			fill: input('noteScale').style.getPropertyValue('--fill'),
			appended: [$$('.rsRoot', host()).length, $$('#previewNotes', host()).length],
			volume: [$('.volumeMasterLabel', host()).textContent, $('.volumeMode button[data-mixed="true"]', host()).className],
			icons: $$('.settings-tab-button > svg.icon', host()).length,
		});
		const written = snapshot();
		const settings = new modules.Settings();
		const lazy = new LazySettingsPanel(host(), settings, icons, async () => (mode === 'production' ? islands : devIslands));
		const warnings: unknown[] = [];
		const {warn, error} = console;
		console.warn = console.error = (...args: unknown[]) => void warnings.push(args);
		try {
			await lazy.load();
		} finally {
			Object.assign(console, {warn, error});
		}
		assert.deepEqual(warnings, []);
		const now = $$('*', host());
		assert.deepEqual(elements.filter(el => !host().contains(el)).map(el => el.outerHTML.slice(0, 60)), []);
		assert.ok(now.length > elements.length);
		assert.deepEqual(snapshot(), written);
		assert.equal(written.icons, 16);
	});
}

test('the store’s values in the inputs', async () => {
	main = await startup(firstPaint, {stored: {headsetOpacity: 40, reducedDebris: false, arcVisibility: 'high', settingsTab: 'audio'}});
	assert.equal(input('headsetOpacity').value, '40');
	assert.equal(input('headsetOpacityLabel').textContent, '40%');
	assert.equal(input('reducedDebris').checked, false);
	assert.equal(input('showHud').checked, true);
	assert.equal(select('arcVisibility').value, 'high');
	main.settings.set('showHud', false);
	await settle();
	assert.equal(input('showHud').checked, false);
	main.settings.set('showHud', true);
});

test('a change by the user is in the store before the page’s own listeners run', async () => {
	const seen: unknown[] = [];
	for (const id of ['showFps', 'fov', 'uiAnimations']) input(id).addEventListener(id === 'uiAnimations' ? 'change' : 'input', () => seen.push([id, main.settings.get(id)]));
	input('showFps').click();
	input('fov').value = '75';
	fire(input('fov'), 'input');
	select('uiAnimations').value = 'never';
	fire(select('uiAnimations'), 'change');
	assert.deepEqual(seen, [['showFps', true], ['fov', '75'], ['uiAnimations', 'never']]);
	await settle();
	assert.equal(input('fovLabel').textContent, '75°');
	assert.equal(JSON.parse(localStorage.getItem('settings')!).fov, '75');
	// the colour preset's value and options are colors.ts's (not in this page): its change still stored
	const preset = select('colorPreset');
	preset.innerHTML = '<option value="custom">Custom</option><option value="thefirst">The First</option>';
	preset.value = 'custom';
	fire(preset, 'change');
	assert.equal(main.settings.get('colorPreset'), 'custom');
	main.settings.set('colorPreset', 'thefirst');
	await settle();
	assert.equal(preset.value, 'custom');
});

test('the saved tab; a tab, its button, its pane', async () => {
	const active = () => [$$('.settings-tab-button.active').map(b => b.dataset.tab), $$('.settings-tab-pane.active').map(p => p.dataset.tab)];
	assert.deepEqual(active(), [['audio'], ['audio']]);
	$('.settings-tab-button[data-tab="camera"]').click();
	await settle();
	assert.deepEqual(active(), [['camera'], ['camera']]);
	assert.equal(main.settings.get('settingsTab'), 'camera');
});

test('the load tabs: hidden until a load shows them, Graphics while gone, back when they return', async () => {
	const button = (tab: string) => $(`.settings-tab-button[data-tab="${tab}"]`);
	assert.deepEqual(['mapview', 'cinema', 'chroma'].map(tab => button(tab).hidden), [true, true, true]);
	main.lazy.showLoadTab('cinema', true);
	await settle();
	assert.equal(button('cinema').hidden, false);
	button('cinema').click();
	main.lazy.showLoadTab('cinema', false);
	await settle();
	assert.equal(button('cinema').hidden, true);
	assert.ok(button('graphics').classList.contains('active'));
	main.lazy.showLoadTab('cinema', true);
	await settle();
	assert.ok(button('cinema').classList.contains('active'));
	// another tab chosen: the next one does not take it over
	main.lazy.showLoadTab('cinema', false);
	button('player').click();
	main.lazy.showLoadTab('cinema', true);
	await settle();
	assert.ok(button('player').classList.contains('active'));
});

test('a saved load tab opens once a load shows it', async () => {
	const page = await startup(firstPaint, {stored: {settingsTab: 'chroma'}, writes: false});
	await settle();
	assert.ok($('.settings-tab-button[data-tab="player"]').classList.contains('active'));
	page.lazy.showLoadTab('chroma', true);
	await settle();
	assert.ok($('.settings-tab-button[data-tab="chroma"]').classList.contains('active'));
	main = await startup();
});

test('the links: a hidden tab’s does nothing; the mod hints show with their tabs', async () => {
	const links = $('.modEnvLinks');
	const hint = (mod: string) => $(`[data-mod="${mod}"]`, links);
	assert.deepEqual([links.hidden, hint('chroma').hidden, hint('cinema').hidden], [true, true, true]);
	main.lazy.showLoadTab('chroma', true);
	await settle();
	assert.deepEqual([links.hidden, hint('chroma').hidden, hint('cinema').hidden], [false, false, true]);
	$('[data-goto="cinema"]').click();
	await settle();
	assert.ok(!$('.settings-tab-button[data-tab="cinema"]').classList.contains('active'));
	$('[data-goto="chroma"]', links).click();
	await settle();
	assert.ok($('.settings-tab-button[data-tab="chroma"]').classList.contains('active'));
	assert.equal(main.settings.get('settingsTab'), 'chroma');
	main.lazy.showLoadTab('chroma', false);
});

test('each tab keeps its scroll; the panel opening shows the active tab’s button', async () => {
	const content = $('.tab-content');
	container().classList.add('settingsActive');
	main.lazy.showTab('camera');
	content.scrollTop = 120;
	fire(content, 'scroll');
	main.lazy.showTab('audio');
	assert.equal(content.scrollTop, 0);
	content.scrollTop = 40;
	fire(content, 'scroll');
	main.lazy.showTab('camera');
	assert.equal(content.scrollTop, 120);
	scrolled.length = 0;
	main.lazy.opened();
	assert.deepEqual(scrolled, [$('.settings-tab-button[data-tab="camera"]')]);
	container().classList.remove('settingsActive');
	main.lazy.showTab('audio');
	assert.equal(content.scrollTop, 120);
});

test('the inner tabs: a pick, ← / →, and a script’s pick only while the tab does not show', async () => {
	const strip = $('.settings-tab-pane[data-tab="sabers"] .subTabs');
	const panes = () => $$('.settings-tab-pane[data-tab="sabers"] > .subTabPane').map(p => [p.dataset.sub, p.hidden]);
	const selected = () => $$('[role=tab]', strip).map(b => b.getAttribute('aria-selected'));
	assert.deepEqual(panes(), [['settings', false], ['reesabers', true], ['custom', true]]);
	main.lazy.autoSubTab('sabers', 'reesabers');
	await settle();
	assert.deepEqual(selected(), ['false', 'true', 'false']);
	assert.deepEqual(panes(), [['settings', true], ['reesabers', false], ['custom', true]]);
	$('[data-sub="custom"]', strip).click();
	await settle();
	assert.deepEqual(panes(), [['settings', true], ['reesabers', true], ['custom', false]]);
	main.lazy.autoSubTab('sabers', 'settings');
	await settle();
	assert.deepEqual(selected(), ['false', 'false', 'true']);
	fire($('[data-sub="custom"]', strip), 'keydown', {key: 'ArrowRight'});
	await settle();
	assert.deepEqual(selected(), ['true', 'false', 'false']);
	assert.equal(dom.window.document.activeElement, $('[data-sub="settings"]', strip));
	// the Notes tab, shown: no script's pick
	const notes = $('.settings-tab-pane[data-tab="notes"] .subTabs');
	container().classList.add('settingsActive');
	main.lazy.showTab('notes');
	main.lazy.autoSubTab('notes', 'reesabers');
	await settle();
	assert.equal($('[data-sub="reesabers"]', notes).getAttribute('aria-selected'), 'false');
	container().classList.remove('settingsActive');
	main.lazy.autoSubTab('notes', 'reesabers');
	await settle();
	assert.equal($('[data-sub="reesabers"]', notes).getAttribute('aria-selected'), 'true');
});

test('the rows shown for some settings: note jump, upright, trails, time dependence colours', async () => {
	const on = (id: string) => rowOf(id).classList.contains('on');
	const jd = $('.jdRow');
	assert.deepEqual([on('noteJumpStartBeatOffset'), on('noteJumpFixedDuration'), jd.classList.contains('on')], [false, false, true]);
	main.settings.set('noteJumpType', 'static');
	await settle();
	assert.deepEqual([on('noteJumpStartBeatOffset'), on('noteJumpFixedDuration'), jd.classList.contains('on')], [false, true, false]);
	assert.deepEqual([rowOf('cameraXRotation').hidden, rowOf('cameraUprightTilt').hidden], [false, true]);
	main.settings.set('forceForwardLookDirection', true);
	await settle();
	assert.deepEqual([rowOf('cameraXRotation').hidden, rowOf('cameraUprightTilt').hidden], [true, false]);
	const trails = () => ['saberTrailIntensity', 'gameTrailLength', 'trailLength', 'trailWidth', 'goodTdColor', 'badTdColor'].map(id => !rowOf(id).hidden);
	assert.deepEqual(trails(), [true, true, false, true, false, false]);
	main.settings.set('trailType', 'timeDependence');
	await settle();
	assert.deepEqual(trails(), [false, false, true, true, true, true]);
	main.settings.set('trailType', 'none');
	await settle();
	assert.deepEqual(trails(), [false, false, false, false, false, false]);
});

test('the page’s states: Zen Mode, the replay’s data, the environment’s name, group classes', async () => {
	const zen = $$('.mapViewZenOnly');
	assert.deepEqual(zen.map(el => el.hidden), [true, true]);
	main.lazy.setZen(true);
	await settle();
	assert.deepEqual(zen.map(el => el.hidden), [false, false]);
	const style = (id: string) => (dom.window.document.getElementById(id) as HTMLElement).style.display;
	assert.deepEqual(['replayExtras', 'EyeTracking', 'reesabers:tricks-replay', 'HeartBeatQuest'].map(style), ['none', 'none', 'none', 'none']);
	main.lazy.setShown('EyeTracking', true);
	main.lazy.setShown('reesabers:tricks-replay', false);
	main.lazy.setShown('replayExtras', true);
	main.lazy.setShown('appRow', false);
	await settle();
	assert.deepEqual(['replayExtras', 'EyeTracking', 'reesabers:tricks-replay', 'HeartBeatQuest', 'appRow'].map(style), ['', '', 'none', 'none', 'none']);
	main.lazy.setOptionText('environment', 'map', 'Weave');
	main.lazy.setRowTitle('environment', 'The map’s environment (Weave), or Classic: a light stage that loads fast.');
	await settle();
	assert.equal($('#environment option[value="map"]').textContent, 'Weave');
	assert.equal(rowOf('environment').title, 'The map’s environment (Weave), or Classic: a light stage that loads fast.');
	main.lazy.setClass('colorOverrideDetails', 'off', true);
	main.lazy.setClass('colorOverrideDetails', 'notesOnly', false);
	await settle();
	assert.equal($('#colorOverrideDetails').className, 'off');
});

test('Safari hides pitch compensation; an unsupported setting is disabled and says why', async () => {
	assert.ok(input('showHeartrate').disabled);
	assert.ok(rowOf('showHeartrate').classList.contains('unsupported'));
	assert.equal(rowOf('showHeartrate').title, 'Show the heart rate recorded by the HeartBeat mod.\nNot available yet (needs replay custom data: HeartBeatQuest heart rate)');
	assert.equal(rowOf('pitchCompensation').style.display, '');
	const agent = Object.getOwnPropertyDescriptor(dom.window.navigator, 'userAgent');
	Object.defineProperty(dom.window.navigator, 'userAgent', {value: 'Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 Version/18.0 Safari/605.1.15', configurable: true});
	try {
		await startup(firstPaint, {writes: false});
		assert.equal(rowOf('pitchCompensation').style.display, 'none');
		assert.equal(rowOf('pitchCompensationTreshold').style.display, 'none');
	} finally {
		if (agent) Object.defineProperty(dom.window.navigator, 'userAgent', agent);
		else delete (dom.window.navigator as unknown as Record<string, unknown>).userAgent;
	}
	main = await startup();
});

test('the highlight rows: their mode and dimming', async () => {
	const row = rowOf('hlOutlineMiss');
	assert.deepEqual([row.dataset.mode, row.classList.contains('hlInactive')], ['color', true]);
	main.settings.set('highlightErrors', true);
	main.settings.set('hlOutlineMiss', 'gradient');
	await settle();
	assert.deepEqual([row.dataset.mode, row.classList.contains('hlInactive'), select('hlOutlineMiss').value], ['gradient', false, 'gradient']);
	assert.ok(rowOf('hlOutline115').classList.contains('hlInactive'));
});

test('a switch row toggles from anywhere on it, not from its controls', async () => {
	const row = rowOf('showFps');
	const before = main.settings.get('showFps');
	$('.rowLabel', row).click();
	assert.equal(main.settings.get('showFps'), !before);
	$('.slider', row).click();
	assert.equal(main.settings.get('showFps'), before);
	// a range row has no switch; a disabled switch stays
	$('.rowLabel', rowOf('fov')).click();
	$('.rowLabel', rowOf('showHeartrate')).click();
	assert.equal(main.settings.get('showHeartrate'), true);
	// the switch row names its switch
	const label = dom.window.document.getElementById(input('showFps').getAttribute('aria-labelledby')!)!;
	assert.equal(label, $('.rowLabel', row));
	assert.equal($$('[aria-labelledby]', host()).length, 72);
});

test('resets: a changed row’s ↺ and its section’s Reset, through the controls’ own events', async () => {
	main.settings.set('fov', '75');
	await settle();
	const row = rowOf('fov');
	const reset = $('.rowReset', row);
	assert.ok(row.classList.contains('changed'));
	assert.equal(reset.title, 'Reset to default (60)');
	const events: string[] = [];
	input('fov').addEventListener('change', () => events.push('fov'));
	reset.click();
	await settle();
	assert.deepEqual([main.settings.get('fov'), input('fov').value, events, row.classList.contains('changed')], ['60', '60', ['fov'], false]);
	// a section: its changed controls, selects last, then a toast with Undo
	main.settings.set('arcVisibility', 'low');
	main.settings.set('reducedDebris', false);
	await settle();
	const head = [...$$('.settings-tab-pane[data-tab="player"] h3')].find(h => h.firstChild!.textContent === 'Visuals')!;
	assert.ok(head.classList.contains('changed'));
	$('.sectionReset', head).click();
	await settle();
	assert.deepEqual([main.settings.get('arcVisibility'), main.settings.get('reducedDebris')], ['standard', true]);
	const toast = $('.panelToast');
	assert.ok(toast.classList.contains('shown'));
	assert.deepEqual([$('span', toast).textContent, $('button', toast).textContent], ['"Visuals" back to its defaults (2 settings).', 'Undo']);
	$('button', toast).click();
	await settle();
	assert.deepEqual([main.settings.get('arcVisibility'), main.settings.get('reducedDebris'), toast.classList.contains('shown')], ['low', false, false]);
	// a slider's double-click
	main.settings.set('headsetOpacity', '30');
	await settle();
	fire(input('headsetOpacity'), 'dblclick');
	assert.equal(main.settings.get('headsetOpacity'), '100');
	// the volume rows: the Simple | Mixer switch's own buttons
	let mixed: string[] = [];
	$$('.volumeMode button', host()).forEach(b => b.addEventListener('click', () => mixed.push(b.dataset.mixed!)));
	main.settings.set('volumeMixed', true);
	await settle();
	assert.equal($('.rowReset', $('.volumeMode', host()).closest('.row')!).title, 'Reset to default (Simple)');
	$('.rowReset', $('.volumeMode', host()).closest('.row')!).click();
	assert.deepEqual(mixed, ['false']);
	mixed = [];
});

test('the rows and sections the resets cover', () => {
	const rows = $$('.row', host()).filter(row => $('.rowReset', row));
	const sections = $$('h3', host()).filter(h => $('.sectionReset', h));
	assert.deepEqual([rows.length, sections.length], [150, 41]);
	const keys = (head: string) => main.panel.sectionControls([...main.panel.model.sections.keys()].find(h => h.header === head && main.panel.model.sections.get(h))!).map(c => c.key);
	assert.deepEqual(keys('Override colors'), ['colorOverride', 'colorOverrideType', 'colorPreset', 'saberAColor', 'saberBColor', 'wallColor', 'redEventColor', 'blueEventColor', 'environment0BoostColor', 'environment1BoostColor']);
	assert.deepEqual(keys('Volume'), ['volumeMixed', 'volume', 'musicMix', 'hitSoundMix', 'soundDelay']);
	assert.deepEqual(keys('Outline').length, 11);
});

test('a map’s marks: tags before the ↺, its rows held and their controls locked, back as they were', async () => {
	main.settings.set('saberWidth', '50');
	await settle();
	main.lazy.setMarks([
		{key: 'saberWidth', tag: 'map', title: 'Set by this map', lock: true},
		{key: 'volume', tag: 'map', title: 'Set by this map', lock: true},
		{id: 'trailType', tag: 'Vivify', title: 'Vivify', lock: false},
		{tab: 'notes', sub: 'settings', tag: 'Vivify', title: 'Vivify notes', lock: true},
		{key: 'randomScoreSource', tag: 'map', title: 'Set by this map', lock: true},
	]);
	await settle();
	const label = $('.rowLabel', rowOf('saberWidth'));
	assert.deepEqual([...label.children].map(el => el.className), ['mapTag', 'rowReset']);
	assert.ok(rowOf('saberWidth').classList.contains('mapHeld'));
	assert.ok(input('saberWidth').disabled);
	assert.ok(rowOf('masterSettingsSlider').classList.contains('mapHeld'));
	assert.ok(input('masterSettingsSlider').disabled);
	assert.deepEqual([...$('.rowLabel', rowOf('trailType')).children].map(el => el.className), ['mapTag vivify', 'rowReset']);
	assert.ok(!input('trailType').disabled);
	assert.ok(rowOf('hlOutlineMiss').classList.contains('mapHeld'));
	assert.ok(input('hlOutlineMissColor').disabled);
	assert.ok(!$('.rowReset', rowOf('hlOutlineMiss')).hasAttribute('disabled'));
	// a held row does not count for its section
	const sabers = [...$$('.settings-tab-pane[data-tab="sabers"] h3')].find(h => h.firstChild!.textContent === 'Sabers')!;
	assert.ok(!sabers.classList.contains('changed'));
	main.lazy.setMarks([]);
	await settle();
	assert.deepEqual([...label.children].map(el => el.className), ['rowReset']);
	assert.deepEqual([input('saberWidth').disabled, input('masterSettingsSlider').disabled, input('hlOutlineMissColor').disabled], [false, false, false]);
	// one disabled by its own script stays so
	assert.ok(select('randomScoreSource').disabled);
	assert.ok(sabers.classList.contains('changed'));
});

test('the steppers: the page’s stepping, ‹ / › and the wheel while focused', async () => {
	const preset = select('colorPreset');
	preset.innerHTML = '<option value="custom">Custom</option><option value="a">A</option><option value="b">B</option><option value="c">C</option>';
	preset.value = 'a';
	const stepper = preset.closest('.selectStepper')!;
	($('[data-step="1"]', stepper as ParentNode) as HTMLButtonElement).click();
	await settle();
	assert.equal(preset.value, 'b');
	fire(stepper, 'wheel', {deltaY: 100});
	assert.equal(preset.value, 'b');
	preset.focus();
	fire(preset, 'wheel', {deltaY: -100});
	await settle();
	assert.equal(preset.value, 'a');
});

test('the camera peek: a camera slider shows its row alone and its view outlined', async () => {
	const canvas = dom.window.document.getElementById('view') as HTMLCanvasElement;
	canvas.width = 1600;
	canvas.getBoundingClientRect = () => ({left: 0, top: 0, right: 800, bottom: 450, width: 800, height: 450, x: 0, y: 0, toJSON() {}}) as DOMRect;
	main.settings.set('orthographicTopEnabled', true);
	const range = input('orthographicTopFar');
	fire(range, 'pointerdown');
	await settle();
	assert.ok(rowOf('orthographicTopFar').classList.contains('peekRow'));
	assert.ok(container().classList.contains('peek'));
	assert.ok(dom.window.document.body.classList.contains('peeking'));
	const frame = $$('#peekFrame').at(-1)!;
	assert.ok(frame.classList.contains('shown'));
	assert.deepEqual([frame.style.left, frame.style.top, frame.style.width, frame.style.height], ['0px', '300px', '200px', '150px']);
	fire(dom.window, 'pointerup');
	await new Promise(resolve => setTimeout(resolve, 300));
	assert.deepEqual([rowOf('orthographicTopFar').classList.contains('peekRow'), container().classList.contains('peek'), frame.classList.contains('shown')], [false, false, false]);
	// the first person rows peek without a frame; hovering a side view's section outlines it
	fire(input('fov'), 'pointerdown');
	await settle();
	assert.deepEqual([rowOf('fov').classList.contains('peekRow'), frame.classList.contains('shown')], [true, false]);
	fire(dom.window, 'pointerup');
	await new Promise(resolve => setTimeout(resolve, 300));
	fire(rowOf('orthographicTopFar'), 'pointerover');
	await settle();
	assert.ok(frame.classList.contains('shown'));
	fire(rowOf('showHud'), 'pointerover');
	await settle();
	assert.ok(!frame.classList.contains('shown'));
});

test('./lazy.ts: calls before the island is in apply in order, the states as they last were', async () => {
	freshHost(firstPaint);
	localStorage.setItem('settings', JSON.stringify({}));
	const settings = new modules.Settings();
	let loads = 0;
	const lazy = new LazySettingsPanel(host(), settings, icons, async () => (loads++, islands));
	lazy.showLoadTab('mapview', true);
	lazy.showTab('mapview');
	lazy.showLoadTab('mapview', false);
	lazy.showTab('camera');
	lazy.setZen(true);
	lazy.setZen(false);
	lazy.autoSubTab('notes', 'custom');
	lazy.setShown('EyeTracking', true);
	assert.deepEqual([loads, lazy.page], [0, null]);
	// the server's markup meanwhile
	assert.ok($('.settings-tab-button[data-tab="player"]').classList.contains('active'));
	await Promise.all([lazy.load(), lazy.load()]);
	assert.equal(loads, 1);
	await settle();
	assert.ok($('.settings-tab-button[data-tab="camera"]').classList.contains('active'));
	assert.equal($('.settings-tab-button[data-tab="mapview"]').hidden, true);
	assert.deepEqual($$('.mapViewZenOnly').map(el => el.hidden), [true, true]);
	assert.equal($('.settings-tab-pane[data-tab="notes"] [data-sub="custom"]').getAttribute('aria-selected'), 'true');
	assert.equal((dom.window.document.getElementById('EyeTracking') as HTMLElement).style.display, '');
	main = {lazy, settings, panel: lazy.page!};
});

test('the specials draw the page’s states: hints, Cinema, CustomLevels, the jump, the camera, the parts, the colors', async () => {
	freshHost(firstPaint);
	localStorage.setItem('settings', JSON.stringify({}));
	const settings = new modules.Settings();
	const calls: unknown[][] = [];
	const call = (name: string) => (...args: unknown[]) => void calls.push([name, ...args]);
	const lazy = new LazySettingsPanel(host(), settings, icons, async () => islands);
	lazy.setHint('cinemaStatus', {text: 'Off.'});
	lazy.setHint('cinemaStatus', {text: 'YouTube video abc (config: map: cinema-video.json).'});
	lazy.setHint('cameraPreviewHint', {hidden: false});
	lazy.setOptionText('environment', 'map', 'Billie');
	assert.equal(lazy.optionText('environment', 'map', 'Map’s environment'), 'Billie');
	Object.assign(lazy.views, {
		cinema: {view: {offset: '+20 ms (yours)'}, adjustOffset: call('offset')},
		customLevels: {view: {status: 'Using: CustomLevels', title: 'D:/CustomLevels', selectDisabled: false, clearDisabled: true}, select: call('select'), clear: call('clear')},
		jump: {view: {value: 18.5, label: '18.50', defaultAt: 30, defaultText: '17.00', speedAt: null, speedText: '0'}, slide: call('slide'), pickDefault: call('pickDefault')},
		camera: {view: {active: true, preview: true, saved: false}, togglePov: call('togglePov'), mode: call('mode'), preset: call('preset'), save: call('save'), restore: call('restore')},
		viewer: {
			parts: {
				list: [
					{key: 'l:a', name: 'Ring lights', group: 'lights'},
					{key: 'o:b', name: 'Floor', group: 'objects'},
				],
				hidden: ['o:b'],
			},
			showParts: call('show'),
			hideAllParts: call('hideAll'),
		},
		colors: {
			view: {
				keys: ['leftSaberColor', 'rightSaberColor', 'environmentColor0', 'environmentColor1', 'environmentColorW', 'environmentColor0Boost', 'environmentColor1Boost', 'environmentColorWBoost', 'obstaclesColor'],
				profile: ['#123456', null, null, null, null, null, null, null, '#abcdef'],
				unset: ['#bf2121', '#335aff', '#d91616', '#30acff', '#ffffff', '#d91616', '#30acff', '#ffffff', '#ff3030'],
				presets: [
					['custom', 'Custom', ''],
					['thefirst', 'The First', 'Also: Default'],
				],
				preset: 'thefirst',
				resetShown: false,
			},
			input: call('input'),
			setProfile: call('profile'),
			loadPresets: call('loadPresets'),
			usePreset: call('usePreset'),
			reset: call('reset'),
		},
		playlists: {
			open: (text: string) => (calls.push(['playlist', text]), /^\d+$/.test(text) ? null : 'Not a playlist id or link.'),
			openFile: async () => {
				throw new Error('bad file');
			},
		},
	});
	await lazy.load();
	await settle();
	const text = (id: string) => dom.window.document.getElementById(id)!.textContent;
	assert.equal(text('cinemaStatus'), 'YouTube video abc (config: map: cinema-video.json).');
	assert.equal(dom.window.document.getElementById('cameraPreviewHint')!.hidden, false);
	assert.equal(text('cinemaOffsetValue'), '+20 ms (yours)');
	($('.cinemaOffset [data-offset="-100"]') as HTMLButtonElement).click();
	assert.equal(text('customLevelsFolderStatus'), 'Using: CustomLevels');
	assert.equal((dom.window.document.getElementById('clearCustomLevelsFolder') as HTMLButtonElement).disabled, true);
	assert.deepEqual([input('jd').value, text('jdLabel'), text('jdPoint'), $('#jdTick').style.left, $('#vnjsjdTick').style.display], ['18.5', '18.50', '17.00', '30%', 'none']);
	$('#jdPoint').click();
	assert.deepEqual($$('#cameraMode button').map(b => [b.className, b.textContent]), [['', 'Free camera'], ['active', 'Player']]);
	assert.deepEqual([(dom.window.document.getElementById('cameraSave') as HTMLButtonElement).disabled, (dom.window.document.getElementById('cameraRestore') as HTMLButtonElement).disabled], [true, true]);
	($('#cameraMode [data-mode="free"]') as HTMLButtonElement).click();
	(dom.window.document.getElementById('cameraToLeft') as HTMLButtonElement).click();
	assert.ok($('#envPartsHead').classList.contains('partsHidden'));
	assert.deepEqual($$('#envParts input[type=checkbox]').map(el => [el.dataset.group ?? el.dataset.part, (el as HTMLInputElement).checked]), [['lights', true], ['l:a', true], ['objects', false], ['o:b', false]]);
	(dom.window.document.getElementById('envPartsHideAll') as HTMLButtonElement).click();
	const floor = $('#envParts [data-part="o:b"]') as HTMLInputElement;
	floor.checked = true;
	fire(floor, 'change');
	assert.deepEqual([input('leftSaberColor').value, input('rightSaberColor').value, input('obstaclesColor').value], ['#123456', '#335aff', '#abcdef']);
	assert.deepEqual([rowOfProfile('leftSaberColor'), rowOfProfile('rightSaberColor')], [false, true]);
	($('[data-clear="obstaclesColor"]') as HTMLButtonElement).click();
	assert.deepEqual([[...select('colorPreset').options].map(o => o.value), select('colorPreset').value], [['custom', 'thefirst'], 'thefirst']);
	assert.equal(dom.window.document.getElementById('resetColors')!.style.display, 'none');
	// "Open playlist": an id by its button or Enter, a text that names none, a file that does not read
	input('playlistOpenInput').value = '12';
	(dom.window.document.getElementById('playlistOpenButton') as HTMLButtonElement).click();
	input('playlistOpenInput').value = 'nothing';
	fire(input('playlistOpenInput'), 'keydown', {key: 'Enter'});
	await settle();
	assert.equal(text('playlistOpenStatus'), 'Not a playlist id or link.');
	const picker = input('playlistFilePicker');
	Object.defineProperty(picker, 'files', {value: [new dom.window.File(['x'], 'mine.bplist')], configurable: true});
	fire(picker, 'change');
	await settle();
	assert.equal(text('playlistOpenStatus'), 'Could not read mine.bplist: bad file');
	assert.deepEqual(calls, [
		['offset', -100],
		['pickDefault'],
		['mode', false],
		['preset', 'left'],
		['hideAll', true],
		['show', ['o:b'], true],
		['profile', 8, null],
		['playlist', '12'],
		['playlist', 'nothing'],
	]);
});

function rowOfProfile(key: string): boolean {
	return input(key).closest('.profileColor')!.classList.contains('unset');
}
