// Tests of the map viewer's pure parts: web/map-view.js, spectrum.js / spectrum-worker.js and maps-folder.js.
//   node tools/map-view-tests.mjs [path to a map-view.js]   (default web/map-view.js)
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const file = path.resolve(process.argv[2] || path.join(HERE, '..', 'web', 'map-view.js'));
const m = await import(pathToFileURL(file).href);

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
const near = (name, got, want, eps = 1e-6) => eq(name, Math.abs(got - want) <= eps ? want : got, want);
// only the named fields of `got`
const has = (name, got, want) => eq(name, got && typeof got === 'object' ? Object.fromEntries(Object.keys(want).map(k => [k, got[k]])) : got, want);

// the precision boxes
eq('clamp', ['4', '0', '65', '7.4', '', 'x', 64, 1].map(m.clampValue), [4, 1, 64, 7, null, null, 64, 1]);
eq('x2', [1, 4, 7, 32, 33, 64].map(v => m.scaleValue(v, true)), [2, 8, 14, 64, 64, 64]);
eq('half', [1, 2, 3, 7, 64].map(v => m.scaleValue(v, false)), [1, 1, 2, 4, 32]);
eq('nudge', [m.nudgeValue(1, false), m.nudgeValue(1, true), m.nudgeValue(64, true), m.nudgeValue(7, false)], [1, 2, 64, 6]);
eq('stored', m.parsePrecision('[[4,7],[1,64]]'), [
	[4, 7],
	[1, 64],
]);
eq('stored bad', m.parsePrecision('[[0,4],[1,2]]'), m.DEFAULT_PRECISION);
eq('stored junk', m.parsePrecision('nope'), m.DEFAULT_PRECISION);
eq('stored null', m.parsePrecision(null), m.DEFAULT_PRECISION);
eq('defaults', m.DEFAULT_PRECISION, [
	[1, 4],
	[4, 64],
]);

const S = m.stepBeat;
eq('on grid +', S(4, 0.25, 1), 4.25);
eq('on grid -', S(4, 0.25, -1), 3.75);
eq('off grid + lands on the grid', S(4.1, 0.25, 1), 4.25);
eq('off grid - lands on the grid', S(4.1, 0.25, -1), 4);
eq('float noise on the grid', S(4.0000004, 0.25, 1), 4.25);
eq('float noise below the grid', S(3.9999996, 0.25, -1), 3.75);
near('4/7 beats', S(0, 4 / 7, 1), 4 / 7);
near('4/7 from 1', S(1, 4 / 7, 1), 8 / 7);
eq('never before 0', S(0.1, 1, -1), 0);
eq('from 0 back', S(0, 1, -1), 0);
eq('no step', S(3, 0, 1), 3);
// the grid starts at each BPM region's first beat
const O = [0, 10.3];
near('region 2 grid', S(10.3, 1, 1, O), 11.3);
near('region 2 off grid', S(11, 1, 1, O), 11.3);
near('the last point before a region start', S(9.9, 1, 1, O), 10);
near('crossing lands on the region start', S(10.2, 1, 1, O), 10.3);
near('crossing from the last point', S(10, 1, 1, O), 10.3);
near('back from the region start', S(10.3, 1, -1, O), 10);
near('back inside region 2', S(10.8, 1, -1, O), 10.3);
near('back from region 2 point', S(11.3, 1, -1, O), 10.3);
near('quarter crossing back', S(10.3, 0.25, -1, O), 10.25);
near('region start not on the grid back', S(10.3, 4, -1, [0, 10.3]), 8);

const w = new m.WheelSteps();
eq('notch up', w.take({deltaY: -100, deltaMode: 0}, 0), 1);
eq('notch down', w.take({deltaY: 100, deltaMode: 0}, 10), -1);
eq('firefox lines', w.take({deltaY: 3, deltaMode: 1}, 20), -1);
eq('page', w.take({deltaY: -1, deltaMode: 2}, 30), 1);
const t = new m.WheelSteps();
eq('touchpad 1', t.take({deltaY: 30, deltaMode: 0}, 0), 0);
eq('touchpad 2', t.take({deltaY: 30, deltaMode: 0}, 16), 0);
eq('touchpad 3', t.take({deltaY: 45, deltaMode: 0}, 32), -1);
eq('touchpad after quiet', t.take({deltaY: 40, deltaMode: 0}, 1000), 0);
eq('touchpad quiet resets', t.take({deltaY: 40, deltaMode: 0}, 1500), 0);
eq('shift deltaX', new m.WheelSteps().take({deltaY: 0, deltaX: -120, shiftKey: true, deltaMode: 0}, 0), 1);
eq('no delta', new m.WheelSteps().take({deltaY: 0, deltaX: 50, deltaMode: 0}, 0), 0);

