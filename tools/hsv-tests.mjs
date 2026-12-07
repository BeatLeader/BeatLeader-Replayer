// Tests of site/src/app/hud/hsv-config.ts (HitScoreVisualizer configs, over the engine package site/src/app/pkg), the
// engine's TmpText (TextMesh Pro's rich text layout, the editor's previews) and site/src/app/hud/hsv-edit.ts (the visual
// editor's generators, over the package site/src/app/pkg-hsvedit), against configs from the HitScoreVisualizer repository
// (github.com/ErisApps/HitScoreVisualizer, MIT, (c) 2020 Eris: Config-Documentation.md's example, the changelog's
// snippets, HsvConfigModel.Default / .Vanilla) and hand-made edge cases. Build both packages first (README).
//   node tools/hsv-tests.mjs
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {TmpText, initSync} from '../site/src/app/pkg/bsr_web.js';
import * as hsv from '../site/src/app/hud/hsv-config.ts';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const APP = path.join(HERE, '..', 'site', 'src', 'app');
// the packages' wasm from their files (the page fetches them); hsv-edit.ts's own init then finds its package ready
initSync({module: fs.readFileSync(path.join(APP, 'pkg', 'bsr_web_bg.wasm'))});
const editGlue = await import('../site/src/app/pkg-hsvedit/bsr_hsvedit_web.js');
editGlue.initSync({module: fs.readFileSync(path.join(APP, 'pkg-hsvedit', 'bsr_hsvedit_web_bg.wasm'))});
const B = await import('../site/src/app/hud/hsv-edit.ts');
let passed = 0;
let failed = 0;
function check(name, ok, detail = '') {
	if (ok) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}${detail ? ': ' + detail : ''}`);
	}
}
const eq = (name, got, want) => check(name, JSON.stringify(got) === JSON.stringify(want), `got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
const near = (name, got, want, eps = 1e-6) => check(name, Math.abs(got - want) <= eps, `got ${got}, want ${want}`);

// Config-Documentation.md's example config (HSV 3.7.4), verbatim (its tabs included)
const DOC_EXAMPLE = `{
  "majorVersion": 3,
  "minorVersion": 6,
  "patchVersion": 0,
  "displayMode": "format",
  "fixedPosition": null,
  "targetPositionOffset": null,
  "timeDependencyDecimalPrecision": 1,
  "timeDependencyDecimalOffset": 2,
  "doIntermediateUpdates": true,
  "assumeMaxPostSwing": false,
  "judgments": [
    { "threshold": 115, "text": "<size=250%><b>•", "color": [1, 1, 1, 1] },
    { "threshold": 108, "text": "<size=120%>%B%c%A", "color": [1, 1, 1, 1] },
    { "threshold": 0, "text": "<size=120%><alpha=#88>%B%c%A", "color": [1, 1, 1, 1] }
  ],
  "chainHeadJudgments":[
    { "threshold": 85, "text": "<size=250%><b>•", "color": [1, 1, 1, 1] },
    { "threshold": 78, "text": "<size=120%>%B%c", "color": [1, 1, 1, 1] },
    { "threshold": 0, "text": "<size=120%><alpha=#88>%B%c", "color": [1, 1, 1, 1] }
  ],
  "chainLinkDisplay": {
    "text": "<alpha=#66>•",
    "color": [1, 1, 1, 1]
  },
  "beforeCutAngleJudgments": [
    { "threshold": 70, "text": " " },
    { "threshold": 63, "text": "-" },
    { "threshold": 56, "text": "<color=#FFCC44>-</color>" },
    { "threshold": 0, "text": "<color=#FF0000>-</color>" }
  ],
  "accuracyJudgments": [],
  "afterCutAngleJudgments": [
    { "threshold": 30, "text": " " },
    { "threshold": 27, "text": "-" },
    { "threshold": 24, "text": "<color=#FFCC44>-</color>" },
    { "threshold": 0, "text": "<color=#FF0000>-</color>" }
  ],
  "timeDependencyJudgments": [],
  "randomizeBadCutDisplays": false,
  "badCutDisplays": [
	  { "text": "Bad Cut", "type": "WrongDirection", "color": [1, 1, 1, 1] },
	  { "text": "Bad Cut", "type": "WrongColor", "color": [1, 1, 1, 1] },
	  { "text": "Bomb", "type": "Bomb", "color": [1, 1, 1, 1] }
  ],
  "randomizeMissDisplays": true,
  "missDisplays": [
	  { "text": "MISS", "color": [1, 1, 1, 1] },
	  { "text": "MOSS", "color": [1, 1, 1, 1] },
	  { "text": "MASS", "color": [1, 1, 1, 1] },
	  { "text": "MESS", "color": [1, 1, 1, 1] }
  ]
}`;

const cut = (before, center, after, extra = {}) => ({gameplay: 'normal', before, center, after, total: before + center + after, max: 115, cutNormal: [0, 1, 0], notePosition: [0, 1, 0], cutPoint: [0, 1, 0], ...extra});

