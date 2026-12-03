// The map viewer's tools:
//   - ChroMapper-like seeking: two precision boxes, each a fraction n / d of a beat. The wheel over the scene steps by
//     box 1, Ctrl + wheel by box 2, along the map's BPM timeline onto the grid of the BPM region holding the beat (an
//     editor's grid restarts at a BPM change). On a touch screen a tap opens an editor with steppers instead.
//   - The map's editor bookmarks on the timeline: a tick and its name, on a second row only where names would overlap.
//   - The bar's beat readout, centred time and All effects / No effects toggle.

import {formatSeconds} from './timeline.js';
import {icon} from './icons.js';

export const PRECISION_MIN = 1;
export const PRECISION_MAX = 64;
export const DEFAULT_PRECISION = [
	[1, 4],
	[4, 64],
];
const STORAGE_KEY = 'bsr.seekPrecision';

// A whole number in 1..64, null when there is none.
export function clampValue(v) {
	const n = Math.round(Number(v));
	if (!isFinite(n) || String(v).trim() === '') return null;
	return Math.max(PRECISION_MIN, Math.min(PRECISION_MAX, n));
}

// Doubled or halved (rounded: 3 -> 2, 1 stays 1).
export function scaleValue(v, up) {
	return clampValue(up ? v * 2 : Math.max(1, Math.round(v / 2)));
}

export function nudgeValue(v, up) {
	return clampValue(v + (up ? 1 : -1));
}

// [[n, d], [n, d]], else the defaults.
export function parsePrecision(text) {
	try {
		const v = JSON.parse(text);
		if (Array.isArray(v) && v.length === 2 && v.every(b => Array.isArray(b) && b.length === 2 && b.every(x => clampValue(x) === x))) return v.map(b => b.slice());
	} catch (e) {}
	return DEFAULT_PRECISION.map(b => b.slice());
}

// One step of `step` beats (dir +1 / -1) to the next grid point of the BPM region holding the beat (`origins`: the
// regions' first beats, ascending, the first 0). A region's start is never stepped over; a step back from it lands on
// the previous region's last grid point. Never before beat 0.
export function stepBeat(beat, step, dir, origins = [0]) {
	if (!(step > 0)) return beat;
	const eps = 1e-3;
	let i = 0;
	while (i + 1 < origins.length && origins[i + 1] <= beat + eps) i++;
	const o = origins[i];
	const k = (beat - o) / step;
	const ke = eps / step;
	if (dir > 0) {
		let target = o + (Math.floor(k + ke) + 1) * step;
		if (i + 1 < origins.length && origins[i + 1] < target - eps) target = origins[i + 1];
		return target;
	}
	let target = o + (Math.ceil(k - ke) - 1) * step;
	if (target < o - eps) {
		if (i === 0) return Math.max(0, target);
		const p = origins[i - 1];
		target = p + (Math.ceil((o - p) / step - ke) - 1) * step;
		return Math.max(p, target);
	}
	return target;
}

// A mouse notch (|delta| >= 50 px) is one step; touchpad deltas add up to 100 px per step, forgotten after 400 ms.
// Wheel up = later in the song. Some browsers send Shift + wheel as a horizontal scroll.
export class WheelSteps {
	constructor() {
		this.acc = 0;
		this.at = -Infinity;
	}

	take(e, now) {
		let d = e.deltaY || (e.shiftKey ? e.deltaX : 0);
		if (e.deltaMode === 1) d *= 40;
		else if (e.deltaMode === 2) d *= 800;
		if (!d) return 0;
		if (now - this.at > 400) this.acc = 0;
		this.at = now;
		if (Math.abs(d) >= 50) {
			this.acc = 0;
			return d < 0 ? 1 : -1;
		}
		this.acc += d;
		if (Math.abs(this.acc) < 100) return 0;
		const s = this.acc < 0 ? 1 : -1;
		this.acc = 0;
		return s;
	}
}

export function bookmarkAfter(list, t) {
	return list.find(b => b.time > t + 0.01) || null;
}

// `tolerance`: how far a playing song moved on since a jump, so "previous" right after one goes one further back
export function bookmarkBefore(list, t, tolerance = 0.01) {
	for (let i = list.length - 1; i >= 0; i--) if (list[i].time < t - tolerance) return list[i];
	return null;
}

