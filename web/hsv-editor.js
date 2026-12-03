// The Hit scores tab's visual config editor: score regions as bars over the current replay's cuts, a text builder of
// plain-named chips, previews drawn with the scene's own text layout, the problems in plain words with a fix. Every
// control writes HSV's own fields (hsv-builder.js) into the config's JSON.
// HitScoreVisualizer: github.com/ErisApps/HitScoreVisualizer (MIT, (c) 2020 Eris).

import * as hsv from './hsv-config.js';
import * as B from './hsv-builder.js';
import {drawSprite, drawText, loadPreviewFont} from './hsv-render2d.js';
import {HSV_TEXT, REC, SCORE_TEXT, decode} from './hit-scores.js';

const el = (tag, attrs = {}, ...children) => {
	const e = document.createElement(tag);
	for (const [k, v] of Object.entries(attrs)) {
		if (k === 'class') e.className = v;
		else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
		else if (v === true) e.setAttribute(k, '');
		else if (v !== false && v !== null && v !== undefined) e.setAttribute(k, v);
	}
	for (const c of children.flat()) if (c !== null && c !== undefined && c !== false) e.append(c.nodeType ? c : String(c));
	return e;
};
const clamp01 = v => Math.min(1, Math.max(0, v));
const toHex = c => '#' + [0, 1, 2].map(i => Math.round(clamp01(c[i] || 0) * 255).toString(16).padStart(2, '0')).join('');
const fromHex = h => [1, 3, 5].map(i => Math.round((parseInt(h.slice(i, i + 2), 16) / 255) * 1000) / 1000);
const css = c => `rgb(${Math.round(clamp01(c[0]) * 255)},${Math.round(clamp01(c[1]) * 255)},${Math.round(clamp01(c[2]) * 255)})`;
// the effects take the colour's rgb; the fade replaces its 4th value (FlyingScoreEffect / FlyingTextEffect)
const opaque = c => [c[0], c[1], c[2], 1];
const DPR = Math.min(2, Math.max(1, (typeof window !== 'undefined' && window.devicePixelRatio) || 1));
const BG = '#0b0b12';

// value: the cut field a list reads; cuts: the gameplays its histogram counts; ctx: its texts' context
const LISTS = {
	judgments: {title: 'Score regions', min: 0, max: 115, step: 1, colored: true, value: 'total', cuts: ['normal'], hint: 'The cut score of notes (0-115)'},
	chainHeadJudgments: {title: 'Chain head regions', min: 0, max: 85, step: 1, colored: true, value: 'total', cuts: ['chainHead'], gameplay: 'chainHead', hint: 'The cut score of chain heads (0-85: no after-cut part)'},
	beforeCutAngleJudgments: {title: 'Before-cut regions', min: 0, max: 70, step: 1, value: 'before', cuts: ['normal', 'chainHead'], token: 'B', hint: 'What the “before-cut judgment” part shows, by the before-cut points (0-70)'},
	accuracyJudgments: {title: 'Center regions', min: 0, max: 15, step: 1, value: 'center', cuts: ['normal', 'chainHead'], token: 'C', hint: 'What the “center judgment” part shows, by the center points (0-15)'},
	afterCutAngleJudgments: {title: 'After-cut regions', min: 0, max: 30, step: 1, value: 'after', cuts: ['normal'], token: 'A', hint: 'What the “after-cut judgment” part shows, by the after-cut points (0-30)'},
	timeDependenceJudgments: {title: 'Time dependency regions', min: 0, max: 1, step: 0.01, value: 'td', cuts: ['normal', 'chainHead'], token: 'T', ctx: 'td', hint: 'What the “time dependency judgment” part shows: 0 = the cut’s timing did not matter, 1 = it mattered most'},
};

// [HSV's name, plain name, description]
const MODES = [
	['Format', 'Your format', 'Your text with its parts (score, points, judgments) filled in'],
	['None', 'Text, then score', 'Your text as written, the score under it'],
	['ScoreOnTop', 'Score, then text', 'The score, your text as written under it'],
	['TextOnly', 'Text only', 'Your text as written, no score'],
	['Numeric', 'Score only', 'Only the score, in the region’s color'],
	['Directions', 'Text and arrow', 'Your text and an arrow toward the note’s center'],
];

// UI state across re-renders, per config id
const states = new Map();
function stateOf(id) {
	if (!states.has(id)) states.set(id, {tab: 'scores', regions: {}, sel: {}, zoom: {}});
	return states.get(id);
}

let assets = null;
let assetsLoading = null;
function withAssets(fn) {
	if (assets) return fn(assets);
	if (!assetsLoading) assetsLoading = loadPreviewFont().then(a => (assets = a));
	assetsLoading.then(fn).catch(() => {});
}

let stats = null;
let statsKey = null;
let statsRunning = false;
let statsWaiter = null;

// The replay's good cuts and miss / bad-cut / bomb counts, gathered in 10 s windows over animation frames:
// {state: 'none' | 'pending' | 'ready', cuts, misses, bad, bombs}. `onReady` runs once they are in.
export function replayStats(player, onReady) {
	let tl = null;
	try {
		tl = player && player.timeline ? JSON.parse(player.timeline()) : null;
	} catch (e) {
		tl = null;
	}
	if (!tl || !Array.isArray(tl.accuracy) || !tl.accuracy.length) return {state: 'none'};
	const first = tl.accuracy[0][0];
	const last = tl.accuracy[tl.accuracy.length - 1][0];
	const key = `${tl.accuracy.length}|${first}|${last}|${tl.frames}`;
	if (key === statsKey && stats) return {state: 'ready', ...stats};
	statsWaiter = onReady || null;
	if (key === statsKey && statsRunning) return {state: 'pending'};
	statsKey = key;
	stats = null;
	statsRunning = true;
	const acc = {cuts: [], misses: 0, bad: 0, bombs: 0};
	const seen = new Set();
	const end = last + 3;
	let T = first - 2;
	const step = () => {
		if (statsKey !== key) return;
		let recs;
		try {
			recs = player.hit_scores(T + 10, 10);
		} catch (e) {
			statsRunning = false;
			return;
		}
		// the guarded player answers undefined once the device is lost or the engine panicked
		if (!recs) {
			statsRunning = false;
			return;
		}
		const n = Math.floor(recs.length / REC);
		for (let k = 0; k < n; k++) {
			const r = decode(recs, k);
			if (seen.has(r.event)) continue;
			seen.add(r.event);
			if (r.kind === 'good') {
				acc.cuts.push({gameplay: r.gameplay, total: r.before + r.center + r.afterFinal + r.definition[5], before: r.before, center: r.center, after: r.afterFinal, td: Math.abs(r.cutNormal[2])});
			} else if (r.kind === 'miss') acc.misses++;
			else if (r.kind === 'bad') acc.bad++;
			else if (r.kind === 'bomb') acc.bombs++;
		}
		T += 10;
		if (T <= end) {
			requestAnimationFrame(step);
			return;
		}
		stats = acc;
		statsRunning = false;
		const f = statsWaiter;
		statsWaiter = null;
		if (f) f();
	};
	requestAnimationFrame(step);
	return {state: 'pending'};
}

