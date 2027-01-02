// Tests of site/src/app/load/query.ts: the start page's Replays / Maps fields, the page's own URL forms, the preview's
// difficulty pick and the view a URL asks for.
//   node tools/query-tests.mjs [path to a query.ts]   (default site/src/app/load/query.ts)
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {appFolderOf, bootFrom} from './boot-pkg.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const file = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app', 'load', 'query.ts'));
bootFrom(appFolderOf(file));
const q = await import(pathToFileURL(file).href);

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
// only the named fields of `got`
function has(name, got, want) {
	const picked = got && typeof got === 'object' ? Object.fromEntries(Object.keys(want).map(k => [k, got[k]])) : got;
	eq(name, picked, want);
}

const R = q.parseReplayQuery;
has('score id', R(' 7794006 '), {kind: 'score', scoreId: '7794006'});
has('score page com', R('https://beatleader.com/score/35645648'), {kind: 'score', scoreId: '35645648'});
has('score page xyz', R('https://www.beatleader.xyz/score/123'), {kind: 'score', scoreId: '123'});
has('score page no scheme', R('beatleader.com/score/42'), {kind: 'score', scoreId: '42'});
has('old player link', R('https://replay.beatleader.xyz/?scoreId=7794006&time=12345&speed=150'), {kind: 'page', query: 'scoreId=7794006&time=12345&speed=150'});
has('old player com', R('https://replay.beatleader.com/?scoreId=5&jd=18.5&mode=Standard'), {kind: 'page', query: 'scoreId=5&jd=18.5&mode=Standard'});
has('this player', R('https://replayer.beatleader.com/?scoreId=7794006&cpx=0.000&cpy=1.750&cpz=2.000&crx=0.000&cry=0.000&time=1000'), {kind: 'page', query: 'scoreId=7794006&cpx=0.000&cpy=1.750&cpz=2.000&crx=0.000&cry=0.000&time=1000'});
has('test switches dropped', R('http://localhost:3020/?scoreId=1&t=50&bench=60&overlay=1&diag=1&time=5'), {kind: 'page', query: 'scoreId=1&time=5'});
has('player link with a playlist', R('https://replayer.beatleader.com/?playlist=96124&scoreId=9'), {kind: 'page', query: 'playlist=96124&scoreId=9'});
has('link param', R('https://replay.beatleader.xyz/?link=https://cdn.replays.beatleader.xyz/a.bsor'), {kind: 'page'});
has('old player id + playerID', R('https://replay.beatleader.xyz/?id=3f2a1&playerID=76561198&difficulty=Expert&mode=Standard'), {kind: 'page', query: 'id=3f2a1&playerID=76561198&difficulty=Expert&mode=Standard'});
eq('old player id + playerID load', R('https://replay.beatleader.xyz/?hash=ABCDEF&playerID=7&difficulty=ExpertPlus&mode=Standard&context=nomods').load, {kind: 'playerScore', id: null, hash: 'ABCDEF', playerID: '7', difficulty: 'ExpertPlus', mode: 'Standard', context: 'nomods'});
has('bsor link', R('https://cdn.replays.beatleader.xyz/35645648-76561199108348236-ExpertPlus-Standard-631DEBC3.bsor'), {kind: 'link'});
has('bsor link anywhere', R('https://example.com/files/my%20replay.bsor'), {kind: 'link', link: 'https://example.com/files/my%20replay.bsor'});
has('bsortemp', R('https://example.com/a.bsortemp'), {kind: 'link'});
has('discord bsor', R('https://cdn.discordapp.com/attachments/1/2/replay.bsor?ex=1'), {kind: 'link'});
has('playlist guid', R('0f7f4c1e-2c8d-4b4a-9b1e-3f1d2c3b4a5e'), {kind: 'playlist', id: '0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e'});
has('playlist page', R('https://beatleader.com/playlist/96124'), {kind: 'playlist', id: '96124'});
has('playlist api guid', R('https://api.beatleader.com/playlist/guid/0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e'), {kind: 'playlist', id: '0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e'});
has('playlist v2', R('https://api.beatleader.com/v2/playlist/123'), {kind: 'playlist', id: '123'});
has('a map link in replays', R('https://replayer.beatleader.com/?id=3f2a1'), {error: 'That is a map link: open it in the Maps tab.'});
has('nonsense', R('hello world'), {error: 'Not a score id or a link.'});
has('empty', R('  '), {error: 'Paste a score id or a link.'});
has('unrelated link', R('https://example.com/page'), {error: 'This link names no replay.'});

