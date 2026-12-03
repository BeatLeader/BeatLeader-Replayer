// The visual HitScoreVisualizer editor's generators (no DOM). Every operation writes exactly HSV's own fields
// (HitScoreVisualizer 3.7.4, github.com/ErisApps/HitScoreVisualizer, MIT, (c) 2020 Eris: its format tokens, judgments and
// segments, see hsv-config.js).
//
// A text is a list of items, `serialize(parse(text, ctx), ctx) === text` for any text:
//   {k: 'text', v}  literal text; in a token context its '%' is written as '%%'
//   {k: 'tok', v}   a format token letter (an unknown one kept as written)
//   {k: 'tag', v}   a TextMesh Pro tag, verbatim
// Contexts: 'format' (every token), 'td' (time dependence segments: %t %% %n only), 'plain' (no tokens, '%' is literal).

import * as hsv from './hsv-config.js';

export const TOKENS = {
	s: {label: 'total score', hint: 'The cut score (up to 115; 85 for chain heads, 20 for chain links)'},
	b: {label: 'before-cut points', hint: 'Points for the swing before the cut (0-70)'},
	c: {label: 'center points', hint: 'Points for cutting near the center (0-15)'},
	a: {label: 'after-cut points', hint: 'Points for the swing after the cut (0-30)'},
	p: {label: 'score %', hint: 'The cut score as a percent of the maximum'},
	t: {label: 'time dependency', hint: 'How much the cut depended on its timing (0 = not at all), scaled as set under Timing'},
	B: {label: 'before-cut judgment', hint: "The text of the before-cut region the swing's points fall in"},
	C: {label: 'center judgment', hint: 'The text of the center region the points fall in'},
	A: {label: 'after-cut judgment', hint: 'The text of the after-cut region the points fall in'},
	T: {label: 'time dependency judgment', hint: 'The text of the time dependency region the cut falls in'},
	d: {label: 'direction arrow', hint: "An arrow from the cut line toward the note's center"},
	n: {label: 'line break', hint: 'Starts a new line'},
	'%': {label: '% sign', hint: 'A percent sign'},
};
export const CONTEXT_TOKENS = {format: Object.keys(TOKENS), td: ['t', 'n', '%'], plain: []};

export function parse(text, ctx = 'format') {
	const items = [];
	const tokens = ctx !== 'plain';
	let buf = '';
	const flush = () => {
		if (buf) items.push({k: 'text', v: buf});
		buf = '';
	};
	const s = String(text ?? '');
	for (let i = 0; i < s.length; i++) {
		const ch = s[i];
		if (tokens && ch === '%') {
			flush();
			items.push({k: 'tok', v: i + 1 < s.length ? s[i + 1] : ''});
			i++;
			continue;
		}
		if (ch === '<') {
			const end = s.indexOf('>', i + 1);
			const next = s.indexOf('<', i + 1);
			if (end > i && (next < 0 || next > end) && end - i <= 128) {
				flush();
				items.push({k: 'tag', v: s.slice(i, end + 1)});
				i = end;
				continue;
			}
		}
		buf += ch;
	}
	flush();
	return items;
}

export function serialize(items, ctx = 'format') {
	const tokens = ctx !== 'plain';
	return items
		.map(it => {
			if (it.k === 'tok') return '%' + it.v;
			if (it.k === 'tag') return it.v;
			return tokens ? it.v.replace(/%/g, '%%') : it.v;
		})
		.join('');
}

export function tagInfo(raw) {
	const body = raw.slice(1, -1);
	if (body.startsWith('#')) return {name: 'color', value: body, close: false};
	const close = body.startsWith('/');
	const m = /^\/?([a-zA-Z-]+)\s*(?:=\s*"?([^">\s]*)"?)?/.exec(body);
	return {name: m ? m[1].toLowerCase() : body.toLowerCase(), value: m && m[2] !== undefined ? m[2] : null, close};
}

const STYLE_TAGS = {b: 'Bold', i: 'Italic', u: 'Underline', s: 'Strikethrough', size: 'Size', color: 'Color', alpha: 'Transparency', mark: 'Highlight', sup: 'Superscript', sub: 'Subscript', voffset: 'Raised', cspace: 'Letter spacing', 'line-height': 'Line height', lowercase: 'Lowercase', uppercase: 'Uppercase', allcaps: 'Capitals', smallcaps: 'Small capitals', mspace: 'Monospace', width: 'Width', align: 'Alignment', rotate: 'Rotate', scale: 'Stretch', br: 'Line break'};

