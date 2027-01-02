// Tests of the map playlists' difficulty modes and the environment's parts, in node with stand-ins:
//   - site/src/app/library/playlist-library.ts (crates/bsr-shell-library over the wasm package site/src/app/pkg-library: the
//     server's PlaylistControllerHelper.ResolveScores rules) and the playlist island's map entries
//     (site/src/islands/playlist/entries.ts): the entries a remote map playlist (BeatLeader's /scores, mocked) and a
//     local one get per mode, and the requests a 17-item playlist makes;
//   - site/src/app/settings/viewer.ts: the Environment tab's parts and the environment's names (crates/bsr-shell-play in the
//     engine package).
//   node tools/playlist-tests.mjs [path to the modules folder]   (default site/src/app/; its pkg and pkg-library must be
//   built)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {bootFrom} from './boot-pkg.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const app = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app'));
bootFrom(app);
const load = name => import(pathToFileURL(path.join(app, name)).href);
const island = name => import(pathToFileURL(path.join(HERE, '..', 'site', 'src', 'islands', 'playlist', name)).href);

let passed = 0;
let failed = 0;
function eq(name, got, want) {
	const a = JSON.stringify(got);
	const b = JSON.stringify(want);
	if (a === b) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}\n  got  ${a}\n  want ${b}`);
	}
}

globalThis.location = {host: 'replayer.beatleader.com', hostname: 'replayer.beatleader.com', origin: 'https://replayer.beatleader.com', href: 'https://replayer.beatleader.com/', protocol: 'https:', search: ''};

// a mock BeatLeader API; boards: [difficultyName, modeName, value, mode] per map (holdmyhand: a real map's list)
const board = (hash, d, m, value, mode) => ({id: `${hash}-${d}-${m}`, difficulty: {difficultyName: d, modeName: m, value, mode, stars: null}});
const MAPS = {
	holdmyhand: [['Easy', 'Standard', 1, 1], ['Easy', 'NoArrows', 1, 3], ['Normal', 'Standard', 3, 1], ['Normal', 'NoArrows', 3, 3], ['Hard', 'Standard', 5, 1], ['Hard', 'NoArrows', 5, 3], ['Expert', 'Standard', 7, 1], ['Expert', 'ReBeat_Standard', 7, 1076], ['Expert', 'NoArrows', 7, 3], ['ExpertPlus', 'Standard', 9, 1], ['ExpertPlus', 'NoArrows', 9, 3], ['ExpertPlus', 'Lawless', 9, 7]],
	light: [['Expert', 'Standard', 7, 1], ['ExpertPlus', 'Standard', 9, 1]],
	onlylawless: [['Hard', 'Lawless', 5, 7], ['Expert', 'Lawless', 7, 7], ['Easy', 'OneSaber', 1, 2]],
	pool: [['Easy', 'Standard', 1, 1], ['Hard', 'Standard', 5, 1], ['ExpertPlus', 'Standard', 9, 1]],
};
const boardsOf = hash => (MAPS[hash] || []).map(([d, m, v, mo]) => board(hash, d, m, v, mo));
const scoreOn = id => ({id: `s:${id}`, modifiers: '', accuracy: 0.9, pp: 0, player: {name: 'P', avatar: ''}});
// the server's ResolveScores
function serverScores(items, all) {
	const out = [];
	const PlayOrder = list => [...list].sort((a, b) => (a.difficulty.modeName === 'Standard' ? 0 : 1) - (b.difficulty.modeName === 'Standard' ? 0 : 1) || a.difficulty.mode - b.difficulty.mode || a.difficulty.value - b.difficulty.value);
	for (const item of items) {
		const boards = boardsOf(item.hash);
		const entry = l => ({itemId: item.id, difficulty: l.difficulty.difficultyName, mode: l.difficulty.modeName, scoreId: `s:${l.id}`, replayType: 'score', leaderboard: {}});
		if (item.difficulties.length) {
			const picked = boards.filter(l => item.difficulties.some(d => d.name.toLowerCase() === l.difficulty.difficultyName.toLowerCase() && d.characteristic.toLowerCase() === l.difficulty.modeName.toLowerCase()));
			PlayOrder(picked).forEach(l => out.push(entry(l)));
			// a pick without its leaderboard: a hidden entry of that difficulty
			item.difficulties.filter(d => !picked.some(l => l.difficulty.difficultyName.toLowerCase() === d.name.toLowerCase())).forEach(d => out.push({itemId: item.id, hidden: true, difficulty: d.name, mode: d.characteristic}));
		} else if (!boards.length) out.push({itemId: item.id, hidden: true});
		else if (all) PlayOrder(boards).forEach(l => out.push(entry(l)));
		else out.push(entry([...boards].sort((a, b) => (a.difficulty.modeName === 'Standard' ? 0 : 1) - (b.difficulty.modeName === 'Standard' ? 0 : 1) || b.difficulty.value - a.difficulty.value || a.difficulty.mode - b.difficulty.mode)[0]));
	}
	return out;
}
let PLAYLIST = [];
let requests = [];
globalThis.fetch = async url => {
	const u = new URL(url);
	requests.push(u.pathname.replace(/\/[^/]+$/, '/*'));
	const json = body => ({ok: true, status: 200, text: async () => JSON.stringify(body)});
	let m;
	if ((m = u.pathname.match(/^\/v2\/playlist\/\d+\/scores$/))) {
		const ids = u.searchParams.get('itemIds').split(',').map(Number);
		return json(serverScores(PLAYLIST.filter(i => ids.includes(i.id)), u.searchParams.get('allDifficulties') === 'true'));
	}
	if ((m = u.pathname.match(/^\/leaderboards\/hash\/(.+)$/))) {
		if (!MAPS[m[1]]) return {ok: false, status: 404, statusText: 'Not Found', text: async () => ''};
		return json({song: {name: m[1]}, leaderboards: boardsOf(m[1])});
	}
	if ((m = u.pathname.match(/^\/leaderboard\/(.+)$/))) return json({scores: [scoreOn(m[1])]});
	if (u.pathname === '/user/id') return {ok: true, status: 200, text: async () => ''};
	return {ok: false, status: 404, statusText: 'Not Found', text: async () => ''};
};

// the package's wasm from its file (the page fetches it); playlist-library.ts's own init then finds it ready
const glue = await load('pkg-library/bsr_library_web.js');
glue.initSync({module: fs.readFileSync(path.join(app, 'pkg-library', 'bsr_library_web_bg.wasm'))});
const library = await load('library/playlist-library.ts');
const {hardestBoard, playOrder, modeBoards, DIFFICULTY_MODES} = library;
const {fetchWithLogin, getApiUrl} = await load('net/net.ts');
const {createApi} = await island('api.ts');
const {MapEntries} = await island('entries.ts');
const names = list => list.map(l => `${l.difficulty.difficultyName}/${l.difficulty.modeName}`);
eq('modes', DIFFICULTY_MODES, ['top', 'playlist', 'all']);
eq('hardest: Standard first', names([hardestBoard(boardsOf('holdmyhand'))]), ['ExpertPlus/Standard']);
eq('hardest: no Standard: highest value, lowest mode id', names([hardestBoard(boardsOf('onlylawless'))]), ['Expert/Lawless']);
eq('play order: Standard first, mode id, easiest first', names(playOrder(boardsOf('holdmyhand'))), ['Easy/Standard', 'Normal/Standard', 'Hard/Standard', 'Expert/Standard', 'ExpertPlus/Standard', 'Easy/NoArrows', 'Normal/NoArrows', 'Hard/NoArrows', 'Expert/NoArrows', 'ExpertPlus/NoArrows', 'ExpertPlus/Lawless', 'Expert/ReBeat_Standard']);
const picks = [{name: 'hard', characteristic: 'Standard'}, {name: 'easy', characteristic: 'Standard'}];
eq('top ignores the picks', names(modeBoards(boardsOf('pool'), picks, 'top')), ['ExpertPlus/Standard']);
eq('playlist: the picks in play order', names(modeBoards(boardsOf('pool'), picks, 'playlist')), ['Easy/Standard', 'Hard/Standard']);
eq('playlist without picks: the hardest', names(modeBoards(boardsOf('pool'), [], 'playlist')), ['ExpertPlus/Standard']);
eq('all ignores the picks', names(modeBoards(boardsOf('pool'), picks, 'all')), ['Easy/Standard', 'Hard/Standard', 'ExpertPlus/Standard']);
eq('no boards', modeBoards([], picks, 'top'), []);

// the island's map entries (a fresh one: its leaderboards cache empty) for playlist 106443, or a local playlist
const settingsOf = (mode, pick = 'nomods') => ({get: k => ({playlistDifficulties: mode, playlistPick: pick})[k]});
function host(mode, local = false, pick = 'nomods') {
	const entries = new MapEntries({api: createApi({fetchWithLogin, apiUrl: getApiUrl}), library, settings: settingsOf(mode, pick), loginId: async () => ''});
	return {remoteEntries: batch => entries.remote('106443', batch), localEntries: batch => entries.local(batch)};
}
const byItem = entries => {
	const out = {};
	for (const e of entries) (out[e.itemId] = out[e.itemId] || []).push(e.hidden ? 'hidden' : `${e.difficulty}/${e.mode}`);
	return out;
};
// items with every difficulty picked, a pool item picking Hard only, an item without picks, a map BeatLeader lacks
PLAYLIST = [
	{id: 1, hash: 'holdmyhand', difficulties: ['easy', 'normal', 'hard', 'expert', 'expertPlus'].map(name => ({name, characteristic: 'Standard'}))},
	{id: 2, hash: 'light', difficulties: [{name: 'expert', characteristic: 'Standard'}, {name: 'expertPlus', characteristic: 'Standard'}]},
	{id: 3, hash: 'pool', difficulties: [{name: 'hard', characteristic: 'Standard'}]},
	{id: 4, hash: 'onlylawless', difficulties: []},
	{id: 5, hash: 'missing', difficulties: [{name: 'expert', characteristic: 'Standard'}]},
];
for (const [mode, want] of [
	['top', {1: ['ExpertPlus/Standard'], 2: ['ExpertPlus/Standard'], 3: ['ExpertPlus/Standard'], 4: ['Expert/Lawless'], 5: ['hidden']}],
	['playlist', {1: ['Easy/Standard', 'Normal/Standard', 'Hard/Standard', 'Expert/Standard', 'ExpertPlus/Standard'], 2: ['Expert/Standard', 'ExpertPlus/Standard'], 3: ['Hard/Standard'], 4: ['Expert/Lawless'], 5: ['hidden']}],
	['all', {1: names(playOrder(boardsOf('holdmyhand'))), 2: ['Expert/Standard', 'ExpertPlus/Standard'], 3: ['Easy/Standard', 'Hard/Standard', 'ExpertPlus/Standard'], 4: ['Easy/OneSaber', 'Hard/Lawless', 'Expert/Lawless'], 5: ['hidden']}],
]) {
	const h = host(mode);
	const got = {...byItem(await h.remoteEntries(PLAYLIST.slice(0, 3))), ...byItem(await h.remoteEntries(PLAYLIST.slice(3)))};
	eq(`remote ${mode}`, got, want);
	// the map click's (playFirst) and autoplay's first entry of a map
	eq(`remote ${mode}: Hold My Hand's first`, got[1][0], want[1][0]);
}
// a board /scores returned is not fetched again by the page ('top' on light: its E+ was picked)
requests = [];
await host('top').remoteEntries([PLAYLIST[1]]);
eq('top on a picked map whose hardest is picked: no board page', requests.filter(r => r === '/leaderboard/*').length, 0);