{
	const r = hsv.loadConfig(DOC_EXAMPLE);
	eq('doc example state', r.state, 'Compatible');
	eq('doc example warnings', r.warnings, []);
	const c = r.config;
	eq('doc 115', hsv.judge(c, cut(70, 15, 30)).text, '<size=250%><b>•');
	eq('doc 108 segments', hsv.judge(c, cut(65, 14, 29)).text, '<size=120%>-14-');
	eq('doc 107 (alpha judgment)', hsv.judge(c, cut(60, 13, 25)).text, '<size=120%><alpha=#88><color=#FFCC44>-</color>13<color=#FFCC44>-</color>');
	eq('doc chain head 85', hsv.judge(c, {...cut(70, 15, 0), gameplay: 'chainHead', max: 85}).text, '<size=250%><b>•');
	eq('doc chain link', hsv.judge(c, {...cut(0, 0, 0), gameplay: 'chainLink', total: 20, max: 20}).text, '<alpha=#66>•');
	// the 3.7.4 model reads timeDependence..., not "timeDependency...": ignored, the defaults stay
	eq('doc td precision default', [c.timeDependenceDecimalPrecision, c.timeDependenceDecimalOffset, c.timeDependenceJudgments], [1, 2, null]);
	eq('doc bad cut pickers', [hsv.pickDisplay(c, 'bad', true, 0, 0).text, hsv.pickDisplay(c, 'bad', false, 0, 0).text, hsv.pickDisplay(c, 'bomb', false, 5, 0).text], ['Bad Cut', 'Bad Cut', 'Bomb']);
	eq('doc miss random', hsv.pickDisplay(c, 'miss', false, 0, 0.6).text, 'MASS');
}

{
	const d = hsv.loadConfig(hsv.hsvDefaultConfig());
	eq('default state', d.state, 'Compatible');
	const c = d.config;
	eq('default 115', hsv.judge(c, cut(70, 15, 30)).text, '<size=150%><u>115</u></size>');
	eq('default 110', hsv.judge(c, cut(70, 12, 28)).text, ' + <size=120%>110</u></size><color=#ff4f4f> - </color>');
	eq('default 110 color', hsv.judge(c, cut(70, 12, 28)).color, [0, 0.5, 1, 1]);
	eq('default 108 accuracy 15', hsv.judge(c, cut(65, 15, 28)).text, '<color=#ff4f4f> - </color><u>108</u><color=#ff4f4f> - </color>');
	// fade: 75 between 50 (red, fade) and 100 (yellow)
	eq('default fade color', hsv.judge(c, cut(40, 10, 25)).color, [1, 0.5, 0, 1]);
	eq('default chain link', hsv.judge(c, {...cut(0, 0, 0), gameplay: 'chainLink', total: 20, max: 20}).text, '<alpha=#80><size=80%>20');
	const v = hsv.loadConfig(hsv.hsvVanillaConfig());
	eq('vanilla state', v.state, 'Compatible');
	eq('vanilla 103', hsv.judge(v.config, cut(60, 14, 29)).text, '<alpha=#4C>103');
	eq('vanilla 104 accuracy 15', hsv.judge(v.config, cut(60, 15, 29)).text, '<u>104');
	eq('master state', hsv.loadConfig(hsv.masterConfig()).state, 'Compatible');
}

// the changelog's snippets (3.4.0, 3.5.0, 3.6.0)
{
	const base = {majorVersion: 3, minorVersion: 7, patchVersion: 4, displayMode: 'format', judgments: [{threshold: 115, text: '%d%n%s', color: [1, 1, 1, 1]}], chainHeadJudgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}]};
	const r = hsv.loadConfig({...base, chainLinkDisplay: {text: '<alpha=#66>%s', color: [1, 1, 1, 1]}, assumeMaxPostSwing: true, badCutDisplays: [{text: '<size=600%>BOOM', type: 'Bomb', color: [1, 1, 1, 1]}], missDisplays: [{text: 'You Should Work On Your Aim', color: [0.6, 1.0, 0.7, 1.0]}], randomizeMissDisplays: false});
	eq('changelog state', r.state, 'Compatible');
	// %d: a horizontal cut (normal up) above the note's center: the arrow points down to it
	eq('%d down', hsv.judge(r.config, cut(70, 15, 30, {cutNormal: [0, 1, 0], notePosition: [0, 1, 0], cutPoint: [0, 1.05, 0]})).text, '↓\n115');
	// a vertical cut left of the note's center: the arrow points right, toward it
	eq('%d right', hsv.judge(r.config, cut(70, 15, 30, {cutNormal: [1, 0, 0], notePosition: [0.1, 1, 0], cutPoint: [0, 1, 0]})).text, '→\n115');
	eq('bomb only display', [hsv.pickDisplay(r.config, 'bomb', false, 0, 0).text, hsv.pickDisplay(r.config, 'bad', true, 0, 0)], ['<size=600%>BOOM', null]);
	eq('miss display', hsv.pickDisplay(r.config, 'miss', false, 3, 0.9).color, [0.6, 1.0, 0.7, 1.0]);
}