// ctx: {id, json (edited in place), ro, commit(), rerender(), player, italics, advanced(box, refresh)}
export function renderVisualEditor(box, ctx) {
	const st = stateOf(ctx.id);
	const json = ctx.json;
	if (!ctx.ro) B.canonicalKeys(json);
	const live = {refresh: () => {}};
	const E = {
		json,
		ro: ctx.ro,
		st,
		id: ctx.id,
		italics: ctx.italics,
		commit: () => (ctx.commit(), live.refresh()),
		rerender: () => ctx.rerender(),
		stats: replayStats(ctx.player, () => box.isConnected && ctx.rerender()),
	};
	box.textContent = '';
	const problems = el('div', {class: 'hsvProblems', role: 'status'});
	const strip = el('div', {class: 'hsvStrip'});
	live.refresh = () => {
		renderProblems(problems, E);
		renderStrip(strip, E);
	};
	box.append(
		problems,
		el('div', {class: 'hsvStripHead'}, 'Preview', el('span', {class: 'hsvFaint'}, ctx.ro ? ' sample hit scores' : ' sample hit scores (paused, the scene shows your changes too)')),
		strip
	);
	const tabs = [
		['scores', 'Scores'],
		['chains', 'Chains'],
		['parts', 'Score parts'],
		['misses', 'Misses'],
		['position', 'Position'],
		['advanced', 'Advanced'],
	];
	const body = el('div', {class: 'hsvTabBody'});
	box.append(el('div', {class: 'segmented hsvTabs', role: 'tablist'}, ...tabs.map(([k, name]) => el('button', {class: st.tab === k ? 'active' : '', role: 'tab', 'aria-selected': st.tab === k ? 'true' : 'false', onclick: () => ((st.tab = k), E.rerender())}, name))), body);
	if (st.tab === 'scores') {
		body.append(modePicker(E), listEditor('judgments', E), swingSection(E));
	} else if (st.tab === 'chains') {
		body.append(listEditor('chainHeadJudgments', E), chainLinkEditor(E));
	} else if (st.tab === 'parts') {
		body.append(
			el('p', {class: 'hint'}, 'A score text can show judgments of the score’s parts (the “… judgment” chips, with “Your format”). Each part has its own regions here; leave a part out and it shows nothing.'),
			listEditor('beforeCutAngleJudgments', E),
			listEditor('accuracyJudgments', E),
			listEditor('afterCutAngleJudgments', E),
			listEditor('timeDependenceJudgments', E),
			timingSection(E)
		);
	} else if (st.tab === 'misses') {
		body.append(displaysEditor(E));
	} else if (st.tab === 'position') {
		body.append(positionEditor(E));
	} else if (ctx.advanced) {
		body.append(el('p', {class: 'hint'}, 'Every field by its HitScoreVisualizer name, and the JSON itself.'));
		ctx.advanced(body, () => live.refresh());
	}
	live.refresh();
}

function renderProblems(box, E) {
	const {json, ro} = E;
	box.textContent = '';
	const r = hsv.loadConfig(json);
	const problems = r.config ? B.explain(json) : [];
	if (r.usable && !problems.length) {
		box.className = 'hsvProblems ok';
		box.append(el('span', {}, '✓ Ready: HitScoreVisualizer takes this config as it is.'));
		return;
	}
	box.className = 'hsvProblems';
	if (!r.config) box.append(el('div', {class: 'hsvProblem'}, el('span', {}, `HitScoreVisualizer can’t read this config: ${r.error || hsv.stateDescription(r.state, null)}. Fix it under Advanced.`)));
	for (const p of problems) {
		box.append(el('div', {class: 'hsvProblem'}, el('span', {}, p.message), ro ? null : el('button', {class: 'settingButton', onclick: () => (p.fix.apply(json), E.commit(), E.rerender())}, p.fix.label)));
	}
	if (r.config && !problems.length) box.append(el('div', {class: 'hsvProblem'}, el('span', {}, hsv.stateDescription(r.state, r.config))));
	const own = r.config ? (r.warnings.length ? r.warnings : [hsv.stateDescription(r.state, r.config)]) : [r.error || ''];
	box.append(el('details', {class: 'hsvRules'}, el('summary', {}, 'What HitScoreVisualizer says'), ...own.map(w => el('div', {}, w))));
}

// FlyingScoreEffect's text with HSV's rich text and the Italic setting
const scoreOpts = italics => ({...SCORE_TEXT, richText: true, style: italics ? 2 : 0});

function renderStrip(strip, E) {
	if (!strip.cells) {
		strip.cells = [];
		const add = (key, label) => {
			const c = el('canvas', {width: String(88 * DPR), height: String(56 * DPR), class: 'hsvStripCanvas'});
			strip.cells.push([key, c]);
			strip.append(el('div', {class: 'hsvStripCell'}, c, el('span', {}, label)));
		};
		B.SAMPLE_CUTS.forEach((s, i) => add(i, s.label));
		add('head', 'chain head');
		add('link', 'chain link');
		add('bad', 'bad cut');
		add('miss', 'miss');
	}
	const config = hsv.loadConfig(E.json).config;
	withAssets(a => {
		for (const [key, c] of strip.cells) {
			const fit = {maxScale: 240 * DPR, pad: 4 * DPR, background: BG};
			if (!config) {
				drawText(c, a, '?', [0.5, 0.5, 0.5, 1], scoreOpts(E.italics), fit);
				continue;
			}
			if (key === 'bad' || key === 'miss') {
				const d = hsv.pickDisplay(config, key, true, 0, 0);
				if (d) drawText(c, a, d.text || '', opaque(d.color), HSV_TEXT, {...fit, maxScale: 120 * DPR});
				else drawSprite(c, a, key === 'bad' ? 'bad' : 'missed', {background: BG});
				continue;
			}
			let d;
			if (key === 'head') d = B.sampleDetails({before: 70, center: 15, after: 0}, 'chainHead');
			else if (key === 'link') d = B.sampleDetails({before: 0, center: 0, after: 0}, 'chainLink');
			else {
				const s = B.SAMPLE_CUTS[key];
				d = B.sampleDetails(s, 'normal', 0.06 + (115 - s.before - s.center - s.after) * 0.008);
			}
			const j = hsv.judge(config, d);
			drawText(c, a, j.text, opaque(j.color), scoreOpts(E.italics), fit);
		}
	});
}

function modePicker(E) {
	const {json, ro} = E;
	const cur = String(json.displayMode || 'None').toLowerCase();
	const wrap = el('div', {class: 'hsvModes'});
	for (const [name, plain, desc] of MODES) {
		const c = el('canvas', {width: String(112 * DPR), height: String(44 * DPR), class: 'hsvModeCanvas'});
		wrap.append(
			el('button', {class: 'hsvMode' + (cur === name.toLowerCase() ? ' selected' : ''), disabled: ro, title: `HitScoreVisualizer: ${name}`, onclick: () => ((json.displayMode = name), E.commit(), E.rerender())}, c, el('span', {class: 'hsvModeName'}, plain), el('span', {class: 'hsvModeDesc'}, desc))
		);
		withAssets(a => {
			const r = hsv.loadConfig({...json, displayMode: name});
			if (!r.config) return;
			const j = hsv.judge(r.config, B.sampleDetails(B.SAMPLE_CUTS[2]));
			drawText(c, a, j.text, opaque(j.color), scoreOpts(E.italics), {maxScale: 200 * DPR, pad: 3 * DPR, background: BG});
		});
	}
	return el('div', {class: 'hsvSection'}, el('h4', {}, 'What a hit score shows'), wrap);
}

const fmt = (v, L) => (L.step >= 1 ? String(Math.round(v)) : Number(v).toFixed(2));

// ScoreJudgment's colour: the region's, faded toward the one above
function colorAt(list, v) {
	const i = B.regionAt(list, v);
	if (i < 0) return [1, 1, 1];
	const c = hsv.readColor(list[i].color);
	if (!list[i].fade || i === 0) return c;
	const up = list[i - 1];
	const c2 = hsv.readColor(up.color);
	const t = up.threshold !== list[i].threshold ? clamp01((v - list[i].threshold) / (up.threshold - list[i].threshold)) : 0;
	return c.map((x, k) => x + (c2[k] - x) * t);
}

