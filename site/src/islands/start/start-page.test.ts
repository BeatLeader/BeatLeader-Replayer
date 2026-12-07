// The start page island in jsdom: +page.svelte rendered on the server as SvelteKit renders it, hydrated by the island's
// chunks as the page's client build makes them (vite.client.ts).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {after, before, test} from 'node:test';
import {fileURLToPath} from 'node:url';
import {svelte} from '@sveltejs/vite-plugin-svelte';
import {JSDOM} from 'jsdom';
import {createServer} from 'vite';
import {buildClient, type ClientBuild, type ClientChunk} from '../../../vite.client.ts';
import {withScripts} from '../../lib/server/page-scripts.ts';
import type {MapCard, MapsFolder} from '../../app/maps-folder.svelte.ts';
import {LazyStartPage} from './lazy.ts';
import type {Shot, ShotLayer} from '../../app/env-shots.ts';
import type {StartActions, StartPage, StartServices} from './start-page.svelte.ts';
import type {TrendingRules} from './trending.ts';
import * as engine from '../../app/pkg/bsr_web.js';

type Islands = typeof import('./mount.ts');

// src/app/start-lists.ts's rules, over the engine package (started in before())
const trending: TrendingRules = {
	url: (name, apiUrl) => engine.trending_url(name, apiUrl, Math.floor(Date.now() / 1000)),
	items: (name, reply) => {
		const items = engine.trending_items(name, reply);
		return items === undefined ? null : JSON.parse(items);
	},
	compact: value => engine.compact_count(Number(value)),
	accuracy: accuracy => engine.trending_accuracy(accuracy ?? 0),
	difficulties: count => engine.difficulties_text(count),
};

const site = fileURLToPath(new URL('../../../', import.meta.url));
const icons: Record<string, string> = JSON.parse(fs.readFileSync(new URL('../../../../shared/icons.json', import.meta.url), 'utf8'));

let islands: Islands;
let built: ClientBuild;
// the islands' chunks (theirs and the packages'), all of them
let islandChunks: ClientChunk[];
let bundle: string;
// #startPage's content as the server renders it: in production, and in a dev server's HMR compile
let firstPaint: string;
let devPaint: string;
let dom: JSDOM;
const requests: string[] = [];
const responses = new Map<string, () => Promise<Response>>();

// The page's body as SvelteKit renders it (the route's load, then +page.svelte). Vite takes production or development
// from NODE_ENV; a development compile has HMR, which changes the markers around components. Each mode has a dependency
// cache of its own: the optimizer builds Svelte's server runtime for one mode (its DEV flag), and the other mode's
// components would run on it.
async function renderPage(mode: 'production' | 'development'): Promise<string> {
	const env = process.env.NODE_ENV;
	process.env.NODE_ENV = mode;
	const cacheDir = fileURLToPath(new URL(`../../../node_modules/.cache/bsr-islands-test/vite-${mode}`, import.meta.url));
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

before(async () => {
	engine.initSync({module: fs.readFileSync(new URL('../../app/pkg/bsr_web_bg.wasm', import.meta.url))});
	process.env.NODE_ENV = 'production';
	built = await buildClient(site, 'error');
	// the lazy ones: the page's startup graph (the chrome island and Svelte's runtime with main.ts) is not theirs, nor the
	// compositor page's
	const startup = new Set([...built.scripts.early, ...built.scripts.main, built.scripts.boot].map(url => url.slice(2)));
	const compositor = built.chunks.find(chunk => chunk.facade === 'src/app/compositor.ts')!;
	islandChunks = built.chunks.filter(chunk => !startup.has(chunk.fileName) && chunk !== compositor && chunk.modules.some(id => id.startsWith('src/islands/') || id.startsWith('node_modules/')));
	bundle = islandChunks.map(chunk => chunk.code).join('\n');
	const production = await renderPage('production');
	devPaint = new JSDOM(await renderPage('development')).window.document.getElementById('startPage')!.innerHTML;
	dom = new JSDOM(`<!doctype html><html class="startEarly"><head></head><body id="body">${production}</body></html>`, {url: 'https://replays.example/', pretendToBeVisual: true});
	const window = dom.window;
	const globals = {window, document: window.document, customElements: window.customElements, localStorage: window.localStorage, sessionStorage: window.sessionStorage, matchMedia: () => ({matches: true})};
	for (const name of ['Node', 'Element', 'HTMLElement', 'HTMLMediaElement', 'Text', 'Comment']) {
		Object.defineProperty(globalThis, name, {value: window[name as keyof typeof window], configurable: true, writable: true});
	}
	for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, {value, configurable: true, writable: true});
	Object.defineProperty(globalThis, 'fetch', {
		configurable: true,
		writable: true,
		value: async (url: string) => {
			requests.push(url);
			const respond = responses.get(url.replace(/date_from=\d+/, 'date_from=*'));
			return respond ? respond() : new Response(null, {status: 404});
		},
	});
	firstPaint = window.document.getElementById('startPage')!.innerHTML;
	// Svelte's runtime reads the DOM's prototypes as it loads
	const out = new URL('../../../node_modules/.cache/bsr-islands-test/start/', import.meta.url);
	for (const chunk of built.chunks) {
		const target = new URL(chunk.fileName, out);
		fs.mkdirSync(new URL('.', target), {recursive: true});
		fs.writeFileSync(target, chunk.code);
	}
	islands = await import(new URL(built.chunks.find(chunk => chunk.facade === 'src/islands/start/mount.ts')!.fileName, out).href);
});