// Labels start at their tick (right-anchored past the track's end, else cut there), on row 0 when free, else row 1;
// when neither is, the row whose last name can give way the most is cut back (keeping at least `minWidth` px; Infinity:
// whole names only), else the label is left out (row -1). `items`: [{x, width}] by x; returns [{row, left, width}].
export function placeLabels(items, trackWidth, {gap = 4, minWidth = 26} = {}) {
	const out = items.map(it => ({row: -1, left: it.x, width: 0}));
	const last = [-1, -1];
	const end = r => (last[r] < 0 ? -Infinity : out[last[r]].left + out[last[r]].width);
	items.forEach((it, i) => {
		let left = it.x;
		let width = it.width;
		if (left + width > trackWidth) {
			if (it.x - it.width >= 0) left = it.x - it.width;
			else width = trackWidth - it.x;
		}
		if (!(width > 0) || (width < it.width && width < minWidth)) return;
		let row = [0, 1].find(r => left >= end(r) + gap);
		if (row === undefined) {
			// the space each row's last name keeps when cut back to this one's start
			const keep = [0, 1].map(r => (last[r] < 0 ? -Infinity : left - gap - out[last[r]].left));
			const r = keep[1] > keep[0] ? 1 : 0;
			const prev = out[last[r]];
			if (!(keep[r] >= minWidth) || keep[r] >= prev.width) return;
			prev.width = keep[r];
			row = r;
		}
		out[i] = {row, left, width};
		last[row] = i;
	});
	return out;
}

// [r, g, b, a] 0..1 -> {background, dark: whether dark text reads on it}
export function bookmarkCss(color) {
	const c = color || [0.62, 0.62, 0.66, 1];
	const to = v => Math.round(Math.max(0, Math.min(1, v)) * 255);
	const lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
	return {background: `rgb(${to(c[0])}, ${to(c[1])}, ${to(c[2])})`, dark: lum > 0.55};
}

function esc(s) {
	return String(s).replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]);
}

function storageGet(key) {
	try {
		return localStorage.getItem(key);
	} catch (e) {
		return null;
	}
}

function storageSet(key, value) {
	try {
		localStorage.setItem(key, value);
	} catch (e) {}
}

const FRACTION = (n, d) => (d === 1 ? String(n) : `${n}/${d}`);

// an input's [box, part index]
const slotOf = input => [+input.dataset.box, input.dataset.part === 'n' ? 0 : 1];

export class SeekPrecision {
	// actions: {step(box, dir)} (the touch editor's buttons)
	constructor(host, actions) {
		this.actions = actions;
		this.values = parsePrecision(storageGet(STORAGE_KEY));
		const el = (this.el = document.createElement('div'));
		el.id = 'seekPrecision';
		el.className = 'seekPrecision popoverHost';
		el.hidden = true;
		el.setAttribute('role', 'group');
		el.setAttribute('aria-label', 'Seek steps in beats');
		const box = b =>
			`<span class="precisionBox" data-box="${b}" title="${b === 0 ? 'Mouse wheel over the scene' : 'Ctrl + mouse wheel over the scene'}: steps of this many beats (scroll over a value: x2 / ÷2, Shift + scroll: ±1)">` +
			['n', 'd'].map(p => `<input class="precisionValue" data-box="${b}" data-part="${p}" type="text" inputmode="numeric" maxlength="2" autocomplete="off" spellcheck="false" role="spinbutton" aria-valuemin="1" aria-valuemax="64" aria-label="${b === 0 ? 'Wheel' : 'Ctrl + wheel'} step, ${p === 'n' ? 'numerator' : 'denominator'} (beats)" />`).join('<span class="precisionSlash" aria-hidden="true">/</span>') +
			'</span>';
		el.innerHTML = `<span class="precisionIcon" aria-hidden="true">⇕</span>${box(0)}${box(1)}<button type="button" class="precisionOpen" aria-haspopup="dialog" aria-expanded="false" title="Seek steps"></button><div class="popover precisionPopover" role="dialog" aria-label="Seek steps"></div>`;
		host.appendChild(el);
		this.inputs = [...el.querySelectorAll('input.precisionValue')];
		this.popover = el.querySelector('.precisionPopover');
		this.openButton = el.querySelector('.precisionOpen');
		// a touch screen: read-only values; a tap opens the editor
		this.coarse = typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches;
		el.classList.toggle('coarse', this.coarse);
		this.inputs.forEach(input => {
			if (this.coarse) {
				input.readOnly = true;
				input.tabIndex = -1;
			}
			input.addEventListener('wheel', e => this.wheel(e, input), {passive: false});
			input.addEventListener('keydown', e => this.key(e, input));
			input.addEventListener('change', () => this.commit(input));
			input.addEventListener('blur', () => this.commit(input));
			input.addEventListener('focus', () => !this.coarse && input.select());
		});
		el.addEventListener('click', e => {
			if (!this.coarse || e.target.closest('.precisionPopover')) return;
			e.stopPropagation();
			this.openEditor(!el.classList.contains('open'));
		});
		// a press elsewhere closes the editor (touches on the scene make no click)
		document.addEventListener('pointerdown', e => el.classList.contains('open') && !el.contains(e.target) && this.openEditor(false), true);
		this.popover.addEventListener('click', e => {
			// not the field's toggle: a re-render detaches the clicked button from the popover
			e.stopPropagation();
			const b = e.target.closest('button[data-op]');
			if (!b) return;
			const box = +b.dataset.box;
			if (b.dataset.op === 'step') return this.actions.step(box, +b.dataset.dir);
			const part = b.dataset.part === 'n' ? 0 : 1;
			const v = this.values[box][part];
			const next = b.dataset.op === 'x2' ? scaleValue(v, true) : b.dataset.op === 'half' ? scaleValue(v, false) : nudgeValue(v, b.dataset.op === 'plus');
			this.set(box, part, next);
		});
		this.render();
	}

