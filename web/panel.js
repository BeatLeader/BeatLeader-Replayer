// The settings panel's behaviours: whole-row switch toggles, key isolation from the player's shortcuts, the page's own
// dropdown list for select.settingSelect, select steppers, per-row / per-section resets to defaults, the camera peek,
// the links between tabs and the tabs' inner tabs.

import {defaults} from './settings.js';
import {OBJECT_KINDS} from './query.js';

const $ = id => document.getElementById(id);

// The row's only control when it is a switch (a checkbox in label.switch), else null.
function rowSwitch(row) {
	const controls = [...row.querySelectorAll('input, select, textarea, button')].filter(el => !el.classList.contains('rowReset'));
	if (controls.length !== 1) return null;
	const c = controls[0];
	return c.type === 'checkbox' && c.closest('.switch') ? c : null;
}

function setupRowToggles(root) {
	root.addEventListener('click', e => {
		const row = e.target.closest('.row');
		if (!row || !root.contains(row)) return;
		if (e.target.closest('input, select, textarea, button, a, label, [tabindex]')) return;
		const input = rowSwitch(row);
		if (!input || input.disabled) return;
		input.click();
	});
	// the row label names the switch for screen readers
	let n = 0;
	root.querySelectorAll('.row').forEach(row => {
		const input = rowSwitch(row);
		const label = row.querySelector('.rowLabel');
		if (!input || !label || input.hasAttribute('aria-labelledby')) return;
		if (!label.id) label.id = 'rowLabel' + n++;
		input.setAttribute('aria-labelledby', label.id);
	});
}

const NAV = new Set(['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown']);
const TEXT_TYPES = new Set(['text', 'search', 'url', 'email', 'number', 'password', 'tel', 'date', 'time']);
const PANELS = '#settingsContainer, .popover, #playlistPanel, #playlistPicker, #selectMenu';

// Whether the key belongs to the focused control, so no player shortcut may take it: inside the settings panel every
// key but Esc and the F keys; elsewhere the keys the focused control uses.
export function controlOwnsKey(e) {
	const t = e.target;
	if (!t || t.nodeType !== 1) return false;
	if (e.key === 'Escape' || /^F\d+$/.test(e.key) || e.ctrlKey || e.metaKey) return false;
	if (t.closest('#settingsContainer')) return true;
	const tag = t.tagName;
	const space = e.key === ' ' || e.key === 'Enter';
	if (t.isContentEditable || tag === 'TEXTAREA') return true;
	if (tag === 'INPUT') {
		const type = (t.type || 'text').toLowerCase();
		if (TEXT_TYPES.has(type)) return true;
		if (type === 'range') return NAV.has(e.key);
		if (type === 'checkbox') return e.key === ' ';
		if (type === 'radio') return e.key === ' ' || NAV.has(e.key);
		return space;
	}
	// arrows, Space / Enter and type-ahead letters
	if (tag === 'SELECT') return NAV.has(e.key) || space || e.key.length === 1;
	if (!t.closest(PANELS)) return false;
	if (tag === 'BUTTON' || tag === 'SUMMARY' || tag === 'A') return space;
	// the panels' own widgets (the HSV editor's handles and chips, list items)
	if (t.hasAttribute('tabindex') || t.hasAttribute('role')) return space || NAV.has(e.key) || e.key === 'Delete' || e.key === 'Backspace';
	return false;
}

function setupKeyIsolation() {
	// on <html>: after the control's own handlers, before the document's, where every shortcut listens
	document.documentElement.addEventListener('keydown', e => controlOwnsKey(e) && e.stopPropagation());
}

const eligible = t => {
	const s = t && t.closest ? t.closest('select') : null;
	return s && s.classList.contains('settingSelect') && !s.disabled && !s.multiple ? s : null;
};

function fire(el, ...types) {
	types.forEach(type => el.dispatchEvent(new Event(type, {bubbles: true})));
}

// iOS / iPadOS (iPadOS Safari names itself a Mac with touch points): a select focused while a tap or click is handled
// shows the system picker too, so the page's list must open without moving the focus there.
export function focusOpensPicker(nav = typeof navigator !== 'undefined' ? navigator : null) {
	if (!nav) return false;
	return /^(iPhone|iPad|iPod)/.test(nav.platform || '') || (nav.platform === 'MacIntel' && nav.maxTouchPoints > 1);
}