after(() => dom?.window.close());

const $ = (selector: string, root: ParentNode = dom.window.document) => root.querySelector(selector) as HTMLElement;
const settle = () => new Promise(resolve => setTimeout(resolve, 0));

const REPLAYS_URL = 'net:https://api.example/scores/all?sortBy=replaysWatched&order=desc&date_from=*&leaderboardContext=general&count=12';
const MAPS_URL = 'net:https://api.example/maps?leaderboardContext=general&page=1&type=all&date_from=*&date_range=score&sortBy=playcount&order=desc&count=12&allTypes=0&allRequirements=0&duration_from=40';

const SCORES = {
	data: [
		{id: 101, accuracy: 0.95123, replaysWatched: 12345, leaderboard: {song: {name: 'Song A', mapper: 'Mapper A', coverImage: 'https://cdn.example/a.png'}, difficulty: {difficultyName: 'ExpertPlus', modeName: 'Lawless'}}, player: {name: 'Player A', avatar: 'https://cdn.example/pa.png'}},
		{id: 102, accuracy: 0, replaysWatched: 7, leaderboard: {song: {name: 'Song <B>'}, difficulty: {difficultyName: 'Hard', modeName: 'Standard'}}, player: {name: 'Player B'}},
	],
};
const MAPS = {data: [{hash: 'abc123', name: 'Map A', mapper: 'Mapper M', coverImage: null, difficulties: [{plays: 1500}, {plays: 20}]}, {hash: 'def456', name: 'Map B', mapper: 'Mapper N', difficulties: [{plays: 3}]}]};

function json(value: unknown) {
	return async () => new Response(JSON.stringify(value), {status: 200});
}

interface Mounted {
	page: StartPage;
	host: HTMLElement;
	calls: unknown[][];
	shots: [ShotLayer, Shot][];
}

// My maps as main.ts makes it (maps-folder.svelte.ts): its state, `cards` listed
function folderStub(show: () => void, cards: MapCard[] = []): MapsFolder {
	const none = () => {};
	const state = {supported: true, kind: 'levels', filter: '', status: '', where: '', grantShown: false, noteShown: false, cards, more: 0, input: null};
	const actions = {show, setKind: none, setFilter: none, showMore: none, pick: none, pickedFiles: none, grant: none, refresh: none, cover: none, open: none};
	return {...state, ...actions} as unknown as MapsFolder;
}

// main.ts's actions, recorded, and stand-ins for src/app/'s modules
function client({mapsFolder = true} = {}) {
	const calls: unknown[][] = [];
	const shots: [ShotLayer, Shot][] = [];
	const record = (name: string) => (...args: unknown[]) => void calls.push([name, ...args]);
	const actions: StartActions = {
		openQuery: record('openQuery'),
		openPreview: record('openPreview'),
		openFiles: record('openFiles'),
		random: record('random'),
		mapsFolder: mapsFolder ? folderStub(record('mapsFolder.show')) : null,
	};
	const services: StartServices = {
		icons,
		parseReplayQuery: text => (/^\d+$/.test(text) ? {kind: 'score', scoreId: text} : {error: 'Not a score id or a link.'}),
		parseMapQuery: text => (/^[0-9a-f]{1,8}$/i.test(text) ? {kind: 'key', key: text} : {error: 'Not a bsr code, a map hash or a link.'}),
		apiUrl: () => 'https://api.example',
		net: url => 'net:' + url,
		difficultyName: difficulty => (difficulty === 'ExpertPlus' ? 'Expert+' : (difficulty ?? '')),
		trending,
		randomShot: async () => ({env: 'Origins', large: 'origins-l.webp', small: 'origins-s.webp'}),
		showShot: async (layer, shot) => {
			shots.push([layer, shot]);
			Object.assign(layer, {src: shot.large, env: shot.env, shown: true});
			return true;
		},
	};
	return {actions, services, calls, shots};
}

