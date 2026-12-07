// Tests of the page's platform choices and the difficulty picker, in node with stand-ins: site/src/lib/controls.ts
// focusOpensPicker, site/src/app/chrome/fullscreen.ts fullscreenWay / homeScreenHint, the engine package's characteristic
// icons and site/src/app/chrome/difficulties.ts pickerColumns.
//   node tools/page-ui-tests.mjs [path to the modules folder]   (default site/src/app/)
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {bootFrom} from './boot-pkg.mjs';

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

// the characteristics' icons (BeatLeader's website's files) as the preview chip's path has them
// (site/src/islands/chrome/preview/preview.svelte.ts), the cube for any other
{
	const fs = await import('node:fs');
	const engine = await load('pkg/bsr_web.js');
	engine.initSync({module: fs.readFileSync(path.join(app, 'pkg', 'bsr_web_bg.wasm'))});
	const characteristicIcon = name => {
		const file = engine.characteristic_icon(name || '');
		return file === undefined ? null : `assets/characteristics/${file}.svg`;
	};
	eq('icon Standard', characteristicIcon('Standard'), 'assets/characteristics/standard.svg');
	eq('icon any case', characteristicIcon('onesaber'), 'assets/characteristics/onesaber.svg');
	eq('icon 360', characteristicIcon('360Degree'), 'assets/characteristics/360degree.svg');
	eq('icon Lawless controllable', characteristicIcon('Lawless-PinkPlay_Controllable'), 'assets/characteristics/lawless-controllable-icon.svg');
	eq('icon ReBeat', characteristicIcon('ReBeat_Lightshow'), 'assets/characteristics/rebeatlightshow.svg');
	eq('icon unknown', [characteristicIcon('HorizontalOneSaber-PinkPlay_Controllable'), characteristicIcon(''), characteristicIcon(null)], [null, null, null]);
	const names = ['Standard', 'OneSaber', 'NoArrows', '90Degree', '360Degree', 'Lightshow', 'Lawless', 'Legacy', 'Generated90Degree', 'Generated360Degree', 'HorizontalStandard', 'InverseStandard', 'InvertedStandard', 'VerticalStandard', 'RhythmGameStandard', 'Standard-PinkPlay_Controllable', 'OneSaber-PinkPlay_Controllable', 'Lawless-PinkPlay_Controllable', 'ReBeat_Standard', 'ReBeat_OneSaber', 'ReBeat_NoArrows', 'ReBeat_90Degree', 'ReBeat_360Degree', 'ReBeat_Lawless', 'ReBeat_Lightshow'];
	eq('icon files', names.filter(n => !fs.existsSync(path.join(HERE, '..', 'web', characteristicIcon(n)))), []);
}

// iOS / iPadOS: a select focused during a tap shows the system picker
const {focusOpensPicker} = await import(pathToFileURL(path.join(HERE, '..', 'site', 'src', 'lib', 'controls.ts')).href);
// iOS 26.0 Safari: platform 'iPhone', 5 touch points; iPadOS Safari names itself a Mac with touch
eq('iPhone', focusOpensPicker({platform: 'iPhone', maxTouchPoints: 5}), true);
eq('iPad (iPadOS 12)', focusOpensPicker({platform: 'iPad', maxTouchPoints: 5}), true);
eq('iPad as a Mac (iPadOS 13+)', focusOpensPicker({platform: 'MacIntel', maxTouchPoints: 5}), true);
eq('a Mac', focusOpensPicker({platform: 'MacIntel', maxTouchPoints: 0}), false);
eq('Windows with touch', focusOpensPicker({platform: 'Win32', maxTouchPoints: 10}), false);
eq('Android', focusOpensPicker({platform: 'Linux armv81', maxTouchPoints: 5}), false);
eq('no navigator', focusOpensPicker(null), false);