// As a pick in the native list would: input + change.
export function pickOption(sel, value) {
	if (sel.value === value) return;
	sel.value = value;
	fire(sel, 'input', 'change');
}

class Dropdown {
	constructor() {
		this.sel = null;
		this.list = null;
		this.items = [];
		this.active = -1;
		this.typed = '';
		this.typedAt = 0;
		this.focusOpensPicker = focusOpensPicker();
		document.addEventListener('mousedown', e => this.down(e), true);
		document.addEventListener('touchend', e => this.touch(e), {capture: true, passive: false});
		document.addEventListener('keydown', e => this.key(e), true);
		document.addEventListener(
			'pointerdown',
			e => {
				if (this.sel && !this.list.contains(e.target) && !this.sel.contains(e.target)) this.close();
			},
			true
		);
		document.addEventListener('scroll', e => this.sel && !this.list.contains(e.target) && this.close(), true);
		window.addEventListener('resize', () => this.close());
		window.addEventListener('blur', () => this.close());
	}

	// The select takes the focus (its keys then move the list) unless that would open the system picker too.
	down(e) {
		if (e.button !== 0) return;
		const s = eligible(e.target);
		if (!s) return;
		e.preventDefault();
		if (!this.focusOpensPicker) s.focus({preventScroll: true});
		if (this.sel === s) this.close();
		else this.open(s);
	}

	// A tap cancels the native picker (the mouse events and click after the touch) and never focuses the select: on iOS
	// a focus inside the touch's handler shows the system picker over the page's list.
	touch(e) {
		const s = eligible(e.target);
		if (!s || !e.cancelable) return;
		e.preventDefault();
		if (this.sel === s) this.close();
		else this.open(s);
	}

	key(e) {
		const s = this.sel;
		// an open list takes the select's keys, or the page's while nothing has the focus (a tap's list leaves it)
		if (s && (e.target === s || e.target === document.body || e.target === document.documentElement)) {
			const k = e.key;
			let handled = true;
			if (k === 'ArrowDown') this.move(1);
			else if (k === 'ArrowUp') this.move(-1);
			else if (k === 'PageDown') this.move(8);
			else if (k === 'PageUp') this.move(-8);
			else if (k === 'Home') this.move(-Infinity);
			else if (k === 'End') this.move(Infinity);
			else if (k === 'Enter' || k === ' ') this.choose(this.active);
			else if (k === 'Escape') this.close();
			else if (k === 'Tab') {
				this.close();
				handled = false;
			} else if (k.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) this.typeAhead(k);
			else handled = false;
			if (handled) {
				e.preventDefault();
				e.stopPropagation();
			}
			return;
		}
		const t = eligible(e.target);
		if (!t || e.ctrlKey || e.metaKey) return;
		if (e.key === ' ' || e.key === 'Enter' || e.key === 'F4' || (e.altKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp'))) {
			e.preventDefault();
			this.open(t);
		} else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			// closed: one option per press (the browsers differ)
			e.preventDefault();
			stepSelect(t, e.key === 'ArrowDown' ? 1 : -1, false);
		}
	}

	open(s) {
		this.close();
		this.sel = s;
		// a pick gives the focus back only when the select had it: on iOS a focus there would open the system picker
		this.refocus = document.activeElement === s;
		this.host = s.closest('#settingsContainer, #playlistPanel') || document.body;
		const list = (this.list = document.createElement('div'));
		list.id = 'selectMenu';
		list.className = 'selectMenu';
		list.setAttribute('role', 'listbox');
		if (s.getAttribute('aria-label') || s.title) list.setAttribute('aria-label', s.getAttribute('aria-label') || s.title);
		list.style.position = this.host === document.body ? 'fixed' : 'absolute';
		list.addEventListener('mousedown', e => e.preventDefault());
		this.render();
		this.host.appendChild(list);
		s.setAttribute('aria-expanded', 'true');
		s.setAttribute('aria-controls', 'selectMenu');
		this.place();
		this.scrollToActive();
		// options may arrive later (the color presets load on first use)
		this.observer = new MutationObserver(() => {
			this.render();
			this.place();
		});
		this.observer.observe(s, {childList: true, subtree: true, characterData: true});
		const watch = () => {
			if (!this.sel) return;
			if (!s.isConnected || !s.getClientRects().length) return this.close();
			this.place();
			this.raf = requestAnimationFrame(watch);
		};
		this.raf = requestAnimationFrame(watch);
	}