// local (.bplist without a BeatLeader sync): the same choices from the map's boards
for (const [mode, want] of [
	['top', {1: ['ExpertPlus/Standard'], 3: ['ExpertPlus/Standard'], 4: ['Expert/Lawless'], 5: ['hidden']}],
	['playlist', {1: ['Easy/Standard', 'Normal/Standard', 'Hard/Standard', 'Expert/Standard', 'ExpertPlus/Standard'], 3: ['Hard/Standard'], 4: ['Expert/Lawless'], 5: ['hidden']}],
	['all', {1: names(playOrder(boardsOf('holdmyhand'))), 3: ['Easy/Standard', 'Hard/Standard', 'ExpertPlus/Standard'], 4: ['Easy/OneSaber', 'Hard/Lawless', 'Expert/Lawless'], 5: ['hidden']}],
]) {
	const got = byItem(await host(mode, true).localEntries([PLAYLIST[0], PLAYLIST[2], PLAYLIST[3], PLAYLIST[4]]));
	eq(`local ${mode}`, got, want);
}

// the requests of a 17-item map playlist played through, per mode (3-item windows; fresh entries each: hash cache empty)
async function countRequests(mode, items) {
	const h = host(mode);
	requests = [];
	for (let i = 0; i < items.length; i += 3) await h.remoteEntries(items.slice(i, i + 3));
	const count = {};
	requests.forEach(r => (count[r] = (count[r] || 0) + 1));
	return count;
}
const HASHES = ['holdmyhand', 'light', 'pool'];
PLAYLIST = Array.from({length: 17}, (_, i) => ({id: 100 + i, hash: `${HASHES[i % 3]}`, difficulties: i % 3 === 0 ? PLAYLIST[0].difficulties : i % 3 === 1 ? PLAYLIST[1].difficulties : PLAYLIST[2].difficulties}));
const counts = {};
for (const mode of DIFFICULTY_MODES) counts[mode] = await countRequests(mode, PLAYLIST);
// /scores per 3 items: 6; 'top' / 'all' add one /leaderboards/hash per distinct hash and a board page per board /scores
// did not return
eq('17 items, playlist: /scores only', counts.playlist, {'/v2/playlist/106443/*': 6});
eq('17 items, top: + 3 hashes + pool E+ pages', counts.top, {'/v2/playlist/106443/*': 6, '/leaderboards/hash/*': 3, '/leaderboard/*': 5});
eq('17 items, all', counts.all['/v2/playlist/106443/*'], 6);
eq('17 items, all: hashes cached', counts.all['/leaderboards/hash/*'], 3);
console.log('requests of a 17-item playlist (3 distinct maps, every item picked):', JSON.stringify(counts));

