// The playlist islands in jsdom: +page.svelte rendered on the server as SvelteKit renders it, hydrated by the islands'
// chunks as the page's client build makes them (vite.client.ts), driven by ./lazy.ts (main.ts's playlist) over
// src/app/pkg-library and a stand-in for BeatLeader's API.
import '#lib/node-boot.ts';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {after, before, test} from 'node:test';
import {fileURLToPath} from 'node:url';
import {svelte} from '@sveltejs/vite-plugin-svelte';
import {JSDOM} from 'jsdom';
import {createServer} from 'vite';
import {buildClient, type ClientBuild} from '../../../vite.client.ts';
import {LazyPlaylist} from './lazy.ts';
import type {Library} from './library.ts';
import type {PlaylistPanel, ReplaySource} from './playlist-panel.svelte.ts';

type PanelIsland = typeof import('./mount.ts');
type PickerIsland = typeof import('./picker-mount.ts');

const site = fileURLToPath(new URL('../../../', import.meta.url));
const app = new URL('../../app/', import.meta.url);
const icons: Record<string, string> = JSON.parse(fs.readFileSync(new URL('../../../../shared/icons.json', import.meta.url), 'utf8'));
const cache = new URL('../../../node_modules/.cache/bsr-islands-test/playlist/', import.meta.url);
const API = 'https://api.beatleader.com';

let panelIsland: PanelIsland;
let pickerIsland: PickerIsland;
let client: ClientBuild;
let pages: Record<'production' | 'development', string>;
let dom: JSDOM;
let requests: {method: string; path: string; body: unknown}[] = [];
let routes = new Map<string, (body: unknown) => Response | Promise<Response>>();

// The page's body as SvelteKit renders it, in production or in a dev server's HMR compile (a dependency cache and an HMR
// port of its own, apart from the start page test's, which runs beside it).
async function renderPage(mode: 'production' | 'development'): Promise<string> {
	const env = process.env.NODE_ENV;
	process.env.NODE_ENV = mode;
	const cacheDir = fileURLToPath(new URL(`vite-${mode}`, cache));
	const server = await createServer({configFile: false, root: site, cacheDir, logLevel: 'error', plugins: [svelte()], server: {middlewareMode: true, hmr: {port: 24690}}, appType: 'custom'});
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

const json = (value: unknown, status = 200) => () => new Response(value === undefined ? '' : JSON.stringify(value), {status, statusText: status === 200 ? 'OK' : 'Error'});

before(async () => {
	process.env.NODE_ENV = 'production';
	client = await buildClient(site, 'error');
	pages = {production: await renderPage('production'), development: await renderPage('development')};
	dom = new JSDOM(`<!doctype html><html><head></head><body id="body">${pages.production}</body></html>`, {url: 'https://replays.example/', pretendToBeVisual: true});
	const window = dom.window;
	const globals = {window, document: window.document, customElements: window.customElements, localStorage: window.localStorage, sessionStorage: window.sessionStorage, location: window.location, navigator: window.navigator, matchMedia: () => ({matches: true})};
	for (const name of ['Node', 'Element', 'HTMLElement', 'HTMLMediaElement', 'Text', 'Comment', 'Event', 'KeyboardEvent', 'MouseEvent', 'MutationObserver']) {
		Object.defineProperty(globalThis, name, {value: window[name as keyof typeof window], configurable: true, writable: true});
	}
	for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, {value, configurable: true, writable: true});
	Object.defineProperty(globalThis, 'fetch', {
		configurable: true,
		writable: true,
		value: async (url: string, options: RequestInit = {}) => {
			const path = url.startsWith(API) ? url.slice(API.length) : url;
			const method = options.method || 'GET';
			const body = typeof options.body === 'string' ? JSON.parse(options.body) : options.body;
			requests.push({method, path, body});
			const respond = routes.get(`${method} ${path}`);
			return respond ? respond(body) : new Response('', {status: 404, statusText: 'Not Found'});
		},
	});
	// Svelte's runtime reads the DOM's prototypes as it loads
	for (const chunk of client.chunks) {
		const target = new URL(chunk.fileName, cache);
		fs.mkdirSync(new URL('.', target), {recursive: true});
		fs.writeFileSync(target, chunk.code);
	}
	const chunk = (facade: string) => new URL(client.chunks.find(c => c.facade === facade)!.fileName, cache).href;
	panelIsland = await import(chunk('src/islands/playlist/mount.ts'));
	pickerIsland = await import(chunk('src/islands/playlist/picker-mount.ts'));
	// the package's wasm from its file (the page fetches it)
	const glue = await import(new URL('pkg-library/bsr_library_web.js', app).href);
	glue.initSync({module: fs.readFileSync(new URL('pkg-library/bsr_library_web_bg.wasm', app))});
});