function mount(host: HTMLElement, options: {mapsFolder?: boolean} = {}): Mounted {
	const {actions, services, calls, shots} = client(options);
	return {page: islands.mountStartPage(host, actions, services), host, calls, shots};
}

// another #startPage with the server's markup, for a page of its own
function copy(markup = firstPaint): HTMLElement {
	const host = dom.window.document.createElement('div');
	host.innerHTML = markup;
	dom.window.document.body.append(host);
	return host;
}

function type(host: HTMLElement, text: string) {
	const input = $('#startInput', host) as HTMLInputElement;
	input.value = text;
	input.dispatchEvent(new dom.window.Event('input', {bubbles: true}));
}

let main: Mounted;

test('the islands’ chunks hold no page module or shared/icons.json', () => {
	assert.ok(islandChunks.length > 1);
	for (const chunk of islandChunks) assert.deepEqual(chunk.modules.filter(id => id.startsWith('src/app/') || id === '../shared/icons.json'), [], chunk.fileName);
	// query.ts, net.ts, env-shots.ts, preview-ui.js, icons.json texts
	for (const text of ['Paste a score id or a link.', 'cdn.envs.beatleader.com', 'assets/env-shots/', 'Expert+', 'M7 4l13 8-13 8z']) assert.ok(!bundle.includes(text), text);
});

test('hydration keeps the server-rendered elements, My maps’ too', () => {
	const host = $('#startPage');
	const elements = [...host.querySelectorAll('*')];
	const local = [...$('#startLocal').querySelectorAll('*')].map(el => el.outerHTML);
	localStorage.setItem('bsr.startTab', 'maps');
	const warnings: unknown[] = [];
	const {warn, error} = console;
	console.warn = console.error = (...args: unknown[]) => void warnings.push(args);
	try {
		main = mount(host);
	} finally {
		Object.assign(console, {warn, error});
	}
	assert.deepEqual(warnings, []);
	const now = [...host.querySelectorAll('*')];
	assert.equal(now.length, elements.length);
	now.forEach((el, i) => assert.ok(el === elements[i], `element ${i} <${el.tagName}> replaced`));
	// what My maps draws once the island is in: its anchors apart, nothing until it lists a folder
	assert.deepEqual([...$('#startLocal').querySelectorAll('*')].map(el => withoutAnchors(el.outerHTML)), local.map(withoutAnchors));
});

const withoutAnchors = (html: string) => html.replace(/<!--[^>]*-->/g, '');

test('the stored tab and the browser’s attributes over the first paint', () => {
	const tabs = [$('#startTabReplays'), $('#startTabMaps')];
	assert.deepEqual(tabs.map(b => [b.getAttribute('aria-selected'), b.getAttribute('tabindex')]), [['false', '-1'], ['true', '0']]);
	assert.equal($('#startPage').dataset.tab, 'maps');
	const input = $('#startInput');
	assert.deepEqual([input.getAttribute('placeholder'), input.getAttribute('aria-label')], ['bsr code, map page or zip link', 'A map: bsr code, map page or zip link']);
	assert.equal($('#startHint').textContent, 'A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash or a zip link');
	assert.equal($('#startListTitle').textContent, 'Trending maps · past week');
	assert.equal($('.startSource').hidden, false);
	assert.equal($('#startFileInput').getAttribute('accept'), '.zip');
	assert.equal(main.page.visible, false);
	assert.deepEqual(requests, []);
});