// the viewer's settings as main.js makes them, over stand-ins for the page (its camera's listeners go nowhere)
const engine = await load('pkg/bsr_web.js');
engine.initSync({module: fs.readFileSync(path.join(app, 'pkg', 'bsr_web_bg.wasm'))});
const stub = {addEventListener() {}, classList: {contains: () => false}, style: {}, clientWidth: 1280, clientHeight: 720};
globalThis.document = {getElementById: () => stub, querySelector: () => null, addEventListener() {}, documentElement: stub, body: stub, activeElement: null};
globalThis.window = Object.assign(globalThis, {addEventListener() {}});
globalThis.fetch = () => Promise.reject(new Error('no network in tests'));
const {ViewerSettings} = await load('settings/viewer.ts');
const listeners = [];
const store = {envParts: {weave: ['light:laser'], thefirst: ['chroma', 'sky']}};
const settings = {
	settings: store,
	get: k => store[k],
	num: k => parseFloat(store[k]),
	set(k, v) {
		store[k] = v;
		listeners.forEach(f => f(store, k));
	},
	sync: k => listeners.forEach(f => f(store, k ?? null)),
	applyMap() {},
	onChange: f => listeners.push(f),
};
const calls = [];
const list = [
	{key: 'light:back-laser', name: 'Back lasers', group: 'lights', count: 10},
	{key: 'light:ring-light', name: 'Ring lights', group: 'lights', count: 4},
	{key: 'obj:platform', name: 'Platform', group: 'objects', count: 6},
	{key: 'sky', name: 'Sky', group: 'atmosphere', count: 0},
];
const player = new Proxy({env_parts: () => JSON.stringify(list), set_env_parts: json => calls.push(json), map_chroma_capability: () => 'null', jump_info: () => new Float32Array(0)}, {get: (target, key) => target[key] ?? (() => undefined)});
const viewer = new ViewerSettings(player, settings);
eq('the start: the map of every environment to the player', calls.pop(), JSON.stringify(store.envParts));
viewer.environment('thefirst', null);
eq('an environment: its parts listed', viewer.parts.list.map(p => p.key), list.map(p => p.key));
viewer.showParts(['light:back-laser'], false);
eq('a part off: kept with the stored keys this environment lacks now (chroma)', store.envParts.thefirst, ['chroma', 'light:back-laser', 'sky']);
eq('the player told', calls.pop(), JSON.stringify(store.envParts));
eq('the tab shows it hidden', viewer.parts.hidden, ['chroma', 'light:back-laser', 'sky']);
viewer.showParts(['light:back-laser', 'light:ring-light'], false);
eq('a group off: every light', store.envParts.thefirst, ['chroma', 'light:back-laser', 'light:ring-light', 'sky']);
viewer.showParts(['light:back-laser', 'light:ring-light'], true);
eq('a group on from off: every light shown', store.envParts.thefirst, ['chroma', 'sky']);
viewer.hideAllParts(true);
eq('Hide all', store.envParts.thefirst, ['chroma', 'light:back-laser', 'light:ring-light', 'obj:platform', 'sky']);
viewer.hideAllParts(false);
eq('Show all: no entry; other environments kept', store.envParts, {weave: ['light:laser']});
settings.set('hidePlatform', true);
eq('hidePlatform: the loaded pack\'s platform', JSON.parse(calls.pop()).thefirst, ['obj:platform']);
viewer.environment(null, null);
eq('no environment: no parts', viewer.parts.list, []);
for (const [scene, name] of [
	['DefaultEnvironment', 'The First'],
	['GridEnvironment', 'Cube'],
	['PyroEnvironment', 'Fall Out Boy'],
	['Halloween2026Environment', 'Ghastly'],
	['PrismEnvironment', 'Prism'],
	['SomeNewEnvironment', 'Some New'],
	[null, null],
]) {
	const names = JSON.parse(engine.environment_names(scene));
	eq(`environment name ${scene}`, names.name, name);
	eq(`environment option ${scene}`, names.option, name ? `Map: ${name}` : 'Map’s environment');
}

console.log(`playlist-tests: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