// A tester's config (SyncHSV_Direction, 3.3.3: %d on every judgment but the >= 114 one): the arrow comes only from the
// matched judgment's own text (fade mixes colours, never texts), so 114 / 115 have none.
{
	const sync = (fade = false) => ({
		majorVersion: 3,
		minorVersion: 3,
		patchVersion: 3,
		displayMode: 'format',
		doIntermediateUpdates: true,
		judgments: [
			{threshold: 114, text: '<size=200%>%B%c%A</size>', color: [1.0, 1.0, 1.0, 1.0], fade: false},
			{threshold: 110, text: '<size=200%>%B%c%A</size><size=110%>%d</size>', color: [0.0, 0.5686, 1.0, 1.0], fade},
			{threshold: 106, text: '<size=150%>%B%c%A</size><size=110%>%d</size>', color: [1.0, 0.7058, 0.0784, 1.0], fade},
			{threshold: 101, text: '<size=125%>%B%c%A</size><size=110%>%d</size>', color: [1.0, 0.6666, 0.0784, 1.0], fade},
			{threshold: 0, text: '<size=125%>%B%c%A</size><size=110%>%d</size>', color: [1.0, 0.0, 0.0, 1.0], fade},
		],
		beforeCutAngleJudgments: [{threshold: 71, text: '?!?!?!?!'}, {threshold: 70, text: ' '}, {threshold: 0, text: '∙'}],
		accuracyJudgments: [{threshold: 0, text: ' '}],
		afterCutAngleJudgments: [{threshold: 31, text: '?!?!?!?!'}, {threshold: 30, text: ' '}, {threshold: 0, text: '∙'}],
	});
	for (const fade of [false, true]) {
		const r = hsv.loadConfig(JSON.stringify(sync(fade)));
		check(`sync usable (fade ${fade})`, r.usable, hsv.stateDescription(r.state, r.config));
		// a horizontal cut above the note's center: ↓
		const at = (b, c, a) => hsv.judge(r.config, cut(b, c, a, {notePosition: [0, 1, 0], cutPoint: [0, 1.01, 0]}));
		eq(`sync 115 (fade ${fade})`, at(70, 15, 30).text, '<size=200%> 15 </size>');
		eq(`sync 114 (fade ${fade})`, [at(70, 14, 30).text, at(70, 15, 29).text, at(69, 15, 30).text], ['<size=200%> 14 </size>', '<size=200%> 15∙</size>', '<size=200%>∙15 </size>']);
		eq(`sync 114 white (fade ${fade})`, at(70, 15, 29).color, [1, 1, 1, 1]);
		eq(`sync 113 (fade ${fade})`, at(70, 13, 30).text, '<size=200%> 13 </size><size=110%>↓</size>');
		eq(`sync 110 (fade ${fade})`, at(70, 10, 30).text, '<size=200%> 10 </size><size=110%>↓</size>');
		eq(`sync 109 (fade ${fade})`, at(70, 9, 30).text, '<size=150%> 9 </size><size=110%>↓</size>');
		eq(`sync 101 / 100 (fade ${fade})`, [at(70, 1, 30).text, at(70, 0, 30).text], ['<size=125%> 1 </size><size=110%>↓</size>', '<size=125%> 0 </size><size=110%>↓</size>']);
		let wrong = 0;
		for (let b = 0; b <= 70; b++) for (let c = 0; c <= 15; c++) for (let a = 0; a <= 30; a++) if (/[←-↓↖-↙]/.test(at(b, c, a).text) !== b + c + a < 114) wrong++;
		eq(`sync arrow iff < 114 (fade ${fade})`, wrong, 0);
	}
	// fade: 112 blends 110's blue toward 114's white by InverseLerp(110, 114, 112), its text stays 110's
	const f = hsv.loadConfig(JSON.stringify(sync(true))).config;
	const j = hsv.judge(f, cut(70, 12, 30));
	// the cut point on the note's center: dot 0 is not > 0, so CalculateOffDirection turns Down into Up
	eq('sync fade 112 text', j.text, '<size=200%> 12 </size><size=110%>↑</size>');
	check('sync fade 112 color', Math.abs(j.color[0] - 0.5) < 1e-6 && Math.abs(j.color[1] - (0.5686 + 1) / 2) < 1e-6 && j.color[2] === 1, JSON.stringify(j.color));
}

{
	const c = hsv.loadConfig({majorVersion: 3, minorVersion: 7, patchVersion: 0, displayMode: 'format', timeDependenceDecimalPrecision: 2, timeDependenceDecimalOffset: 1, judgments: [{threshold: 0, text: '%b|%c|%a|%t|%s|%p%%|%x|%T%n%', color: [1, 1, 1, 1]}], chainHeadJudgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}], timeDependenceJudgments: [{threshold: 0.5, text: 'late %t'}, {threshold: 0, text: 'ok'}]}).config;
	eq('tokens', hsv.judge(c, cut(60, 10, 20, {cutNormal: [0, 0.8, 0.6]})).text, '60|10|20|6.00|90|78%|%x|late 6.00\n% ');
	eq('tokens td low', hsv.judge(c, cut(60, 10, 20, {cutNormal: [0, 1, 0.123]})).text, '60|10|20|1.23|90|78%|%x|ok\n% ');
	const mode = m => hsv.judge(hsv.loadConfig({majorVersion: 3, minorVersion: 7, patchVersion: 0, displayMode: m, judgments: [{threshold: 0, text: 'Nice %s', color: [1, 1, 1, 1]}], chainHeadJudgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}]}).config, cut(70, 15, 30)).text;
	eq('mode numeric', mode('numeric'), '115');
	eq('mode textOnly', mode('textOnly'), 'Nice %s');
	eq('mode scoreOnTop', mode('scoreOnTop'), '115\nNice %s\n');
	eq('mode none (missing)', mode(undefined), 'Nice %s\n115\n');
	eq('mode directions', mode('Directions'), 'Nice %s\n↑\n');
	eq('mode number value', mode(3), '115');
	// %p of 115 rounds as .NET's "0" format (away from zero at .5)
	const p = hsv.loadConfig({majorVersion: 3, minorVersion: 7, patchVersion: 0, displayMode: 'format', judgments: [{threshold: 0, text: '%p', color: [1, 1, 1, 1]}], chainHeadJudgments: [{threshold: 0, text: '%p', color: [1, 1, 1, 1]}]}).config;
	eq('%p', [hsv.judge(p, cut(50, 7, 0)).text, hsv.judge(p, {...cut(0, 0, 0), max: 0, total: 0}).text], ['50', 'NaN']);
}