test('show: the background, the tab’s list loading, then its cards', async () => {
	responses.set(MAPS_URL, json(MAPS));
	main.page.show();
	assert.ok(dom.window.document.body.classList.contains('startShown'));
	assert.equal(main.page.visible, true);
	assert.deepEqual(requests.map(url => url.replace(/date_from=\d+/, 'date_from=*')), [MAPS_URL]);
	const weekAgo = Math.floor(Date.now() / 1000) - 7 * 86400;
	assert.ok(Math.abs(Number(/date_from=(\d+)/.exec(requests[0])![1]) - weekAgo) < 5);
	await settle();
	assert.equal(main.shots[0][0], main.page.background);
	const background = $('#startBgImage');
	assert.deepEqual([background.getAttribute('src'), background.dataset.env, background.classList.contains('shown')], ['origins-l.webp', 'Origins', true]);
	const items = $('#startItems');
	assert.equal(items.getAttribute('aria-busy'), 'false');
	const cards = [...items.querySelectorAll('a.startItem')] as HTMLAnchorElement[];
	assert.deepEqual(
		cards.map(a => [a.getAttribute('href'), a.dataset.kind, a.dataset.hash, a.getAttribute('role')]),
		[
			['?hash=abc123', 'map', 'abc123', 'listitem'],
			['?hash=def456', 'map', 'def456', 'listitem'],
		]
	);
	const first = cards[0];
	assert.equal(first.querySelector('.startCover')!.tagName, 'SPAN');
	assert.deepEqual([...first.querySelectorAll('.startText > span')].map(s => [s.className, s.textContent]), [
		['startSong', 'Map A'],
		['startSub', 'Mapper M'],
		['startSub', '2 difficulties'],
	]);
	assert.equal(cards[1].querySelector('.startText > span:last-child')!.textContent, '1 difficulty');
	const stat = first.querySelector('.startStat')!;
	assert.deepEqual([stat.getAttribute('title'), stat.textContent, stat.querySelector('svg')!.getAttribute('class')], ['1520 plays this week', '1.5k', 'icon']);
	assert.equal(stat.querySelector('svg')!.innerHTML.replace(/<!---->/g, ''), icons.play.replace(/\/>/g, '></path>'));
});

test('the Replays tab: its hint, title and score cards', async () => {
	responses.set(REPLAYS_URL, json(SCORES));
	$('#startTabReplays').click();
	assert.equal(localStorage.getItem('bsr.startTab'), 'replays');
	await settle();
	assert.equal($('#startPage').dataset.tab, 'replays');
	assert.equal($('#startListTitle').textContent, 'Most viewed replays · past 2 weeks');
	assert.equal($('.startSource').hidden, true);
	assert.equal($('#startInput').getAttribute('placeholder'), 'Score id or link');
	assert.equal($('#startFileInput').getAttribute('accept'), '.bsor,.bsortemp,.tarf,.zip,.bplist,.bsorlist');
	assert.equal(requests.length, 2);
	const [a, b] = [...$('#startItems').querySelectorAll('a.startItem')] as HTMLAnchorElement[];
	assert.deepEqual([a.getAttribute('href'), a.dataset.kind, a.dataset.id], ['?scoreId=101', 'score', '101']);
	assert.deepEqual([(a.querySelector('img.startCover') as HTMLImageElement).getAttribute('src'), a.querySelector('img.startCover')!.getAttribute('loading'), a.querySelector('img.startCover')!.getAttribute('referrerpolicy')], ['https://cdn.example/a.png', 'lazy', 'no-referrer']);
	const sub = a.querySelector('.startSub')!;
	assert.equal(sub.textContent!.replace(/\s+/g, ' ').trim(), 'Mapper A · Expert+ Lawless');
	assert.equal(sub.querySelector('.diffBadge')!.getAttribute('data-diff'), 'ExpertPlus');
	assert.deepEqual([a.querySelector('.startAvatar')!.getAttribute('src'), a.querySelector('.startName')!.textContent, a.querySelector('.startAcc')!.textContent], ['https://cdn.example/pa.png', 'Player A', '95.12%']);
	assert.deepEqual([a.querySelector('.startStat')!.getAttribute('title'), a.querySelector('.startStat')!.textContent], ['12345 views', '12k']);
	assert.equal(b.querySelector('.startSub')!.textContent!.trim(), 'Hard');
	assert.equal(b.querySelector('.startMode'), null);
	assert.equal(b.querySelector('.startAvatar'), null);
	assert.deepEqual([b.querySelector('.startSong')!.textContent, b.querySelector('.startAcc')!.textContent, b.querySelector('.startCover')!.tagName], ['Song <B>', '', 'SPAN']);
});