const M = q.parseMapQuery;
has('bsr key', M('3f2a1'), {kind: 'key', key: '3f2a1'});
has('!bsr', M('!bsr 3F2A1'), {kind: 'key', key: '3f2a1'});
has('bsr without !', M('bsr 43a5d'), {kind: 'key', key: '43a5d'});
has('digit key', M('25f'), {kind: 'key', key: '25f'});
has('hash', M('6F3E5A591648DBB927199C6DEBA7647AC85B341A'), {kind: 'hash', hash: '6f3e5a591648dbb927199c6deba7647ac85b341a'});
has('custom_level hash', M('custom_level_6f3e5a591648dbb927199c6deba7647ac85b341a'), {kind: 'hash', hash: '6f3e5a591648dbb927199c6deba7647ac85b341a'});
has('beatsaver page', M('https://beatsaver.com/maps/43a5d'), {kind: 'key', key: '43a5d'});
has('beatsaver page no scheme', M('beatsaver.com/maps/43a5d/leaderboard'), {kind: 'key', key: '43a5d'});
has('beatsaver old page', M('https://beatsaver.com/beatmap/3f2a1'), {kind: 'key', key: '3f2a1'});
has('beatsaver cdn zip', M('https://r2cdn.beatsaver.com/6f3e5a591648dbb927199c6deba7647ac85b341a.zip'), {kind: 'zip', url: 'https://r2cdn.beatsaver.com/6f3e5a591648dbb927199c6deba7647ac85b341a.zip'});
has('eu cdn zip', M('https://eu.cdn.beatsaver.com/6f3e5a591648dbb927199c6deba7647ac85b341a.zip'), {kind: 'zip'});
has('zip anywhere', M('https://example.com/maps/my map.zip'), {kind: 'zip'});
has('discord zip', M('https://cdn.discordapp.com/attachments/1/2/map.zip?ex=abc'), {kind: 'zip'});
has('leaderboard page', M('https://beatleader.com/leaderboard/global/4d77bxx71/1'), {kind: 'leaderboard', id: '4d77bxx71'});
has('leaderboard xyz no page', M('https://beatleader.xyz/leaderboard/clanranking/43a5dx91'), {kind: 'leaderboard', id: '43a5dx91'});
has('leaderboard approval', M('https://beatleader.com/leaderboard/approval/global/abc71'), {kind: 'leaderboard', id: 'abc71'});
has('preview link of this page', M('https://replayer.beatleader.com/?id=43a5d&difficulty=Expert&mode=Standard'), {kind: 'page', query: 'id=43a5d&difficulty=Expert&mode=Standard'});
has('replay link in maps', M('https://replayer.beatleader.com/?scoreId=5'), {error: 'That is a replay link: open it in the Replays tab.'});
has('beatsaver non-map page', M('https://beatsaver.com/profile/1'), {error: 'A BeatSaver link to a map page (beatsaver.com/maps/<key>) is needed.'});
has('map nonsense', M('not a map'), {error: 'Not a bsr code, a map hash or a link.'});