export function label(it) {
	if (it.k === 'tok') return TOKENS[it.v] ? TOKENS[it.v].label : `%${it.v}`;
	if (it.k === 'text') return it.v.replace(/\n/g, '↵');
	const t = tagInfo(it.v);
	const name = STYLE_TAGS[t.name] || `<${t.name}>`;
	if (t.close) return `end ${name.toLowerCase()}`;
	if (t.name === 'alpha' && t.value) return `${name} ${Math.round((1 - parseInt(t.value.slice(1), 16) / 255) * 100)}%`;
	if (t.name === 'size' && t.value) return `${name} ${t.value}`;
	return name;
}

// The tag at `i`'s partner (same name, nesting counted), -1 when none.
export function partner(items, i) {
	const t = tagInfo(items[i].v);
	if (t.close) {
		let depth = 0;
		for (let k = i - 1; k >= 0; k--) {
			if (items[k].k !== 'tag') continue;
			const u = tagInfo(items[k].v);
			if (u.name !== t.name) continue;
			if (u.close) depth++;
			else if (depth === 0) return k;
			else depth--;
		}
		return -1;
	}
	let depth = 0;
	for (let k = i + 1; k < items.length; k++) {
		if (items[k].k !== 'tag') continue;
		const u = tagInfo(items[k].v);
		if (u.name !== t.name) continue;
		if (!u.close) depth++;
		else if (depth === 0) return k;
		else depth--;
	}
	return -1;
}

// [open, close]; size in percent, color '#rrggbb' or '#rrggbbaa'
export function styleTags(style, value) {
	switch (style) {
		case 'size':
			return [`<size=${value}%>`, '</size>'];
		case 'color':
			return [`<color=${value}>`, '</color>'];
		case 'alpha':
			// TMP's alpha has no closing tag: opaque again after the part
			return [`<alpha=#${value}>`, '<alpha=#FF>'];
		case 'b':
		case 'i':
		case 'u':
		case 's':
		case 'sup':
		case 'sub':
		case 'mark':
		case 'uppercase':
		case 'lowercase':
			return [`<${style}>`, `</${style}>`];
		default:
			throw new Error(`no style ${style}`);
	}
}

// Wraps items [from, to] (inclusive) in a style's tags; a part already wrapped exactly by that style gets the new value
// instead (or loses it with `value === null`).
export function applyStyle(items, from, to, style, value) {
	const out = items.slice();
	if (wrappedBy(out, from, to, style)) {
		if (value === null || value === false) {
			out.splice(to + 1, 1);
			out.splice(from - 1, 1);
			return out;
		}
		const [open, close] = styleTags(style, value);
		out[from - 1] = {k: 'tag', v: open};
		out[to + 1] = {k: 'tag', v: close};
		return out;
	}
	if (value === null || value === false) return out;
	const [open, close] = styleTags(style, value);
	out.splice(to + 1, 0, {k: 'tag', v: close});
	out.splice(from, 0, {k: 'tag', v: open});
	return out;
}

export function wrappedBy(items, from, to, style) {
	if (from <= 0 || to + 1 >= items.length || items[from - 1].k !== 'tag' || items[to + 1].k !== 'tag') return false;
	const a = tagInfo(items[from - 1].v);
	if (style === 'alpha') return a.name === 'alpha' && items[to + 1].v === '<alpha=#FF>';
	return a.name === style && !a.close && partner(items, from - 1) === to + 1;
}

export function stylesAt(items, i) {
	const st = {};
	for (let k = 0; k < i; k++) {
		if (items[k].k !== 'tag') continue;
		const t = tagInfo(items[k].v);
		if (t.name === 'alpha') st.alpha = t.value && t.value.toUpperCase() !== '#FF' ? t.value : undefined;
		else if (t.close) delete st[t.name];
		else st[t.name] = t.value ?? true;
	}
	return st;
}

// A tag takes its partner with it.
export function removeItem(items, i) {
	const out = items.slice();
	if (out[i].k === 'tag') {
		const p = partner(out, i);
		if (p >= 0) {
			out.splice(Math.max(i, p), 1);
			out.splice(Math.min(i, p), 1);
			return out;
		}
	}
	out.splice(i, 1);
	return out;
}

export function insertItem(items, at, item) {
	const out = items.slice();
	out.splice(at, 0, item);
	return out;
}

// A judgment list's (thresholds descending) regions, ascending: {index, from, to (exclusive; the top one ends past
// `max`)}.
export function regions(list, max) {
	const out = [];
	for (let i = list.length - 1; i >= 0; i--) {
		const from = list[i].threshold;
		const to = i > 0 ? list[i - 1].threshold : Math.max(max, from) + (Number.isInteger(max) ? 1 : 1e-6);
		out.push({index: i, from, to});
	}
	return out;
}