after(() => dom?.window.close());

const $ = (selector: string) => dom.window.document.querySelector(selector) as HTMLElement;
const settle = async (n = 3) => {
	for (let i = 0; i < n; i++) await new Promise(resolve => setTimeout(resolve, 0));
};

// src/app/'s modules (computed specifiers: svelte-check leaves the page's scripts alone)
interface SettingsLike {
	get(key: string): unknown;
	set(key: string, value: unknown): void;
	onChange(fn: (s: unknown, key: string | null) => void): void;
}
const appModule = async <T>(name: string): Promise<T> => import(new URL(name, app).href);

interface Page {
	settings: SettingsLike;
	playlist: LazyPlaylist;
	setSource(source: ReplaySource | null): void;
	calls: unknown[][];
	loads: {islands: number; library: number};
}

// main.ts's startup over a fresh page body: the store made, the playlist made; its actions as main.ts's
// (openReplay: the playlist follows the replay)
async function startPage(markup = pages.production, stored: Record<string, unknown> = {}): Promise<Page> {
	const document = dom.window.document;
	document.body.className = '';
	document.body.innerHTML = markup;
	localStorage.setItem('settings', JSON.stringify(stored));
	const {Settings} = await appModule<{Settings: new () => SettingsLike}>('settings.ts');
	const {fetchWithLogin, getApiUrl} = await appModule<{fetchWithLogin: unknown; getApiUrl: unknown}>('net.ts');
	const settings = new Settings();
	const calls: unknown[][] = [];
	const loads = {islands: 0, library: 0};
	let source: ReplaySource | null = null;
	const page: Page = {settings, calls, loads, playlist: null as unknown as LazyPlaylist, setSource: next => (source = next)};
	const actions = {
		openReplay: (next: ReplaySource, options: object) => {
			calls.push(['openReplay', next, options]);
			source = next;
			page.playlist.onReplayUnload({...next});
		},
		openPlaylist: (id: string) => {
			calls.push(['openPlaylist', id]);
			source = null;
			page.playlist.open(id);
		},
		source: () => source,
		finished: () => false,
		notify: (text: string, icon: string) => calls.push(['notify', text, icon]),
		prefetch: (id: string) => calls.push(['prefetch', id]),
	};
	const load = {
		panel: async () => (loads.islands++, panelIsland),
		picker: async () => (loads.islands++, pickerIsland),
		library: async () => (loads.library++, appModule<Library>('playlist-library.ts')),
	};
	const hosts = {panel: $('#playlistPanel'), picker: $('#playlistPicker'), bar: {previous: $('#barPrevious') as HTMLButtonElement, next: $('#barNext') as HTMLButtonElement}};
	page.playlist = new LazyPlaylist(settings, actions, {icons, fetchWithLogin, apiUrl: getApiUrl} as ConstructorParameters<typeof LazyPlaylist>[2], hosts, load);
	return page;
}

function playlistRoutes({logged = false, role = 'viewer', vote = null as unknown} = {}) {
	routes = new Map();
	requests = [];
	routes.set('GET /user/id', () => new Response(logged ? '76561198\n' : '', {status: 200}));
	routes.set('GET /v2/playlist/123', json({id: 123, type: 'replays', title: 'Best', description: 'Desc', owner: {id: '7', name: 'Owner', avatar: 'o.png'}, isPublic: true, role, revision: 4, vote, items: []}));
	routes.set('GET /v2/playlist/123/replays', json(REPLAYS));
}