test('a card opens in place; with a modifier the link’s own way', () => {
	const card = $('#startItems a.startItem');
	// whether the island prevented the link; jsdom has no navigation
	const prevented: boolean[] = [];
	const stop = (event: Event) => (prevented.push(event.defaultPrevented), event.preventDefault());
	dom.window.addEventListener('click', stop);
	card.dispatchEvent(new dom.window.MouseEvent('click', {bubbles: true, cancelable: true, ctrlKey: true}));
	card.dispatchEvent(new dom.window.MouseEvent('click', {bubbles: true, cancelable: true, button: 1}));
	card.dispatchEvent(new dom.window.MouseEvent('click', {bubbles: true, cancelable: true}));
	dom.window.removeEventListener('click', stop);
	assert.deepEqual(prevented, [false, false, true]);
	assert.deepEqual(main.calls.splice(0), [['openQuery', {kind: 'score', scoreId: '101'}]]);
});

test('← / → switch the tabs and move the focus', async () => {
	$('#startTabReplays').focus();
	$('#startTabReplays').dispatchEvent(new dom.window.KeyboardEvent('keydown', {key: 'ArrowRight', bubbles: true, cancelable: true}));
	assert.equal(dom.window.document.activeElement, $('#startTabMaps'));
	await settle();
	assert.equal($('#startTabMaps').getAttribute('aria-selected'), 'true');
	assert.equal(localStorage.getItem('bsr.startTab'), 'maps');
	// the lists are kept for the page's life
	assert.equal(requests.length, 2);
	assert.equal($('#startItems a.startItem').dataset.kind, 'map');
});

test('the hint as the text changes; Enter opens; an error shows until the text changes', async () => {
	const hint = $('#startHint');
	type(main.host, '3f2a1');
	await settle();
	assert.equal(hint.textContent, 'BeatSaver map 3f2a1 — Enter to preview');
	$('#startForm').dispatchEvent(new dom.window.Event('submit', {bubbles: true, cancelable: true}));
	assert.deepEqual(main.calls.splice(0), [['openPreview', {key: '3f2a1'}, {}]]);
	type(main.host, 'not a map');
	await settle();
	assert.equal(hint.className, 'startHint');
	$('#startForm').dispatchEvent(new dom.window.Event('submit', {bubbles: true, cancelable: true}));
	await settle();
	assert.deepEqual([hint.className, hint.textContent, main.calls.length], ['startHint error', 'Not a bsr code, a map hash or a link.', 0]);
	type(main.host, 'not a map!');
	await settle();
	assert.deepEqual([hint.className, hint.textContent], ['startHint', 'A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash or a zip link']);
	type(main.host, '');
	$('#startForm').dispatchEvent(new dom.window.Event('submit', {bubbles: true, cancelable: true}));
	assert.equal(dom.window.document.activeElement, $('#startInput'));
});

test('a pasted text that names something opens at once', async () => {
	type(main.host, 'abc');
	$('#startInput').dispatchEvent(new dom.window.Event('paste', {bubbles: true}));
	await settle();
	assert.deepEqual(main.calls.splice(0), [['openPreview', {key: 'abc'}, {}]]);
	type(main.host, '');
});

test('My maps: MapsFolder shows its list, the trending one and Random hide', async () => {
	$('.startSource [data-source="local"]').click();
	await settle();
	assert.deepEqual(main.calls.splice(0), [['mapsFolder.show']]);
	assert.equal(localStorage.getItem('bsr.startMapSource'), 'local');
	assert.deepEqual([$('#startLocal').hidden, $('#startItems').hidden, $('#startRandom').hidden], [false, true, true]);
	assert.equal($('#startListTitle').textContent, 'My maps');
	assert.equal($('.startSource [data-source="local"]').getAttribute('aria-pressed'), 'true');
	$('.startSource [data-source="trending"]').click();
	await settle();
	assert.deepEqual([$('#startLocal').hidden, $('#startItems').hidden, $('#startRandom').hidden], [true, false, false]);
});

test('Random replay and the file button', () => {
	$('#startRandom').click();
	const input = $('#startFileInput') as HTMLInputElement;
	let opened = 0;
	input.click = () => void opened++;
	$('#startFile').click();
	const file = new dom.window.File(['x'], 'a.bsor');
	Object.defineProperty(input, 'files', {value: [file], configurable: true});
	input.dispatchEvent(new dom.window.Event('change', {bubbles: true}));
	assert.equal(opened, 1);
	assert.deepEqual(main.calls.splice(0), [['random'], ['openFiles', [file]]]);
});