// Newtonsoft's tolerance and HSV's converters
{
	const r = hsv.loadConfig(`{
	  // a comment
	  "MajorVersion": "3", "MINORVERSION": 7, "patchversion": 0, "DisplayMode": "FORMAT",
	  "Judgments": [{"Threshold": 0, "Text": "%s", "Color": "[1, 0.5, 0, 1]",},],
	  "chainHeadJudgments": [{"threshold": 0, "text": "%s", "color": [1, 1, 1]}],
	  /* block */ "fixedPosition": {"x": 1, "Y": 2}
	}`);
	eq('lenient state', r.state, 'Compatible');
	eq('string color', r.config.judgments[0].color, [1, 0.5, 0, 1]);
	eq('3-component color = transparent black', r.config.chainHeadJudgments[0].color, [0, 0, 0, 0]);
	eq('vector', r.config.fixedPosition, [1, 2, 0]);
	eq('negative color', hsv.readColor([-1, 1, 1, 1]), [0, 0, 0, 0]);
	eq('tiny color (1E-06)', hsv.readColor([0.000001, 1, 1, 1]), [0, 0, 0, 0]);
	eq('big color', hsv.readColor([2, 1, 0.25, 1]), [2, 1, 0.25, 1]);
	eq('broken json', hsv.loadConfig('{"majorVersion": 3,').state, 'Broken');
	eq('broken type', hsv.loadConfig({majorVersion: 3, minorVersion: 7, patchVersion: 0, displayMode: 'sideways', judgments: [], chainHeadJudgments: []}).state, 'Broken');
	eq('broken threshold', hsv.loadConfig({majorVersion: 3, minorVersion: 7, patchVersion: 0, judgments: [{threshold: 1.5, text: '', color: [1, 1, 1, 1]}], chainHeadJudgments: []}).state, 'Broken');
	eq('array root', hsv.loadConfig('[]').state, 'Broken');
}

{
	const j = [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}];
	eq('newer', hsv.loadConfig({majorVersion: 3, minorVersion: 7, patchVersion: 5, judgments: j, chainHeadJudgments: j}).state, 'NewerVersion');
	eq('newer major', hsv.loadConfig({majorVersion: 4, minorVersion: 0, patchVersion: 0, judgments: j, chainHeadJudgments: j}).state, 'NewerVersion');
	eq('missing version', hsv.loadConfig({judgments: j, chainHeadJudgments: j}).state, 'Incompatible');
	eq('too old', hsv.loadConfig({majorVersion: 1, minorVersion: 9, patchVersion: 0, judgments: j}).state, 'Incompatible');
	eq('0.0.0 text', hsv.stateDescription('Incompatible', {majorVersion: 0, minorVersion: 0, patchVersion: 0}), 'Config version is missing or set as 0.0.0');
	// 3.4.0 without chain head judgments, judgments unsorted: migration 3.4.0 adds the default, 3.6.0 sorts
	const m = hsv.loadConfig({majorVersion: 3, minorVersion: 4, patchVersion: 0, displayMode: 'format', judgments: [{threshold: 50, text: 'a', color: [1, 1, 1, 1]}, {threshold: 110, text: 'b', color: [1, 1, 1, 1]}]});
	eq('migrated state', [m.state, m.migrated, m.from], ['Compatible', true, '3.4.0']);
	eq('migrated judgments', m.config.judgments.map(x => x.threshold), [110, 50]);
	eq('migrated chain head', m.config.chainHeadJudgments, [{threshold: 0, text: '%s', color: [1, 1, 1, 1], fade: false}]);
	eq('migrated version', [m.config.majorVersion, m.config.minorVersion, m.config.patchVersion], [3, 7, 4]);
	// 3.2.0's fixed position
	const f = hsv.loadConfig({majorVersion: 3, minorVersion: 1, patchVersion: 0, useFixedPos: true, fixedPosX: 0, fixedPosY: 2, fixedPosZ: 5, judgments: j, chainHeadJudgments: j});
	eq('fixed position migration', f.config.fixedPosition, [0, 2, 5]);
	// 2.1.0: only the 110 judgment survives, as 115; accuracy 10 -> 15
	const o = hsv.loadConfig({majorVersion: 2, minorVersion: 0, patchVersion: 5, judgments: [{threshold: 110, text: 'top', color: [1, 1, 1, 1]}, {threshold: 0, text: 'x', color: [1, 1, 1, 1]}], accuracyJudgments: [{threshold: 10, text: 'acc'}]});
	eq('2.1.0 migration', [o.config.judgments.map(x => [x.threshold, x.text]), o.config.accuracyJudgments, o.config.doIntermediateUpdates], [[[115, 'top']], [{threshold: 15, text: 'acc'}], true]);
}