const board = (difficultyName: string, modeName = 'Standard') => ({difficultyName, modeName, stars: 7.123});
const REPLAYS = [
	{id: 1, replayType: 'score', replayId: 101, scoreId: 101, description: 'Watch the walls', accuracy: 0.95123, pp: 412.5, player: {name: 'P1', avatar: 'p1.png'}, leaderboard: {songName: 'Song 1', author: 'A1', mapper: 'M1', coverImage: 'c1.png', ...board('ExpertPlus')}},
	{id: 2, replayType: 'score', replayId: 102, hidden: true},
	{id: 3, replayType: 'attempt', replayId: 103, replay: 'https://cdn.example/103.bsortemp', endType: 2, player: {name: 'P3', avatar: ''}, leaderboard: {songName: 'Song 3', author: 'A3', mapper: 'M3', coverImage: null, ...board('Hard', 'Lawless')}},
];

test('the playlist islands are chunks of their own, without a page module', () => {
	const startup = new Set([...client.scripts.early, ...client.scripts.main, client.scripts.boot]);
	const entry = client.chunks
		.filter(chunk => startup.has(`./${chunk.fileName}`))
		.map(chunk => chunk.code)
		.join('\n');
	// the panel's and the picker's (./lazy.ts is in the startup graph)
	const islandChunks = client.chunks.filter(chunk => !startup.has(`./${chunk.fileName}`) && chunk.modules.some(id => id.startsWith('src/islands/playlist/')));
	assert.ok(islandChunks.every(chunk => chunk.modules.every(id => id.startsWith('src/islands/') || id.startsWith('src/lib/'))));
	const chunks = islandChunks.map(chunk => chunk.code).join('\n');
	for (const text of ['Loading the playlist...', 'There are no replays to watch in this playlist.', 'Loading your playlists...']) {
		assert.ok(!entry.includes(text), text);
		assert.ok(chunks.includes(text), text);
	}
	// playlist-library.ts (and its package), ./lazy.ts, the page's "Open playlist" (main.ts), query.ts, net.ts, icons.json
	for (const text of ['read_bplist', 'pkg-library', '/user/id', 'Not a playlist id or link.', 'Paste a score id or a link.', 'credentials', 'M7 4l13 8-13 8z']) assert.ok(!chunks.includes(text), text);
});

for (const mode of ['production', 'development'] as const) {
	test(`hydration keeps the ${mode} server markup's elements after main.ts's startup`, async () => {
		playlistRoutes();
		// the playlist's own requests never answer: the panel shows its first state
		routes.set('GET /v2/playlist/123', () => new Promise<Response>(() => {}));
		const {playlist, settings, loads} = await startPage(pages[mode], {playlistCollapsed: true, playlistPick: 'top', playlistAutoplay: false});
		const panel = $('#playlistPanel');
		const pickerHost = $('#playlistPicker');
		const elements = [...panel.querySelectorAll('*'), ...pickerHost.querySelectorAll('*')];
		const autoplay = $('#playlistAutoplay') as HTMLInputElement;
		const pick = $('#playlistPick') as HTMLSelectElement;
		assert.equal(panel.classList.contains('collapsed'), true);
		assert.deepEqual(loads, {islands: 0, library: 0});
		const warnings: unknown[] = [];
		const {warn, error} = console;
		console.warn = console.error = (...args: unknown[]) => void warnings.push(args);
		try {
			playlist.open('123');
			assert.ok(dom.window.document.body.classList.contains('playlistOpen'));
			await playlist.loadPanel();
			await playlist.loadPicker();
			await settle();
		} finally {
			Object.assign(console, {warn, error});
		}
		assert.deepEqual(warnings, []);
		const now = [...panel.querySelectorAll('*'), ...pickerHost.querySelectorAll('*')];
		assert.equal(now.length, elements.length);
		now.forEach((el, i) => assert.ok(el === elements[i], `element ${i} <${el.tagName}> replaced`));
		assert.ok($('#playlistToggle svg.icon'));
		assert.deepEqual([autoplay.checked, pick.value, settings.get('playlistPick')], [false, 'top', 'top']);
		assert.deepEqual([$('#playlistToggle').title, $('#playlistToggle').getAttribute('aria-expanded'), panel.classList.contains('collapsed')], ['Show playlist', 'false', true]);
		assert.equal($('#playlistStatus').textContent, 'Loading the playlist...');
		// one islands and one library import per island
		assert.deepEqual(loads, {islands: 2, library: 2});
		$('#playlistToggle').click();
		await settle();
		assert.deepEqual([panel.classList.contains('collapsed'), settings.get('playlistCollapsed'), $('#playlistToggle').title], [false, false, 'Hide playlist']);
	});
}