const B = [{time: 2, name: 'a'}, {time: 5, name: 'b'}, {time: 9, name: 'c'}];
eq('after', m.bookmarkAfter(B, 2).name, 'b');
eq('after none', m.bookmarkAfter(B, 9), null);
eq('before', m.bookmarkBefore(B, 5).name, 'a');
eq('before from between', m.bookmarkBefore(B, 6).name, 'b');
eq('before playing tolerance', m.bookmarkBefore(B, 5.2, 0.4).name, 'a');
eq('before none', m.bookmarkBefore(B, 2), null);
eq('css light', m.bookmarkCss([1, 0.94, 0.25, 1]), {background: 'rgb(255, 240, 64)', dark: true});
eq('css dark', m.bookmarkCss([0.25, 0.36, 1, 1]), {background: 'rgb(64, 92, 255)', dark: false});
eq('css none', m.bookmarkCss(null).background, 'rgb(158, 158, 168)');

// label placement: the upper row only where a name would overlap the one before
const P = m.placeLabels;
eq('one row when they fit', P([{x: 0, width: 40}, {x: 50, width: 40}], 200).map(p => p.row), [0, 0]);
eq('up only where they overlap', P([{x: 0, width: 40}, {x: 20, width: 40}, {x: 50, width: 40}, {x: 200, width: 40}], 300).map(p => [p.row, p.width]), [
	[0, 40],
	[1, 40],
	[0, 40],
	[0, 40],
]);
eq('a crowded pair among spaced names', P([0, 200, 230, 400, 600].map(x => ({x, width: 60})), 800).map(p => p.row), [0, 0, 1, 0, 0]);
eq('whole on the upper row before anything is cut', P([{x: 0, width: 80}, {x: 10, width: 30}, {x: 60, width: 30}], 200), [
	{row: 0, left: 0, width: 80},
	{row: 1, left: 10, width: 30},
	{row: 1, left: 60, width: 30},
]);
eq('both rows taken: the name that keeps more is cut', P([{x: 0, width: 100}, {x: 30, width: 100}, {x: 60, width: 100}], 300).map(p => [p.row, p.width]), [
	[0, 56],
	[1, 100],
	[0, 100],
]);
eq('too short to cut: left out', P([{x: 0, width: 80}, {x: 5, width: 30}, {x: 20, width: 30}], 200).map(p => p.row), [0, 1, -1]);
eq('whole names only', P([{x: 0, width: 80}, {x: 10, width: 30}, {x: 60, width: 30}, {x: 65, width: 30}], 200, {minWidth: Infinity}).map(p => p.row), [0, 1, 1, -1]);
eq('end of track right-anchored', P([{x: 0, width: 30}, {x: 190, width: 40}], 200)[1], {row: 0, left: 150, width: 40});
eq('short names whole', P([{x: 0, width: 19}, {x: 10, width: 19}, {x: 24, width: 19}], 200).map(p => p.row), [0, 1, 0]);
eq('nothing at all', P([], 200), []);

