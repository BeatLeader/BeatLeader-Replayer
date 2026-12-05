import assert from 'node:assert/strict';
import {validateCompositor, placements, legacyCompositor, replaySpeed, liveBounds, autoOwner} from '../web/compositor-protocol.js';
import {validateConfig} from '../web/embed.js';
const base = 'https://viewer.example/embed/';
const player = {id: 'one', source: {kind: 'tarf', path: './one.tarf'}};
const config = validateConfig(
	{
		version: 1,
		compositor: {
			players: [player],
			views: [
				{id: 'a', player: 'one'},
				{id: 'b', player: 'one', camera: {mode: 'free', pz: -3, fov: 80}}
			]
		}
	},
	base
);
assert.equal(config.compositor.players[0].source.path, 'https://viewer.example/embed/one.tarf');
assert.equal(config.compositor.views.length, 2);
for (const value of [
	{players: [player, player]},
	{views: [{id: 'a', player: 'one', rect: [0.8, 0, 0.3, 1]}]},
	{views: [{id: 'a', player: 'one', camera: {mode: 'free', fov: 0}}]},
	{scores: {rateHz: 61}},
	{players: [{id: 'one', source: {kind: 'tarf', path: 'javascript:alert(1)'}}]},
	{players: [{id: 'one', offsetSeconds: NaN}]}
])
	assert.throws(() => validateCompositor(value, base));
const views = ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => ({id, player: id}));
const grid = placements(views);
assert.equal(grid.length, 6);
assert.deepEqual(grid[5].rect, [2 / 3, 1 / 2, 1 / 3, 1 / 2]);
assert.deepEqual(
	placements(views, 'auto', 'c').map((v) => [v.id, v.rect]),
	[['c', [0, 0, 1, 1]]]
);
assert.equal(placements([{...views[0], visible: false}]).length, 0);
const legacy = legacyCompositor(
	{type: 'beatkhana:replay-compositor-config', version: 1, players: [{id: 'one', tarfPath: './one.tarf', side: 0}]},
	base
);
assert.equal(legacy.compositor.players[0].source.kind, 'tarf');
assert.equal(
	legacyCompositor({type: 'beatkhana:replay-compositor-transport', version: 1, playing: true, time: 12, rate: 1}, base).transport.time,
	12
);
const based = validateCompositor({players: [{id: 'red', scoreBase: {songPosition: 41.2, notesMissed: 2, badCuts: 1, maxCombo: 118}}]}, base);
assert.equal(based.players[0].scoreBase.notesMissed, 2);
assert.throws(() => validateCompositor({players: [{id: 'red', scoreBase: {misses: 1}}]}, base), /unknown scoreBase field misses/);
assert.throws(() => validateCompositor({players: [{id: 'red', scoreBase: {badCuts: -1}}]}, base), /scoreBase.badCuts/);
const labelled = validateCompositor({views: [{id: 'v', player: 'red', waitingText: 'Waiting for Red', background: '#000000', textColor: 'white'}]}, base);
assert.equal(labelled.views[0].waitingText, 'Waiting for Red');
assert.throws(() => validateCompositor({views: [{id: 'v', player: 'red', waitingText: 'x'.repeat(201)}]}, base), /waitingText/);
assert.equal(validateCompositor({players: [{id: 'p', source: {kind: 'preview', source: {key: '3f2a1'}, replay: 'beatleader'}}]}, base).players[0].source.replay, 'beatleader');
assert.throws(() => validateCompositor({players: [{id: 'p', source: {kind: 'preview', source: {key: '3f2a1'}, replay: 'scoresaber'}}]}, base), /replay must be beatleader/);

// BSOR speed is the practice speed (0 outside practice); TA live and TARF carry a song speed
assert.equal(replaySpeed({speed: 0, modifiers: 'SF,GN'}), 1.5);
assert.equal(replaySpeed({speed: 0, modifiers: 'FS'}), 1.2);
assert.equal(replaySpeed({speed: 0, modifiers: 'NF,SS'}), 0.85);
assert.equal(replaySpeed({speed: 0.7, modifiers: 'SF'}), 0.7);
assert.equal(replaySpeed({speed: 1.5, modifiers: 'NoFail'}), 1.5);
assert.equal(replaySpeed({speed: 0, modifiers: ''}), 1);
assert.equal(replaySpeed(undefined), 1);

const live = (id, fields = {}, stream = {}) => ({id, ready: true, offset: 0, source: {kind: 'taLive'}, map: 'a', ...fields, live: {status: 'watching', ended: false, first: 0, edge: 10, delay: 1.5, ...stream}});
const mapOf = (p) => p.map;
const streamingRed = live('red', {}, {edge: 12});
const endedBlue = live('blue', {offset: 1}, {ended: true, edge: 9});
let bounds = liveBounds([streamingRed, endedBlue]);
assert.deepEqual([bounds.active, bounds.edge, bounds.end], [[streamingRed], 12, 8], 'an ended stream does not hold the clock');
bounds = liveBounds([live('red', {}, {ended: true, edge: 20}), endedBlue, live('green', {}, {status: 'reconnecting'})]);
assert.deepEqual([bounds.active.length, bounds.edge, bounds.end], [0, null, 20], 'all ended: the clock plays to the last end');
assert.equal(liveBounds([live('red', {}, {status: 'waiting'})]).end, null, 'nobody streaming, nobody ended: held');

const waitingRed = live('red', {ready: false, map: ''}, {status: 'connecting', edge: null});
const blue = live('blue');
assert.equal(autoOwner([waitingRed, blue], waitingRed, mapOf), blue, 'a player not streaming yet does not own the clock');
assert.equal(autoOwner([waitingRed, live('blue', {ready: false}, {status: 'waiting'})], null, mapOf), waitingRed, 'nobody streams: the first');
const red = live('red');
assert.equal(autoOwner([red, blue], blue, mapOf), blue, 'a streaming owner is kept');
const reconnecting = live('red', {}, {status: 'reconnecting'});
assert.equal(autoOwner([reconnecting, blue], reconnecting, mapOf), reconnecting, 'kept while another player streams its map');
const endedRed = live('red', {}, {ended: true});
assert.equal(autoOwner([endedRed, blue], endedRed, mapOf), endedRed, 'an ended owner keeps the song while its map plays on');
assert.equal(autoOwner([endedRed, live('blue', {map: 'b'})], endedRed, mapOf).id, 'blue', 'the next map takes over');
assert.equal(autoOwner([endedRed, live('blue', {map: 'b'}, {status: 'waiting'})], endedRed, mapOf), endedRed, 'nobody streams: kept');
const reloading = live('red', {ready: false}, {edge: null});
assert.equal(autoOwner([reloading, blue], reloading, mapOf), blue, 'an owner loading a new recording hands over to a streaming player');
const tarf = {id: 'tarf', source: {kind: 'tarf'}, ready: false};
assert.equal(autoOwner([tarf, blue], blue, mapOf), tarf, 'recorded or mixed: the first usable player');
assert.equal(autoOwner([], null, mapOf), null);
console.log('compositor-tests: protocol, relative sources, independent camera references, layout, focus, legacy transport, score bases, view labels, replay speed, live bounds and audio owner pass');