test('a page without a playlist loads neither island; the calls answer as a panel without one', async () => {
	playlistRoutes();
	const {playlist, loads} = await startPage();
	playlist.onReplayUnload({scoreId: '5'});
	playlist.matchMapItem('abc');
	assert.equal(await playlist.next(), false);
	assert.equal(await playlist.previous(), false);
	await settle();
	assert.deepEqual([loads, playlist.active, dom.window.document.body.classList.contains('playlistOpen')], [{islands: 0, library: 0}, false, false]);
	// the context menu's item (the chrome asks, ui.playlistMenu): hidden until logged in with a replay
	assert.equal($('#addToPlaylist').style.display, 'none');
	assert.equal(playlist.canAddReplay(), false);
	assert.deepEqual(
		requests.map(r => r.path),
		['/user/id']
	);
});

test('a replay playlist: its head, rows and first replay; navigation', async () => {
	playlistRoutes();
	const {playlist, calls} = await startPage();
	playlist.open('123');
	await playlist.loadPanel();
	await settle(6);
	assert.deepEqual(calls.shift(), ['openReplay', {scoreId: '101', playlistId: '123', playlistItemId: 1, playlistEntry: undefined}, {replaceUrl: true, auto: false}]);
	const panel = $('#playlistPanel');
	assert.deepEqual([...panel.classList].sort(), ['loaded']);
	assert.deepEqual([$('#playlistTitle').textContent, $('#playlistTitle').getAttribute('href'), $('#playlistTitle').title], ['Best', 'https://beatleader.xyz/playlist/123', 'Best']);
	assert.deepEqual([$('#playlistOwner').getAttribute('href'), $('#playlistOwnerAvatar').getAttribute('src'), $('#playlistOwnerName').textContent], ['https://beatleader.xyz/u/7', 'o.png', 'Owner']);
	const visibility = $('#playlistVisibility');
	assert.deepEqual([visibility.textContent, visibility.className, (visibility as HTMLButtonElement).disabled, visibility.querySelector('svg') !== null], [' Public', 'playlistBadge public', true, true]);
	assert.deepEqual([$('#playlistRole').style.display, $('#playlistCopy').style.display, $('#playlistDescription').textContent], ['none', 'none', 'Desc']);
	assert.deepEqual([$('#playlistPosition').textContent, ($('#playlistPrevious') as HTMLButtonElement).disabled, ($('#playlistNext') as HTMLButtonElement).disabled], ['1 / 3', true, false]);
	assert.deepEqual([($('#barPrevious') as HTMLButtonElement).disabled, ($('#barNext') as HTMLButtonElement).disabled], [true, false]);
	const rows = [...$('#playlistItems').querySelectorAll('.playlistItem')];
	assert.deepEqual(
		rows.map(row => [row.className, row.getAttribute('data-id'), row.getAttribute('draggable'), row.getAttribute('title')]),
		[
			['playlistItem current', '1', 'false', 'Song 1 by A1, mapped by M1'],
			['playlistItem unavailable', '2', 'false', null],
			['playlistItem', '3', 'false', 'Song 3 by A3, mapped by M3'],
		]
	);
	const shape = (el: Element): string => el.tagName.toLowerCase() + (el.className && typeof el.className === 'string' ? '.' + el.className.split(' ').join('.') : '') + (el.children.length && el.tagName !== 'svg' ? `[${[...el.children].map(shape).join(' ')}]` : '');
	assert.equal(
		shape(rows[0]),
		'div.playlistItem.current[span.playlistItemPosition[span.playlistItemNumber] img.playlistItemCover div.playlistItemInfo[span.playlistItemSong span.playlistItemMap[span.playlistItemDifficulty span.playlistItemStars span.playlistItemMapper] span.playlistItemPlayer[img.playlistItemAvatar span.playlistItemPlayerName span.playlistItemStats[span span.playlistItemPp]] span.playlistItemNote]]'
	);
	assert.equal(rows[0].querySelector('.playlistItemInfo')!.textContent, 'Song 1Expert+★7.12M1P195.12%412.50ppWatch the walls');
	assert.equal((rows[0].querySelector('.playlistItemDifficulty') as HTMLElement).style.backgroundColor, 'rgb(143, 72, 219)');
	assert.equal(shape(rows[1]), 'div.playlistItem.unavailable[span.playlistItemPosition[span.playlistItemNumber] span.playlistItemCover[svg] div.playlistItemInfo[span.playlistItemSong]]');
	assert.equal(rows[2].querySelector('.playlistItemInfo')!.textContent, 'Song 3Lawless Hard★7.12M3P3Fail');
	assert.equal(rows[2].querySelector('span.playlistItemCover svg') !== null, true);
	// Shift+N: the next playable replay, the hidden one skipped
	dom.window.document.dispatchEvent(new dom.window.KeyboardEvent('keydown', {code: 'KeyN', shiftKey: true, bubbles: true}));
	await settle();
	assert.deepEqual(calls.splice(0), [
		['openReplay', {link: 'https://cdn.example/103.bsortemp', playlistId: '123', playlistItemId: 3, playlistEntry: undefined}, {replaceUrl: false, auto: false}],
		['notify', 'Next replay', 'forward-step'],
	]);
	await settle();
	assert.deepEqual([$('#playlistPosition').textContent, ($('#playlistNext') as HTMLButtonElement).disabled, $('.playlistItem.current').getAttribute('data-id')], ['3 / 3', true, '3']);
	// a click on a row plays it
	(rows[0].querySelector('.playlistItemSong') as HTMLElement).click();
	await settle(1);
	assert.equal(calls.length, 1);
	assert.equal((calls[0][1] as ReplaySource).scoreId, '101');
	// another replay closes the panel
	playlist.onReplayUnload({scoreId: '9'});
	assert.equal(dom.window.document.body.classList.contains('playlistOpen'), false);
	assert.equal(playlist.active, false);
});