// The bar's range: the whole one, or zoomed in on the replay's cuts (all but their lowest 3 %; without cuts, the
// regions above the lowest), at least a fifth of the range. Value v is the cell [v, v + step); a boundary is the left
// edge of its cell.
function viewOf(L, list, values, zoom) {
	const view = min => ({min, max: L.max, step: L.step, cells: Math.round((L.max - min) / L.step) + 1, zoomed: min > L.min});
	let z;
	if (values && values.length >= 10) {
		const sorted = values.slice().sort((a, b) => a - b);
		z = sorted[Math.floor(sorted.length * 0.03)];
	} else {
		const ts = list.slice(0, -1).map(x => x.threshold).filter(t => t > L.min && t <= L.max);
		z = ts.length ? Math.min(...ts) : L.min;
	}
	const span = L.max - L.min;
	let vmin = Math.min(z - span * 0.03, L.max - span * 0.2);
	vmin = L.step >= 1 ? Math.floor(vmin) : Math.floor(vmin / L.step) * L.step;
	vmin = Math.max(L.min, vmin);
	if (L.step < 1) vmin = Number(vmin.toFixed(6));
	if (vmin <= L.min) return {...view(L.min), zoomable: false};
	return {...view(zoom ? vmin : L.min), zoomable: true};
}

function listEditor(key, E) {
	const L = LISTS[key];
	const {json, ro, st} = E;
	const section = el('div', {class: 'hsvSection'});
	const head = el('div', {class: 'hsvSectionHead'}, el('h4', {}, L.title), el('span', {class: 'hsvFaint'}, L.hint));
	section.append(head);
	if (!Array.isArray(json[key])) {
		section.append(el('p', {class: 'hint'}, L.colored ? 'No regions.' : `Left out: the “${B.TOKENS[L.token].label}” part shows nothing.`));
		if (!ro) section.append(el('button', {class: 'settingButton', onclick: () => ((json[key] = [newRegion(L)]), E.commit(), E.rerender())}, 'Add regions'));
		return section;
	}
	const list = json[key];
	const values = E.stats.state === 'ready' ? E.stats.cuts.filter(c => L.cuts.includes(c.gameplay)).map(c => c[L.value]) : null;
	if (st.zoom[key] === undefined) st.zoom[key] = true;
	const V = viewOf(L, list, values, st.zoom[key]);
	if (V.zoomable) head.append(el('button', {class: 'hsvStyle hsvZoom', title: V.zoomed ? `Show the whole range ${fmt(L.min, L)}-${fmt(L.max, L)}` : 'Zoom in on the regions', onclick: () => ((st.zoom[key] = !V.zoomed), E.rerender())}, V.zoomed ? 'Whole range' : 'Zoom in'));
	let sel = st.regions[key];
	if (sel === undefined || sel >= list.length) sel = st.regions[key] = list.length ? 0 : -1;
	const editBox = el('div');
	const showRegion = i => editBox.replaceChildren(...(list[i] ? [regionEditor(key, i, E)] : []));
	const bar = regionBar(L, V, list, values, sel, E, {
		key,
		select: i => {
			st.regions[key] = i;
			bar.querySelectorAll('.hsvRegion[data-index]').forEach(d => d.classList.toggle('selected', Number(d.dataset.index) === i));
			showRegion(i);
		},
		change: next => {
			json[key] = next;
			E.commit();
			E.rerender();
		},
	});
	section.append(bar);
	const note = B.coverage(list, L.min, L.colored);
	if (note) section.append(el('p', {class: 'hint'}, note));
	if (E.stats.state === 'ready') {
		const what = L.gameplay === 'chainHead' ? 'chain head cuts' : 'cuts';
		const below = V.zoomed ? values.filter(v => v < V.min).length : 0;
		section.append(el('p', {class: 'hint'}, values.length ? `Above the bar: this replay’s ${values.length} ${what}; each region shows how many fall in it${below ? ` (${below} below ${fmt(V.min, L)}, off the zoomed bar)` : ''}.` : `This replay has no ${what} to show.`));
	}
	else if (E.stats.state === 'pending') section.append(el('p', {class: 'hint'}, 'Counting this replay’s cuts...'));
	if (!ro && !list.length) section.append(el('button', {class: 'settingButton', onclick: () => (list.push(newRegion(L)), E.commit(), E.rerender())}, 'Add a region'));
	section.append(editBox);
	showRegion(sel);
	if (!ro && !L.colored) section.append(el('button', {class: 'settingButton hsvLeave', title: 'The part then shows nothing', onclick: () => (delete json[key], E.commit(), E.rerender())}, 'Leave this part out'));
	return section;
}

const newRegion = L => (L.colored ? {threshold: L.min, text: '%s', color: [1, 1, 1, 1], fade: false} : {threshold: L.min, text: ''});

const REGION_TINTS = ['#44527a', '#5a4a7a', '#3f6e5e', '#76643f', '#764252', '#3f6a76'];