// HSV's first threshold <= value from the top, -1 for none
export function regionAt(list, value) {
	for (let i = 0; i < list.length; i++) if (list[i].threshold <= value) return i;
	return -1;
}

// A copy of the region takes [value, its top).
export function splitRegion(list, index, value) {
	const out = list.map(x => ({...x}));
	const src = out[index];
	if (value <= src.threshold || (index > 0 && value >= out[index - 1].threshold)) return out;
	const copy = JSON.parse(JSON.stringify(src));
	copy.threshold = value;
	out.splice(index, 0, copy);
	// the top region cannot fade (HSV's rule)
	if (index === 0 && copy.fade) copy.fade = false;
	return out;
}

// Keeps the threshold `step` apart from its neighbours.
export function moveThreshold(list, index, value, step = 1) {
	const out = list.map(x => ({...x}));
	const hi = index > 0 ? out[index - 1].threshold - step : Infinity;
	const lo = index + 1 < out.length ? out[index + 1].threshold + step : -Infinity;
	let v = Math.min(hi, Math.max(lo, value));
	v = step >= 1 ? Math.round(v) : Math.round(v / step) * step;
	out[index].threshold = step >= 1 ? v : Number(v.toFixed(6));
	return out;
}

// The region below grows up to the removed one's top; the top region cannot fade (HSV's rule).
export function removeRegion(list, index) {
	const out = list.map(x => ({...x}));
	out.splice(index, 1);
	if (out.length && out[0].fade) out[0].fade = false;
	return out;
}

export const SAMPLE_CUTS = [
	{label: '115', before: 70, center: 15, after: 30},
	{label: '113', before: 70, center: 13, after: 30},
	{label: '110', before: 70, center: 12, after: 28},
	{label: '106', before: 68, center: 10, after: 28},
	{label: '100', before: 65, center: 9, after: 26},
	{label: '90', before: 60, center: 8, after: 22},
	{label: '70', before: 45, center: 5, after: 20},
];

// The parts in proportion to their maximums (70 / 15 / 30; a chain head's after part 0).
export function sampleAt(total, gameplay = 'normal', td = 0.12) {
	const aMax = gameplay === 'chainHead' ? 0 : 30;
	const max = 70 + 15 + aMax;
	const t = Math.max(0, Math.min(max, Math.round(total)));
	const center = Math.round((t * 15) / max);
	const after = Math.round((t * aMax) / max);
	return sampleDetails({before: t - center - after, center, after}, gameplay, td);
}

export function sampleDetails(sample, gameplay = 'normal', td = 0.12) {
	const max = gameplay === 'chainHead' ? 85 : gameplay === 'chainLink' ? 20 : 115;
	const after = gameplay === 'chainHead' ? 0 : sample.after;
	const total = gameplay === 'chainLink' ? 20 : sample.before + sample.center + after;
	const z = Math.min(0.99, Math.max(0, td));
	return {gameplay, before: sample.before, center: sample.center, after, total, max, cutNormal: [Math.sqrt(1 - z * z) * 0.6, Math.sqrt(1 - z * z) * 0.8, z], notePosition: [0, 1, 0], cutPoint: [0.04, 1.03, 0]};
}

// What is wrong with a config's JSON: [{list, message, fix: {label, apply(json) in place}}].
export function explain(json) {
	const out = [];
	const lists = [
		['judgments', 'Score regions', true],
		['chainHeadJudgments', 'Chain head regions', true],
		['beforeCutAngleJudgments', 'Before-cut regions', false],
		['accuracyJudgments', 'Center regions', false],
		['afterCutAngleJudgments', 'After-cut regions', false],
		['timeDependenceJudgments', 'Time dependency regions', false],
	];
	for (const [key, name, required] of lists) {
		const list = json[key];
		if (!Array.isArray(list)) {
			if (required) out.push({list: key, message: `${name}: there are none; a config needs at least one.`, fix: {label: 'Add one', apply: j => (j[key] = [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}])}});
			continue;
		}
		if (required && list.length === 0) {
			out.push({list: key, message: `${name}: there are none; a config needs at least one.`, fix: {label: 'Add one', apply: j => j[key].push({threshold: 0, text: '%s', color: [1, 1, 1, 1]})}});
			continue;
		}
		const ts = list.map(x => Number(x.threshold) || 0);
		const sorted = ts.every((t, i) => i === 0 || ts[i - 1] > t);
		const dup = ts.find((t, i) => ts.indexOf(t) !== i);
		if (dup !== undefined) {
			out.push({list: key, message: `${name}: two regions start at ${dup}. Each region needs its own starting value.`, fix: {label: 'Merge them', apply: j => (j[key] = j[key].filter((x, i, a) => a.findIndex(y => y.threshold === x.threshold) === i))}});
		} else if (!sorted) {
			out.push({list: key, message: `${name}: the regions are out of order (HSV wants the highest first).`, fix: {label: 'Sort them', apply: j => j[key].sort((a, b) => b.threshold - a.threshold)}});
		}
		if (required && list[0] && list[0].fade) {
			out.push({list: key, message: `${name}: the top region fades, but nothing is above it to fade into.`, fix: {label: 'Stop its fade', apply: j => (j[key][0].fade = false)}});
		}
	}
	const p = json.timeDependenceDecimalPrecision;
	if (p !== undefined && (p < 0 || p > 99)) out.push({list: 'timing', message: 'Time dependency decimals must be 0 to 99.', fix: {label: 'Use 1', apply: j => (j.timeDependenceDecimalPrecision = 1)}});
	const o = json.timeDependenceDecimalOffset;
	if (o !== undefined && (o < 0 || o > 38)) out.push({list: 'timing', message: 'The time dependency scale must be 10^0 to 10^38.', fix: {label: 'Use ×100', apply: j => (j.timeDependenceDecimalOffset = 2)}});
	return out;
}

