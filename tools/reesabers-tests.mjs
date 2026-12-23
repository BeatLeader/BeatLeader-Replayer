// Tests of the ReeSabers setups in node with stand-ins: site/src/app/reesabers/reesabers-setup.ts over the wasm package
// site/src/app/pkg-reesabers (the profile API's SetupDocument clamped as the server clamps it, the URL forms, the
// tables, the page's link, which setup shows, the sub-tabs a link opens, the viewer's own setup's edits, the profile's
// answers, the save hints), that the startup graph leaves the package out, and site/src/app/reesabers/reesabers-adapter.ts over
// ext.ts's plans (which file reaches the module, stale loads, clearing) against a stand-in player, network and wasm.
// Build the package first (README).
//   node tools/reesabers-tests.mjs [path to the modules folder]   (default site/src/app/)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {bootFrom} from './boot-pkg.mjs';

globalThis.location = new URL('http://localhost:3387/');
const HERE = path.dirname(fileURLToPath(import.meta.url));
const app = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app'));
bootFrom(app);
const load = name => import(pathToFileURL(path.join(app, name)).href);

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

// the package's wasm from its file (the page fetches it); reesabers-setup.ts's own init then finds it ready
const glue = await load('pkg-reesabers/bsr_reesabers_web.js');
glue.initSync({module: fs.readFileSync(path.join(app, 'pkg-reesabers', 'bsr_reesabers_web_bg.wasm'))});
const rs = await load('reesabers/reesabers-setup.ts');
const group = g => rs.normalizeSetup({equipped: {leftSabers: [g]}}).equipped.leftSabers[0] || null;
const emptySetup = () => rs.normalizeSetup(null);
const decode = text => (rs.parseReesetupParam(text) || {}).setup || null;

// groups: the server's clamps, Identity for what is missing, Everything for a missing visibility
{
	const g = group({
		presetId: '24',
		fileId: 6,
		colorSettings: {type: 7, hue: 3, saturation: -1, value: 'x', hueShiftPerSecond: -20, fakeGlowMultiplier: 11, colorSource: 2},
		tweaks: {scaleMultiplier: 12, blurMultiplier: -1},
		ignoreSmoothing: 1,
		visibility: {mode: 1, hmd: false, layerOverride: 40},
	});
	eq('group ids', [g.presetId, g.fileId], [24, 6]);
	eq('color clamps', g.colorSettings, {type: 0, hue: 1, saturation: 0, value: 1, hueShiftPerSecond: -10, fakeGlowMultiplier: 10, colorSource: 2});
	eq('tweak clamps', [g.tweaks.scaleMultiplier, g.tweaks.blurMultiplier, g.tweaks.thicknessMultiplier], [10, 0, 1]);
	eq('ignoreSmoothing only true', g.ignoreSmoothing, false);
	eq('visibility', g.visibility, {mode: 1, hmd: false, desktop: true, reflections: true, layerOverride: null, inGame: true, inMenu: true, inVR: true, inFPFC: true});
	const layer = visibility => group({presetId: 1, fileId: 1, visibility}).visibility.layerOverride;
	eq('layer 0 and 31 kept', [layer({layerOverride: 0}), layer({layerOverride: 31})], [0, 31]);
	const bare = group({presetId: 1, fileId: 2});
	const identity = [
		{type: 0, hue: 0, saturation: 1, value: 1, hueShiftPerSecond: 0, fakeGlowMultiplier: 1, colorSource: 0},
		Object.fromEntries(rs.TWEAK_INPUTS.map(s => [s.key, 1])),
		{mode: 0, hmd: true, desktop: true, reflections: true, layerOverride: null, inGame: true, inMenu: true, inVR: true, inFPFC: true},
	];
	eq('missing settings = Identity', [bare.colorSettings, bare.tweaks, bare.visibility], identity);
	eq('no file -> null', [group({presetId: 1}), group({presetId: 0, fileId: 2}), group({presetId: 1.5, fileId: 2}), group(null)], [null, null, null, null]);
	eq('new group: notes color, same hand', [rs.newGroup(1, 2).colorSettings.type, rs.newGroup(1, 2).colorSettings.colorSource], [3, 0]);
}

// setups: every list, at most 4 groups, bad groups and unknown lists dropped
{
	const s = rs.normalizeSetup({version: 1, equipped: {leftSabers: [1, 2, 3, 4, 5, 6].map(i => ({presetId: i, fileId: i})), rightSabers: [{presetId: 'a'}], bogus: [{presetId: 1, fileId: 1}]}});
	eq('lists', Object.keys(s.equipped), rs.LISTS.map(l => l.key));
	eq('4 groups', s.equipped.leftSabers.map(g => g.presetId), [1, 2, 3, 4]);
	eq('bad group dropped', s.equipped.rightSabers, []);
	eq('version', s.version, 1);
	eq('empty', [rs.isEmpty(emptySetup()), rs.isEmpty(s), rs.isEmpty(null)], [true, false, true]);
	eq('presetIds of the kept groups', rs.presetIds(s), [1, 2, 3, 4]);
	eq('garbage -> empty', rs.normalizeSetup('nope'), emptySetup());
	// the page edits what it gets
	const [a, b] = [rs.normalizeSetup(s), rs.normalizeSetup(s)];
	a.equipped.leftSabers.pop();
	eq('each answer a new object', [a === b, b.equipped.leftSabers.length, rs.normalizeSetup(s).equipped.leftSabers.length], [false, 4, 4]);
}