function regionBar(L, V, list, values, sel, E, on) {
	const ro = E.ro;
	const pct = v => clamp01((v - V.min) / V.step / V.cells) * 100;
	// the first label that fits its width (% of a bar of about 420 px, about 6 px a character)
	const labelFor = (texts, width) => {
		const t = texts.find(x => width > x.length * 1.5 + 2);
		return t ? el('span', {class: 'hsvRegionLabel'}, t) : null;
	};
	const wrap = el('div', {class: 'hsvBarWrap'});
	const hist = el('canvas', {class: 'hsvHist', width: '400', height: String(30 * DPR)});
	const bar = el('div', {class: 'hsvBar'});
	const tip = el('div', {class: 'hsvTip', hidden: true});
	wrap.append(hist, bar, tip);
	const regs = B.regions(list, L.max);
	const count = (from, to) => (values ? values.filter(v => v >= from && v < to).length : null);
	const low = regs.length ? regs[0].from : Infinity;
	if (low > V.min) {
		const n = count(-Infinity, low);
		bar.append(el('div', {class: 'hsvRegion uncovered', style: `left:0%;width:${pct(low)}%`, title: L.colored ? 'No region: the score in white' : 'No region: the part shows nothing'}, labelFor(n !== null ? [`none · ${n}`, String(n)] : ['none'], pct(low))));
	}
	regs.forEach((r, k) => {
		if (r.to <= V.min) return;
		const item = list[r.index];
		let background;
		if (L.colored) {
			const c = css(colorAt(list, r.from));
			background = item.fade && r.index > 0 ? `linear-gradient(90deg, ${c}, ${css(hsv.readColor(list[r.index - 1].color))})` : c;
		} else background = REGION_TINTS[k % REGION_TINTS.length];
		const left = pct(r.from);
		const width = pct(r.to) - left;
		const n = count(r.from, r.to);
		const from = r.from < V.min ? '◂' : fmt(r.from, L);
		const div = el(
			'div',
			{
				class: 'hsvRegion' + (r.index === sel ? ' selected' : ''),
				'data-index': String(r.index),
				style: `left:${left}%;width:${width}%;background:${background}`,
				title: `${fmt(r.from, L)} and up${r.index > 0 ? ` to ${L.step >= 1 ? fmt(list[r.index - 1].threshold - 1, L) : 'below ' + fmt(list[r.index - 1].threshold, L)}` : ''}${n !== null ? `: ${n} cut${n === 1 ? '' : 's'}` : ''}`,
				onclick: e => (e.stopPropagation(), on.select(r.index)),
			},
			labelFor(n !== null ? [`${from} · ${n}`, String(n)] : [from], width)
		);
		if (!ro)
			div.addEventListener('dblclick', e => {
				e.stopPropagation();
				const v = cellAt(e, bar, V);
				if (v > r.from && v < r.to) on.change(B.splitRegion(list, r.index, v));
			});
		bar.append(div);
	});
	// the boundaries: each region's start
	if (!ro) {
		for (const r of regs) {
			if (r.from < V.min || r.from > V.max) continue;
			const h = el('div', {class: 'hsvHandle', style: `left:${pct(r.from)}%`, title: `${fmt(r.from, L)}: drag to move (or the arrow keys)`, role: 'slider', tabindex: '0', 'aria-label': `Region start ${fmt(r.from, L)}`, 'aria-valuemin': String(L.min), 'aria-valuemax': String(L.max), 'aria-valuenow': String(r.from)});
			// the arrow keys move it a step (shift: five); the re-rendered bar gives the focus back
			const focusId = `${on.key}:${r.index}`;
			h.addEventListener('keydown', e => {
				const d = e.key === 'ArrowLeft' || e.key === 'ArrowDown' ? -1 : e.key === 'ArrowRight' || e.key === 'ArrowUp' ? 1 : 0;
				if (!d) return;
				e.preventDefault();
				const next = B.moveThreshold(list, r.index, r.from + d * L.step * (e.shiftKey ? 5 : 1), L.step);
				if (next[r.index].threshold === list[r.index].threshold) return;
				E.st.focus = focusId;
				on.change(next);
			});
			if (E.st.focus === focusId) {
				E.st.focus = null;
				requestAnimationFrame(() => h.focus());
			}
			h.addEventListener('pointerdown', e => {
				e.preventDefault();
				e.stopPropagation();
				h.setPointerCapture(e.pointerId);
				let cur = null;
				const move = ev => {
					cur = B.moveThreshold(list, r.index, edgeAt(ev, bar, V), L.step);
					const t = cur[r.index].threshold;
					h.style.left = `${pct(t)}%`;
					tip.textContent = fmt(t, L);
					tip.style.left = `${pct(t)}%`;
					tip.hidden = false;
				};
				const up = () => {
					h.removeEventListener('pointermove', move);
					h.removeEventListener('pointerup', up);
					h.removeEventListener('pointercancel', up);
					tip.hidden = true;
					if (cur && cur[r.index].threshold !== list[r.index].threshold) on.change(cur);
				};
				h.addEventListener('pointermove', move);
				h.addEventListener('pointerup', up);
				h.addEventListener('pointercancel', up);
			});
			bar.append(h);
		}
	}
	const hover = e => {
		if (e.buttons) return;
		const v = cellAt(e, bar, V);
		const i = B.regionAt(list, v);
		const n = values ? values.filter(x => (L.step >= 1 ? Math.round(x) === v : x >= v && x < v + L.step)).length : null;
		tip.textContent = `${fmt(v, L)}${n !== null ? ` · ${n} cut${n === 1 ? '' : 's'}` : ''}${i < 0 ? ' · no region' : ''}`;
		tip.style.left = `${pct(v + V.step / 2)}%`;
		tip.hidden = false;
	};
	bar.addEventListener('pointermove', hover);
	hist.addEventListener('pointermove', e => hover({buttons: e.buttons, clientX: e.clientX}));
	for (const t of [bar, hist]) t.addEventListener('pointerleave', () => (tip.hidden = true));
	const draw = () => drawHistogram(hist, values, V, L.colored ? v => colorAt(list, v) : null);
	if (hist.isConnected) draw();
	else requestAnimationFrame(draw);
	// the range's ends and each boundary in view (one every 7 % at most)
	const scale = el('div', {class: 'hsvScale'});
	const ticks = [[V.min, 'first']].concat(regs.filter(r => r.from > V.min && r.from <= V.max).map(r => [r.from, '']));
	let last = -Infinity;
	for (const [v, cls] of ticks) {
		const p = pct(v);
		if (p - last < 7 || p > 93) continue;
		scale.append(el('span', {class: cls, style: `left:${p}%`}, fmt(v, L)));
		last = p;
	}
	scale.append(el('span', {class: 'last', style: 'left:100%'}, fmt(V.max, L)));
	wrap.append(scale);
	if (!ro) wrap.append(el('p', {class: 'hint'}, 'Drag a white boundary to move it, double-click inside a region to split it there, click a region to edit it below.'));
	return wrap;
}

// cellAt: the cell under the pointer; edgeAt: the nearest cell edge (a boundary's value)
function barFraction(e, bar) {
	const r = bar.getBoundingClientRect();
	return clamp01((e.clientX - r.left) / Math.max(1, r.width));
}
const cellValue = (V, k) => (V.step >= 1 ? V.min + k : Number((V.min + k * V.step).toFixed(6)));
const cellAt = (e, bar, V) => cellValue(V, Math.min(V.cells - 1, Math.floor(barFraction(e, bar) * V.cells)));
const edgeAt = (e, bar, V) => cellValue(V, Math.min(V.cells - 1, Math.round(barFraction(e, bar) * V.cells)));

function drawHistogram(canvas, values, V, colorOf) {
	const w = (canvas.width = Math.max(100, Math.round((canvas.clientWidth || 400) * DPR)));
	const h = canvas.height;
	const ctx = canvas.getContext('2d');
	ctx.clearRect(0, 0, w, h);
	if (!values || !values.length) return;
	const counts = new Array(V.cells).fill(0);
	for (const v of values) {
		if (v < V.min) continue;
		counts[Math.min(V.cells - 1, Math.floor((v - V.min) / V.step + 1e-9))]++;
	}
	const top = Math.max(1, ...counts);
	const bw = w / V.cells;
	for (let k = 0; k < V.cells; k++) {
		if (!counts[k]) continue;
		const bh = Math.max(2 * DPR, Math.sqrt(counts[k] / top) * (h - 2));
		ctx.fillStyle = colorOf ? css(colorOf(cellValue(V, k))) : 'rgba(255,255,255,0.75)';
		ctx.fillRect(k * bw + (bw > 3 ? 0.5 : 0), h - bh, Math.max(1, bw - (bw > 3 ? 1 : 0)), bh);
	}
}