// the spectrogram
await import(pathToFileURL(path.join(path.dirname(file), 'spectrum.js')).href);
const sw = await import(pathToFileURL(path.join(path.dirname(file), 'spectrum-worker.js')).href);
const h = sw.halve(new Float32Array([1, 3, 5, 7, 9]), 48000);
eq('halve', [Array.from(h.pcm), h.rate], [[2, 6], 24000]);
eq('halve low rate keeps', sw.halve(new Float32Array([1, 2]), 22050).rate, 22050);
{
	// 1 s of 1 kHz, then 1 s of silence
	const rate = 22050;
	const pcm = new Float32Array(rate * 2);
	for (let i = 0; i < rate; i++) pcm[i] = Math.sin((2 * Math.PI * 1000 * i) / rate);
	const cols = 16;
	const rows = 64;
	const rgba = sw.spectrogram(pcm, rate, cols, rows, 1024, 70);
	eq('rgba size', rgba.length, cols * rows * 4);
	const alphaAt = (c, r) => rgba[((rows - 1 - r) * cols + c) * 4 + 3];
	let best = 0;
	for (let r = 1; r < rows; r++) if (alphaAt(3, r) > alphaAt(3, best)) best = r;
	const hz = 40 * Math.pow(11000 / 40, (best + 0.5) / rows);
	eq('1 kHz row', Math.abs(Math.log2(hz / 1000)) < 0.15, true);
	eq('silence transparent', alphaAt(12, best), 0);
}
{
	// The streamed copy's parts: one picture of the whole song once the copy says its file is decoded (`complete`),
	// never earlier (a zip's song entry has no length known ahead).
	const spec = await import(pathToFileURL(path.join(path.dirname(file), 'spectrum.js')).href);
	const rate = 48000;
	const parts = [4.49, 3, 6, 12, 191.07].map(s => new Float32Array(Math.round(s * rate)).fill(0.25));
	const posted = [];
	const s = new spec.SongSpectrum(() => {}, null);
	s.worker_ = () => ({postMessage: m => posted.push(m)});
	let from = 0;
	for (const [i, p] of parts.entries()) {
		s.append(p, rate, from, false);
		from += p.length;
		eq(`no picture before the copy is complete (part ${i + 1})`, posted.length, 0);
	}
	s.append(new Float32Array(0), rate, from, true);
	// song() halves the copy in slices between tasks
	const settle = async list => {
		for (let i = 0; i < 400 && !list.length; i++) await new Promise(r => setTimeout(r, 5));
		await new Promise(r => setTimeout(r, 20));
	};
	await settle(posted);
	eq('one picture of the whole song, halved', [posted.length, posted[0] && posted[0].pcm.length, posted[0] && posted[0].rate], [1, from >> 1, 24000]);
	s.append(new Float32Array(10), rate, from, true);
	s.song(new Float32Array(44100 * 216), 44100);
	await new Promise(r => setTimeout(r, 300));
	eq('done: later parts and the whole decode add nothing', posted.length, 1);
	// a part lost: no picture from the parts; the whole decode makes it
	const g = new spec.SongSpectrum(() => {}, null);
	const gp = [];
	g.worker_ = () => ({postMessage: m => gp.push(m)});
	g.append(new Float32Array(100), rate, 0, false);
	g.append(new Float32Array(100), rate, 200, true);
	await new Promise(r => setTimeout(r, 20));
	eq('a gap: not from the parts', gp.length, 0);
	g.song(new Float32Array(48000), 48000);
	await new Promise(r => setTimeout(r, 50));
	eq('a gap: the whole decode', [gp.length, gp[0] && gp[0].pcm.length], [1, 24000]);
	// a copy restarted on other bytes (StreamedSong.restart: parts from 0 again)
	const r2 = new spec.SongSpectrum(() => {}, null);
	const rp = [];
	r2.worker_ = () => ({postMessage: m => rp.push(m)});
	r2.append(new Float32Array(500), rate, 0, false);
	r2.append(new Float32Array(100), rate, 0, false);
	r2.append(new Float32Array(100), rate, 100, true);
	await new Promise(r => setTimeout(r, 50));
	eq('a restart: only the new parts', [rp.length, rp[0] && rp[0].pcm.length], [1, 100]);
	eq('gapless', [spec.gapless([[0, new Float32Array(5)], [5, new Float32Array(5)]]), spec.gapless([[5, new Float32Array(5)], [0, new Float32Array(6)]]), spec.gapless([[1, new Float32Array(5)]]), spec.gapless([])], [true, true, false, false]);
	// the picture kept for the same song (a switch between the map view's preview and its replays)
	const k = new spec.SongSpectrum(() => {}, null);
	k.worker_ = () => ({postMessage: () => {}});
	k.canvas = {kept: true};
	k.setKey('abc');
	eq('same song: kept', [k.reset('abc'), !!k.canvas], [true, true]);
	eq('another song: dropped', [k.reset('abd'), k.canvas], [false, null]);
	eq('no key: dropped', [k.reset(null), k.canvas], [false, null]);
}