	close() {
		if (!this.sel) return;
		cancelAnimationFrame(this.raf);
		if (this.observer) this.observer.disconnect();
		this.sel.setAttribute('aria-expanded', 'false');
		this.sel.removeAttribute('aria-activedescendant');
		this.list.remove();
		this.sel = this.list = null;
		this.items = [];
	}

	render() {
		const s = this.sel;
		const list = this.list;
		const scroll = list.scrollTop;
		list.textContent = '';
		this.items = [];
		const add = (o, group) => {
			if (o.hidden) return;
			const i = this.items.length;
			const el = document.createElement('div');
			el.className = 'selectOption' + (group ? ' inGroup' : '') + (o.disabled ? ' disabled' : '') + (o.value === s.value ? ' selected' : '');
			el.id = 'selectMenuOption' + i;
			el.setAttribute('role', 'option');
			el.setAttribute('aria-selected', o.value === s.value ? 'true' : 'false');
			if (o.disabled) el.setAttribute('aria-disabled', 'true');
			el.textContent = o.textContent;
			if (o.title) el.title = o.title;
			el.addEventListener('pointermove', () => this.setActive(i, false));
			el.addEventListener('click', () => this.choose(i));
			list.appendChild(el);
			this.items.push({el, option: o});
		};
		for (const child of s.children) {
			if (child.tagName === 'OPTGROUP') {
				const h = document.createElement('div');
				h.className = 'selectGroup';
				h.textContent = child.label;
				list.appendChild(h);
				[...child.children].forEach(o => add(o, true));
			} else if (child.tagName === 'OPTION') add(child, false);
		}
		list.scrollTop = scroll;
		this.setActive(Math.max(0, this.items.findIndex(x => x.option.value === s.value)), false);
	}

	setActive(i, scroll = true) {
		if (!this.items.length) return;
		this.active = Math.max(0, Math.min(this.items.length - 1, i));
		this.items.forEach((x, k) => x.el.classList.toggle('active', k === this.active));
		this.sel.setAttribute('aria-activedescendant', this.items[this.active].el.id);
		if (scroll) this.scrollToActive();
	}