function regionEditor(key, i, E) {
	const L = LISTS[key];
	const {json, ro, st} = E;
	const list = json[key];
	const item = list[i];
	const r = B.regions(list, L.max).find(x => x.index === i);
	const top = L.step >= 1 ? Math.min(r.to, L.max + 1) : Math.min(r.to, L.max);
	const mid = L.step >= 1 ? Math.floor((r.from + top) / 2) : Number((Math.round((r.from + top) / 2 / L.step) * L.step).toFixed(6));
	const canSplit = mid > r.from && mid < r.to;
	const upper = i > 0 ? (L.step >= 1 ? `to ${fmt(list[i - 1].threshold - 1, L)}` : `to below ${fmt(list[i - 1].threshold, L)}`) : 'and up';
	const box = el('div', {class: 'hsvRegionEdit'});
	box.append(
		el(
			'div',
			{class: 'hsvRow'},
			el('span', {class: 'hsvCell'}, i === 0 ? 'Top region: from' : 'Region from'),
			el('input', {
				type: 'number',
				class: 'hsvNum',
				step: L.step >= 1 ? '1' : '0.01',
				value: item.threshold,
				disabled: ro,
				'aria-label': 'Where the region starts',
				onchange: e => {
					const v = Number(e.target.value);
					if (!Number.isFinite(v)) return;
					json[key] = B.moveThreshold(list, i, v, L.step);
					E.commit();
					E.rerender();
				},
			}),
			el('span', {class: 'hsvCell'}, upper),
			ro ? null : el('button', {class: 'settingButton', disabled: !canSplit, title: 'Split this region in two at its middle', onclick: () => ((json[key] = B.splitRegion(list, i, mid)), E.commit(), E.rerender())}, 'Split'),
			ro || list.length <= (L.colored ? 1 : 0)
				? null
				: el('button', {class: 'settingButton', title: 'Remove this region: the one below takes its values', onclick: () => ((json[key] = B.removeRegion(list, i)), (st.regions[key] = Math.max(0, i - 1)), E.commit(), E.rerender())}, 'Remove')
		)
	);
	if (L.colored) {
		const col = hsv.readColor(item.color);
		const fourth = Array.isArray(item.color) && item.color.length > 3 ? item.color[3] : 1;
		const above = i > 0 ? hsv.readColor(list[i - 1].color) : null;
		box.append(
			el(
				'div',
				{class: 'hsvRow'},
				el('span', {class: 'hsvCell'}, 'Color'),
				el('input', {type: 'color', value: toHex(col), disabled: ro, 'aria-label': 'Color', oninput: e => ((item.color = [...fromHex(e.target.value), fourth]), E.commit()), onchange: () => E.rerender()}),
				opacityControl(item, ro, E),
				el(
					'label',
					{class: 'hsvFade', title: above ? 'From this color at the region’s start to the color of the region above at its end' : 'The top region has nothing above it to fade into'},
					el('input', {type: 'checkbox', checked: !!item.fade, disabled: ro || !above, onchange: e => ((item.fade = e.target.checked), E.commit(), E.rerender())}),
					above ? ' fade into ' : ' fade (not the top region)',
					above ? el('span', {class: 'hsvSwatch', style: `background:${css(above)}`}) : null
				)
			)
		);
	}
	const ctxName = L.ctx || (L.colored ? ctxFor(json) : 'plain');
	if (L.colored && ctxName === 'plain') box.append(el('p', {class: 'hint'}, 'In this display mode the text shows as written: the score’s parts are filled in only with “Your format”.'));
	const at = Math.max(L.min, Math.min(L.max, r.from));
	box.append(
		textBuilder(E, {
			key: `${key}:${i}`,
			text: item.text ?? '',
			ctx: ctxName,
			onChange: v => ((item.text = v), E.commit()),
			caption: L.colored ? `Its text, at ${fmt(at, L)}` : 'Its text',
			preview: (canvas, text, a) => {
				if (L.colored) {
					const c = hsv.loadConfig({...json, [key]: list.map((x, k) => (k === i ? {...x, text} : x))}).config;
					if (!c) return;
					const j = hsv.judge(c, B.sampleAt(at, L.gameplay || 'normal'));
					drawText(canvas, a, j.text, opaque(j.color), scoreOpts(E.italics), {maxScale: 300 * DPR, pad: 6 * DPR, background: BG});
				} else {
					drawText(canvas, a, L.ctx === 'td' ? tdPreview(text, json) : text, [1, 1, 1, 1], scoreOpts(E.italics), {maxScale: 300 * DPR, pad: 6 * DPR, background: BG});
				}
			},
		})
	);
	return box;
}

// FormatTimeDependenceSegment with a sample value
function tdPreview(text, json) {
	const off = json.timeDependenceDecimalOffset ?? 2;
	const prec = json.timeDependenceDecimalPrecision ?? 1;
	const t = (0.123 * Math.pow(10, off)).toFixed(Math.max(0, Math.min(20, prec)));
	return B.parse(text, 'td')
		.map(it => (it.k === 'tok' ? (it.v === 't' ? t : it.v === 'n' ? '\n' : it.v === '%' ? '%' : '%' + it.v) : it.v))
		.join('');
}

// a judgment's tokens are filled in only in Format mode
function ctxFor(json) {
	return String(json.displayMode || '').toLowerCase() === 'format' ? 'format' : 'plain';
}

// A text's opacity is a leading <alpha=#xx> tag (the effect's fade replaces the colour's 4th value).
function opacityControl(item, ro, E) {
	const lead = its => its.length && its[0].k === 'tag' && B.tagInfo(its[0].v).name === 'alpha';
	const items = B.parse(item.text ?? '', 'format');
	const value = lead(items) ? parseInt((B.tagInfo(items[0].v).value || '#FF').slice(1, 3), 16) || 0 : 255;
	const out = el('output', {class: 'rowValue'}, `${Math.round((value / 255) * 100)}%`);
	return el(
		'label',
		{class: 'hsvOpacity', title: 'How opaque the text is (an <alpha> tag at its start)'},
		'opacity',
		el('input', {
			type: 'range',
			min: '0',
			max: '255',
			step: '1',
			value,
			disabled: ro,
			oninput: e => {
				const v = Number(e.target.value);
				const its = B.parse(item.text ?? '', 'format');
				if (v >= 255) {
					if (lead(its)) its.shift();
				} else {
					const tag = {k: 'tag', v: `<alpha=#${v.toString(16).padStart(2, '0').toUpperCase()}>`};
					if (lead(its)) its[0] = tag;
					else its.unshift(tag);
				}
				item.text = B.serialize(its, 'format');
				out.textContent = `${Math.round((v / 255) * 100)}%`;
				E.commit();
			},
			onchange: () => E.rerender(),
		}),
		out
	);
}

const SIZES = [50, 70, 80, 100, 120, 150, 200, 250, 300];