test('a map playlist: its entries per difficulty; a chip plays its entry', async () => {
	playlistRoutes();
	routes.set('GET /v2/playlist/77', json({id: 77, type: 'maps', title: 'Maps', role: 'viewer', items: [{id: 1, hash: 'aa', songName: 'Map A', levelAuthorName: 'Mapper A', difficulties: [{name: 'hard', characteristic: 'Standard'}]}, {id: 2, hash: 'bb', songName: 'Map B', difficulties: []}]}));
	routes.set('GET /v2/playlist/77/replays', json(undefined, 400));
	routes.set(
		'GET /v2/playlist/77/scores?itemIds=1%2C2&pick=nomods&allDifficulties=false',
		json([
			{itemId: 1, difficulty: 'Hard', mode: 'Standard', scoreId: 501, replayType: 'score', replayId: 501, player: {name: 'Q', avatar: 'q.png'}, accuracy: 0.9, leaderboard: {songName: 'Map A', coverImage: 'a.png', mapper: 'MA'}},
			{itemId: 2, hidden: true},
		])
	);
	routes.set('GET /leaderboards/hash/aa', json({song: {name: 'Map A'}, leaderboards: [{id: 'aa-h', difficulty: {difficultyName: 'Hard', modeName: 'Standard', value: 5, mode: 1}}, {id: 'aa-x', difficulty: {difficultyName: 'Expert', modeName: 'Standard', value: 7, mode: 1}}]}));
	routes.set('GET /leaderboard/aa-x?page=1&count=10', json({scores: [{id: 601, modifiers: 'FS'}, {id: 602, modifiers: '', accuracy: 0.8, player: {name: 'R', avatar: 'r.png'}}]}));
	const {playlist, calls} = await startPage();
	playlist.open('77');
	await playlist.loadPanel();
	await settle(10);
	// 'top' plays the map's hardest: Expert, scored by the page (its top score without modifiers)
	assert.deepEqual(calls.shift(), ['openReplay', {scoreId: '602', playlistId: '77', playlistItemId: 1, playlistEntry: 'Expert/Standard'}, {replaceUrl: true, auto: false}]);
	await settle();
	assert.ok($('#playlistPanel').classList.contains('mapPlaylist'));
	const [a, b] = [...$('#playlistItems').querySelectorAll('.playlistItem')];
	assert.deepEqual(
		[...a.querySelectorAll('.playlistItemDifficulty')].map(chip => [chip.textContent, chip.className, chip.getAttribute('data-entry'), chip.getAttribute('title')]),
		[['Expert', 'playlistItemDifficulty current', 'Expert/Standard', 'Watch this difficulty']]
	);
	assert.equal(a.querySelector('.playlistItemPlayerName')!.textContent, 'R');
	assert.deepEqual([b.className, b.querySelector('.playlistItemPlayer')!.textContent], ['playlistItem unavailable', 'This map is not on BeatLeader']);
	assert.equal($('#playlistPosition').textContent, '1 / 2');
	// the difficulties setting: every item's entries again, 'playlist' as /scores served them
	routes.set('GET /v2/playlist/77/scores?itemIds=1%2C2&pick=nomods&allDifficulties=false', json([{itemId: 1, difficulty: 'Hard', mode: 'Standard', scoreId: 501, replayType: 'score', replayId: 501}, {itemId: 2, hidden: true}]));
	const select = $('#playlistDifficulties') as HTMLSelectElement;
	select.value = 'playlist';
	select.dispatchEvent(new dom.window.Event('change', {bubbles: true}));
	await settle(6);
	const chip = $('#playlistItems .playlistItem [data-entry="Hard/Standard"]');
	assert.ok(chip);
	chip.click();
	assert.deepEqual(calls.splice(0), [['openReplay', {scoreId: '501', playlistId: '77', playlistItemId: 1, playlistEntry: 'Hard/Standard'}, {replaceUrl: false, auto: false}]]);
});