const {fullscreenWay, homeScreenHint} = await load('chrome/fullscreen.ts');
class Doc {
	constructor(props = {}) {
		Object.assign(this, props);
		this.listeners = {};
	}
	addEventListener(t, f) {
		(this.listeners[t] = this.listeners[t] || []).push(f);
	}
	removeEventListener(t, f) {
		this.listeners[t] = (this.listeners[t] || []).filter(x => x !== f);
	}
	fire(t) {
		(this.listeners[t] || []).slice().forEach(f => f());
	}
}
// desktop / Android / iPadOS 16.4+: the API
{
	const doc = new Doc({fullscreenEnabled: true, fullscreenElement: null, exitFullscreen: () => Promise.resolve()});
	const el = {requestFullscreen: () => ((doc.fullscreenElement = el), Promise.resolve())};
	const way = fullscreenWay(doc, el);
	eq('API: kind', way.kind, 'api');
	await way.request();
	eq('API: element after the request', way.element() === el, true);
	eq('API: events', way.events, {change: 'fullscreenchange', error: 'fullscreenerror'});
}
// a frame without fullscreen allowed (Chrome's webkit names are disabled too): the page's own
{
	const doc = new Doc({fullscreenEnabled: false, webkitFullscreenEnabled: false});
	const el = {requestFullscreen() {}, webkitRequestFullscreen() {}};
	eq('a frame without fullscreen allowed', fullscreenWay(doc, el).kind, 'page');
}
// iPadOS 12-16.3: the prefixed API, settled by its events
{
	const doc = new Doc({webkitFullscreenEnabled: true, webkitFullscreenElement: null});
	let asked = 0;
	const el = {
		webkitRequestFullscreen() {
			asked++;
			doc.webkitFullscreenElement = el;
			doc.fire('webkitfullscreenchange');
		},
	};
	doc.webkitExitFullscreen = () => (doc.webkitFullscreenElement = null);
	const way = fullscreenWay(doc, el);
	eq('webkit: kind', way.kind, 'webkit');
	await way.request();
	eq('webkit: requested once, element', [asked, way.element() === el], [1, true]);
	await way.exit();
	eq('webkit: exit', way.element(), null);
	const refusing = new Doc({webkitFullscreenEnabled: true});
	const el2 = {webkitRequestFullscreen: () => refusing.fire('webkitfullscreenerror')};
	let refused = false;
	await fullscreenWay(refusing, el2)
		.request()
		.catch(() => (refused = true));
	eq('webkit: a refusal rejects', refused, true);
	eq('webkit: listeners removed', [refusing.listeners.webkitfullscreenchange.length, refusing.listeners.webkitfullscreenerror.length], [0, 0]);
}
// Safari on iPhone: no requestFullscreen / webkitRequestFullscreen / fullscreenEnabled, but a fullscreenElement property
{
	const doc = new Doc({fullscreenElement: null});
	const way = fullscreenWay(doc, {});
	eq('iPhone: the page’s own', [way.kind, way.events, way.element()], ['page', null, null]);
	let rejected = false;
	await way.request().catch(() => (rejected = true));
	eq('iPhone: no request', rejected, true);
}
const mm = matches => q => ({matches: matches.includes(q)});
eq('hint: iPhone Safari', homeScreenHint({platform: 'iPhone', standalone: false}, mm([])), true);
eq('hint: iPhone web app (navigator.standalone)', homeScreenHint({platform: 'iPhone', standalone: true}, mm([])), false);
eq('hint: iPhone web app (display-mode)', homeScreenHint({platform: 'iPhone'}, mm(['(display-mode: standalone)'])), false);
eq('hint: iPad', homeScreenHint({platform: 'MacIntel', maxTouchPoints: 5}, mm([])), false);
eq('hint: desktop', homeScreenHint({platform: 'Win32'}, mm([])), false);

// a column per difficulty in the game's order across every characteristic
globalThis.document = globalThis.document || {getElementById: () => null};
const {pickerColumns} = await load('chrome/difficulties.ts');
const girl = [
	{characteristic: 'Standard', difficulties: [{difficulty: 'Hard'}, {difficulty: 'Expert'}, {difficulty: 'ExpertPlus'}]},
	{characteristic: 'Lawless', difficulties: [{difficulty: 'Expert'}, {difficulty: 'ExpertPlus'}]},
];
eq('columns: the user’s map', pickerColumns(girl), ['Hard', 'Expert', 'ExpertPlus']);
eq('columns: the game’s order whatever the sets list', pickerColumns([{characteristic: 'Lawless', difficulties: [{difficulty: 'ExpertPlus'}, {difficulty: 'Easy'}]}, {characteristic: 'Standard', difficulties: [{difficulty: 'normal'}, {difficulty: 'Expert+'}]}]), ['Easy', 'Normal', 'ExpertPlus']);
eq('columns: an unknown name after them', pickerColumns([{characteristic: 'Standard', difficulties: [{difficulty: 'Weird'}, {difficulty: 'Hard'}]}]), ['Hard', 'Weird']);
eq('columns: none', pickerColumns(null), []);

console.log(`page-ui-tests: ${passed} passed, ${failed} failed`);
if (failed) process.exit(1);