// o: {key (its selection's), text, ctx ('format' | 'td' | 'plain'), onChange(text), preview(canvas, text, assets), caption}
function textBuilder(E, o) {
	const {ro, st} = E;
	const ctxName = o.ctx;
	const allowed = B.CONTEXT_TOKENS[ctxName];
	let items = B.parse(o.text, ctxName);
	// the selection [first, last] survives a re-render only for the same text (another control may have changed it)
	const kept = st.sel[o.key];
	let sel = kept && kept.text === o.text && kept.range[1] < items.length ? kept.range : null;
	const remember = () => (st.sel[o.key] = sel ? {range: sel, text: B.serialize(items, ctxName)} : null);
	const setSel = s => {
		sel = s;
		remember();
	};
	const box = el('div', {class: 'hsvBuilder'});
	const chips = el('div', {class: 'hsvChips', tabindex: '0', 'aria-label': 'The text’s parts: click to select, shift-click for more, Delete removes'});
	const editRow = el('div', {class: 'hsvRow'});
	const canvas = el('canvas', {width: String(320 * DPR), height: String(76 * DPR), class: 'hsvTextPreview'});
	const draw = () => withAssets(a => o.preview(canvas, B.serialize(items, ctxName), a));
	const write = () => {
		o.onChange(B.serialize(items, ctxName));
		remember();
		draw();
	};
	const removeSelected = () => {
		if (!sel) return;
		for (const t of items.slice(sel[0], sel[1] + 1)) {
			const k = items.indexOf(t);
			if (k >= 0) items = B.removeItem(items, k);
		}
		setSel(null);
		write();
		refresh();
	};
	// Moves the parts [s0, s1] before item `gap`; the selection follows them.
	const moveTo = (s0, s1, gap) => {
		if (gap < 0 || gap > items.length || (gap >= s0 && gap <= s1 + 1)) return false;
		const block = items.slice(s0, s1 + 1);
		const rest = items.slice(0, s0).concat(items.slice(s1 + 1));
		const at = gap > s1 ? gap - block.length : gap;
		items = rest.slice(0, at).concat(block, rest.slice(at));
		setSel([at, at + block.length - 1]);
		write();
		refresh();
		return true;
	};
	// drag and drop of a chip (or the selection it is in) to a gap between chips; a press without a move stays a click
	let drag = null;
	const gapAt = (x, y) => {
		const buttons = [...chips.querySelectorAll('.hsvChip')];
		for (let k = 0; k < buttons.length; k++) {
			const r = buttons[k].getBoundingClientRect();
			if (y < r.top - 3) return k;
			if (y <= r.bottom + 3 && x < r.left + r.width / 2) return k;
		}
		return buttons.length;
	};
	const marker = el('div', {class: 'hsvDropMark'});
	const showMark = gap => {
		const buttons = [...chips.querySelectorAll('.hsvChip')];
		const box = chips.getBoundingClientRect();
		const ref = buttons[Math.min(gap, buttons.length - 1)];
		if (!ref) return;
		const r = ref.getBoundingClientRect();
		const x = gap < buttons.length ? r.left - 2 : r.right + 1;
		Object.assign(marker.style, {left: x - box.left + 'px', top: r.top - box.top + 'px', height: r.height + 'px'});
		if (!marker.isConnected) chips.append(marker);
	};
	const startDrag = (e, i) => {
		if (ro || e.button > 0) return;
		const inSel = sel && i >= sel[0] && i <= sel[1];
		drag = {range: inSel ? sel.slice() : [i, i], x: e.clientX, y: e.clientY, active: false, id: e.pointerId, target: e.currentTarget};
	};
	const swallowClick = ev => {
		ev.stopPropagation();
		ev.preventDefault();
	};
	chips.addEventListener('pointermove', e => {
		if (!drag || e.pointerId !== drag.id) return;
		if (!drag.active) {
			if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 6) return;
			drag.active = true;
			chips.classList.add('dragging');
			try {
				drag.target.setPointerCapture(e.pointerId);
			} catch (err) {}
		}
		drag.gap = gapAt(e.clientX, e.clientY);
		showMark(drag.gap);
	});
	const endDrag = (e, drop) => {
		if (!drag || e.pointerId !== drag.id) return;
		const d = drag;
		drag = null;
		chips.classList.remove('dragging');
		marker.remove();
		if (!d.active) return;
		// the click that follows the release belongs to the drag, not to a selection
		chips.addEventListener('click', swallowClick, {capture: true, once: true});
		setTimeout(() => chips.removeEventListener('click', swallowClick, {capture: true}), 50);
		if (drop && d.gap !== undefined) moveTo(d.range[0], d.range[1], d.gap);
	};
	chips.addEventListener('pointerup', e => endDrag(e, true));
	chips.addEventListener('pointercancel', e => endDrag(e, false));
	const renderChips = () => {
		chips.textContent = '';
		items.forEach((it, i) => {
			const known = it.k !== 'tok' || allowed.includes(it.v);
			const cls = `hsvChip ${it.k}` + (known ? '' : ' unknown') + (sel && i >= sel[0] && i <= sel[1] ? ' selected' : '') + (it.k === 'tag' && B.tagInfo(it.v).close ? ' close' : '');
			const title = (it.k === 'tok' ? (known ? (B.TOKENS[it.v] || {}).hint || '' : 'Not filled in here: shows as written') : it.k === 'tag' ? `Style tag ${it.v}` : 'Text') + (ro ? '' : ' (drag to move it, or Alt + ← / →)');
			chips.append(
				el(
					'button',
					{
						class: cls,
						title,
						onpointerdown: e => startDrag(e, i),
						onclick: e => {
							if (e.shiftKey && sel) setSel([Math.min(sel[0], i), Math.max(sel[1], i)]);
							else setSel(sel && sel[0] === i && sel[1] === i ? null : [i, i]);
							refresh();
						},
					},
					known || it.k !== 'tok' ? B.label(it) || '␣' : `%${it.v}`
				)
			);
		});
		if (!items.length) chips.append(el('span', {class: 'hsvFaint'}, ro ? 'Empty' : 'Empty: add parts below.'));
	};
	// The selection's text field: a plain text part as it reads, anything else as HSV's format text; what the typed text
	// parses into replaces the selection.
	const renderEdit = focus => {
		editRow.textContent = '';
		if (!sel || ro) return;
		const one = sel[0] === sel[1] ? items[sel[0]] : null;
		const plain = !!one && one.k === 'text';
		let range = sel.slice();
		const input = el('input', {
			type: 'text',
			class: 'hsvText',
			value: plain ? one.v : B.serialize(items.slice(sel[0], sel[1] + 1), ctxName),
			spellcheck: 'false',
			'aria-label': plain ? 'The selected text' : 'The selected parts as format text',
			oninput: e => {
				const v = e.target.value;
				const parts = plain ? (v ? [{k: 'text', v}] : []) : B.parse(v, ctxName);
				items = items.slice(0, range[0]).concat(parts, items.slice(range[1] + 1));
				range = [range[0], range[0] + parts.length - 1];
				sel = parts.length ? range.slice() : null;
				remember();
				write();
				renderChips();
				syncSize();
			},
		});
		editRow.append(el('span', {class: 'hsvCell', title: plain ? '' : 'HitScoreVisualizer’s format text of the selection: %s, %c, %d ... for the score’s parts, <size=150%> ... for styles'}, plain ? 'Text' : 'Format text'), input);
		if (focus)
			requestAnimationFrame(() => {
				input.focus();
				input.select();
			});
		editRow.append(el('button', {class: 'settingButton', title: 'Remove the selected parts (a style takes its end with it)', onclick: removeSelected}, 'Remove'));
	};
	// set with the Style row below
	let syncSize = () => {};
	const refresh = focus => {
		renderChips();
		renderEdit(focus);
		syncSize();
	};
	chips.addEventListener('keydown', e => {
		if (ro) return;
		if ((e.key === 'Delete' || e.key === 'Backspace') && e.target === chips) {
			e.preventDefault();
			removeSelected();
		} else if (e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight') && sel) {
			e.preventDefault();
			e.stopPropagation();
			const [s0, s1] = sel;
			if (moveTo(s0, s1, e.key === 'ArrowLeft' ? s0 - 1 : s1 + 2)) {
				const b = chips.querySelectorAll('.hsvChip')[sel[0]];
				if (b) b.focus();
			}
		}
	});
	const insert = item => {
		const at = sel ? sel[1] + 1 : items.length;
		items = B.insertItem(items, at, item);
		setSel([at, at]);
		write();
		refresh(item.k === 'text' && item.v !== '\n');
	};
	box.append(chips, editRow);
	if (!ro) {
		const add = el('div', {class: 'hsvTools'}, el('span', {class: 'hsvCell'}, 'Add'), el('button', {class: 'hsvAddChip', onclick: () => insert({k: 'text', v: 'text'})}, 'text'));
		for (const t of allowed) {
			if (t === '%') continue;
			add.append(el('button', {class: 'hsvAddChip tok', title: B.TOKENS[t].hint, onclick: () => insert({k: 'tok', v: t})}, B.TOKENS[t].label));
		}
		if (!allowed.includes('n')) add.append(el('button', {class: 'hsvAddChip', title: 'Starts a new line', onclick: () => insert({k: 'text', v: '\n'})}, 'line break'));
		// on the selected parts, else on the whole text
		const style = (name, value) => {
			if (!items.length) return;
			const s = sel || [0, items.length - 1];
			const before = items.length;
			items = B.applyStyle(items, s[0], s[1], name, value);
			const shift = Math.sign(items.length - before);
			setSel([s[0] + shift, s[1] + shift]);
			write();
			refresh();
		};
		const range = () => sel || [0, items.length - 1];
		const toggle = (name, label, title) => el('button', {class: `hsvStyle hsvStyle-${name}`, title, onclick: () => style(name, B.wrappedBy(items, range()[0], range()[1], name) ? null : true)}, label);
		// The size select shows a selected size tag's value, else the size in effect at the selection's start; picking one
		// re-sizes a selected size tag in place, else wraps / re-values the selection.
		const sizeTagAt = () => {
			if (!sel) return -1;
			const one = sel[0] === sel[1] ? items[sel[0]] : null;
			if (!one || one.k !== 'tag') return -1;
			const t = B.tagInfo(one.v);
			if (t.name !== 'size') return -1;
			return t.close ? B.partner(items, sel[0]) : sel[0];
		};
		const custom = el('option', {value: 'custom', disabled: true, hidden: true}, '');
		const size = el(
			'select',
			{
				class: 'settingSelect',
				title: 'Size of the selected parts (or of the whole text): shows the size they have',
				onchange: e => {
					const v = e.target.value;
					if (!v || v === 'custom') return;
					const tag = sizeTagAt();
					if (tag >= 0 && v !== 'none') {
						items = items.slice();
						items[tag] = {k: 'tag', v: `<size=${v}%>`};
						write();
						refresh();
					} else style('size', v === 'none' ? null : Number(v));
				},
			},
			el('option', {value: '', disabled: true}, 'size'),
			custom,
			...SIZES.map(v => el('option', {value: String(v)}, `${v}%`)),
			el('option', {value: 'none'}, 'no size')
		);
		syncSize = () => {
			const tag = sizeTagAt();
			const value = tag >= 0 ? B.tagInfo(items[tag].v).value : items.length ? B.stylesAt(items, range()[0]).size : null;
			const m = value && /^(\d+(?:\.\d+)?)%$/.exec(String(value));
			if (!value) size.value = '';
			else if (m && SIZES.includes(Number(m[1]))) size.value = String(Number(m[1]));
			else {
				custom.textContent = String(value);
				custom.hidden = false;
				size.value = 'custom';
				return;
			}
			custom.hidden = true;
		};
		const color = el('input', {type: 'color', value: '#ffffff', title: 'Color of the selected parts (or of the whole text)', 'aria-label': 'Part color', oninput: e => style('color', e.target.value)});
		box.append(
			add,
			el(
				'div',
				{class: 'hsvTools'},
				el('span', {class: 'hsvCell'}, 'Style'),
				size,
				toggle('b', 'B', 'Bold'),
				toggle('i', 'I', 'Italic'),
				toggle('u', 'U', 'Underline'),
				toggle('s', 'S', 'Strikethrough'),
				color,
				el('button', {class: 'hsvStyle', title: 'Remove the color of the selected parts', onclick: () => style('color', null)}, 'no color')
			)
		);
	}
	box.append(canvas, el('div', {class: 'hsvFaint'}, o.caption || ''));
	refresh();
	draw();
	return box;
}