{
	const ok = {threshold: 0, text: '%s', color: [1, 1, 1, 1]};
	const base = {majorVersion: 3, minorVersion: 7, patchVersion: 0, chainHeadJudgments: [ok]};
	const st = extra => hsv.loadConfig({...base, ...extra});
	eq('no judgments', st({judgments: []}).state, 'ValidationFailed');
	eq('unordered', st({judgments: [ok, {...ok, threshold: 10}]}).state, 'ValidationFailed');
	eq('duplicate', st({judgments: [{...ok, threshold: 10}, {...ok, threshold: 10}]}).state, 'ValidationFailed');
	eq('first fade', st({judgments: [{...ok, fade: true}]}).state, 'ValidationFailed');
	eq('segments unordered', st({judgments: [ok], beforeCutAngleJudgments: [{threshold: 0, text: ''}, {threshold: 70, text: ''}]}).state, 'ValidationFailed');
	eq('one segment ok', st({judgments: [ok], afterCutAngleJudgments: [{threshold: 0, text: ''}]}).state, 'Compatible');
	eq('td precision', st({judgments: [ok], timeDependenceDecimalPrecision: 100}).state, 'ValidationFailed');
	eq('td offset', st({judgments: [ok], timeDependenceDecimalOffset: 39}).state, 'ValidationFailed');
	eq('td duplicate', st({judgments: [ok], timeDependenceJudgments: [{threshold: 0.5, text: ''}, {threshold: 0.5, text: ''}]}).state, 'ValidationFailed');
	eq('missing judgments', st({}).state, 'Broken');
}

{
	const r = hsv.loadConfig(DOC_EXAMPLE);
	const again = hsv.loadConfig(JSON.stringify(hsv.writeConfig(r.config)));
	eq('round trip', hsv.writeConfig(again.config), hsv.writeConfig(r.config));
	eq('written display mode', hsv.writeConfig(r.config).displayMode, 'Format');
}

// TextMesh Pro layout with the game's font (the flying score's text; crates/bsr-shell-hud's tests match it to the old
// JS bit for bit): quads of 18 floats, corners TL, BL, TR, BR, uv, bold, rgb (NaN: the component's), alpha, solid
{
	const font = new TmpText(fs.readFileSync(path.join(HERE, '..', 'web', 'assets', 'hitscores', 'teko-medium-sdf.json'), 'utf8'));
	const quads = (text, {richText = true, style = 2} = {}) => {
		const q = font.quads(text, false, richText, style);
		const out = [];
		for (let i = 0; i < q.length; i += 18) {
			const f = q.slice(i, i + 18);
			out.push({tl: [f[0], f[1]], bl: [f[2], f[3]], tr: [f[4], f[5]], uv: Array.from(f.slice(8, 12)), bold: f[12] === 1, color: Number.isNaN(f[13]) ? null : Array.from(f.slice(13, 16)), alpha: Number.isNaN(f[16]) ? null : f[16], solid: f[17] === 1});
		}
		return out;
	};
	const q = quads('115');
	eq('115 quads', q.length, 3);
	// centered on x = -0.01 (the advances; the quads add bearings and padding)
	near('115 centered', (q[0].tl[0] + q[2].tr[0]) / 2, -0.01, 0.025);
	// capline: the caps' middle near y 0 (cap height 57 of 89 at 2.2 → 0.1409 m)
	near('capline', (Math.max(q[0].tl[1], q[1].tl[1]) + Math.min(q[0].bl[1], q[1].bl[1])) / 2, 0, 0.02);
	const big = quads('<size=200%>1</size>1');
	near('size 200%', (big[0].tr[0] - big[0].tl[0]) / (big[1].tr[0] - big[1].tl[0]), 2, 0.02);
	eq('colors', quads('<color=#ff000080>A</color><alpha=#40>B<#00f>C').map(c => [c.color, c.alpha]), [[[255, 0, 0], 128], [null, 64], [[0, 0, 255], 255]]);
	eq('unknown tag literal', quads('<foo>1').length, quads('<foo>1', {richText: false}).length);
	eq('no rich text', quads('<b>1', {richText: false}).length, 4);
	eq('bullet is a space', quads('•').length, 0);
	const lines = quads('1<br>2\n3');
	eq('line breaks', lines.length, 3);
	check('lines go down', lines[1].tl[1] < lines[0].tl[1] && lines[2].tl[1] < lines[1].tl[1]);
	eq('underline = 3 slices + 2 glyphs', quads('<u>11</u>').length, 5);
	eq('bold flag', quads('<b>1</b>1').map(b => b.bold), [true, false]);
	const mark = quads('<mark=#ffff0080>1</mark>');
	eq('mark solid first', [mark[0].solid, mark[0].alpha], [true, 128]);
	eq('case tags', quads('<uppercase>ab</uppercase><lowercase>CD</lowercase>').map(g => g.uv), quads('ABcd').map(g => g.uv));
	const ital = quads('<i>1</i>', {style: 0});
	check('italic shear', ital[0].tl[0] > ital[0].bl[0], 'the top leans right');
	// the emoji has no glyph: a space
	eq('tags after astral characters', quads('😀<b>1</b>😀😀<size=50%>2<br>3').map(g => g.bold), [true, false, false]);
	eq('tags after astral characters: bold', quads('😀<b>1</b>1').map(g => g.bold), [true, false]);
}