// HSV reads property names case-insensitively; the editor edits the camelCase ones. canonicalKeys renames keys that
// differ only in case, in place, and returns how many.
const KEYS = ['majorVersion', 'minorVersion', 'patchVersion', 'displayMode', 'useFixedPos', 'fixedPosX', 'fixedPosY', 'fixedPosZ', 'fixedPosition', 'targetPositionOffset', 'doIntermediateUpdates', 'assumeMaxPostSwing', 'judgments', 'chainHeadJudgments', 'chainLinkDisplay', 'beforeCutAngleJudgments', 'accuracyJudgments', 'afterCutAngleJudgments', 'timeDependenceDecimalPrecision', 'timeDependenceDecimalOffset', 'timeDependenceJudgments', 'randomizeBadCutDisplays', 'badCutDisplays', 'randomizeMissDisplays', 'missDisplays'];
const ITEM_KEYS = ['threshold', 'text', 'color', 'fade', 'type', 'x', 'y', 'z'];
function renameKeys(obj, names) {
	if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return 0;
	let n = 0;
	for (const name of names) {
		if (Object.prototype.hasOwnProperty.call(obj, name)) continue;
		const k = Object.keys(obj).find(x => x.toLowerCase() === name.toLowerCase());
		if (k === undefined) continue;
		obj[name] = obj[k];
		delete obj[k];
		n++;
	}
	return n;
}
export function canonicalKeys(json) {
	let n = renameKeys(json, KEYS);
	if (!json || typeof json !== 'object') return n;
	for (const k of ['judgments', 'chainHeadJudgments', 'beforeCutAngleJudgments', 'accuracyJudgments', 'afterCutAngleJudgments', 'timeDependenceJudgments', 'badCutDisplays', 'missDisplays']) {
		if (Array.isArray(json[k])) for (const it of json[k]) n += renameKeys(it, ITEM_KEYS);
	}
	for (const k of ['chainLinkDisplay', 'fixedPosition', 'targetPositionOffset']) n += renameKeys(json[k], ITEM_KEYS);
	return n;
}

// A new config's start points; `current`: the selected config's entry {name, kind, json}.
export function startPoints(current) {
	const norm = j => hsv.writeConfig(hsv.loadConfig(j).config);
	const out = [
		{id: 'hsv-default', name: "HitScoreVisualizer's default", note: 'Colored score regions, + / − marks for the swing parts', make: () => norm(hsv.hsvDefaultConfig())},
		{id: 'hsv-vanilla', name: 'Like the game', note: "HitScoreVisualizer's imitation of the game's grey scores", make: () => norm(hsv.hsvVanillaConfig())},
		{id: 'master', name: 'Classic', note: 'The score in the classic viewer’s judgment colors', make: () => norm(hsv.masterConfig())},
		{
			id: 'blank',
			name: 'Blank',
			note: 'One white region showing the score',
			make: () => norm({majorVersion: 3, minorVersion: 7, patchVersion: 4, displayMode: 'Format', judgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}], chainHeadJudgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}]}),
		},
	];
	if (current && current.json && current.kind === 'hsv') out.unshift({id: 'current', name: `A copy of “${current.name}”`, note: 'The config selected now', make: () => JSON.parse(JSON.stringify(current.json))});
	return out;
}

// A note (not an error) on the values no region covers.
export function coverage(list, min, required) {
	if (!Array.isArray(list) || !list.length) return null;
	const low = list[list.length - 1].threshold;
	if (low <= min) return null;
	return required ? `Scores below ${low} have no region: they show the plain number in white.` : `Below ${low} no region applies: the part shows nothing.`;
}