	scrollToActive() {
		const x = this.items[this.active];
		if (!x) return;
		const el = x.el;
		const list = this.list;
		if (el.offsetTop < list.scrollTop) list.scrollTop = el.offsetTop - 4;
		else if (el.offsetTop + el.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = el.offsetTop + el.offsetHeight - list.clientHeight + 4;
	}

	move(d) {
		const n = this.items.length;
		if (!n) return;
		let i = d === -Infinity ? -1 : d === Infinity ? n : this.active;
		const dir = d > 0 ? 1 : -1;
		let steps = Number.isFinite(d) ? Math.abs(d) : 1;
		let last = this.active;
		while (steps > 0) {
			i += dir;
			if (i < 0 || i >= n) break;
			if (!this.items[i].option.disabled) {
				last = i;
				steps--;
			}
		}
		this.setActive(last);
	}

	typeAhead(ch) {
		const now = performance.now();
		this.typed = now - this.typedAt < 700 ? this.typed + ch.toLowerCase() : ch.toLowerCase();
		this.typedAt = now;
		const n = this.items.length;
		const start = this.typed.length > 1 ? this.active : this.active + 1;
		for (let k = 0; k < n; k++) {
			const i = (start + k) % n;
			const x = this.items[i];
			if (!x.option.disabled && x.option.textContent.trim().toLowerCase().startsWith(this.typed)) return this.setActive(i);
		}
	}

	choose(i) {
		const x = this.items[i];
		if (!x || x.option.disabled) return;
		const s = this.sel;
		const refocus = this.refocus;
		this.close();
		if (refocus) s.focus({preventScroll: true});
		pickOption(s, x.option.value);
	}

	// Under the select (above when there is more room), inside the panel holding it or the viewport, right edges aligned.
	place() {
		const s = this.sel;
		const list = this.list;
		const r = s.getBoundingClientRect();
		const body = this.host === document.body;
		const hr = body ? {left: 0, top: 0, right: innerWidth, bottom: innerHeight, width: innerWidth} : this.host.getBoundingClientRect();
		const m = 6;
		list.style.minWidth = Math.round(r.width) + 'px';
		list.style.maxWidth = Math.max(120, hr.width - 2 * m) + 'px';
		// scrollHeight holds the content's height under a max-height too; resetting max-height here (place() runs every
		// frame) would clamp the list's scroll to the top
		const natural = list.scrollHeight + 2;
		const below = hr.bottom - m - r.bottom - 4;
		const above = r.top - 4 - (hr.top + m);
		const down = below >= Math.min(natural, 180) || below >= above;
		const maxH = Math.max(60, Math.min(340, down ? below : above));
		list.style.maxHeight = maxH + 'px';
		const h = Math.min(natural, maxH);
		const w = list.offsetWidth;
		let left = Math.max(hr.left + m, Math.min(hr.right - m - w, r.right - w));
		let top = down ? r.bottom + 4 : r.top - 4 - h;
		if (!body) {
			left -= hr.left + this.host.clientLeft;
			top -= hr.top + this.host.clientTop;
		}
		list.style.left = Math.round(left) + 'px';
		list.style.top = Math.round(top) + 'px';
	}
}

// Skips disabled options and the select's data-step-skip value. A select whose options load on first use gets them
// first.
export async function stepSelect(sel, dir, wrap = true) {
	if (sel.dataset.stepSkip && sel.options.length <= 2) {
		sel.dispatchEvent(new Event('pointerdown'));
		await new Promise(resolve => {
			const done = () => (obs.disconnect(), clearTimeout(timer), resolve());
			const obs = new MutationObserver(() => sel.options.length > 2 && done());
			obs.observe(sel, {childList: true});
			const timer = setTimeout(done, 1500);
		});
	}
	const options = [...sel.options].filter(o => !o.disabled && !o.hidden && o.value !== sel.dataset.stepSkip);
	if (!options.length) return;
	const i = options.findIndex(o => o.value === sel.value);
	let next = i < 0 ? (dir > 0 ? 0 : options.length - 1) : i + dir;
	if (next < 0 || next >= options.length) {
		if (!wrap) return;
		next = (next + options.length) % options.length;
	}
	pickOption(sel, options[next].value);
}

function setupSteppers() {
	document.addEventListener('click', e => {
		const b = e.target.closest('.stepButton');
		if (!b) return;
		const sel = $(b.dataset.for);
		if (sel) stepSelect(sel, parseInt(b.dataset.step, 10) || 1);
	});
	// the wheel steps only while the stepper has the focus (a panel scroll passing over it changes nothing)
	let last = 0;
	document.addEventListener(
		'wheel',
		e => {
			const box = e.target.closest && e.target.closest('.selectStepper');
			if (!box || !box.contains(document.activeElement) || !e.deltaY) return;
			e.preventDefault();
			const now = performance.now();
			if (now - last < 90) return;
			last = now;
			const sel = box.querySelector('select');
			if (sel) stepSelect(sel, e.deltaY > 0 ? 1 : -1);
		},
		{passive: false}
	);
}

// Containers whose controls are not settings. (Controls bound to a setting by another id name it in data-key.)
const NOT_SETTINGS = '#hsvEditor, #profileColors, #hsvImport, #playlistOpenContainer';

// Ranges store strings ("20"), the defaults numbers; colors compare in any case.
const norm = v => {
	if (typeof v === 'string') {
		if (/^#[0-9a-f]{6}$/i.test(v)) return v.toLowerCase();
		if (v.trim() !== '' && isFinite(Number(v))) return String(Number(v));
		return v;
	}
	return typeof v === 'object' ? JSON.stringify(v) : String(v);
};

class Resets {
	constructor(settings, panel) {
		this.settings = settings;
		this.panel = panel;
		// the object switches are page values, shown by default
		this.defaults = {...defaults(), ...Object.fromEntries(OBJECT_KINDS.map(([, key]) => [key, true]))};
		this.rows = [];
		this.sections = [];
		panel.querySelectorAll('.settings-tab-pane').forEach(pane => this.scan(pane));
		settings.onChange(() => this.schedule());
		settings.onLayers(() => this.schedule());
		this.refresh();
		// a slider's double-click resets it
		panel.addEventListener('dblclick', e => {
			const el = e.target.closest('input[type=range]');
			const c = el && this.controlOf(el);
			if (c && !el.disabled && !el.dataset.key) this.apply([c]);
		});
		this.toast = document.createElement('div');
		this.toast.className = 'panelToast';
		this.toast.setAttribute('role', 'status');
		panel.appendChild(this.toast);
	}

	// {el, key} for a control bound to a setting, else null
	controlOf(el) {
		if (el.closest(NOT_SETTINGS)) return null;
		const key = el.id in this.defaults ? el.id : el.dataset.key;
		return key && key in this.defaults ? {el, key} : null;
	}

	controlsIn(root) {
		const list = [];
		root.querySelectorAll('input, select').forEach(el => {
			const c = this.controlOf(el);
			if (c) list.push(c);
		});
		root.querySelectorAll('.segmented.volumeMode').forEach(el => !el.closest('#volumeSliderContainer') && list.push({el, key: 'volumeMixed'}));
		return list;
	}

	scan(pane) {
		// a ↺ in each row's label
		pane.querySelectorAll('.row').forEach(row => {
			if (row.closest(NOT_SETTINGS)) return;
			const controls = this.controlsIn(row);
			if (!controls.length) return;
			const label = row.querySelector('.rowLabel');
			if (!label) return;
			const b = document.createElement('button');
			b.type = 'button';
			b.className = 'rowReset';
			b.setAttribute('aria-label', 'Reset to default');
			b.innerHTML = '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7"/><path d="M3 4v5h5"/></svg>';
			b.addEventListener('click', e => {
				e.stopPropagation();
				this.apply(controls);
			});
			label.appendChild(b);
			this.rows.push({row, controls, button: b});
		});
		// a section: an h3 and what follows it up to the next h3
		pane.querySelectorAll('h3').forEach(h => {
			if (h.closest(NOT_SETTINGS)) return;
			const controls = [];
			let el = h.nextElementSibling;
			while (el && el.tagName !== 'H3' && !el.querySelector('h3')) {
				controls.push(...this.controlsIn(el));
				el = el.nextElementSibling;
			}
			if (!controls.length) return;
			const name = h.textContent.trim();
			const b = document.createElement('button');
			b.type = 'button';
			b.className = 'sectionReset';
			b.textContent = 'Reset';
			b.title = `Reset "${name}" to its defaults`;
			b.addEventListener('click', () => this.apply(controls, name));
			h.appendChild(b);
			this.sections.push({h, controls, button: b});
		});
	}

	// Compares the value a change of the control would write: the page's when the page holds the key, else the user's.
	changed(key) {
		const v = this.settings.holder(key) === 'page' ? this.settings.get(key) : this.settings.userValue(key);
		return norm(v) !== norm(this.defaults[key]);
	}

	describe(key, el) {
		const d = this.defaults[key];
		if (el.type === 'checkbox') return d ? 'on' : 'off';
		if (el.tagName === 'SELECT') {
			const o = [...el.options].find(x => x.value === String(d));
			return o ? o.textContent : String(d);
		}
		if (key === 'volumeMixed') return d ? 'Mixer' : 'Simple';
		// a hidden input (the Notes tab's gradients) names its default
		if (el.type === 'hidden' && el.dataset.defaultName) return el.dataset.defaultName;
		return String(d);
	}

	schedule() {
		if (this.pending) return;
		this.pending = requestAnimationFrame(() => {
			this.pending = 0;
			this.refresh();
		});
	}

	refresh() {
		for (const r of this.rows) {
			const ch = r.controls.some(c => this.changed(c.key));
			r.row.classList.toggle('changed', ch);
			if (ch) r.button.title = 'Reset to default (' + r.controls.map(c => this.describe(c.key, c.el)).join(', ') + ')';
		}
		// rows locked by a map's settings request don't count
		for (const s of this.sections) s.h.classList.toggle('changed', s.controls.some(c => this.changed(c.key) && !c.el.disabled));
	}

	// Sets each control as the user would (through its own events), selects last: a preset select re-applies what it
	// stands for.
	apply(controls, title = null) {
		const todo = controls.filter(c => this.changed(c.key) && !c.el.disabled);
		if (!todo.length) return;
		const before = todo.map(c => ({c, value: this.settings.get(c.key)}));
		const order = [...todo].sort((a, b) => (a.el.tagName === 'SELECT') - (b.el.tagName === 'SELECT'));
		order.forEach(c => this.set(c, this.defaults[c.key]));
		if (title) this.notify(`"${title}" back to its defaults (${todo.length} setting${todo.length > 1 ? 's' : ''}).`, () => before.forEach(({c, value}) => this.set(c, value)));
		this.refresh();
	}

	set({el, key}, value) {
		if (key === 'volumeMixed') {
			const b = el.querySelector(`button[data-mixed="${!!value}"]`);
			if (b) b.click();
		} else if (el.type === 'checkbox') {
			if (el.checked === !!value) return;
			el.checked = !!value;
			fire(el, 'input', 'change');
		} else if (el.tagName === 'SELECT') {
			pickOption(el, String(value));
		} else {
			el.value = value;
			fire(el, 'input', 'change');
		}
	}

	notify(text, undo) {
		const t = this.toast;
		t.textContent = '';
		const span = document.createElement('span');
		span.textContent = text;
		const b = document.createElement('button');
		b.type = 'button';
		b.className = 'settingButton';
		b.textContent = 'Undo';
		b.addEventListener('click', () => {
			undo();
			this.refresh();
			t.classList.remove('shown');
		});
		t.append(span, b);
		t.classList.add('shown');
		clearTimeout(this.toastTimer);
		this.toastTimer = setTimeout(() => t.classList.remove('shown'), 8000);
	}
}

// The camera peek: while a camera setting is adjusted only its row stays and the side view's frame is outlined.

// {camera: the Camera tab section's h3[data-camera], row}, or null
function cameraOf(el) {
	const row = el.closest('.row');
	if (!row || !row.closest('.settings-tab-pane[data-tab="camera"]')) return null;
	let h = row.previousElementSibling;
	while (h && h.tagName !== 'H3') h = h.previousElementSibling;
	return h && h.dataset.camera ? {camera: h.dataset.camera, row} : null;
}

// As bsr_engine::side_views lays them out: a quarter of the canvas wide, 1.333 wide per high, in its corner (the whole
// canvas while fullscreen); null for the first person view.
function viewRect(camera) {
	const canvas = $('view');
	if (!canvas || camera === 'fpv') return null;
	const c = canvas.getBoundingClientRect();
	const name = camera[0].toUpperCase() + camera.slice(1);
	const full = $('orthographic' + name + 'Fullscreen');
	if (full && full.classList.contains('inFullscreen')) return {left: c.left, top: c.top, width: c.width, height: c.height};
	const px = canvas.width / (c.width || 1);
	const w = Math.round(canvas.width / 4) / px;
	const h = Math.round(Math.round(canvas.width / 4) / 1.333) / px;
	const right = camera === 'back' || camera === 'right';
	const bottom = camera === 'back' || camera === 'top';
	return {left: right ? c.right - w : c.left, top: bottom ? c.bottom - h : c.top, width: w, height: h};
}

function setupPeek(panel, settings) {
	const frame = document.createElement('div');
	frame.id = 'peekFrame';
	document.body.appendChild(frame);
	let peeking = null;
	let endTimer = 0;
	const showFrame = camera => {
		const name = camera && camera !== 'fpv' ? 'orthographic' + camera[0].toUpperCase() + camera.slice(1) + 'Enabled' : null;
		const r = name && settings.get(name) ? viewRect(camera) : null;
		frame.classList.toggle('shown', !!r);
		if (r) Object.assign(frame.style, {left: r.left + 'px', top: r.top + 'px', width: r.width + 'px', height: r.height + 'px'});
	};
	const start = hit => {
		clearTimeout(endTimer);
		if (peeking && peeking.row !== hit.row) peeking.row.classList.remove('peekRow');
		peeking = hit;
		hit.row.classList.add('peekRow');
		panel.classList.add('peek');
		// the bar too: it covers the Back and Top views' lower part
		document.body.classList.add('peeking');
		showFrame(hit.camera);
	};
	const end = (delay = 250) => {
		clearTimeout(endTimer);
		endTimer = setTimeout(() => {
			if (!peeking) return;
			peeking.row.classList.remove('peekRow');
			peeking = null;
			panel.classList.remove('peek');
			document.body.classList.remove('peeking');
			frame.classList.remove('shown');
		}, delay);
	};
	panel.addEventListener('pointerdown', e => {
		const hit = e.target.closest('input[type=range]') && cameraOf(e.target);
		if (hit) start(hit);
	});
	window.addEventListener('pointerup', () => peeking && end());
	window.addEventListener('pointercancel', () => peeking && end());
	panel.addEventListener('keydown', e => {
		if (!NAV.has(e.key) || !e.target.matches('input[type=range]')) return;
		const hit = cameraOf(e.target);
		if (!hit) return;
		start(hit);
		end(900);
	});
	// hovering a side view's section outlines its view (no peek)
	panel.addEventListener('pointerover', e => {
		if (peeking) return;
		const hit = cameraOf(e.target);
		if (hit) showFrame(hit.camera);
		else frame.classList.remove('shown');
	});
	panel.addEventListener('pointerleave', () => !peeking && frame.classList.remove('shown'));
	settings.onChange((s, key) => {
		if (key && /^orthographic(Back|Right|Top)Enabled$/.test(key) && !peeking) frame.classList.remove('shown');
	});
}

function setupLinks(panel) {
	panel.addEventListener('click', e => {
		const b = e.target.closest('[data-goto]');
		if (!b) return;
		const tab = b.dataset.goto;
		const button = panel.querySelector(`.settings-tab-button[data-tab="${tab}"]`);
		if (!button || button.hidden) return;
		button.click();
	});
	// the Environment tab's mod links show with their tabs (on Cinema / Chroma maps)
	const links = panel.querySelector('.modEnvLinks');
	if (!links) return;
	const sync = () => {
		let any = false;
		links.querySelectorAll('[data-mod]').forEach(p => {
			const button = panel.querySelector(`.settings-tab-button[data-tab="${p.dataset.mod}"]`);
			const on = !!button && !button.hidden;
			p.hidden = !on;
			any = any || on;
		});
		links.hidden = !any;
	};
	panel.querySelectorAll('.settings-tab-button[data-tab="cinema"], .settings-tab-button[data-tab="chroma"]').forEach(b => new MutationObserver(sync).observe(b, {attributes: true, attributeFilter: ['hidden']}));
	sync();
}

// A tab's inner tabs: the buttons of its .subTabs strip, each showing the .subTabPane of its data-sub. A pick stays for
// the page's life; until then auto() may open one, though not while the tab shows (its content would change under the
// viewer).
class SubTabs {
	constructor(pane, strip) {
		this.pane = pane;
		this.buttons = [...strip.querySelectorAll('[role=tab]')];
		this.panes = [...pane.querySelectorAll(':scope > .subTabPane')];
		this.picked = false;
		for (const b of this.buttons) b.addEventListener('click', () => this.show(b.dataset.sub, true));
		strip.addEventListener('keydown', e => {
			if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
			e.preventDefault();
			const at = this.buttons.findIndex(b => b.dataset.sub === this.current);
			const next = this.buttons[(at + (e.key === 'ArrowRight' ? 1 : this.buttons.length - 1)) % this.buttons.length];
			this.show(next.dataset.sub, true);
			next.focus();
		});
		this.show(this.buttons[0].dataset.sub);
	}

	show(name, picked = false) {
		if (picked) this.picked = true;
		const changed = this.current !== undefined && this.current !== name;
		this.current = name;
		for (const b of this.buttons) b.setAttribute('aria-selected', b.dataset.sub === name ? 'true' : 'false');
		for (const p of this.panes) p.hidden = p.dataset.sub !== name;
		const box = this.pane.closest('.tab-content');
		if (changed && box && this.pane.classList.contains('active')) box.scrollTop = 0;
	}

	auto(name) {
		const shown = this.pane.classList.contains('active') && this.pane.closest('.settingsActive');
		if (!this.picked && this.current !== name && !shown) this.show(name);
	}
}

const subTabsOf = new WeakMap();

// The settings tab's SubTabs, null without a strip.
export function subTabs(pane) {
	if (!pane) return null;
	if (!subTabsOf.has(pane)) {
		const strip = pane.querySelector(':scope > .subTabs');
		subTabsOf.set(pane, strip ? new SubTabs(pane, strip) : null);
	}
	return subTabsOf.get(pane);
}

export function setupPanel(settings) {
	const panel = $('settingsContainer');
	panel.querySelectorAll('.settings-tab-pane').forEach(subTabs);
	setupRowToggles(panel);
	setupKeyIsolation();
	new Dropdown();
	setupSteppers();
	new Resets(settings, panel);
	setupPeek(panel, settings);
	setupLinks(panel);
}