// the URL forms
{
	const s = emptySetup();
	s.equipped.leftSabers.push(rs.newGroup(24, 6));
	s.equipped.bombs.push(rs.newGroup(7, 9));
	s.equipped.bombs[0].visibility.layerOverride = 3;
	s.equipped.bombs[0].visibility.hmd = false;
	s.equipped.bombs[0].tweaks.blurMultiplier = 0;
	s.equipped.bombs[0].ignoreSmoothing = true;
	s.equipped.leftSabers.push(group({presetId: 3, fileId: 4}));
	const text = rs.encodeSetup(s);
	eq('encoded is URL-safe', /^[A-Za-z0-9_-]+$/.test(text), true);
	eq('round trip', decode(text), s);
	const two = emptySetup();
	two.equipped.leftSabers.push(rs.newGroup(24, 26));
	two.equipped.rightSabers.push(rs.newGroup(24, 26));
	eq('a two-group link is short', rs.encodeSetup(two).length < 300, true);
	eq('decode garbage', [decode('!!!'), decode(''), decode(rs.encodeSetup(null).slice(0, 5))], [null, null, null]);
	const link = doc => btoa(JSON.stringify(doc)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
	const one = {leftSabers: [{presetId: 1, fileId: 2}]};
	eq('version 1 only', [link({version: 1, equipped: one}), link({version: 2, equipped: one}), link({equipped: one}), link({version: '1', equipped: one})].map(t => !!decode(t)), [true, false, false, false]);
	eq('reesetup sources', ['player', 'mine', 'none'].map(rs.parseReesetupParam), [{source: 'player'}, {source: 'mine'}, {source: 'none'}]);
	eq('reesetup setup', rs.parseReesetupParam(text), {setup: s});
	eq('reesetup absent / unreadable', [rs.parseReesetupParam(null), rs.parseReesetupParam(' '), rs.parseReesetupParam('zzz'), rs.parseReesetupParam(text.slice(0, -3)), rs.parseReesetupParam(link({version: 2, equipped: one}))], [null, null, {unreadable: true}, {unreadable: true}, {unreadable: true}]);
	eq('reesaber id', rs.parseReesaberParam('24'), [{presetId: 24, fileId: null}]);
	eq('reesaber id.file list', rs.parseReesaberParam('24, 8.6,x,0,3.'), [
		{presetId: 24, fileId: null},
		{presetId: 8, fileId: 6},
	]);
	eq('reesaber: positive safe integers only', rs.parseReesaberParam(`5.0,9007199254740991,9007199254740992,1${'0'.repeat(400)},7.9007199254740993,6`), [
		{presetId: 9007199254740991, fileId: null},
		{presetId: 6, fileId: null},
	]);
	eq('reesaber absent', rs.parseReesaberParam(null), []);
}

// records as they come in: ids and root types as numbers, files without an id left out, unknown root types null
{
	const r = rs.normalizeRecord({id: '24', name: 'P', author: 'A', extra: 1, files: [{id: '5', name: 'f', rootType: '7', link: 'l'}, {id: 6, rootType: 99}, {id: 7, rootType: null}, {id: 'x', rootType: 0}, {id: 0, rootType: 0}, {id: 2 ** 53, rootType: 0}, null, 'f']});
	eq('record', r, {id: 24, name: 'P', author: 'A', files: [{id: 5, name: 'f', rootType: 7, link: 'l'}, {id: 6, rootType: null}, {id: 7, rootType: null}]});
	eq('no record', [rs.normalizeRecord(null), rs.normalizeRecord({id: 'x', files: []}), rs.normalizeRecord({id: 1.5}), rs.normalizeRecord([])], [null, null, null, null]);
	eq('a record without files', rs.normalizeRecord({id: 3}), {id: 3, files: []});
	eq('idOf', [rs.idOf(5), rs.idOf(' 5 '), rs.idOf(0), rs.idOf(2 ** 53), rs.idOf(true), rs.idOf(null)], [5, 5, null, null, null, null]);
	eq('categoryOfRoot: integers the table knows', ['7', null, true, 7.5, -1, 14].map(rs.categoryOfRoot), [null, null, null, null, null, null]);
}

// ?reesaber= as a setup: each file in its category on both hands, the first file of a category wins
{
	const presets = new Map([
		[24, {id: 24, name: 'P', files: [{id: 1, rootType: 0}, {id: 2, rootType: 0}, {id: 3, rootType: 7}, {id: 4, rootType: 8}, {id: 5, rootType: 99}, {id: 6, rootType: 12}]}],
		[8, {id: 8, name: 'Q', files: [{id: 10, rootType: 1}, {id: 11, rootType: 0}]}],
	]);
	const ids = (s, k) => s.equipped[k].map(g => `${g.presetId}.${g.fileId}`);
	const a = rs.setupFromPresets([{presetId: 24, fileId: null}], presets);
	eq('whole preset', ['leftSabers', 'rightSabers', 'leftNotes', 'rightNotes', 'bombs', 'leftControllers'].map(k => ids(a, k)), [['24.1'], ['24.1'], ['24.3'], ['24.3'], ['24.6'], []]);
	const b = rs.setupFromPresets([{presetId: 24, fileId: 2}, {presetId: 8, fileId: null}], presets);
	eq('picked file, then another preset', ['leftSabers', 'rightSabers', 'leftControllers', 'rightControllers', 'leftNotes'].map(k => ids(b, k)), [['24.2'], ['24.2'], ['8.10'], ['8.10'], []]);
	eq('unknown preset', rs.isEmpty(rs.setupFromPresets([{presetId: 5, fileId: null}], presets)), true);
	const bad = new Map([
		[30, {id: 'x', files: [{id: 1, rootType: 0}]}],
		[31, {id: 31, files: [{id: 0, rootType: 0}, {id: '2', rootType: 12}, {id: 3, rootType: '7'}, {id: 4, rootType: 3}]}],
	]);
	const c = rs.setupFromPresets([{presetId: 30, fileId: null}, {presetId: 31, fileId: null}], bad);
	eq('ids that are not positive safe integers: skipped, no null group', [c.equipped.leftSabers, c.equipped.bombs, c.equipped.leftNotes, ids(c, 'headset')], [[], [], [], ['31.4']]);
	eq('filesFor', [rs.filesFor(presets.get(24), 'leftNotes').map(f => f.id), rs.filesFor(presets.get(24), 'headset'), rs.filesFor(null, 'bombs')], [[3, 4], [], []]);
	eq('categoryOfRoot', [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14].map(r => (rs.categoryOfRoot(r) || {id: null}).id), ['sabers', 'controllers', 'platform', 'headset', 'menu', 'menu', 'menu', 'notes', 'notes', 'notes', 'notes', 'notes', 'bombs', 'notes', null]);
}

// what the module draws and what the note lists (the tables' flags), the lookups (the tables' own objects: the page
// compares categories), presetIds
{
	const ids = keep => rs.CATEGORIES.filter(keep).map(c => c.id);
	eq('drawn and shown categories', [ids(c => c.drawn), ids(c => c.shown !== false)], [['sabers', 'notes', 'bombs', 'platform', 'headset'], ['sabers', 'notes', 'bombs', 'platform', 'headset']]);
	eq('a note on each category not drawn', rs.CATEGORIES.filter(c => !c.drawn).map(c => c.note), ["Replays don't record the controllers.", 'Menu pointers show only in menus and the pause screen.']);
	eq('lookups', [rs.categoryOfRoot(7) === rs.CATEGORIES[1], rs.categoryOfRoot(-0) === rs.CATEGORIES[0], rs.categoryOf('bombs') === rs.CATEGORIES[2], rs.listOf('bombs') === rs.LISTS[4], rs.listOf('x'), rs.categoryOf('x')], [true, true, true, true, null, null]);
	const s = emptySetup();
	s.equipped.rightSabers.push(rs.newGroup(5, 50));
	s.equipped.leftSabers.push(rs.newGroup(4, 40), rs.newGroup(9, 90));
	s.equipped.bombs.push(rs.newGroup(6, 60));
	s.equipped.platform.push(rs.newGroup(10, 8));
	s.equipped.rightNotes.push(rs.newGroup(3, 30));
	s.equipped.leftControllers.push(rs.newGroup(11, 110));
	s.equipped.rightMenu.push(rs.newGroup(12, 120), rs.newGroup(4, 41));
	const original = emptySetup();
	original.equipped.leftSabers.push(group({presetId: 4, fileId: 40}));
	eq('presetIds', [rs.presetIds(s).sort((a, b) => a - b), rs.presetIds(original)], [[3, 4, 5, 6, 9, 10, 11, 12], [4]]);
}

// the mod's editor ranges (ColorTransformPicker, TweaksPicker)
{
	const by = (list, key) => list.find(s => s.key === key);
	eq('glow', [by(rs.COLOR_INPUTS, 'fakeGlowMultiplier').slider, by(rs.COLOR_INPUTS, 'fakeGlowMultiplier').field, by(rs.COLOR_INPUTS, 'fakeGlowMultiplier').percent], [[0, 1], [0, 2], true]);
	eq('saturation', [by(rs.COLOR_INPUTS, 'saturation').slider, by(rs.COLOR_INPUTS, 'saturation').field, by(rs.COLOR_INPUTS, 'saturation').types], [[0, 1], [0, 5], [1, 2]]);
	eq('hue scroll', [by(rs.COLOR_INPUTS, 'hueShiftPerSecond').slider, by(rs.COLOR_INPUTS, 'hueShiftPerSecond').field], [[-1, 1], [-2, 2]]);
	eq('tweak sliders', rs.TWEAK_INPUTS.map(s => s.slider), [[0.1, 2], [0, 1], [0, 1], [0, 2], [0, 2], [0, 2], [0, 2]]);
	eq('tweak fields', rs.TWEAK_INPUTS.map(s => s.field[0] + '-' + s.field[1]), ['0.01-10', '0-10', '0-10', '0-10', '0-10', '0-10', '0-10']);
}

// which setup shows, the page's link, the sub-tabs a link opens (the package's rules over the page's objects)
{
	const s = emptySetup();
	s.equipped.leftSabers.push(rs.newGroup(24, 6));
	const params = (query) => new URLSearchParams(query);
	const read = rs.readLink(params(`reesetup=${rs.encodeSetup(s)}`));
	eq('a link setup', [read.link.text, read.link.setup, read.entries, read.error], ['a shared setup', s, [], '']);
	const pending = rs.readLink(params('reesaber=5.7,x'));
	eq('a pending link', [pending.link, pending.entries], [{pending: true, text: '?reesaber=5.7,x'}, [{presetId: 5, fileId: 7}]]);
	eq('an unreadable link', rs.readLink(params('reesetup=zzz')), {link: null, entries: [], error: rs.UNREADABLE_LINK});
	const presets = new Map([[5, {id: 5, files: [{id: 7, rootType: 0}]}]]);
	const resolved = rs.resolveLink(pending.link, pending.entries, presets);
	eq('resolved', [resolved.link.pending, resolved.link.text, resolved.link.setup.equipped.rightSabers.map(g => g.fileId), resolved.error], [false, '?reesaber=5.7,x', [7], '']);
	eq('resolved to nothing', rs.resolveLink(pending.link, pending.entries, new Map()).error, '?reesaber=5.7,x: no preset file to draw');
	eq('sources', [rs.sourceOf(null, 'mine'), rs.sourceOf({source: 'none', text: ''}, 'mine'), rs.sourceOf(null, 5), rs.sourceOf(read.link, 'bogus')], ['mine', 'none', 'player', 'player']);
	const player = {playerId: '1', name: 'P', setup: s, shown: true};
	eq('effective', [rs.effective(read.link, false, 'none', null, null), rs.effective(pending.link, false, 'player', null, null), rs.effective(null, true, 'player', player, s), rs.effective(null, false, 'player', player, null), rs.effective(null, false, 'player', {...player, setup: undefined, loading: true}, null), rs.effective(null, false, 'mine', player, s), rs.effective(null, false, 'mine', player, null)], ['link', 'wait', null, 'player', 'wait', 'mine', null]);
	const missing = {playerId: '1', name: 'P', none: true};
	eq('show control', [rs.showControl('player', false, null), rs.showControl('player', false, missing), rs.showControl('none', false, missing), rs.showControl('player', false, {...player, setup: undefined, loading: true}), rs.showControl('player', false, player), rs.showControl('player', true, null)], [{source: 'mine', playerOff: "Player's setups show on BeatLeader replays of supporters who saved one."}, {source: 'mine', playerOff: 'P has no saved setup.'}, {source: 'none', playerOff: 'P has no saved setup.'}, {source: 'player', playerOff: null}, {source: 'player', playerOff: null}, {source: 'player', playerOff: null}]);
	eq('player lines', [rs.playerLine(missing, false, new Map()), rs.playerLine(null, false, new Map()), rs.playerLine(null, true, new Map())], [{text: 'P has no saved setup.', copy: false}, {text: "Player's setups show on BeatLeader replays of supporters who saved one.", copy: false}, {text: '', copy: false}]);
	eq('auto-opened tabs', [rs.autoOpens(read.link, false, []), rs.autoOpens({source: 'none', text: ''}, false, []), rs.autoOpens(null, true, [{list: 'bombs', drawn: true}]), rs.autoOpens(null, false, [{list: 'bombs', drawn: true}]), rs.autoOpens({setup: emptySetup(), text: ''}, false, [])], [['sabers'], ['sabers', 'notes'], ['notes'], [], ['sabers']]);
}

// the viewer's own setup: a group on the other hand, a portal file added, the profile's answers
{
	const s = emptySetup();
	s.equipped.leftSabers.push(rs.newGroup(24, 6));
	eq('mirrored', rs.mirrorGroup(s, 'leftSabers', 0).setup.equipped.rightSabers, [rs.newGroup(24, 6)]);
	for (let i = 0; i < 4; i++) s.equipped.rightSabers.push(rs.newGroup(i + 1, 1));
	eq('the other hand full', rs.mirrorGroup(s, 'leftSabers', 0), {error: 'Right saber already has 4 groups.'});
	eq('no other hand', rs.mirrorGroup(s, 'bombs', 0), {});
	const record = rs.normalizeRecord({id: 5, name: 'P', files: [{id: 50, name: 'f', rootType: 12}]});
	const added = rs.addFile(s, record, 50, ['bombs'], 'none', null);
	eq('added', [added.setup.equipped.bombs.map(g => g.presetId), added.showMine, added.message], [[5], true, 'P (f) added to Bombs.']);
	eq('added under a link', rs.addFile(s, record, 50, ['bombs'], 'none', {source: 'player', text: ''}).showMine, false);
	const saved = rs.saveReply(200, '{"setup":{"equipped":{"bombs":[{"presetId":5,"fileId":50}]}},"shown":false,"presets":[{"id":5}],"timeupdated":7}');
	eq('profile replies', [[saved.change, saved.text, saved.error], rs.saveReply(400, '"Nope"').text, rs.saveReply(null, 'offline').text, rs.removeReply(204, ''), rs.removeReply(401, '').text], [['saved', 'Saved to your profile. Your role hides it from others for now.', false], 'Not saved: Nope.', 'Saving failed: offline', {change: 'cleared', text: "Your profile's setup is removed.", error: false}, 'Log in on BeatLeader first.']);
	eq('a saved profile', [saved.profile.setup.equipped.bombs.map(g => g.fileId), saved.profile.shown, saved.profile.presets, saved.profile.updated], [[50], false, [{id: 5}], 7]);
	eq('a 200 that does not read', rs.saveReply(200, '<html>'), {change: 'unchanged', text: 'Saving failed (200).', error: true});
	eq('profile loads', [rs.loadProfile(200, '<html>'), rs.loadProfile(200, '{"setup":null}').profile.shown], [{profile: null}, true]);
	eq('profile lines', [rs.profileLine(null, true), rs.profileLine({none: true}, false), rs.profileLine({setup: s, shown: false}, true)], [`Your profile could not be read. Your configured setup is used for everyone who watches your replays.`, 'Your profile has no setup yet. Saving one requires a BeatLeader Patreon role (Tipper or higher).', `Your profile has a setup (${s.equipped.leftSabers.length + s.equipped.rightSabers.length} groups), hidden from others by your role. Your configured setup is used for everyone who watches your replays.`]);
	eq('portal errors', [rs.recordError(9, 404), rs.recordError(9), rs.recordError(9, null, 'Failed to fetch'), rs.fileError('https://x/f.reesaber', 403), rs.browseError(500), rs.browseError(null, 'Unexpected token')], ['preset 9: 404', 'preset 9: not a preset record', 'Failed to fetch', 'https://x/f.reesaber: 403', 'Presets could not load: the portal answered 500', 'Presets could not load: Unexpected token']);
	eq('tables', [rs.SORTS.map(([id]) => id), rs.SORTS[3], rs.FILE_CACHE], [['new', 'trending', 'updated', 'top', 'downloads', 'comments', 'name'], ['top', 'Top rated'], 4]);
	// the browser's query and page, the replay player's setup
	const query = {search: ' blue ', sort: 'top', order: 'asc', parts: 0, tags: 2, page: 3};
	eq('browser query', rs.browseUrl('https://api.beatleader.com', 'notes', query), 'https://api.beatleader.com/reepresets?page=3&count=24&sort=top&order=asc&search=blue&parts=6&tags=2');
	const page = rs.browsePage(JSON.stringify({data: [{id: 7, name: 'P7', owner: {name: 'A'}, parts: 1, files: [], coverLink: 'https://x/c.png'}], metadata: {total: 25}}));
	eq('browser page', [page.pages, page.cards.map(c => [c.id, c.name, c.owner, c.parts, c.cover, c.record.id])], [2, [[7, 'P7', 'A', 1, 'https://x/c.png', 7]]]);
	eq('browser page that does not read', [rs.browsePage('<html>'), rs.browsePage('null')], [{error: "Presets could not load: the portal's answer does not read"}, {error: "Presets could not load: the portal's answer does not read"}]);
	const player = rs.playerSetup(200, JSON.stringify({setup: {equipped: {bombs: [{presetId: 5, fileId: 50}]}}, presets: [{id: 5}], shown: false}));
	eq('player setup', [player.setup.equipped.bombs.map(g => g.fileId), player.shown, player.presets, rs.playerSetup(404, ''), rs.playerSetup(200, 'null'), rs.playerSetup(null, 'Failed to fetch')], [[50], false, [{id: 5}], null, null, null]);
}

// the server's 400 answers
eq(
	'save hints',
	['Unsupported setup version', 'At most 4 groups per list', 'Preset 12 is not published', 'File 4 is in the wrong tab', 'Only supporters can save', 'Player is banned', 'something else'].map(m => rs.saveHint(m).split(' ')[0]),
	['The', 'Each', 'A', 'A', 'Saving', 'This', '']
);

// the startup graph (boot.ts, early.ts, main.ts and their static imports; type-only imports are erased) imports
// neither reesabers-setup.ts nor the package: they load on the first ReeSabers use
{
	const roots = ['boot.ts', 'early.ts', 'main.ts'];
	const graph = new Set();
	const visit = file => {
		if (graph.has(file) || !/\.(js|ts)$/.test(file) || !fs.existsSync(path.join(app, file))) return;
		graph.add(file);
		const text = fs.readFileSync(path.join(app, file), 'utf8');
		for (const m of text.matchAll(/^\s*(?:import|export)\b(?!\s+type\b)[^'"();]*?\bfrom\s*['"](\.[^'"]+)['"]|^\s*import\s*['"](\.[^'"]+)['"]/gm)) visit(path.posix.join(path.posix.dirname(file), m[1] || m[2]));
	};
	roots.forEach(visit);
	eq('the startup graph holds the ReeSabers modules', ['main.ts', 'reesabers/reesabers.svelte.ts', 'reesabers/reesabers-adapter.ts', 'reesabers/ext.ts', 'pkg/bsr_web.js'].map(f => graph.has(f)), [true, true, true, true, true]);
	eq('the startup graph leaves the package out', [...graph].filter(f => f === 'reesabers/reesabers-setup.ts' || f.startsWith('pkg-reesabers/')), []);
}

// ext.ts loadModule: an answer's Error log lines on the call function (a file the module can't read); a trap heard once,
// after the call, and every later call throws
{
	const ext = await load('reesabers/ext.ts');
	const realWasm = globalThis.WebAssembly;
	const realFetch = globalThis.fetch;
	globalThis.fetch = async () => ({ok: true, status: 200, arrayBuffer: async () => new ArrayBuffer(8)});
	const memory = {buffer: new ArrayBuffer(256)};
	const text = new TextEncoder().encode('bad.reesaber: Corrupted zip archive');
	let trap = false;
	globalThis.WebAssembly = {
		instantiate: async () => ({
			instance: {
				exports: {
					memory,
					bsr_ext_alloc: () => 0,
					bsr_ext_free: () => {},
					bsr_ext_call: () => {
						if (trap) throw new Error('unreachable');
						// the answer at 64: its length, then Log {level Error, text}
						const v = new DataView(memory.buffer);
						const payload = 1 + 4 + text.length;
						v.setUint32(64, 6 + payload, true);
						v.setUint16(68, 1, true);
						v.setUint32(70, payload, true);
						v.setUint8(74, 0);
						v.setUint32(75, text.length, true);
						new Uint8Array(memory.buffer, 79, text.length).set(text);
						return 64;
					},
				},
			},
		}),
	};
	const heard = [];
	const send = await ext.loadModule('module.wasm', e => heard.push(e.message));
	send(new Uint8Array(4));
	eq('the Error lines of an answer', send.errors, ['bad.reesaber: Corrupted zip archive']);
	trap = true;
	let threw = 0;
	for (let k = 0; k < 2; k++) {
		try {
			send(new Uint8Array(4));
		} catch (e) {
			threw++;
		}
	}
	eq('a trap: not heard during the call', heard, []);
	await new Promise(res => setTimeout(res, 5));
	eq('a trap: heard once, every later call throws', [threw, heard], [2, ['unreachable']]);
	globalThis.WebAssembly = realWasm;
	globalThis.fetch = realFetch;
}

// the adapter through ext.ts loadSetup: each group in its slot (category, hand, index), files sent once, settings and
// unequips as the setup changes, the first drawn saber slot's names, superseded calls, stopping
{
	const {default: DATA} = await import(pathToFileURL(path.join(HERE, '..', 'shared', 'data.json')).href, {with: {type: 'json'}});
	const {ReeSabersAdapter} = await load('reesabers/reesabers-adapter.ts');
	const requests = [];
	const gates = new Map();
	globalThis.fetch = async url => {
		requests.push(String(url));
		const gate = gates.get(String(url));
		if (gate) await gate;
		if (String(url).includes('/reepreset/99999/')) return {ok: false, status: 404};
		if (String(url).includes('/f404.reesaber')) return {ok: false, status: 404};
		// a record whose ids come as text
		if (String(url).includes('/reepreset/77/')) return {ok: true, status: 200, json: async () => ({id: '77', name: 'P77', files: [{id: '770', name: 'f77', rootType: '0', link: 'https://cdn.assets.beatleader.com/f77.reesaber'}]})};
		if (/\/reepreset\/(\d+)\/viewer/.test(url)) {
			const id = Number(/\/reepreset\/(\d+)\//.exec(url)[1]);
			return {ok: true, status: 200, json: async () => ({id, name: `P${id}`, author: 'A', files: [{id: id * 10, name: `f${id}`, rootType: 0, link: `https://cdn.assets.beatleader.com/f${id}.reesaber`}, {id: id * 10 + 1, name: `n${id}`, rootType: 7, link: `https://cdn.assets.beatleader.com/n${id}.reesaber`}]})};
		}
		return {ok: true, status: 200, arrayBuffer: async () => new Uint8Array([1, 2, 3]).buffer};
	};
	const realWasm = globalThis.WebAssembly;
	let modules = 0;
	globalThis.WebAssembly = {
		instantiate: async () => {
			const n = ++modules;
			return {instance: {exports: {memory: {buffer: new ArrayBuffer(8)}, bsr_ext_alloc: () => 0, bsr_ext_call: () => 0, bsr_ext_free: () => {}, n}}};
		},
	};
	const log = [];
	// the module's call function, and the files it can't read (its answer to them logs an error)
	let current = null;
	const unreadable = new Map([[660, 'f66: Corrupted zip archive']]);
	const player = {
		set_extension: call => ((current = call), log.push(['set', call ? 'module' : null]), call ? 'reesabers 6' : ''),
		extension_asset: (id, name, bytes) => {
			log.push(['asset', id, name, bytes.length]);
			if (unreadable.has(id)) current.errors = [unreadable.get(id)];
		},
		extension_equip: (category, hand, index, fileId, settings) => log.push(['equip', category, hand, index, fileId, JSON.parse(settings).colorSettings.type]),
		extension_settings: (category, hand, index, settings) => log.push(['settings', category, hand, index, JSON.parse(settings).colorSettings.type]),
		extension_unequip: (category, hand, index) => log.push(['unequip', category, hand, index]),
		extension_drop_asset: id => log.push(['drop', id]),
		extension_status: () => '{"failed":null}',
	};
	const ad = new ReeSabersAdapter(player);
	const setupOf = (left, right = [], more = {}) => {
		const s = emptySetup();
		left.forEach(([p, f]) => s.equipped.leftSabers.push(rs.newGroup(p, f)));
		right.forEach(([p, f]) => s.equipped.rightSabers.push(rs.newGroup(p, f)));
		for (const [k, groups] of Object.entries(more)) groups.forEach(([p, f]) => s.equipped[k].push(rs.newGroup(p, f)));
		return s;
	};
	const slots = r => r.slots.map(s => `${s.list}.${s.index} ${s.preset}/${s.file}${s.drawn ? '' : ' (not drawn)'}`);
	if (DATA.ext && DATA.ext.reesabers) {
		const r = await ad.apply(setupOf([[24, 240]], [[8, 80]]), new Map());
		eq('two hands', [r.module, r.preset, r.author, r.file, r.presetId, r.fileId, slots(r), r.errors], ['reesabers 6', 'P24', 'A', 'f24', 24, 240, ['leftSabers.0 P24/f24', 'rightSabers.0 P8/f8'], []]);
		eq('two hands: calls', log.splice(0), [['set', 'module'], ['asset', 240, 'f24', 3], ['asset', 80, 'f8', 3], ['equip', 0, 0, 0, 240, 3], ['equip', 0, 1, 0, 80, 3]]);
		eq('requests proxied', requests.splice(0).map(u => u.replace(/^\/proxy\/[^/]+/, '')).sort(), [`data/${DATA.ext.reesabers}`, '/f24.reesaber', '/f8.reesaber', '/reepreset/24/viewer', '/reepreset/8/viewer'].sort());
		await ad.apply(setupOf([[24, 240]], [[8, 80]]), new Map());
		eq('same setup: nothing sent', [log.splice(0), requests.splice(0)], [[], []]);
		const stacked = setupOf([[24, 240], [9, 90]], [[8, 80]]);
		await ad.apply(stacked, new Map());
		eq('a stacked group', log.splice(0), [['asset', 90, 'f9', 3], ['equip', 0, 0, 1, 90, 3]]);
		stacked.equipped.leftSabers[0].colorSettings.type = 1;
		await ad.apply(stacked, new Map());
		eq('a color override: the slot gets settings', log.splice(0), [['settings', 0, 0, 0, 1]]);
		const r2 = await ad.apply(setupOf([], [[8, 80]], {leftNotes: [[24, 241]]}), new Map());
		eq('right only, a note slot', [r2.preset, slots(r2)], ['P8', ['rightSabers.0 P8/f8', 'leftNotes.0 P24/n24']]);
		eq('right only: calls', log.splice(0), [['asset', 241, 'n24', 3], ['unequip', 0, 0, 0], ['unequip', 0, 0, 1], ['equip', 5, 0, 0, 241, 3], ['drop', 240], ['drop', 90]]);
		const r3 = await ad.apply(setupOf([[99999, 1]], [[8, 80]]), new Map());
		eq('a preset the portal lacks', [r3.errors, slots(r3)], [['preset 99999: 404'], ['rightSabers.0 P8/f8']]);
		const asked = requests.filter(u => u.includes('/99999/')).length;
		await ad.apply(setupOf([[99999, 1]], [[8, 80]], {bombs: [[3, 30]]}), new Map());
		eq('a missing preset is asked for once', [asked, requests.filter(u => u.includes('/99999/')).length], [1, 1]);
		log.length = 0;
		// a call overtaken by a newer one resolves as the newer
		let open;
		gates.set('/proxy/cdn.assets.beatleader.com/f7.reesaber', new Promise(res => (open = res)));
		const slow = ad.apply(setupOf([[7, 70]]), new Map());
		await new Promise(res => setTimeout(res, 10));
		const fast = ad.apply(setupOf([[11, 110]]), new Map());
		open();
		const [a, b] = await Promise.all([slow, fast]);
		eq('superseded', [a.file, b.file, log.filter(l => l[0] === 'equip').map(l => l[4])], ['f11', 'f11', [110]]);
		log.length = 0;
		eq('empty stops', [await ad.apply(emptySetup(), new Map()), log.splice(0)], [null, [['set', null]]]);
		eq('empty again: nothing to do', [await ad.apply(null, new Map()), log.splice(0)], [null, []]);
		const r5 = await ad.apply(setupOf([[99999, 1]]), new Map());
		eq('only a missing preset: nothing equipped, the error kept', [r5, log.splice(0)], [{module: null, slots: [], errors: ['preset 99999: 404']}, []]);
		const r4 = await ad.apply(setupOf([[24, 240]]), new Map());
		// since the first calls: 9, 99999, 3, 7 and 11 once each
		eq('after a stop: a new module, viewer records cached', [r4.file, log.splice(0)[0], requests.filter(u => u.includes('/viewer')).length], ['f24', ['set', 'module'], 5]);
		eq('status', ad.status(), {failed: null});
		const r6 = await ad.apply(setupOf([[77, 770]]), new Map());
		eq('ids as text: numbers once they come in', [slots(r6), r6.errors, log.splice(0).filter(l => l[0] !== 'drop')], [['leftSabers.0 P77/f77'], [], [['asset', 770, 'f77', 3], ['equip', 0, 0, 0, 770, 3]]]);
		// a file that can't be downloaded or read: its groups left out with the error, the others drawn
		const failing = more => setupOf([[24, 240]], [[404, 4040]], {platform: [[66, 660]], ...more});
		const r7 = await ad.apply(failing({}), new Map());
		const notFound = 'https://cdn.assets.beatleader.com/f404.reesaber: 404';
		eq('files that fail: left out', [slots(r7), r7.errors], [['leftSabers.0 P24/f24'], [notFound, 'f66: Corrupted zip archive']]);
		eq('files that fail: calls', log.splice(0), [['asset', 240, 'f24', 3], ['asset', 660, 'f66', 3], ['equip', 0, 0, 0, 240, 3], ['drop', 770]]);
		requests.length = 0;
		const r8 = await ad.apply(failing({bombs: [[3, 30]]}), new Map());
		eq('a download that failed is tried again, an unreadable file not sent again', [slots(r8), r8.errors, log.splice(0), requests.filter(u => /\/f(404|66)\.reesaber/.test(u)).map(u => u.split('/').pop())], [['leftSabers.0 P24/f24', 'bombs.0 P3/f3'], [notFound, 'f66: Corrupted zip archive'], [['asset', 30, 'f3', 3], ['equip', 6, 0, 0, 30, 3]], ['f404.reesaber']]);
		const r9 = await ad.apply(setupOf([[404, 4040]]), new Map());
		eq('only a failing file: the module stopped, the error kept', [r9.module, slots(r9), r9.errors, log.splice(0)], [null, [], [notFound], [['set', null]]]);
		// one setup applied again while the first apply is on its way: one module, each file fetched once
		const before = modules;
		requests.length = 0;
		let open2;
		gates.set('/proxy/cdn.assets.beatleader.com/f5.reesaber', new Promise(res => (open2 = res)));
		const s5 = setupOf([[5, 50]], [[6, 60]]);
		const p1 = ad.apply(s5, new Map());
		await new Promise(res => setTimeout(res, 10));
		const p2 = ad.apply(JSON.parse(JSON.stringify(s5)), new Map());
		open2();
		const [x1, x2] = await Promise.all([p1, p2]);
		eq('the same setup twice on its way: applied once', [x1 === x2, slots(x2), modules - before, requests.filter(u => /\/f[56]\.reesaber/.test(u)).length, log.splice(0).filter(l => l[0] === 'set').length], [true, ['leftSabers.0 P5/f5', 'rightSabers.0 P6/f6'], 1, 2, 1]);
	} else console.log('skipped the adapter: shared/data.json names no ReeSabers module');
	globalThis.WebAssembly = realWasm;
}

// local presets, copy from the other hand and the effects through the package (bsr-shell-reesabers tests them; these
// check the values crossing the binding)
{
	const read = rs.readLocal(new TextEncoder().encode('{"Version":1}'), 'Mine.json', null);
	const record = read.record;
	eq('local preset read', [read.error, record.id < 0, record.name, record.files[0].rootType, record.files[0].id === record.id], [undefined, true, 'Mine', 0, true]);
	eq('local preset kept and its origin', [rs.localRecordOf(JSON.parse(JSON.stringify(record))).id === record.id, rs.localOrigin(record)], [true, 'on this device']);
	eq('not a preset', rs.readLocal(new TextEncoder().encode('[1]'), 'x.json', null), {error: "x.json isn't a ReeSabers preset (a .reesaber or .json file)."});
	const added = rs.addLocal(emptySetup(), record, 'none', null);
	eq('local preset added', [added.message, added.showMine, rs.localIds(added.setup).length], ['Mine (Mine.json) added to Left saber and Right saber.', true, 1]);
	eq('the save and the link wait', rs.localNotice(added.setup, new Map([[record.id, record]])), 'Mine is a local preset: remove it to save your setup to your profile or copy a link to it.');
	eq('nothing waits without one', rs.localNotice(emptySetup(), new Map()), null);
	eq('url forms', [rs.localUrl(' https://example.com/a b.json ').url, rs.localUrl('ftp://x.org/a').error, rs.urlFileName('https://example.com/a%20b.json')], ['https://example.com/a%20b.json', rs.LOCAL_URL_INVALID, 'a b.json']);
	eq('url failures', [rs.localUrlError('https://x.org/a', 404), rs.localUrlError('https://x.org/a', null), rs.localUrlError('https://x.org/a', null, true)], ['https://x.org/a didn\'t load: the site answered 404.', "https://x.org/a didn't load: the site can't be reached, or it doesn't let other sites read its files (CORS).", 'https://x.org/a is larger than 64 MiB.']);
	const left = rs.normalizeSetup({equipped: {leftSabers: [{presetId: 1, fileId: 2, colorSettings: {type: 3, colorSource: 0}}]}});
	eq('copy from the other hand', [rs.copyHand(left, 'rightSabers'), JSON.stringify(rs.copyOtherHand(left, 'rightSabers').setup.equipped.rightSabers) === JSON.stringify(left.equipped.leftSabers), rs.copyOtherHand(left, 'leftSabers').setup ?? null], [{label: 'Copy from left', title: 'Replace the Right saber groups with copies of the Left saber ones, settings included.', question: null, enabled: true}, true, null]);
	const notes = rs.normalizeSetup({equipped: {leftNotes: [{presetId: 7, fileId: 8, colorSettings: {type: 1, hue: 0.25}, visibility: {mode: 1, layerOverride: 8, inMenu: false}}], rightNotes: [{presetId: 9, fileId: 10}]}});
	const hands = fs.readFileSync(path.join(HERE, '..', 'crates', 'bsr-shell-reesabers', 'tests', 'hands.rs'), 'utf8');
	const appCopy = hands.match(/const COPIED_NOTES: &str = r#"(.*)"#;/)?.[1];
	eq('copy notes stores what the app stores', [rs.copyHand(notes, 'rightNotes').label, JSON.stringify(rs.copyOtherHand(notes, 'rightNotes').setup)], ['Copy from left', appCopy]);
	eq('every two-hand list copies', rs.CATEGORIES.filter(c => c.lists.length === 2).map(c => [rs.copyHand(emptySetup(), c.lists[0])?.label, rs.copyHand(emptySetup(), c.lists[1])?.label]), rs.CATEGORIES.filter(c => c.lists.length === 2).map(() => ['Copy from right', 'Copy from left']));
	const effects = rs.normalizeSetup({preferences: {effects: {cutSparks: {mode: 2}}}}).preferences.effects;
	eq('effects', [rs.EFFECTS.map(e => e.key), effects.cutSparks.mode, effects.burnMarks.mode, rs.EFFECT_MODES.map(([n]) => n)], [['cutSparks', 'arcSparks', 'bombExplosion', 'saberClash', 'wallSparks', 'floorSparks', 'burnMarks'], 2, 0, ['Auto', 'Show', 'Hide', 'Custom']]);
	const sparks = rs.EFFECTS[0].description;
	eq('effect titles', [rs.effectTitle('cutSparks', 0), rs.effectTitle('cutSparks', rs.EFFECT_CUSTOM), rs.effectTitle('nothing', 0)], [`${sparks}. Shown: no preset can replace this effect yet.`, `${sparks}.`, '']);
	eq('visibility tables', [rs.VISIBILITY_MODES, rs.VISIBILITY_ADVANCED, rs.VISIBILITY_SHOWN, rs.VISIBILITY_LAYERS.length, rs.VISIBILITY_LAYERS[12], rs.EFFECT_CUSTOM], [['Simple', 'Advanced'], 1, {group: [['hmd', 'desktop', 'reflections', 'inGame', 'inVR'], ['inGame', 'inVR']], effect: [['hmd', 'desktop'], []]}, 32, 'Saber', 3]);
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
