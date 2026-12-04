import assert from 'node:assert/strict';
import {validateCompositor, placements, legacyCompositor} from '../web/compositor-protocol.js';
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
console.log('compositor-tests: protocol, relative sources, independent camera references, layout, focus, legacy transport, score bases and view labels pass');