test('an owner edits: the info, visibility, a note, a row removed and moved; a changed revision reloads', async () => {
	playlistRoutes({logged: true, role: 'owner'});
	let revision = 4;
	const answer = () => () => new Response(JSON.stringify({revision: ++revision}), {status: 200});
	routes.set('PATCH /v2/playlist/123', answer());
	routes.set('PATCH /v2/playlist/123/items/1', answer());
	routes.set('DELETE /v2/playlist/123/items/2', answer());
	routes.set('POST /v2/playlist/123/items/3/move?afterItemId=0', () => new Response(JSON.stringify({revision: 99}), {status: 200}));
	const {playlist} = await startPage();
	playlist.open('123');
	await playlist.loadPanel();
	await settle(6);
	const panel = $('#playlistPanel');
	assert.deepEqual([panel.classList.contains('editable'), ($('#playlistVisibility') as HTMLButtonElement).disabled, $('#playlistVisibility').title, $('#playlistCopy').style.display], [true, false, 'Make private', '']);
	assert.equal($('.playlistItem').getAttribute('draggable'), 'true');
	assert.ok($('.playlistItem .playlistItemPosition.draggable svg'));
	$('#playlistEditInfo').click();
	await settle(1);
	assert.ok(panel.classList.contains('editingInfo'));
	($('#playlistTitleInput') as HTMLInputElement).value = '  New title ';
	$('#playlistInfoForm').dispatchEvent(new dom.window.Event('submit', {bubbles: true, cancelable: true}));
	$('#playlistVisibility').click();
	await settle(4);
	assert.deepEqual([$('#playlistTitle').textContent, $('#playlistVisibility').textContent, panel.classList.contains('editingInfo')], ['New title', ' Private', false]);
	// the note editor: Ctrl+Enter saves
	($('.playlistItem[data-id="1"] .playlistItemActions button[title="Edit note"]') as HTMLElement).click();
	await settle(1);
	const field = $('.playlistNoteForm textarea') as HTMLTextAreaElement;
	assert.deepEqual([field.value, dom.window.document.activeElement === field, $('.playlistItem[data-id="1"]').getAttribute('draggable')], ['Watch the walls', true, 'false']);
	field.value = 'Watch the arcs ';
	field.dispatchEvent(new dom.window.KeyboardEvent('keydown', {key: 'Enter', ctrlKey: true, bubbles: true}));
	await settle(4);
	assert.equal($('.playlistItem[data-id="1"] .playlistItemNote').textContent, 'Watch the arcs');
	($('.playlistItem[data-id="2"] button[title="Remove from playlist"]') as HTMLElement).click();
	await settle(4);
	assert.deepEqual(
		[...$('#playlistItems').querySelectorAll('.playlistItem')].map(row => row.getAttribute('data-id')),
		['1', '3']
	);
	(playlist.panel as PlaylistPanel).moveItem((playlist.panel as PlaylistPanel).items[1], (playlist.panel as PlaylistPanel).items[0], false);
	await settle(8);
	const edits = requests.filter(r => r.method !== 'GET').map(r => [r.method, r.path, r.body]);
	assert.deepEqual(edits, [
		['PATCH', '/v2/playlist/123', {title: 'New title', description: 'Desc'}],
		['PATCH', '/v2/playlist/123', {isPublic: false}],
		['PATCH', '/v2/playlist/123/items/1', {description: 'Watch the arcs'}],
		['DELETE', '/v2/playlist/123/items/2', undefined],
		['POST', '/v2/playlist/123/items/3/move?afterItemId=0', undefined],
	]);
	// the move's answer skipped a revision: the playlist was reloaded (as the server has it)
	assert.deepEqual(requests.slice(-2).map(r => r.path), ['/v2/playlist/123', '/v2/playlist/123/replays']);
	assert.deepEqual(
		[...$('#playlistItems').querySelectorAll('.playlistItem')].map(row => row.getAttribute('data-id')),
		['1', '2', '3']
	);
});