function chainLinkEditor(E) {
	const {json, ro} = E;
	const section = el('div', {class: 'hsvSection'}, el('div', {class: 'hsvSectionHead'}, el('h4', {}, 'Chain links'), el('span', {class: 'hsvFaint'}, 'Every link after a chain’s head (always 20 points)')));
	const d = json.chainLinkDisplay;
	if (!d || typeof d !== 'object') {
		section.append(el('p', {class: 'hint'}, 'Not set: HitScoreVisualizer shows an underlined 20 in white.'));
		if (!ro) section.append(el('button', {class: 'settingButton', onclick: () => ((json.chainLinkDisplay = {text: '%s', color: [1, 1, 1, 1]}), E.commit(), E.rerender())}, 'Set the link text'));
		return section;
	}
	const col = hsv.readColor(d.color);
	const fourth = Array.isArray(d.color) && d.color.length > 3 ? d.color[3] : 1;
	section.append(
		el('div', {class: 'hsvRow'}, el('span', {class: 'hsvCell'}, 'Color'), el('input', {type: 'color', value: toHex(col), disabled: ro, 'aria-label': 'Color', oninput: e => ((d.color = [...fromHex(e.target.value), fourth]), E.commit()), onchange: () => E.rerender()}), opacityControl(d, ro, E)),
		textBuilder(E, {
			key: 'chainLink',
			text: d.text ?? '',
			ctx: ctxFor(json),
			onChange: v => ((d.text = v), E.commit()),
			caption: 'Its text',
			preview: (canvas, text, a) => {
				const c = hsv.loadConfig({...json, chainLinkDisplay: {...d, text}}).config;
				if (!c) return;
				const j = hsv.judge(c, B.sampleDetails({before: 0, center: 0, after: 0}, 'chainLink'));
				drawText(canvas, a, j.text, opaque(j.color), scoreOpts(E.italics), {maxScale: 300 * DPR, pad: 6 * DPR, background: BG});
			},
		}),
		ro ? null : el('button', {class: 'settingButton hsvLeave', onclick: () => (delete json.chainLinkDisplay, E.commit(), E.rerender())}, 'Use HitScoreVisualizer’s')
	);
	return section;
}

function timingSection(E) {
	const {json, ro} = E;
	const prec = json.timeDependenceDecimalPrecision ?? 1;
	const off = json.timeDependenceDecimalOffset ?? 2;
	const example = () => `A time dependency of 0.123 shows as ${(0.123 * Math.pow(10, json.timeDependenceDecimalOffset ?? 2)).toFixed(Math.max(0, Math.min(20, json.timeDependenceDecimalPrecision ?? 1)))}`;
	const ex = el('p', {class: 'hint'}, example());
	return el(
		'div',
		{class: 'hsvSection'},
		el('h4', {}, 'How the time dependency number shows'),
		el(
			'div',
			{class: 'hsvRow'},
			el('span', {class: 'hsvCell'}, 'Scale'),
			el('select', {class: 'settingSelect', disabled: ro, title: 'HSV timeDependenceDecimalOffset', onchange: e => ((json.timeDependenceDecimalOffset = Number(e.target.value)), E.commit(), (ex.textContent = example()))}, ...[0, 1, 2, 3].map(v => el('option', {value: String(v), selected: v === off}, `×${Math.pow(10, v)}`))),
			el('span', {class: 'hsvCell'}, 'Decimals'),
			el('select', {class: 'settingSelect', disabled: ro, title: 'HSV timeDependenceDecimalPrecision', onchange: e => ((json.timeDependenceDecimalPrecision = Number(e.target.value)), E.commit(), (ex.textContent = example()))}, ...[0, 1, 2, 3, 4].map(v => el('option', {value: String(v), selected: v === prec}, String(v))))
		),
		ex
	);
}

function swingSection(E) {
	const {json, ro} = E;
	const toggle = (key, def, label, title) =>
		el('div', {class: 'row', title}, el('span', {class: 'rowLabel'}, label), el('label', {class: 'switch'}, el('input', {type: 'checkbox', checked: json[key] ?? def, disabled: ro, onchange: e => ((json[key] = e.target.checked), E.commit())}), el('span', {class: 'slider'})));
	return el(
		'div',
		{class: 'hsvSection'},
		el('h4', {}, 'While the after-cut swing is rated'),
		toggle('doIntermediateUpdates', true, 'Update the text as the swing goes on', 'HSV doIntermediateUpdates: off, the text stays as it first showed until the rating ends'),
		toggle('assumeMaxPostSwing', false, 'Count the after-cut points as full at first', 'HSV assumeMaxPostSwing: the first text counts 30 after-cut points')
	);
}

const BAD_TYPES = [
	['All', 'Any bad cut'],
	['WrongDirection', 'Wrong direction'],
	['WrongColor', 'Wrong saber'],
	['Bomb', 'Bomb hit'],
];