	show(on) {
		this.el.hidden = !on;
		if (!on) this.openEditor(false);
	}

	// beats per step
	step(box) {
		const [n, d] = this.values[box];
		return n / d;
	}

	label(box) {
		return FRACTION(...this.values[box]);
	}

	set(box, part, v) {
		if (v === null) return;
		this.values[box][part] = v;
		storageSet(STORAGE_KEY, JSON.stringify(this.values));
		this.render();
	}

	render() {
		this.inputs.forEach(input => {
			const [box, part] = slotOf(input);
			const v = this.values[box][part];
			if (document.activeElement !== input || input.readOnly) input.value = String(v);
			input.setAttribute('aria-valuenow', String(v));
		});
		this.openButton.setAttribute('aria-label', `Seek steps: wheel ${this.label(0)} beat, Ctrl + wheel ${this.label(1)} beat`);
		if (this.el.classList.contains('open')) this.renderEditor();
	}

	commit(input) {
		const [box, part] = slotOf(input);
		const v = clampValue(input.value);
		if (v === null) input.value = String(this.values[box][part]);
		else this.set(box, part, v);
	}

	wheel(e, input) {
		e.preventDefault();
		e.stopPropagation();
		const d = e.deltaY || (e.shiftKey ? e.deltaX : 0);
		if (!d) return;
		const [box, part] = slotOf(input);
		const v = this.values[box][part];
		this.set(box, part, e.shiftKey ? nudgeValue(v, d < 0) : scaleValue(v, d < 0));
	}

	key(e, input) {
		const [box, part] = slotOf(input);
		const v = this.values[box][part];
		let next = null;
		if (e.key === 'ArrowUp' || e.key === 'ArrowDown') next = e.shiftKey ? nudgeValue(v, e.key === 'ArrowUp') : scaleValue(v, e.key === 'ArrowUp');
		else if (e.key === 'PageUp' || e.key === 'PageDown') next = scaleValue(v, e.key === 'PageUp');
		else if (e.key === 'Home') next = PRECISION_MIN;
		else if (e.key === 'End') next = PRECISION_MAX;
		else if (e.key === 'Enter') {
			this.commit(input);
			input.blur();
		} else if (e.key === 'Escape') {
			input.value = String(v);
			input.blur();
		} else if (e.key.length === 1 && !/[0-9]/.test(e.key) && !e.ctrlKey && !e.metaKey) e.preventDefault();
		if (next !== null) {
			e.preventDefault();
			this.set(box, part, next);
			input.value = String(next);
			input.select();
		}
	}

	openEditor(on) {
		this.el.classList.toggle('open', !!on);
		this.openButton.setAttribute('aria-expanded', String(!!on));
		if (on) this.renderEditor();
	}