test('hide, then showLocal on Home’s "My maps"', async () => {
	main.page.hide();
	assert.equal(dom.window.document.body.classList.contains('startShown'), false);
	assert.equal(dom.window.document.documentElement.classList.contains('startEarly'), false);
	main.page.show();
	main.page.showLocal();
	await settle();
	assert.deepEqual(main.calls.splice(0), [['mapsFolder.show']]);
	assert.equal($('#startListTitle').textContent, 'My maps');
});

test('a list that did not load, an empty one, the session cache', async () => {
	localStorage.clear();
	sessionStorage.clear();
	const failing = mount(copy());
	responses.set(REPLAYS_URL, async () => (await settle(), new Response(null, {status: 500})));
	failing.page.show();
	await Promise.resolve();
	assert.equal($('#startItems', failing.host).textContent, 'Loading…');
	assert.equal($('#startItems', failing.host).getAttribute('aria-busy'), 'true');
	await settle();
	await settle();
	assert.equal($('#startItems', failing.host).textContent, 'The list did not load.');

	responses.set(MAPS_URL, json({data: []}));
	failing.page.setTab('maps', false);
	await settle();
	assert.equal($('#startItems', failing.host).textContent, 'Nothing here right now.');

	sessionStorage.setItem('bsr.start.replays', JSON.stringify({at: Date.now(), items: [{id: 7, song: 'Cached'}]}));
	const before = requests.length;
	const cached = mount(copy());
	cached.page.show();
	await settle();
	assert.equal(requests.length, before);
	assert.equal($('#startItems .startSong', cached.host).textContent, 'Cached');
});

test('without MapsFolder no source switch', () => {
	localStorage.setItem('bsr.startTab', 'maps');
	const {host} = mount(copy(), {mapsFolder: false});
	assert.equal($('.startSource', host).hidden, true);
});

test('the head preloads the island only where the start page shows from the first paint', () => {
	const {start} = built.scripts;
	assert.equal(start[0], `./${built.chunks.find(chunk => chunk.facade === 'src/islands/start/mount.ts')!.fileName}`);
	const html = withScripts(fs.readFileSync(new URL('../../app.html', import.meta.url), 'utf8'), built.scripts).replace(/%sveltekit\.\w+%/g, '');
	const head = (search: string) => {
		const page = new JSDOM(html, {url: 'https://replays.example/' + search, runScripts: 'dangerously', beforeParse: window => Object.assign(window, {fetch: () => new Promise(() => {})})});
		const root = page.window.document.documentElement;
		const preloads = [...root.querySelectorAll('link[rel="modulepreload"]')].map(link => link.getAttribute('href')).filter(href => start.includes(href!));
		page.window.close();
		return [root.classList.contains('startEarly'), preloads];
	};
	assert.deepEqual(head(''), [true, start]);
	for (const search of ['?scoreId=1', '?hash=abc&difficulty=Expert', '?playlist=12', '?live=player', '?env=Origins']) assert.deepEqual(head(search), [false, []], search);
	// the page's startup graph holds the island only as ./lazy.ts, which imports it at its first show
	const startup = new Set([...built.scripts.early, ...built.scripts.main, built.scripts.boot]);
	const startupModules = built.chunks.filter(chunk => startup.has(`./${chunk.fileName}`)).flatMap(chunk => chunk.modules);
	assert.deepEqual(startupModules.filter(id => id.startsWith('src/islands/start/')), ['src/islands/start/lazy.ts']);
});