const L = s => q.loadOf(new URLSearchParams(s));
eq('empty URL', L(''), null);
eq('empty values', L('?scoreId=&id='), null);
has('scoreId', L('?scoreId=12'), {kind: 'score', scoreId: '12'});
eq('preview by key', L('?id=3F2A1&difficulty=expert%2B&mode=Standard'), {kind: 'preview', source: {key: '3f2a1'}, difficulty: 'expert+', mode: 'Standard'});
eq('preview by hash', L('?hash=0123456789ABCDEF0123456789ABCDEF01234567'), {kind: 'preview', source: {hash: '0123456789abcdef0123456789abcdef01234567'}, difficulty: null, mode: null});
eq('an official level keeps its case', L('?hash=KILLSHOT'), {kind: 'preview', source: {hash: 'KILLSHOT'}, difficulty: null, mode: null});
eq('an id that is no BeatSaver key is an official level', L('?id=KILLSHOT&difficulty=ExpertPlus&mode=Standard'), {kind: 'preview', source: {hash: 'KILLSHOT'}, difficulty: 'ExpertPlus', mode: 'Standard'});
eq('preview by zip', L('?mapLink=https%3A%2F%2Fr2cdn.beatsaver.com%2Fx.zip'), {kind: 'preview', source: {zip: 'https://r2cdn.beatsaver.com/x.zip'}, difficulty: null, mode: null});
eq('old player id + playerID defaults', L('?id=3f2a1&playerID=7'), {kind: 'playerScore', id: '3f2a1', hash: null, playerID: '7', difficulty: 'ExpertPlus', mode: 'Standard', context: 'general'});
has('playlist alone', L('?playlist=5'), {kind: 'playlist', playlist: '5'});
eq('preview query', q.previewQuery({key: '3f2a1'}, 'Expert', 'Standard'), 'id=3f2a1&difficulty=Expert&mode=Standard');
eq('preview query zip', q.previewQuery({zip: 'https://a.b/c d.zip'}), 'mapLink=https%3A%2F%2Fa.b%2Fc+d.zip');
eq('preview query round trip', L('?' + q.previewQuery({hash: 'abc'}, 'Hard', 'OneSaber')), {kind: 'preview', source: {hash: 'abc'}, difficulty: 'Hard', mode: 'OneSaber'});

// a replay inside the map view: the preview's query + scoreId
eq('map view replay by hash', L('?hash=KILLSHOT&difficulty=ExpertPlus&mode=Standard&scoreId=42'), {kind: 'mapScore', scoreId: '42', source: {hash: 'KILLSHOT'}, difficulty: 'ExpertPlus', mode: 'Standard'});
eq('map view replay by key', L('?id=F91E&scoreId=7'), {kind: 'mapScore', scoreId: '7', source: {key: 'f91e'}, difficulty: null, mode: null});
has('scoreId + playerID stays the old player', L('?id=f91e&playerID=7&scoreId=9'), {kind: 'score', scoreId: '9'});
has('scoreId + playlist stays a playlist replay', L('?hash=abc&scoreId=9&playlist=5'), {kind: 'score', scoreId: '9', playlist: '5'});
eq('map score query (hash)', q.mapScoreQuery({hash: 'abc'}, 'Expert', 'Standard', 42), 'hash=abc&difficulty=Expert&mode=Standard&scoreId=42');
eq('map score query keeps the key', q.mapScoreQuery({key: 'f91e', hash: 'abc'}, 'Hard', 'OneSaber', '9'), 'id=f91e&difficulty=Hard&mode=OneSaber&scoreId=9');
eq('map score round trip', L('?' + q.mapScoreQuery({hash: 'abc'}, 'Hard', 'Lawless', '5')), {kind: 'mapScore', scoreId: '5', source: {hash: 'abc'}, difficulty: 'Hard', mode: 'Lawless'});
const V = (source, hash, difficulty, mode) => ({source, hash, difficulty, mode});
eq('same view: preview by key vs its replay by hash', q.sameMapView(V({key: 'f91e'}, 'abc', 'ExpertPlus', 'Standard'), V({hash: 'abc'}, 'abc', 'Expert+', null)), true);
eq('same view: the key both ways', q.sameMapView(V({key: 'f91e'}, null, 'Hard', 'Standard'), V({key: 'f91e'}, null, 'Hard', 'Standard')), true);
eq('another difficulty', q.sameMapView(V({hash: 'abc'}, 'abc', 'Hard', 'Standard'), V({hash: 'abc'}, 'abc', 'Expert', 'Standard')), false);
eq('another characteristic', q.sameMapView(V({hash: 'abc'}, 'abc', 'Hard', 'Standard'), V({hash: 'abc'}, 'abc', 'Hard', 'OneSaber')), false);
eq('another map', q.sameMapView(V({hash: 'abc'}, 'abc', 'Hard', 'Standard'), V({hash: 'abd'}, 'abd', 'Hard', 'Standard')), false);
eq('outside the map view', [q.sameMapView(null, V({hash: 'abc'}, 'abc', 'Hard', 'Standard')), q.sameMapView(V({hash: 'abc'}, 'abc', 'Hard', 'Standard'), null)], [false, false]);
eq('a key and an unknown hash', q.sameMapView(V({key: 'f91e'}, null, 'Hard', 'Standard'), V({hash: 'abc'}, 'abc', 'Hard', 'Standard')), false);