// The visual editor's generators (hsv-edit.ts): what they write is HSV JSON that loads, validates and judges.
{
	const texts = new Set(['', '%', '%%', '100%', '%s%', '50% off', '%%%s', '<b', 'a<b>c<', '<<b>>', '<size=150%><u>%s</u></size>', '\n', '%n%t%%', '•', '<alpha=#4C>%C%s', '<color=#ff4f4f> - </color>', '%x%', '<' + 'x'.repeat(130) + '>']);
	const configs = [hsv.hsvDefaultConfig(), hsv.hsvVanillaConfig(), hsv.masterConfig(), JSON.parse(DOC_EXAMPLE)];
	for (const c of configs) {
		for (const k of ['judgments', 'chainHeadJudgments', 'beforeCutAngleJudgments', 'accuracyJudgments', 'afterCutAngleJudgments', 'timeDependenceJudgments', 'badCutDisplays', 'missDisplays']) for (const x of c[k] || []) texts.add(x.text);
		if (c.chainLinkDisplay) texts.add(c.chainLinkDisplay.text);
	}
	let trips = 0;
	for (const t of texts) {
		for (const ctx of ['format', 'td', 'plain']) {
			const back = B.serialize(B.parse(t, ctx), ctx);
			check(`round trip ${ctx} ${JSON.stringify(t)}`, back === t, `got ${JSON.stringify(back)}`);
			trips++;
		}
	}
	check('round trips counted', trips >= 3 * 30, `${trips}`);
	eq('parse format', B.parse('<size=150%>%s 100%%%n', 'format'), [{k: 'tag', v: '<size=150%>'}, {k: 'tok', v: 's'}, {k: 'text', v: ' 100'}, {k: 'tok', v: '%'}, {k: 'tok', v: 'n'}]);
	eq('parse plain keeps %', B.parse('50%<b>', 'plain'), [{k: 'text', v: '50%'}, {k: 'tag', v: '<b>'}]);
	const built = [{k: 'tag', v: '<size=150%>'}, {k: 'tok', v: 's'}, {k: 'text', v: ' 100% '}, {k: 'tok', v: 'n'}, {k: 'tok', v: 'B'}];
	const s = B.serialize(built, 'format');
	eq('built string', s, '<size=150%>%s 100%% %n%B');
	eq('built parses back', B.parse(s, 'format'), [{k: 'tag', v: '<size=150%>'}, {k: 'tok', v: 's'}, {k: 'text', v: ' 100'}, {k: 'tok', v: '%'}, {k: 'text', v: ' '}, {k: 'tok', v: 'n'}, {k: 'tok', v: 'B'}]);
	eq('built parses to the same string', B.serialize(B.parse(s, 'format'), 'format'), s);
	{
		const json = hsv.writeConfig(hsv.loadConfig(hsv.hsvDefaultConfig()).config);
		json.judgments[0].text = s;
		const r = hsv.loadConfig(JSON.stringify(json));
		check('built config usable', r.usable, hsv.stateDescription(r.state, r.config));
		eq('built judged', hsv.judge(r.config, B.sampleDetails({before: 70, center: 15, after: 30})).text, '<size=150%>115 100% \n + ');
	}
	eq('td string', B.serialize([{k: 'tok', v: 't'}, {k: 'text', v: '% late'}], 'td'), '%t%% late');
	eq('plain string', B.serialize([{k: 'text', v: '50%'}, {k: 'text', v: '\n'}, {k: 'tag', v: '<b>'}], 'plain'), '50%\n<b>');
	eq('tokens', B.TOKENS.map(t => t.letter).join(''), 'sbcaptBCATdn%');
	eq('labels', B.labels(B.parse('<size=150%><u>%s</u><alpha=#80>%B%q', 'format')), ['Size 150%', 'Underline', 'total score', 'end underline', 'Transparency 50%', 'before-cut judgment', '%q']);
	const one = B.parse('%s', 'format');
	const bold = B.applyStyle(one, 0, 0, 'b', true);
	eq('bold', B.serialize(bold, 'format'), '<b>%s</b>');
	check('wrapped by bold', B.wrappedBy(bold, 1, 1, 'b') && !B.wrappedBy(bold, 1, 1, 'i'));
	eq('bold off', B.serialize(B.applyStyle(bold, 1, 1, 'b', null), 'format'), '%s');
	const sized = B.applyStyle(B.parse('<size=150%>%s</size>', 'format'), 1, 1, 'size', 200);
	eq('size re-valued', B.serialize(sized, 'format'), '<size=200%>%s</size>');
	eq('color', B.serialize(B.applyStyle(one, 0, 0, 'color', '#ff0000'), 'format'), '<color=#ff0000>%s</color>');
	const alpha = B.applyStyle(B.parse('%s!', 'format'), 0, 0, 'alpha', '80');
	eq('alpha', B.serialize(alpha, 'format'), '<alpha=#80>%s<alpha=#FF>!');
	eq('alpha off', B.serialize(B.applyStyle(alpha, 1, 1, 'alpha', null), 'format'), '%s!');
	eq('nested styles', B.serialize(B.applyStyle(bold, 1, 1, 'size', 80), 'format'), '<b><size=80%>%s</size></b>');
	eq('size at', B.sizeAt(B.parse('<b><size=80%>%s</size></b>', 'format'), 2), '80%');
	eq('remove a tag takes its partner', B.serialize(B.removeItem(B.parse('<b>%s</b>x', 'format'), 2), 'format'), '%sx');
	eq('remove an open tag', B.serialize(B.removeItem(B.parse('<u>%s', 'format'), 0), 'format'), '%s');
	eq('insert', B.serialize(B.insertItem(one, 1, {k: 'tok', v: 'd'}), 'format'), '%s%d');
	// every style the builder writes is a tag TextMesh Pro takes: one glyph quad, plus an underline's / strikethrough's
	// three slices or a highlight's solid quad
	const font = new TmpText(fs.readFileSync(path.join(HERE, '..', 'web', 'assets', 'hitscores', 'teko-medium-sdf.json'), 'utf8'));
	for (const [style, value] of [['size', 150], ['color', '#ff0000'], ['alpha', '80'], ['b', true], ['i', true], ['u', true], ['s', true], ['sup', true], ['sub', true], ['mark', '#ffff0080'], ['uppercase', true], ['lowercase', true]]) {
		const styled = B.serialize(B.applyStyle(B.parse('1', 'format'), 0, 0, style, value), 'format');
		const extra = style === 'u' || style === 's' ? 3 : style === 'mark' ? 1 : 0;
		eq(`tag ${style} is markup`, font.quads(styled, false, true, 0).length / 18, 1 + extra);
	}
	const def =hsv.hsvDefaultConfig().judgments;
	eq('regions', B.regions(def, 115).map(r => [r.index, r.from, r.to]), [[5, 0, 50], [4, 50, 100], [3, 100, 105], [2, 105, 110], [1, 110, 115], [0, 115, 116]]);
	eq('region at', [B.regionAt(def, 112), B.regionAt(def, 115), B.regionAt(def, -3)], [1, 0, -1]);
	eq('split', B.splitRegion(def, 1, 112).map(j => j.threshold), [115, 112, 110, 105, 100, 50, 0]);
	eq('split outside', B.splitRegion(def, 1, 115).map(j => j.threshold), def.map(j => j.threshold));
	eq('move clamps up', B.moveThreshold(def, 2, 200, 1)[2].threshold, 109);
	eq('move clamps down', B.moveThreshold(def, 2, -5, 1)[2].threshold, 101);
	eq('remove top: the next loses its fade', B.removeRegion([{threshold: 115, text: '', color: [1, 1, 1, 1]}, {threshold: 100, text: '', color: [1, 1, 1, 1], fade: true}], 0), [{threshold: 100, text: '', color: [1, 1, 1, 1], fade: false}]);
	const td = B.moveThreshold(B.splitRegion([{threshold: 0, text: 'a'}], 0, 0.5), 0, 0.3333, 0.01);
	eq('time dependency steps', td.map(x => x.threshold), [0.33, 0]);
	let seed = 12345;
	const rand = () => ((seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) / 4294967296);
	let edits = 0;
	let invalid = 0;
	for (let n = 0; n < 300; n++) {
		const json = hsv.writeConfig(hsv.loadConfig(hsv.hsvDefaultConfig()).config);
		json.timeDependenceJudgments = [{threshold: 0, text: '%t'}];
		for (const [key, max, step] of [['judgments', 115, 1], ['chainHeadJudgments', 85, 1], ['beforeCutAngleJudgments', 70, 1], ['accuracyJudgments', 15, 1], ['afterCutAngleJudgments', 30, 1], ['timeDependenceJudgments', 1, 0.01]]) {
			for (let k = 0; k < 6; k++) {
				const list = json[key];
				const i = Math.floor(rand() * list.length);
				const v = step >= 1 ? Math.round(rand() * max) : Math.round(rand() * 100) / 100;
				const op = rand();
				if (op < 0.45) json[key] = B.splitRegion(list, i, v);
				else if (op < 0.85) json[key] = B.moveThreshold(list, i, v, step);
				else if (list.length > 1) json[key] = B.removeRegion(list, i);
				if (key === 'judgments' && rand() < 0.3) json[key][Math.floor(rand() * json[key].length)].fade = true;
				if (json[key][0].fade) json[key][0].fade = false;
				edits++;
			}
		}
		const r = hsv.loadConfig(JSON.stringify(json));
		if (!r.usable || B.explain(json).length) {
			invalid++;
			if (invalid < 3) console.log('invalid after edits', r.warnings, B.explain(json).map(p => p.message));
		}
	}
	eq(`random region edits (${edits}) stay valid`, invalid, 0);
	let broken = hsv.writeConfig(hsv.loadConfig(hsv.hsvDefaultConfig()).config);
	broken.judgments = [{threshold: 50, text: '%s', color: [1, 0, 0, 1], fade: true}, {threshold: 100, text: '%s', color: [1, 1, 1, 1]}, {threshold: 100, text: 'x', color: [1, 1, 1, 1]}];
	delete broken.chainHeadJudgments;
	broken.beforeCutAngleJudgments = [{threshold: 0, text: '-'}, {threshold: 70, text: '+'}];
	broken.timeDependenceDecimalPrecision = 120;
	broken.timeDependenceDecimalOffset = 40;
	check('broken is not usable', !hsv.loadConfig(JSON.stringify(broken)).usable);
	const problems = B.explain(broken);
	eq('problems found', problems.map(p => p.list), ['judgments', 'judgments', 'chainHeadJudgments', 'beforeCutAngleJudgments', 'timing', 'timing']);
	check('problems are plain words', problems.every(p => /^[A-Z]/.test(p.message) && !/threshold|judgments/.test(p.message)), problems.map(p => p.message).join(' | '));
	for (let k = 0; k < 10 && B.explain(broken).length; k++) broken = B.applyFix(broken, 0);
	eq('fixed: no problems', B.explain(broken).map(p => p.message), []);
	check('fixed: usable', hsv.loadConfig(JSON.stringify(broken)).usable, hsv.loadConfig(JSON.stringify(broken)).warnings.join('; '));
	eq('empty judgments explained', B.explain({...hsv.writeConfig(hsv.loadConfig(hsv.hsvDefaultConfig()).config), judgments: []}).map(p => p.label), ['Add one']);
	eq('coverage', [B.coverage([{threshold: 100}, {threshold: 20}], 0, true), B.coverage([{threshold: 0}], 0, true)], ['Scores below 20 have no region: they show the plain number in white.', null]);
	let samplesOk = true;
	for (let t = 0; t <= 115; t++) {
		const d = B.sampleAt(t);
		if (d.before + d.center + d.after !== t || d.total !== t || d.before > 70 || d.center > 15 || d.after > 30 || d.before < 0) samplesOk = false;
	}
	for (let t = 0; t <= 85; t++) {
		const d = B.sampleAt(t, 'chainHead');
		if (d.before + d.center !== t || d.after !== 0 || d.before > 70 || d.center > 15) samplesOk = false;
	}
	check('samples add up', samplesOk);
	eq('sample strip totals', B.SAMPLE_CUTS.map(c => c.before + c.center + c.after), [115, 113, 110, 106, 100, 90, 70]);
	const odd = {MajorVersion: 3, minorversion: 7, PatchVersion: 4, DisplayMode: 'format', Judgments: [{Threshold: 0, TEXT: '%s', Color: [1, 0, 0, 1]}], chainheadjudgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}], FixedPosition: {X: 1, y: 2, Z: 3}};
	const before = hsv.writeConfig(hsv.loadConfig(JSON.parse(JSON.stringify(odd))).config);
	const renamed = B.canonicalKeys(odd);
	eq('keys renamed', renamed.renamed, 12);
	eq('canonical keys', Object.keys(renamed.config).sort(), ['chainHeadJudgments', 'displayMode', 'fixedPosition', 'judgments', 'majorVersion', 'minorVersion', 'patchVersion']);
	eq('same config after renaming', hsv.writeConfig(hsv.loadConfig(renamed.config).config), before);
	for (const p of B.startPoints({name: 'Mine', json: hsv.writeConfig(hsv.loadConfig(hsv.hsvDefaultConfig()).config)})) {
		const j = p.json;
		const r = hsv.loadConfig(JSON.stringify(j));
		check(`start point ${p.id} usable`, r.usable, hsv.stateDescription(r.state, r.config));
		eq(`start point ${p.id} as HSV writes it`, hsv.writeConfig(r.config), j);
	}
	eq('start points', B.startPoints(null).map(p => p.id), ['hsv-default', 'hsv-vanilla', 'master', 'blank']);
}

// the startup graph (boot.ts, early.ts, main.ts and their static imports) leaves the editor's model and its package out:
// they load with the editor, an import, an export or a shared link
{
	const graph = new Set();
	const visit = file => {
		if (graph.has(file) || !/\.(js|ts)$/.test(file) || !fs.existsSync(path.join(APP, file))) return;
		graph.add(file);
		const text = fs.readFileSync(path.join(APP, file), 'utf8');
		// type-only imports are erased
		for (const m of text.matchAll(/^\s*(?:import|export)\b(?!\s+type\b)[^'"();]*?\bfrom\s*['"](\.[^'"]+)['"]|^\s*import\s*['"](\.[^'"]+)['"]/gm)) visit(path.posix.join(path.posix.dirname(file), m[1] || m[2]));
	};
	['boot.ts', 'early.ts', 'main.ts'].forEach(visit);
	eq('the startup graph holds the configs', ['hud/hit-score-configs.svelte.ts', 'hud/hsv-config.ts'].map(f => graph.has(f)), [true, true]);
	eq('the startup graph leaves the editor out', [...graph].filter(f => f === 'hud/hsv-edit.ts' || f.startsWith('pkg-hsvedit/') || f.includes('hitscores/editor/')), []);
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
