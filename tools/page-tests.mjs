// Tests of the page's title / meta (site/src/app/chrome/info.ts pageMeta; the titles: the engine package's info_cards) on a
// stand-in document.
//   node tools/page-tests.mjs [path to the modules folder]   (default site/src/app/)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const app = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app'));

class Meta {
	constructor() {
		this.attrs = {};
	}
	setAttribute(k, v) {
		this.attrs[k] = String(v);
	}
	getAttribute(k) {
		return k in this.attrs ? this.attrs[k] : null;
	}
}
const head = {
	children: [],
	querySelector(sel) {
		const m = /^meta\[(\w+)="([^"]+)"\]$/.exec(sel);
		return m ? this.children.find(c => c.getAttribute(m[1]) === m[2]) || null : null;
	},
	appendChild(el) {
		this.children.push(el);
	},
};
globalThis.document = {title: '', head, createElement: () => new Meta(), getElementById: () => null};
globalThis.location = {hostname: 'localhost', host: 'localhost', href: 'http://localhost/'};
// no media session here: updateTitle stops after the title and the metas
globalThis.window = globalThis;

const info = await import(pathToFileURL(path.join(app, 'chrome/info.ts')).href);
const engine = await import(pathToFileURL(path.join(app, 'pkg', 'bsr_web.js')).href);
engine.initSync({module: fs.readFileSync(path.join(app, 'pkg', 'bsr_web_bg.wasm'))});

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
const metas = () => Object.fromEntries(head.children.map(c => [c.getAttribute('name') || c.getAttribute('property'), c.getAttribute('content')]));

info.pageMeta('A title', 'A description');
eq('title', document.title, 'A title');
eq('metas made', metas(), {description: 'A description', 'og:title': 'A title', 'og:description': 'A description', 'twitter:title': 'A title', 'twitter:description': 'A description'});
info.pageMeta('B', 'C');
eq('metas kept in step, not duplicated', [head.children.length, metas()['og:title'], metas().description], [5, 'B', 'C']);
info.pageMeta();
eq('start page', [document.title, metas().description], [info.DEFAULT_TITLE, 'Beat Saber replays and map previews in the browser.']);

// the chips' Info: the title and the metas once the song has a name
const title = ({song, player = null, difficulty = null, mode = null, isPreview = false}) => {
	if (song.name) {
		const t = JSON.parse(engine.info_cards(JSON.stringify({song, player, difficulty, mode, isPreview}), location.host)).title;
		info.pageMeta(t.title, t.description);
	}
	return [document.title, metas().description];
};
const song = {name: 'MOSHI', author: 'Pegboard Nerds & Tokyo Machine', mapper: 'Huh'};
eq('preview', title({song, isPreview: true, difficulty: 'ExpertPlus', mode: 'Standard'}), ['Map preview | MOSHI | Expert+ | Huh', 'Map preview of MOSHI by Pegboard Nerds & Tokyo Machine, Expert+, mapped by Huh: every note cut on its beat in Beat Saber\'s environment, in the browser.']);
eq('preview, another characteristic', title({song, isPreview: true, difficulty: 'Hard', mode: 'OneSaber'})[0], 'Map preview | MOSHI | Hard OneSaber | Huh');
eq('preview before its difficulty', title({song: {name: 'MOSHI'}, isPreview: true})[0], 'Map preview | MOSHI');
eq('replay (as before: Replay | player | song)', title({song, player: {name: 'Pandita'}, difficulty: 'ExpertPlus', mode: 'Standard'}), ['Replay | Pandita | MOSHI', "Pandita's Beat Saber replay of MOSHI by Pegboard Nerds & Tokyo Machine, Expert+, mapped by Huh."]);
eq('replay before its player', title({song: {name: 'MOSHI'}})[0], 'Replay |  | MOSHI');
document.title = 'kept';
title({song: {}});
eq('no song name: nothing changes', document.title, 'kept');

console.log(`page-tests: ${passed} passed, ${failed} failed`);
if (failed) process.exit(1);