	renderEditor() {
		const part = (box, p) => {
			const v = this.values[box][p === 'n' ? 0 : 1];
			const b = (op, text, label) => `<button type="button" class="settingButton" data-op="${op}" data-box="${box}" data-part="${p}" aria-label="${label}">${text}</button>`;
			return `<span class="precisionStepper">${b('half', '÷2', 'Halve')}${b('minus', '−', 'Minus one')}<b>${v}</b>${b('plus', '+', 'Plus one')}${b('x2', '×2', 'Double')}</span>`;
		};
		const row = (box, title) =>
			`<div class="precisionRow"><div class="precisionRowHead"><span>${title}</span><b>${this.label(box)} beat</b></div>${part(box, 'n')}<span class="precisionOver">over</span>${part(box, 'd')}<div class="precisionSteps"><button type="button" class="settingButton" data-op="step" data-box="${box}" data-dir="-1">◀ ${this.label(box)}</button><button type="button" class="settingButton primary" data-op="step" data-box="${box}" data-dir="1">${this.label(box)} ▶</button></div></div>`;
		this.popover.innerHTML = `<div class="popoverTitle">Seek steps</div>${row(0, 'Wheel')}${row(1, 'Ctrl + wheel')}`;
	}
}

const LABEL_FONT = '600 11px system-ui, -apple-system, Segoe UI, sans-serif';
const LABEL_PAD = 12;
const LABEL_MAX = 180;

export class BookmarkStrip {
	// actions: {seek(t), duration()}
	constructor(timeline, actions) {
		this.timeline = timeline;
		this.actions = actions;
		this.list = [];
		this.on = false;
		const el = (this.el = document.createElement('div'));
		el.id = 'bookmarks';
		el.className = 'bookmarks';
		el.hidden = true;
		// beside the timeline, not in it: hovering a name does not raise the graph from under it
		timeline.after(el);
		this.measureCtx = document.createElement('canvas').getContext('2d');
		el.addEventListener('pointerdown', e => {
			const b = e.target.closest('button[data-i]');
			if (!b) return;
			// not the timeline's own seek at the pointer
			e.stopPropagation();
			e.preventDefault();
			const m = this.list[+b.dataset.i];
			if (m) this.actions.seek(m.time);
		});
		new ResizeObserver(() => this.layout()).observe(timeline);
	}

	set(list, on) {
		this.list = list || [];
		this.on = !!on && this.list.length > 0;
		this.el.hidden = !this.on;
		document.body.classList.toggle('mapBookmarks', this.on);
		this.el.innerHTML = this.list
			.map((m, i) => {
				const css = bookmarkCss(m.color);
				const title = `${m.name || 'Bookmark'} · beat ${+m.beat.toFixed(3)} · ${formatSeconds(m.time, true)}`;
				return `<button type="button" tabindex="-1" class="bookmark${css.dark ? ' dark' : ''}" data-i="${i}" style="--bm: ${css.background}" title="${esc(title)}"><span class="bookmarkTick"></span><span class="bookmarkName">${esc(m.name || '')}</span></button>`;
			})
			.join('');
		this.widths = null;
		this.xs = null;
		this.placed = null;
		this.layout();
	}

	layout() {
		if (!this.on) return;
		const w = Math.round(this.timeline.getBoundingClientRect().width);
		const d = this.actions.duration();
		this.laidOutFor = d;
		if (!w || !(d > 0)) return;
		if (!this.widths) {
			this.measureCtx.font = LABEL_FONT;
			this.widths = this.list.map(m => (m.name ? Math.min(LABEL_MAX, Math.ceil(this.measureCtx.measureText(m.name).width) + LABEL_PAD) : 0));
		}
		const xs = (this.xs = this.list.map(m => Math.max(0, Math.min(1, m.time / d)) * w));
		this.width = w;
		// a narrow track: whole names only
		this.placed = placeLabels(
			xs.map((x, i) => ({x, width: this.widths[i]})),
			w,
			{minWidth: w < 600 ? Infinity : 40}
		);
		[...this.el.children].forEach((b, i) => {
			b.style.left = xs[i].toFixed(1) + 'px';
			this.place(i);
		});
	}