// the local maps folder
const mf = await import(pathToFileURL(path.join(path.dirname(file), 'maps-folder.js')).href);
eq('folder: a map', mf.classifyFolder('My Map', ['Info.dat', 'song.egg']), 'map');
eq('folder: a map, lower case info', mf.classifyFolder('x', ['info.dat']), 'map');
eq('folder: the game', mf.classifyFolder('Beat Saber', ['Beat Saber_Data', 'Beat Saber.exe']), 'game');
eq('folder: Beat Saber_Data', mf.classifyFolder('Beat Saber_Data', ['CustomLevels', 'Managed']), 'data');
eq('folder: WIP', mf.classifyFolder('CustomWIPLevels', ['a', 'b']), 'wip');
eq('folder: levels', mf.classifyFolder('CustomLevels', ['1a2b (Song - Mapper)']), 'levels');
eq('folder: any folder of maps', mf.classifyFolder('maps', []), 'levels');
const v2 = mf.parseInfo('﻿{"_version":"2.1.0","_songName":"Song","_songSubName":"Sub","_songAuthorName":"Artist","_levelAuthorName":"Mapper","_beatsPerMinute":128,"_songFilename":"song.egg","_coverImageFilename":"cover.jpg","_environmentName":"WeaveEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard","_difficultyBeatmaps":[{"_difficulty":"ExpertPlus","_customData":{"_difficultyLabel":"Hard core"}},{"_difficulty":"Hard"}]},{"_beatmapCharacteristicName":"Lawless","_difficultyBeatmaps":[{"_difficulty":"Expert"}]}]}');
has('info v2', v2, {song: 'Song', sub: 'Sub', artist: 'Artist', mapper: 'Mapper', bpm: 128, cover: 'cover.jpg', songFile: 'song.egg', environment: 'WeaveEnvironment'});
eq('info v2 sets', v2.sets, [
	{characteristic: 'Standard', difficulties: [{difficulty: 'ExpertPlus', label: 'Hard core'}, {difficulty: 'Hard', label: null}]},
	{characteristic: 'Lawless', difficulties: [{difficulty: 'Expert', label: null}]},
]);
eq('badges v2', mf.badges(v2), {characteristic: 'Standard', list: ['Hard', 'ExpertPlus'], others: 1});
const v4 = mf.parseInfo('{"version":"4.0.1","song":{"title":"T","subTitle":"","author":"A"},"audio":{"songFilename":"s.ogg","bpm":200},"coverImageFilename":"c.png","environmentNames":["Weave"],"difficultyBeatmaps":[{"characteristic":"Standard","difficulty":"Easy","beatmapAuthors":{"mappers":["M1","M2"],"lighters":["L"]}},{"characteristic":"Standard","difficulty":"Expert","beatmapAuthors":{"mappers":["M1"]},"customData":{"difficultyLabel":"X"}}]}');
has('info v4', v4, {song: 'T', artist: 'A', mapper: 'M1, M2', bpm: 200, cover: 'c.png', songFile: 's.ogg', environment: 'Weave'});
eq('info v4 sets', v4.sets, [{characteristic: 'Standard', difficulties: [{difficulty: 'Easy', label: null}, {difficulty: 'Expert', label: 'X'}]}]);
eq('info junk', mf.parseInfo('not json'), null);
eq('info not a map', mf.parseInfo('{"a":1}'), null);
const items = [
	{folder: 'b (Song - X)', info: {song: 'Alpha', sub: '', artist: 'Band', mapper: 'Jo'}, modified: 5},
	{folder: 'a', info: {song: 'Beta', sub: 'remix', artist: 'Other', mapper: 'Kim'}, modified: 9},
	{folder: 'c', info: {song: 'Gamma', sub: '', artist: 'Band', mapper: 'Kim'}, modified: 5},
];
eq('filter words', items.filter(i => mf.matchesFilter(i, 'band kim')).map(i => i.folder), ['c']);
eq('filter folder name, any case', items.filter(i => mf.matchesFilter(i, 'SONG - x')).length, 1);
eq('filter no match', items.filter(i => mf.matchesFilter(i, 'zeta')).length, 0);
eq('filter folder word', items.filter(i => mf.matchesFilter(i, 'x)')).map(i => i.folder), ['b (Song - X)']);
eq('filter empty', items.filter(i => mf.matchesFilter(i, '  ')).length, 3);
eq('sort newest first', mf.sortItems(items.slice()).map(i => i.folder), ['a', 'b (Song - X)', 'c']);
eq('watch names', mf.watchNames('Info.dat', [['ExpertPlusStandard.dat', 'x'], ['Sub\\Light.dat', 'y']]), ['info.dat', 'expertplusstandard.dat', 'sub/light.dat']);
eq('ago', [mf.ago(0, 30e3), mf.ago(0, 5 * 60e3), mf.ago(0, 3 * 3600e3), mf.ago(0, 2 * 86400e3)], ['just now', '5 min ago', '3 h ago', '2 d ago']);
{
	const f = (p, text) => ({name: p.split('/').pop(), webkitRelativePath: p, text: async () => text});
	const root = mf.virtualTree([f('CustomWIPLevels/My Map/Info.dat', '{}'), f('CustomWIPLevels/My Map/ExpertPlusStandard.dat', '[]'), f('CustomWIPLevels/Other/info.dat', '{}')]);
	const names = [];
	for await (const [n, h] of root.entries()) names.push(`${n}:${h.kind}`);
	eq('tree root', [root.name, names.sort()], ['CustomWIPLevels', ['My Map:directory', 'Other:directory']]);
	const map = await root.getDirectoryHandle('my map');
	const file = await (await map.getFileHandle('INFO.DAT')).getFile();
	eq('tree file', [file.name, await file.text()], ['Info.dat', '{}']);
	let missing = '';
	try {
		await root.getDirectoryHandle('nope');
	} catch (e) {
		missing = e.name;
	}
	eq('tree missing', missing, 'NotFoundError');
}