test('a running vote: its box, picks and ballot', async () => {
	const vote = {id: 9, active: true, endsAt: Math.floor(Date.now() / 1000) + 3 * 3600 + 150, maxChoices: 2, allowChange: true, voterCount: 4, resultsVisible: true, myChoices: [], options: [{id: 91, itemId: 1, votes: 3}, {id: 93, itemId: 3, votes: 1}]};
	playlistRoutes({logged: true, vote});
	routes.set('GET /v2/playlist/123/votes/9', json(vote));
	routes.set('PUT /v2/playlist/123/votes/9/ballot', json({...vote, myChoices: [93, 91], voterCount: 5}));
	const {playlist} = await startPage();
	playlist.open('123');
	await playlist.loadPanel();
	await settle(8);
	const box = $('#playlistVote');
	assert.equal(box.querySelector('.playlistVoteHead')!.textContent, 'Vote for your favorite replays');
	assert.deepEqual([...box.querySelectorAll('.playlistVoteMeta span')].map(s => s.textContent), ['Ends in 3h 2m', 'Up to 2 picks', '4 voters']);
	assert.equal(box.querySelector('.playlistVoteActions')!.textContent, 'Submit vote (0/2)Pick up to 2 below.');
	const tally = $('.playlistItem[data-id="1"] .playlistVoteTally');
	assert.deepEqual([tally.title, tally.textContent, (tally.querySelector('.playlistVoteBar span') as HTMLElement).style.width], ['3 votes, 75% of voters', '375%', '75%']);
	($('.playlistItem[data-id="3"] .playlistVotePick') as HTMLElement).click();
	($('.playlistItem[data-id="1"] .playlistVotePick') as HTMLElement).click();
	await settle(1);
	assert.deepEqual([...$('#playlistItems').querySelectorAll('.playlistVotePick')].map(p => p.className), ['playlistVotePick on', 'playlistVotePick on']);
	(box.querySelector('.playlistButton') as HTMLElement).click();
	await settle(4);
	assert.deepEqual(requests.find(r => r.method === 'PUT')?.body, {optionIds: [93, 91]});
	assert.deepEqual([$('#playlistStatus').textContent, box.querySelector('.playlistVoteActions')!.textContent], ['Vote counted.', 'Change voteTake back my vote']);
	(playlist.panel as PlaylistPanel).closeVote();
});