	place(i) {
		const b = this.el.children[i];
		const p = this.placed[i];
		b.dataset.row = String(p.row);
		const name = b.lastElementChild;
		name.style.left = (p.left - this.xs[i]).toFixed(1) + 'px';
		name.style.width = p.width + 'px';
	}

	// The timeline's hover label (HTML): the bookmarks within 6 CSS px of x.
	near(x) {
		if (!this.on || !this.xs) return '';
		return this.list
			.filter((m, i) => Math.abs(this.xs[i] - x) <= 6)
			.map(m => `<span class="bookmarkHover" style="--bm: ${bookmarkCss(m.color).background}">${esc(m.name || 'Bookmark')}</span>`)
			.join('\n');
	}

	next(t, dir, playing) {
		return dir > 0 ? bookmarkAfter(this.list, t) : bookmarkBefore(this.list, t, playing ? 0.4 : 0.01);
	}
}

// setting beatTime: whether the bar shows the current beat
export const BEAT_TIME_MODES = ['mapView', 'always', 'off'];
export function beatsShown(mode, mapView) {
	return mode === 'always' || (mode === 'mapView' && !!mapView);
}

// Fixed three decimals so the readout keeps its width. Rounded to the thousandth first: a step lands on its grid line
// within f32 error, which must read x.000, never x.999. '' when not finite.
export const BEAT_DECIMALS = 3;
export function formatBeat(beat) {
	if (typeof beat !== 'number' || !isFinite(beat)) return '';
	const r = Math.round(beat * 1000) / 1000;
	return (r === 0 ? 0 : r).toFixed(BEAT_DECIMALS);
}

// Whether the bar's middle (#barMid, `mid` px) goes in the centre of the row: when asked (barCenterTime) and when each
// half beside it fits the right buttons and the left group's least width, `gap` px apart.
export function centerLayout(on, {row, mid, right, left, gap = 8}) {
	if (!on || !(row > 0)) return false;
	return (row - mid) / 2 - gap >= Math.max(right, left);
}

// environmentEffects 'all' | 'strobeFilter' | 'none': a click turns effects off, and on again to what they were.
// `held`: a map's settings request holds the value; no next value then, the button opens the settings instead.
export function effectsToggle(value, lastOn = 'all', held = false) {
	const on = value !== 'none';
	const label = value === 'strobeFilter' ? 'Strobe filter' : on ? 'All effects' : 'No effects';
	return {on, label, next: held ? null : on ? 'none' : lastOn === 'strobeFilter' ? 'strobeFilter' : 'all', icon: on ? 'lightbulb' : 'lightbulb-slash'};
}

export class EffectsToggle {
	// actions: {openSettings()}
	constructor(button, settings, actions) {
		this.button = button;
		this.settings = settings;
		this.actions = actions;
		this.lastOn = settings.get('environmentEffects') === 'strobeFilter' ? 'strobeFilter' : 'all';
		button.addEventListener('click', e => {
			e.stopPropagation();
			const s = this.state();
			if (s.next === null) return this.actions.openSettings();
			this.settings.set('environmentEffects', s.next);
			this.settings.refreshInputs();
		});
		settings.onChange((x, key) => (key === null || key === 'environmentEffects') && this.render());
		settings.onLayers(() => this.render());
		this.render();
	}

	state() {
		return effectsToggle(this.settings.get('environmentEffects'), this.lastOn, this.settings.holder('environmentEffects') === 'map');
	}

	show(on) {
		this.button.hidden = !on;
	}

	render() {
		const v = this.settings.get('environmentEffects');
		if (v === 'all' || v === 'strobeFilter') this.lastOn = v;
		const s = this.state();
		if (s.label === this.label && s.next === this.next) return;
		this.label = s.label;
		this.next = s.next;
		this.button.querySelector('.effectsIcon').innerHTML = icon(s.icon);
		this.button.classList.toggle('off', !s.on);
		this.button.classList.toggle('held', s.next === null);
		this.button.setAttribute('aria-pressed', String(s.on));
		this.button.setAttribute('aria-label', `Environment effects: ${s.label}`);
		this.button.title = s.next === null ? `Environment effects: ${s.label}, set by this map (Settings: Revert)` : `Environment effects: ${s.label} (click: ${s.next === 'none' ? 'No effects' : s.next === 'strobeFilter' ? 'Strobe filter' : 'All effects'})`;
	}
}