// the bar: the beat readout, the time's place, the effects toggle
eq('beats shown', [['mapView', true], ['mapView', false], ['always', false], ['always', true], ['off', true], ['off', false], [undefined, true], ['x', true]].map(([mode, view]) => m.beatsShown(mode, view)), [true, false, true, true, false, false, false, false]);
eq('beat modes', m.BEAT_TIME_MODES, ['mapView', 'always', 'off']);
// three decimals; a grid line within float error reads x.000
eq('beat format', [0, 12, 12.5, 12.25, 1 / 3, 2 / 3, 12.125, 12.0625, 1 / 64, 12.9999996, 12.0004, 12.0005, 211.99999, 1e-9, -1e-9, -0.25].map(m.formatBeat), ['0.000', '12.000', '12.500', '12.250', '0.333', '0.667', '12.125', '12.063', '0.016', '13.000', '12.000', '12.001', '212.000', '0.000', '0.000', '-0.250']);
eq('beat format junk', [NaN, Infinity, -Infinity, null, undefined, '3'].map(m.formatBeat), ['', '', '', '', '', '']);
{
	// a step of the 1/4 box from the BPM region's grid through f32 (time_to_beat(beat_to_time(b)) as the page reads it)
	const f32 = x => Math.fround(x);
	const bpm = 174;
	const back = b => f32(f32(f32(b * 60) / bpm) * bpm) / 60;
	eq('grid lines through f32', [4, 12.25, 100.5, 333.75].map(b => m.formatBeat(f32(back(b)))), ['4.000', '12.250', '100.500', '333.750']);
	eq('stepBeat then format', m.formatBeat(m.stepBeat(12.2499999, 0.25, 1)), '12.500');
}
// the time in the centre: asked and the sides fit (each half at least the right buttons / the left group's least width)
eq('centre off', m.centerLayout(false, {row: 1248, mid: 300, right: 300, left: 140}), false);
eq('centre desktop', m.centerLayout(true, {row: 1248, mid: 300, right: 300, left: 140}), true);
eq('centre too narrow', m.centerLayout(true, {row: 900, mid: 300, right: 300, left: 140}), false);
eq('centre just fits', m.centerLayout(true, {row: 916, mid: 300, right: 300, left: 140}), true);
eq('centre left wider', m.centerLayout(true, {row: 916, mid: 300, right: 100, left: 301}), false);
eq('centre phone 390', m.centerLayout(true, {row: 358, mid: 150, right: 110, left: 86}), false);
eq('centre hidden bar', m.centerLayout(true, {row: 0, mid: 0, right: 0, left: 48}), false);
// Strobe filter counts as on and comes back; a map's request holding it: no next value
has('effects all', m.effectsToggle('all'), {on: true, label: 'All effects', next: 'none', icon: 'lightbulb'});
has('effects none', m.effectsToggle('none'), {on: false, label: 'No effects', next: 'all', icon: 'lightbulb-slash'});
has('effects strobe', m.effectsToggle('strobeFilter', 'strobeFilter'), {on: true, label: 'Strobe filter', next: 'none'});
has('effects none after strobe', m.effectsToggle('none', 'strobeFilter'), {on: false, next: 'strobeFilter'});
has('effects none after all', m.effectsToggle('none', 'all'), {next: 'all'});
has('effects held', m.effectsToggle('none', 'all', true), {on: false, label: 'No effects', next: null});
has('effects held on', m.effectsToggle('all', 'all', true), {on: true, next: null});

console.log(`map-view-tests: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