const sets = [
	{characteristic: 'OneSaber', difficulties: [{difficulty: 'Expert', rank: 7}]},
	{characteristic: 'Standard', difficulties: [{difficulty: 'Normal', rank: 3}, {difficulty: 'ExpertPlus', rank: 9}, {difficulty: 'Hard', rank: 5}]},
];
eq('default: hardest Standard', q.pickDifficulty(sets), {characteristic: 'Standard', difficulty: 'ExpertPlus', requested: false});
eq('requested found', q.pickDifficulty(sets, 'standard', 'hard'), {characteristic: 'Standard', difficulty: 'Hard', requested: true});
eq('requested Expert+ spelling', q.pickDifficulty(sets, 'Standard', 'Expert+'), {characteristic: 'Standard', difficulty: 'ExpertPlus', requested: true});
eq('requested missing', q.pickDifficulty(sets, 'Standard', 'Easy'), {characteristic: 'Standard', difficulty: 'ExpertPlus', requested: false});
eq('requested other set', q.pickDifficulty(sets, 'OneSaber', 'Expert'), {characteristic: 'OneSaber', difficulty: 'Expert', requested: true});
eq('no Standard: first set', q.pickDifficulty([{characteristic: '360Degree', difficulties: [{difficulty: 'Hard', rank: 5}, {difficulty: 'Expert', rank: 7}]}, {characteristic: 'Lawless', difficulties: [{difficulty: 'ExpertPlus', rank: 9}]}]), {characteristic: '360Degree', difficulty: 'Expert', requested: false});
eq('no difficulties', q.pickDifficulty([{characteristic: 'Standard', difficulties: []}]), null);
eq('normalize', ['expertplus', 'Expert+', 'E+', 'HARD', 'x', null].map(q.normalizeDifficulty), ['ExpertPlus', 'ExpertPlus', 'ExpertPlus', 'Hard', null, null]);

eq('playlist id number', q.parsePlaylistId('96124'), '96124');
eq('playlist replay link', q.parsePlaylistId('https://replayer.beatleader.com/?playlist=0F7F4C1E-2C8D-4B4A-9B1E-3F1D2C3B4A5E'), '0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e');