test('"Add to playlist": the menu item, the dialog\'s list, an add, a note saved, a new playlist', async () => {
	playlistRoutes({logged: true});
	routes.set(
		'GET /v2/user/playlists',
		json([
			{id: 5, type: 'replays', role: 'owner', title: 'Mine', cover: 'm.png', items: [{id: 50, replayType: 'score', replayId: 42, description: 'old'}]},
			{id: 6, type: 'replays', role: 'editor', title: 'Shared', items: []},
			{id: 7, type: 'maps', role: 'owner', title: 'Maps', items: []},
		])
	);
	routes.set('POST /v2/playlist/6/items', json({items: [{id: 60, replayType: 'score', replayId: 42}]}));
	routes.set('PATCH /v2/playlist/5/items/50', json({revision: 2}));
	routes.set('PATCH /v2/playlist/6/items/60', json({revision: 2}));
	routes.set('POST /v2/playlist?type=replays', json({id: 8, title: 'Favorite replays', items: [{id: 80, replayType: 'score', replayId: 42}]}));
	const {playlist, loads, setSource} = await startPage();
	// a replay without a playlist playing
	playlist.onReplayUnload({scoreId: '42'});
	setSource({scoreId: '42'});
	await settle();
	// the chrome's context menu offers the item and opens the dialog (ui.playlistMenu)
	assert.equal(playlist.canAddReplay(), true);
	playlist.openPicker();
	await settle(6);
	assert.deepEqual(loads, {islands: 1, library: 1});
	assert.ok($('#playlistPicker').classList.contains('open'));
	const note = $('#playlistPickerNote') as HTMLTextAreaElement;
	assert.deepEqual([note.value, note.placeholder, $('#playlistPickerNoteHint').textContent], ['old', 'Note for this replay, e.g. what to watch for (optional)', 'Note changes save to the playlist that have it, and go with new adds.']);
	const rows = () => [...$('#playlistPickerList').querySelectorAll('.playlistPickerRow')] as HTMLButtonElement[];
	assert.deepEqual(
		rows().map(row => [row.className, row.title, row.textContent, row.querySelector('img')!.getAttribute('src')]),
		[
			['playlistPickerRow in', 'Remove the replay from this playlist', 'Mine1 replay', 'm.png'],
			['playlistPickerRow', 'Add the replay to this playlist', 'Shared0 replays · shared with you', 'https://beatleader.xyz/assets/defaultplaylisticon.png'],
		]
	);
	rows()[1].click();
	await settle(4);
	assert.deepEqual(rows().map(row => row.className), ['playlistPickerRow in', 'playlistPickerRow in']);
	assert.equal($('#playlistPickerNoteHint').textContent, 'Note changes save to the 2 playlists that have it, and go with new adds.');
	note.value = 'new note';
	note.dispatchEvent(new dom.window.Event('input', {bubbles: true}));
	note.dispatchEvent(new dom.window.Event('blur'));
	await settle(4);
	assert.equal($('#playlistPickerNoteHint').textContent, 'Saved to the 2 playlists that have it.');
	$('#playlistPickerNew').click();
	await settle(1);
	assert.ok($('#playlistPickerCreate').classList.contains('open'));
	$('#playlistPickerCreate').dispatchEvent(new dom.window.Event('submit', {bubbles: true, cancelable: true}));
	await settle(4);
	assert.deepEqual(rows().map(row => row.textContent), ['Favorite replays1 replay', 'Mine1 replay', 'Shared1 replay · shared with you']);
	const sent = requests.filter(r => r.method !== 'GET').map(r => [r.method, r.path, r.body]);
	assert.deepEqual(sent, [
		['POST', '/v2/playlist/6/items', [{replayType: 'score', id: 42, description: 'old'}]],
		['PATCH', '/v2/playlist/5/items/50', {description: 'new note'}],
		['PATCH', '/v2/playlist/6/items/60', {description: 'new note'}],
		['POST', '/v2/playlist?type=replays', {playlistTitle: 'Favorite replays', replays: [{replayType: 'score', id: 42, description: 'new note'}]}],
	]);
	// Escape closes it; the page's keys stay off while it is open
	dom.window.document.dispatchEvent(new dom.window.KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
	await settle(1);
	assert.equal($('#playlistPicker').classList.contains('open'), false);
});

test('a local .bplist file opens through the panel, a synced one by its id', async () => {
	playlistRoutes();
	routes.set('GET /leaderboards/hash/aa', json(undefined, 404));
	const {playlist, calls} = await startPage();
	const file = (text: string, name: string) => new dom.window.File([text], name) as unknown as File;
	await playlist.openFile(file(JSON.stringify({playlistTitle: 'Local', songs: [{hash: 'AA', songName: 'Song AA'}]}), 'mine.bplist'));
	await settle(6);
	assert.deepEqual([$('#playlistTitle').textContent, $('#playlistTitle').hasAttribute('href'), $('#playlistVisibility').textContent], ['Local', false, ' Local file']);
	assert.equal($('#playlistStatus').textContent, 'There are no replays to watch in this playlist.');
	await playlist.openFile(file(JSON.stringify({customData: {syncURL: 'https://api.beatleader.com/playlist/guid/0123456789abcdef0123456789abcdef'}}), 'synced.bplist'));
	assert.deepEqual(calls.splice(0), [['openPlaylist', '0123456789abcdef0123456789abcdef']]);
	await assert.rejects(playlist.openFile(file('not json', 'bad.bplist')), SyntaxError);
});