function displaysEditor(E) {
	const {json, ro} = E;
	const box = el('div', {});
	const part = (key, title, randomKey, bad) => {
		const section = el('div', {class: 'hsvSection'}, el('h4', {}, title));
		const list = Array.isArray(json[key]) ? json[key] : null;
		const count = E.stats.state === 'ready' ? (bad ? E.stats.bad + E.stats.bombs : E.stats.misses) : null;
		section.append(el('p', {class: 'hint'}, (list && list.length ? `Your texts instead of the game’s ${bad ? 'X' : 'MISS'}.` : `None: the game’s ${bad ? 'X' : 'MISS'} shows.`) + (count !== null ? ` This replay has ${count}.` : '')));
		if (list && list.length > 1)
			section.append(
				el(
					'div',
					{class: 'hsvRow'},
					el('span', {class: 'hsvCell'}, 'Which text shows'),
					el('select', {class: 'settingSelect', disabled: ro, onchange: e => ((json[randomKey] = e.target.value === 'random'), E.commit())}, el('option', {value: 'random', selected: json[randomKey] !== false}, 'one at random'), el('option', {value: 'turn', selected: json[randomKey] === false}, 'each in turn'))
				)
			);
		(list || []).forEach((d, i) => {
			const col = hsv.readColor(d.color);
			const fourth = Array.isArray(d.color) && d.color.length > 3 ? d.color[3] : 1;
			section.append(
				el(
					'div',
					{class: 'hsvDisplay'},
					el(
						'div',
						{class: 'hsvRow'},
						el('span', {class: 'hsvCell'}, 'Color'),
						el('input', {type: 'color', value: toHex(col), disabled: ro, 'aria-label': 'Color', oninput: e => ((d.color = [...fromHex(e.target.value), fourth]), E.commit()), onchange: () => E.rerender()}),
						opacityControl(d, ro, E),
						bad ? el('select', {class: 'settingSelect', disabled: ro, title: 'Which bad cuts it is for', onchange: e => ((d.type = e.target.value), E.commit())}, ...BAD_TYPES.map(([v, l]) => el('option', {value: v, selected: (d.type || 'All') === v}, l))) : null,
						ro ? null : el('button', {class: 'settingButton', onclick: () => (list.splice(i, 1), E.commit(), E.rerender())}, 'Remove')
					),
					textBuilder(E, {
						key: `${key}:${i}`,
						text: d.text ?? '',
						ctx: 'plain',
						onChange: v => ((d.text = v), E.commit()),
						caption: 'Its text',
						preview: (canvas, text, a) => drawText(canvas, a, text, opaque(hsv.readColor(d.color)), HSV_TEXT, {maxScale: 140 * DPR, pad: 6 * DPR, background: BG}),
					})
				)
			);
		});
		if (!ro) section.append(el('button', {class: 'settingButton', onclick: () => ((json[key] = (list || []).concat([bad ? {text: 'Bad cut', color: [1, 0.3, 0.3, 1], type: 'All'} : {text: 'MISS', color: [1, 0.3, 0.3, 1]}])), E.commit(), E.rerender())}, bad ? 'Add a bad cut text' : 'Add a miss text'));
		return section;
	};
	box.append(part('missDisplays', 'Misses', 'randomizeMissDisplays', false), part('badCutDisplays', 'Bad cuts and bomb hits', 'randomizeBadCutDisplays', true));
	return box;
}

function positionEditor(E) {
	const {json, ro} = E;
	const vec = v => (Array.isArray(v) ? {x: v[0], y: v[1], z: v[2]} : v && typeof v === 'object' ? v : null);
	const mode = json.fixedPosition ? 'fixed' : json.targetPositionOffset ? 'offset' : 'fly';
	const section = el('div', {class: 'hsvSection'}, el('h4', {}, 'Where the hit scores go'));
	const set = m => {
		if (m === 'fixed') json.fixedPosition = vec(json.fixedPosition) || {x: 0, y: 1.6, z: 4};
		else delete json.fixedPosition;
		if (m === 'offset') json.targetPositionOffset = vec(json.targetPositionOffset) || {x: 0, y: 0.5, z: 0};
		else if (m === 'fly') delete json.targetPositionOffset;
		E.commit();
		E.rerender();
	};
	section.append(
		el(
			'div',
			{class: 'hsvModes'},
			...[
				['fly', 'Fly away', 'From the cut along its lane, as in the game'],
				['offset', 'Fly, end moved', 'As in the game, the end point moved by the amounts below'],
				['fixed', 'Stay at one point', 'Every hit score shows and stays at the point below'],
			].map(([m, name, desc]) => el('button', {class: 'hsvMode' + (mode === m ? ' selected' : ''), disabled: ro, title: m === 'fixed' ? 'HSV fixedPosition' : m === 'offset' ? 'HSV targetPositionOffset' : '', onclick: () => set(m)}, el('span', {class: 'hsvModeName'}, name), el('span', {class: 'hsvModeDesc'}, desc)))
		)
	);
	const key = mode === 'fixed' ? 'fixedPosition' : mode === 'offset' ? 'targetPositionOffset' : null;
	const diagram = el('div', {class: 'hsvDiagram'});
	const drawDiagram = () => {
		const v = key ? vec(json[key]) : null;
		// a side view (z to the right, y up): the player at z 0, a cut at (z 0.8, y 1.1), the game's end (z 7.55, y 0.15)
		const X = z => 22 + (z + 1) * 19;
		const Y = y => 112 - y * 28;
		let to = {y: 0.15, z: 7.55};
		if (mode === 'offset' && v) to = {y: to.y + (v.y || 0), z: to.z + (v.z || 0)};
		const parts = [
			`<line x1="0" y1="${Y(0)}" x2="380" y2="${Y(0)}" stroke="#666"/>`,
			`<text x="4" y="${Y(0) + 12}" fill="#888" font-size="10">floor</text>`,
			`<circle cx="${X(0)}" cy="${Y(1.7)}" r="6" fill="#bbb"/><line x1="${X(0)}" y1="${Y(1.6)}" x2="${X(0)}" y2="${Y(0)}" stroke="#bbb" stroke-width="2"/><text x="${X(0) - 16}" y="${Y(1.7) - 10}" fill="#aaa" font-size="10">player</text>`,
			`<rect x="${X(0.8) - 4}" y="${Y(1.1) - 4}" width="8" height="8" fill="#e8317d"/><text x="${X(0.8) + 7}" y="${Y(1.1) + 14}" fill="#aaa" font-size="10">cut</text>`,
		];
		if (mode === 'fixed' && v) {
			parts.push(`<circle cx="${X(v.z || 0)}" cy="${Y(v.y || 0)}" r="6" fill="#ffd34d"/><text x="${X(v.z || 0) + 9}" y="${Y(v.y || 0) - 6}" fill="#ffd34d" font-size="10">stays here</text>`);
		} else {
			parts.push(`<path d="M${X(0.8)} ${Y(1.1)} L${X(to.z)} ${Y(to.y)}" stroke="#ffd34d" stroke-dasharray="4 3" fill="none"/>`);
			parts.push(`<circle cx="${X(to.z)}" cy="${Y(to.y)}" r="5" fill="#ffd34d"/><text x="${X(to.z) - 34}" y="${Y(to.y) - 9}" fill="#ffd34d" font-size="10">ends here</text>`);
		}
		diagram.innerHTML = `<svg viewBox="0 0 380 130" width="100%" height="130" role="img" aria-label="Side view of where the hit scores go">${parts.join('')}</svg>`;
	};
	section.append(diagram);
	if (key) {
		const v = vec(json[key]);
		const ranges = {x: [-4, 4], y: [-1, 5], z: [-2, 16]};
		for (const axis of ['x', 'y', 'z']) {
			const out = el('output', {class: 'rowValue'}, Number(v[axis] || 0).toFixed(2));
			section.append(
				el(
					'div',
					{class: 'row range'},
					el('span', {class: 'rowLabel'}, {x: 'Left / right (x)', y: 'Down / up (y)', z: 'Near / far (z)'}[axis]),
					el('input', {
						type: 'range',
						class: 'settingRange',
						min: String(ranges[axis][0]),
						max: String(ranges[axis][1]),
						step: '0.05',
						value: String(v[axis] || 0),
						disabled: ro,
						oninput: e => {
							json[key] = v;
							v[axis] = Number(e.target.value);
							out.textContent = v[axis].toFixed(2);
							E.commit();
							drawDiagram();
						},
					}),
					out
				)
			);
		}
		section.append(el('p', {class: 'hint'}, mode === 'fixed' ? 'In metres from the middle of the play area at the floor: y is the height, z how far ahead.' : 'In metres, added to where the game’s scores end.'));
	}
	drawDiagram();
	return section;
}