// the view a URL asks for: ?zen=, ?hide=, ?hud=, ?stream=
{
	const V = s => q.viewOf(new URLSearchParams(s));
	eq('view: none', V(''), {zen: false, zenWalls: null, hide: [], hud: null, stream: false});
	eq('view: zen', V('id=55dd6&zen=1'), {zen: true, zenWalls: null, hide: [], hud: null, stream: false});
	eq('view: zen=true / yes, zen=0 / other', [V('zen=true').zen, V('zen=Yes').zen, V('zen=0').zen, V('zen=x').zen, V('zen=').zen], [true, true, false, false, false]);
	eq('view: zenWalls', [V('zenWalls=none').zenWalls, V('zenWalls=Decor').zenWalls, V('zenWalls=all').zenWalls, V('zenWalls=some').zenWalls, V('zenWalls=').zenWalls], ['none', 'decor', 'all', null, null]);
	eq('view: hide in kind order, case and spaces forgiven, unknown left out', V('hide=walls, Notes,,foo,sabers').hide, ['notes', 'walls', 'sabers']);
	eq('view: hide=walls is the walls in the grid only; decor the decorative ones', [V('hide=walls').hide, V('hide=decor').hide, V('hide=decor,walls').hide], [['walls'], ['decor'], ['walls', 'decor']]);
	eq('view: hide=all', V('hide=all').hide, ['notes', 'bombs', 'chains', 'arcs', 'walls', 'decor', 'sabers', 'headset']);
	eq('view: hide repeated names once', V('hide=notes,notes').hide, ['notes']);
	eq('view: hud', [V('hud=0').hud, V('hud=false').hud, V('hud=1').hud, V('hud=').hud], [false, false, true, null]);
	eq('view: stream', [V('stream=1').stream, V('stream=true').stream, V('stream=0').stream], [true, true, false]);
	const keys = ['showNotes', 'showBombs', 'showChains', 'showArcs', 'showWalls', 'showDecorWalls', 'showSabers', 'showHeadset'];
	eq('page: every switch shown by default (page values)', q.viewPage(V('')), Object.fromEntries(keys.map(k => [k, true])));
	const p = q.viewPage(V('hide=walls,headset&hud=0&stream=1&zenWalls=decor'));
	eq('page: hidden kinds, hud, zen walls, stream', p, {showNotes: true, showBombs: true, showChains: true, showArcs: true, showWalls: false, showDecorWalls: true, showSabers: true, showHeadset: false, showHud: false, zenWalls: 'decor', autoplayOnLoad: true, loopReplays: true, orthographicBackEnabled: false, orthographicRightEnabled: false, orthographicTopEnabled: false});
	eq('page: hud=1 alone', q.viewPage(V('hud=1')).showHud, true);
	eq('page: no stream keys without stream, no zenWalls without it', ['autoplayOnLoad' in q.viewPage(V('hide=notes')), 'zenWalls' in q.viewPage(V('zen=1'))], [false, false]);
	const get = o => k => o[k];
	eq('mask: nothing hidden', q.hiddenMask(get({showNotes: true})), 0);
	eq('mask: bits (bsr_engine::objects::hidden)', q.hiddenMask(get(q.viewPage(V('hide=notes,chains,walls,headset')))), 1 | 4 | 16 | 64);
	eq('mask: decor', q.hiddenMask(get(q.viewPage(V('hide=decor')))), 128);
	eq('mask: all', q.hiddenMask(get(q.viewPage(V('hide=all')))), 255);
	eq('mask: an absent key is shown', q.hiddenMask(get({})), 0);
	eq('names', q.hiddenNames(get(q.viewPage(V('hide=sabers,bombs')))), ['bombs', 'sabers']);
	eq('zen walls codes (Player.start_preview_zen)', q.ZEN_WALLS, {none: 0, decor: 1, all: 2, nonInteractable: 3});
	const r = q.parseReplayQuery('https://replayer.beatleader.com/?scoreId=123&stream=1&hide=notes&zen=1&zenWalls=all');
	eq('pasted stream link: stream dropped', r.kind === 'page' && r.query, 'scoreId=123&hide=notes&zen=1&zenWalls=all');
}

eq('TARF URL', q.loadOf(new URLSearchParams('tarfPath=/recording.tarf')), {kind: 'tarf', path: '/recording.tarf', map: null});
eq('ChroViewer TA URL', q.loadOf(new URLSearchParams('liveSource=ta&playerId=p22105033')), {kind: 'taLive', playerId: 'p22105033', socket: null});
eq('map hash alias', q.loadOf(new URLSearchParams('map=' + 'A'.repeat(40))).source, {hash: 'a'.repeat(40)});
eq('BeatLeader score alias', q.loadOf(new URLSearchParams('scoreIdBL=42')).scoreId, '42');
eq('broadcast aliases', q.integrationPage(new URLSearchParams('maxFps=30&renderScale=0.5&lights=none&disableGameUI=true')), {fpsLimit: 30, pixelRatio: 0.5, showHud: false, environmentEffects: 'off'});
eq('a free camera link: its field of view', q.integrationPage(new URLSearchParams('cpy=1.750&cfov=55.500')), {freeCameraFov: 55.5});
eq('forced lightshow mask', q.hiddenMask(key => key === 'lightshowMode' ? 'full-lightshow' : true), 367);
eq('strict wall query', q.viewOf(new URLSearchParams('zenWalls=nonInteractable')).zenWalls, 'nonInteractable');

console.log(`query-tests: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