test('elsewhere the island loads at the first show, the calls made meanwhile applied in order', async () => {
	const document = dom.window.document;
	document.documentElement.classList.remove('startEarly');
	document.body.classList.remove('startShown');
	localStorage.clear();
	sessionStorage.clear();
	responses.set(REPLAYS_URL, json(SCORES));
	responses.set(MAPS_URL, json(MAPS));
	const host = copy();
	const {actions, services, calls} = client();
	let loads = 0;
	const start = new LazyStartPage(host, actions, services, async () => (loads++, islands));
	// every load hides it
	start.hide();
	await settle();
	assert.deepEqual([loads, start.visible, start.page], [0, false, null]);

	const before = requests.length;
	start.show();
	start.showLocal();
	assert.equal(start.visible, true);
	// the server's markup meanwhile, shown at once
	assert.ok(document.body.classList.contains('startShown'));
	assert.equal($('#startTabMaps', host).getAttribute('aria-selected'), 'false');
	assert.equal(loads, 1);
	await settle();
	await settle();
	assert.ok(start.page);
	assert.equal(start.visible, true);
	assert.ok(document.body.classList.contains('startShown'));
	assert.deepEqual([$('#startTabMaps', host).getAttribute('aria-selected'), $('#startLocal', host).hidden, $('#startListTitle', host).textContent], ['true', false, 'My maps']);
	// show's list, then showLocal's Maps tab and My maps
	assert.deepEqual(requests.slice(before).map(url => url.replace(/date_from=\d+/, 'date_from=*')), [REPLAYS_URL, MAPS_URL]);
	assert.deepEqual(calls.splice(0), [['mapsFolder.show']]);

	start.hide();
	assert.deepEqual([start.visible, document.body.classList.contains('startShown'), document.documentElement.classList.contains('startEarly')], [false, false, false]);
	start.show();
	assert.equal(start.visible, true);
	assert.equal(loads, 1);
});

test('a show and a hide before the island is in leave it hidden', async () => {
	const document = dom.window.document;
	document.body.classList.remove('startShown');
	const {actions, services} = client();
	const start = new LazyStartPage(copy(), actions, services, async () => islands);
	start.show();
	start.hide();
	assert.equal(start.visible, false);
	await settle();
	assert.ok(start.page);
	assert.deepEqual([start.visible, document.body.classList.contains('startShown'), document.documentElement.classList.contains('startEarly')], [false, false, false]);
});

test('on the empty URL the island loads at startup', async () => {
	dom.window.document.documentElement.classList.add('startEarly');
	const {actions, services} = client();
	let loads = 0;
	const start = new LazyStartPage(copy(), actions, services, async () => (loads++, islands));
	assert.deepEqual([loads, start.visible], [1, false]);
	await settle();
	assert.ok(start.page);
	assert.equal(start.visible, false);
});

// main.ts's startup on the server's markup before the island is in: My maps made (here
// also with a folder listed, as once My maps was open), drawn once the island is in
const LISTED: MapCard = {key: '0 Map', folder: 'Map', song: 'Song', sub: '', byline: 'Artist · Mapper', diffs: [{name: 'Expert', short: 'Ex'}], others: 0, ago: 'just now', cover: null, item: {} as MapCard['item']};

async function startup(markup: string, listed: boolean) {
	const host = copy(markup);
	return {host, mapsFolder: folderStub(() => {}, listed ? [LISTED] : [])};
}

test('the development markup is a dev server’s', () => {
	// a dev compile marks each {@html} with its content's hash, for its hydration check
	assert.match(devPaint, /<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><!--[0-9a-z]+-->/);
	assert.doesNotMatch(firstPaint, /<!--[0-9a-z]+-->/);
});

for (const mode of ['production', 'development'] as const) {
	for (const home of [false, true]) {
		for (const listed of [false, true]) {
			test(`hydration keeps the ${mode} server markup's elements after main.ts's startup${listed ? ', My maps listed' : ''}, ${home ? 'at Home' : 'on the empty URL'}`, async () => {
							dom.window.document.documentElement.classList.toggle('startEarly', !home);
				// the default tab and source: Svelte, not the island's own showing of My maps, is under test
				localStorage.clear();
				const {host, mapsFolder} = await startup(mode === 'production' ? firstPaint : devPaint, listed);
				const elements = [...host.querySelectorAll('*')];
				const local = $('#startLocal', host).innerHTML;
				const {actions, services} = client();
				const warnings: unknown[] = [];
				const {warn, error} = console;
				console.warn = console.error = (...args: unknown[]) => void warnings.push(args);
				let start: LazyStartPage;
				try {
					start = new LazyStartPage(host, {...actions, mapsFolder}, services, async () => islands);
					if (home) start.show();
					await settle();
					await settle();
				} finally {
					Object.assign(console, {warn, error});
				}
				assert.deepEqual(warnings, []);
				assert.ok(start.page);
				assert.deepEqual(elements.filter(el => !host.contains(el)).map(el => el.outerHTML.slice(0, 60)), []);
				if (listed) assert.equal($('#startLocal .localItem .startSong', host).textContent, 'Song');
				else assert.equal(withoutAnchors($('#startLocal', host).innerHTML), withoutAnchors(local));
				start.hide();
			});
		}
	}
}
