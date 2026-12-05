// The overlay mode (?overlay=1): the player inside the host page's one iframe (overlay-host.js), either whole
// ("expanded") or collapsed into a draggable, resizable 16:9 mini view above the bar. An iframe cannot pass clicks
// through itself, so the player reports the regions it draws in and the host clips the iframe to them.
// The viewer's own mode choices and the mini view's place and size are kept per viewer; an explicit mode (?mode=, open's
// `mode`) wins, a shown player keeps its mode. Fullscreen from the mini view expands it and collapses it back after.
//
// postMessage protocol, version 1: {protocol: 'bsr-overlay', version: 1, type, ...}, accepted only from the other
// side's window and an ALLOWED_ORIGIN, sent only to that origin. Optional fields are ignored by older peers.
//   host -> player
//     {type: 'open', scoreId | link | playlist (+ scoreId / link: that entry) | live: playerId |
//         preview: {id | hash, difficulty?, mode?}, time?: ms, mode?: 'expanded' | 'collapsed'}
//         loads in place (entering or leaving a live view reloads the page); without `mode` a shown player keeps its
//         mode, a closed one opens in the viewer's last. The page URL names the mode ?overlayMode= (?mode= is a map's
//         characteristic).
//     {type: 'collapse'} / {type: 'expand'}
//     {type: 'close'}                             pause, hide everything (mode 'closed'), answer 'closed'
//     {type: 'ping'}                              answer 'ready' again (a host listening late)
//     {type: 'host', capabilities: ['glass']}    sent on every 'ready'; 'glass': the host blurs its page under the
//                                                 regions that ask for it
//   player -> host
//     {type: 'ready', capabilities: [...], mode?}  on load and on 'ping'; mode: what an `open` without one shows
//     {type: 'layout', mode, regions: [{id, x, y, w, h, r, glass?: {blur, saturate, opacity?, box?}}], viewport: {w, h}}
//         whenever they change; CSS px, r = corner radius; 'expanded': one region, the whole viewport; 'closed': none.
//         glass (only to a 'glass' host): the host draws `backdrop-filter: blur(<blur>px) saturate(<saturate>)` under
//         the region and the player turns its own blur off. While a region's element enters or leaves, the layout is
//         sent every frame: the region covers its whole path (MOVE_PAD) and its glass gains the element's `opacity` and
//         `box` this frame.
//     {type: 'score', source: {scoreId, link, playlistId}, info: {song, player, difficulty, mode, leaderboardId,
//         accuracy, pp}}                         the replay playing (again when its details arrive)
//     {type: 'navigate', url}                     a BeatLeader website link was clicked: the host routes it
//     {type: 'closeRequest'}                      the bar's close button: the host decides
//     {type: 'closed'}                            after 'close'

import {icon} from './icons.js';

export const PROTOCOL = 'bsr-overlay';
export const VERSION = 1;
export const ALLOWED_ORIGIN = /^(https:\/\/([a-z0-9-]+\.)*beatleader\.(com|xyz|net)|https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?)$/;
const CAPABILITIES = ['open', 'collapse', 'expand', 'close', 'regions', 'navigate', 'remember', 'resize'];

const $ = id => document.getElementById(id);
// {rx, ry}: position as fractions of the free space; rw: width as a fraction of the page's (absent: the default)
const MINI_KEY = 'bsrOverlayMini';
// 'collapsed' | 'expanded'
const MODE_KEY = 'bsrOverlayMode';
const GUTTER = 16;
const ASPECT = 16 / 9;
// ui.css transforms move an entering or leaving element up to ~20 px
const MOVE_PAD = 24;
// the elements whose transitions move a region
const MOVING = '#controls, #settingsContainer, .popover, .card, #ctxMenu, .hotkey-notification, .hotkey-help-overlay, #timelineGraph, #timelineHover';
// the bar's height before it is laid out (ui.css --bar-h)
const BAR_H = 70;

function originOf(url) {
	try {
		return new URL(url).origin;
	} catch (e) {
		return null;
	}
}

function readStore(key) {
	try {
		return localStorage.getItem(key);
	} catch (e) {
		return null;
	}
}

function writeStore(key, value) {
	try {
		localStorage.setItem(key, value);
	} catch (e) {}
}

function rememberedMode() {
	const m = readStore(MODE_KEY);
	return m === 'collapsed' || m === 'expanded' ? m : null;
}

function startMode() {
	const m = new URLSearchParams(location.search).get('overlayMode');
	return m === 'collapsed' || m === 'expanded' ? m : rememberedMode() || 'expanded';
}

function readMini() {
	try {
		const s = JSON.parse(readStore(MINI_KEY));
		return s && typeof s === 'object' ? s : null;
	} catch (e) {
		return null;
	}
}

// [min, max] width in CSS px: at most the page's width and the height above the bar
function widthLimits(vw, vh, bar) {
	const max = Math.max(1, Math.min(vw - GUTTER, (vh - bar - 8 - GUTTER / 2) * ASPECT));
	return [Math.min(max, vw < 640 ? 160 : 240), max];
}

function defaultWidth(vw) {
	return Math.max(Math.min(240, vw - 2 * GUTTER), Math.min(480, vw * (vw < 640 ? 0.6 : 0.3)));
}

// Clamps the box inside the page above the bar and writes it to the root's --mini-*.
function fitMini(m, bar) {
	const vw = window.innerWidth;
	const vh = window.innerHeight;
	const [lo, hi] = widthLimits(vw, vh, bar);
	m.w = Math.round(Math.max(lo, Math.min(hi, m.rw > 0 ? m.rw * vw : defaultWidth(vw))));
	m.h = Math.round(m.w / ASPECT);
	const bottom = vh - bar - 8;
	m.x = Math.round(Math.max(GUTTER / 2, Math.min(vw - m.w - GUTTER / 2, m.x)));
	m.y = Math.round(Math.max(GUTTER / 2, Math.min(bottom - m.h, m.y)));
	const style = document.documentElement.style;
	style.setProperty('--mini-w', m.w + 'px');
	style.setProperty('--mini-h', m.h + 'px');
	style.setProperty('--mini-x', m.x + 'px');
	style.setProperty('--mini-y', m.y + 'px');
}

// The default: bottom right above the bar.
function loadMini(bar) {
	const saved = readMini();
	const vw = window.innerWidth;
	const vh = window.innerHeight;
	const m = {rw: saved && saved.rw > 0 && isFinite(saved.rw) ? saved.rw : 0, x: 0, y: 0, w: 0, h: 0};
	fitMini(m, bar);
	if (saved && isFinite(saved.rx) && isFinite(saved.ry)) {
		m.x = saved.rx * (vw - m.w);
		m.y = saved.ry * (vh - m.h);
	} else {
		m.x = vw - m.w - GUTTER;
		m.y = vh - bar - m.h - GUTTER;
	}
	fitMini(m, bar);
	return m;
}

const ENABLED = new URLSearchParams(location.search).get('overlay') === '1' && window.parent !== window;
// Before the wasm and the GPU load, so a player starting collapsed never shows its whole-page stage first (ui.css hides
// the stage until .overlayReady).
if (ENABLED) {
	const root = document.documentElement;
	if (startMode() === 'collapsed') {
		root.classList.add('collapsed');
		loadMini(BAR_H);
	}
	root.classList.add('overlayReady');
}

// The computed backdrop-filter ('blur(18px) saturate(1.5)') as {blur, saturate}; null without a blur.
function glassOf(style) {
	const f = style.backdropFilter || style.webkitBackdropFilter || 'none';
	const blur = /blur\(([\d.]+)px\)/.exec(f);
	if (!blur) return null;
	const sat = /saturate\(([\d.]+)(%?)\)/.exec(f);
	return {blur: +blur[1], saturate: sat ? (sat[2] ? +sat[1] / 100 : +sat[1]) : 1};
}

// entering or leaving
function running(el) {
	return !!el && el.getAnimations().some(a => a.playState === 'running');
}

const tenth = v => Math.round(v * 10) / 10;

export class Overlay {
	// actions: {open(message), close(), source(), summary(), barHeight()}
	constructor(ui, actions) {
		this.enabled = ENABLED;
		this.ui = ui;
		this.actions = actions;
		this.mode = 'expanded';
		this.layoutKey = '';
		this.scoreKey = '';
		this.hostGlass = false;
		this.glassCache = new WeakMap();
		// region id -> blur patch over the mini view
		this.patches = new Map();
		// 'collapsed' while a fullscreen entered from the mini view lasts
		this.fullscreenFrom = null;
		// a region was entering or leaving in the last report: the next frame reports again
		this.moving = false;
		if (!this.enabled) return;
		const root = document.documentElement;
		root.classList.add('overlay');
		this.patchBox = document.createElement('div');
		this.patchBox.id = 'glassPatches';
		this.patchBox.setAttribute('aria-hidden', 'true');
		document.body.appendChild(this.patchBox);
		// the embedding page's origin when the browser tells it, else the first allowed host message's; after the page
		// reloaded itself (main.js reloadInOverlay) the referrer is its own URL, so the host's origin comes along as ?overlayHost=
		const ancestor = location.ancestorOrigins && location.ancestorOrigins.length ? location.ancestorOrigins[0] : new URLSearchParams(location.search).get('overlayHost') || originOf(document.referrer);
		this.hostOrigin = ancestor && ALLOWED_ORIGIN.test(ancestor) ? ancestor : null;
		this.mini = loadMini(this.actions.barHeight());
		window.addEventListener('message', e => this.receive(e));
		window.addEventListener('resize', () => {
			this.clampMini();
			this.schedule();
		});
		ui.onPanels(() => this.schedule());
		['mouseenter', 'mouseleave', 'pointerdown', 'pointerup'].forEach(ev => $('timeline').addEventListener(ev, () => this.schedule()));
		// an element starting to enter or leave (also a notification's timed exit) is reported from its first frame
		document.addEventListener('transitionrun', e => e.target.closest && e.target.closest(MOVING) && this.schedule(), true);
		// the viewer's own mode choices, kept
		$('overlayCollapse').addEventListener('click', () => this.setMode(this.mode === 'collapsed' ? 'expanded' : 'collapsed', true));
		$('overlayClose').addEventListener('click', () => this.send({type: 'closeRequest'}));
		$('miniExpand').addEventListener('click', e => {
			e.stopPropagation();
			this.setMode('expanded', true);
		});
		$('stage').addEventListener('dblclick', () => this.mode === 'collapsed' && this.setMode('expanded', true));
		this.setupFullscreen();
		this.setupDrag();
		this.setupResize();
		this.setMode(startMode());
		// checked 10 times a second, sent only when they changed
		setInterval(() => this.report(), 100);
		this.sendReady();
	}

	send(message) {
		if (!this.enabled || !this.hostOrigin) return;
		window.parent.postMessage({protocol: PROTOCOL, version: VERSION, ...message}, this.hostOrigin);
	}

	sendReady() {
		this.send({type: 'ready', capabilities: CAPABILITIES, mode: this.mode === 'closed' ? rememberedMode() || 'expanded' : this.mode});
	}

	receive(e) {
		if (e.source !== window.parent || !ALLOWED_ORIGIN.test(e.origin)) return;
		const m = e.data;
		if (!m || m.protocol !== PROTOCOL || m.version !== VERSION || typeof m.type !== 'string') return;
		// once fixed, another origin cannot take over
		if (!this.hostOrigin) this.hostOrigin = e.origin;
		else if (e.origin !== this.hostOrigin) return;
		switch (m.type) {
			case 'ping':
				this.sendReady();
				this.layoutKey = '';
				this.report();
				this.scoreKey = '';
				this.reportScore();
				break;
			case 'open':
				if (m.mode === 'collapsed' || m.mode === 'expanded') {
					this.fullscreenFrom = null;
					this.setMode(m.mode);
				} else if (this.mode === 'closed') this.setMode(rememberedMode() || 'expanded');
				this.actions.open(m);
				break;
			case 'collapse':
				this.fullscreenFrom = null;
				this.setMode('collapsed');
				break;
			case 'expand':
				this.fullscreenFrom = null;
				this.setMode('expanded');
				break;
			case 'close':
				this.actions.close();
				this.setMode('closed');
				this.send({type: 'closed'});
				break;
			case 'host':
				this.setHostGlass(Array.isArray(m.capabilities) && m.capabilities.includes('glass'));
				break;
		}
	}

	// With a glass host the panels are as translucent as on the player's own page and lose their own backdrop-filter
	// (.hostGlassed): Chrome composites a same-site iframe with its parent, which would blur the host's page twice; a
	// cross-site iframe's blur sees nothing there.
	setHostGlass(on) {
		if (on === this.hostGlass) return;
		this.hostGlass = on;
		document.documentElement.classList.toggle('hostGlass', on);
		if (!on) document.querySelectorAll('.hostGlassed').forEach(el => el.classList.remove('hostGlassed'));
		this.layoutKey = '';
		this.report();
	}

	// Read once while its own blur is still on (before .hostGlassed): its backdrop-filter, else its ::before's (the bar's).
	glassFor(el) {
		if (!this.glassCache.has(el)) this.glassCache.set(el, el.classList.contains('hostGlassed') ? null : glassOf(getComputedStyle(el)) || glassOf(getComputedStyle(el, '::before')));
		return this.glassCache.get(el);
	}

	// The host's glass is hidden under the opaque mini view, so there a patch per overlapping glass region blurs the
	// scene in the iframe itself (not the bar, which never overlaps, nor the F2 help, which keeps its own blur). A corner
	// takes the region's or the view's radius where their corners coincide.
	placePatches(regions) {
		const mini = regions.find(r => r.id === 'mini');
		const want = new Map();
		if (this.hostGlass && this.mode === 'collapsed' && mini) {
			for (const region of regions) {
				if (!region.glass || region.id === 'bar' || region.id === 'help') continue;
				const r = region.glass.box ? {...region.glass.box, r: region.r} : region;
				const x0 = Math.max(r.x, mini.x);
				const y0 = Math.max(r.y, mini.y);
				const x1 = Math.min(r.x + r.w, mini.x + mini.w);
				const y1 = Math.min(r.y + r.h, mini.y + mini.h);
				if (x1 - x0 < 1 || y1 - y0 < 1) continue;
				const corner = (x, y, rx, ry, mx, my) => (x === rx && y === ry ? r.r : x === mx && y === my ? mini.r : 0);
				const radius = [
					corner(x0, y0, r.x, r.y, mini.x, mini.y),
					corner(x1, y0, r.x + r.w, r.y, mini.x + mini.w, mini.y),
					corner(x1, y1, r.x + r.w, r.y + r.h, mini.x + mini.w, mini.y + mini.h),
					corner(x0, y1, r.x, r.y + r.h, mini.x, mini.y + mini.h),
				];
				const opacity = typeof region.glass.opacity === 'number' ? region.glass.opacity : null;
				want.set(region.id, {x: x0, y: y0, w: x1 - x0, h: y1 - y0, radius, opacity, filter: `blur(${region.glass.blur}px) saturate(${region.glass.saturate})`});
			}
		}
		for (const [id, el] of this.patches) {
			if (want.has(id)) continue;
			el.remove();
			this.patches.delete(id);
		}
		for (const [id, p] of want) {
			let el = this.patches.get(id);
			if (!el) {
				el = document.createElement('div');
				this.patchBox.appendChild(el);
				this.patches.set(id, el);
				const root = document.documentElement.classList;
				if (p.opacity === null && el.animate && !root.contains('motion-none')) el.animate([{opacity: 0}, {opacity: 1}], {duration: root.contains('motion-soft') ? 150 : 200, easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)'});
			}
			el.style.left = p.x + 'px';
			el.style.top = p.y + 'px';
			el.style.width = p.w + 'px';
			el.style.height = p.h + 'px';
			el.style.borderRadius = p.radius.map(v => v + 'px').join(' ');
			el.style.opacity = p.opacity === null ? '' : String(p.opacity);
			el.style.setProperty('backdrop-filter', p.filter);
			el.style.setProperty('-webkit-backdrop-filter', p.filter);
		}
	}

	// `remember`: the viewer's own choice. Leaving the expanded view ends a fullscreen first (a clipped iframe in
	// fullscreen would show the bar and the mini view on black).
	setMode(mode, remember = false) {
		if (!this.enabled) return;
		if (remember && (mode === 'collapsed' || mode === 'expanded')) writeStore(MODE_KEY, mode);
		if (mode !== 'expanded' && this.ui.inFullscreen()) {
			this.fullscreenFrom = null;
			this.ui.exitFullscreen();
		}
		this.mode = mode;
		const root = document.documentElement;
		root.classList.toggle('collapsed', mode === 'collapsed');
		root.classList.toggle('closedOverlay', mode === 'closed');
		this.ui.placeDetails(mode === 'collapsed');
		this.ui.keepShown = mode === 'collapsed';
		this.ui.updateShowControls();
		if (mode === 'collapsed') this.clampMini();
		const button = $('overlayCollapse');
		button.innerHTML = icon(mode === 'collapsed' ? 'maximize' : 'minimize');
		button.title = mode === 'collapsed' ? 'Expand the player' : 'Collapse the player into a small view';
		this.layoutKey = '';
		this.report();
		// the canvas resized: report again once laid out
		requestAnimationFrame(() => this.report());
	}

	// Fullscreen from the mini view expands it first and collapses it back when fullscreen ends or is refused; neither is
	// kept as the viewer's mode, and a mode set meanwhile cancels the way back.
	setupFullscreen() {
		this.ui.beforeFullscreen = () => {
			if (this.mode !== 'collapsed') return null;
			this.fullscreenFrom = 'collapsed';
			this.setMode('expanded');
			return () => this.fullscreenEnded();
		};
		this.ui.onFullscreenChange(on => !on && this.fullscreenEnded());
	}

	fullscreenEnded() {
		const from = this.fullscreenFrom;
		this.fullscreenFrom = null;
		if (from === 'collapsed' && this.mode === 'expanded') this.setMode('collapsed');
	}

	saveMini() {
		const m = this.mini;
		const kept = {rx: m.x / Math.max(1, window.innerWidth - m.w), ry: m.y / Math.max(1, window.innerHeight - m.h)};
		if (m.rw > 0) kept.rw = m.rw;
		writeStore(MINI_KEY, JSON.stringify(kept));
	}

	// The resize grip goes in the corner facing the page's centre.
	clampMini() {
		const m = this.mini;
		const bar = this.actions.barHeight();
		fitMini(m, bar);
		if (this.resizeBox) {
			const right = m.x + m.w / 2 < window.innerWidth / 2;
			const down = m.y + m.h / 2 < (window.innerHeight - bar) / 2;
			this.resizeBox.dataset.grip = (down ? 's' : 'n') + (right ? 'e' : 'w');
		}
	}

	setupDrag() {
		const handle = $('miniDrag');
		let drag = null;
		handle.addEventListener('pointerdown', e => {
			if (this.mode !== 'collapsed' || e.button > 0) return;
			e.preventDefault();
			handle.setPointerCapture(e.pointerId);
			drag = {x: e.clientX - this.mini.x, y: e.clientY - this.mini.y};
			document.documentElement.classList.add('dragging');
		});
		handle.addEventListener('pointermove', e => {
			if (!drag) return;
			this.mini.x = e.clientX - drag.x;
			this.mini.y = e.clientY - drag.y;
			this.clampMini();
			this.report();
		});
		const end = e => {
			if (!drag) return;
			drag = null;
			try {
				handle.releasePointerCapture(e.pointerId);
			} catch (err) {}
			document.documentElement.classList.remove('dragging');
			this.saveMini();
			this.report();
		};
		handle.addEventListener('pointerup', end);
		handle.addEventListener('pointercancel', end);
		// touch: the mini view's chrome shows while touched
		$('stage').addEventListener('touchstart', () => {
			const stage = $('stage');
			stage.classList.add('touched');
			clearTimeout(this.touchTimer);
			this.touchTimer = setTimeout(() => stage.classList.remove('touched'), 2500);
		}, {passive: true});
	}

	// Resize zones on the four edges and corners. 16:9 is kept: the camera frames the play area for a wide view (a tall
	// view would cut the outer lanes off). A corner follows the larger of the pointer's two moves with the opposite corner
	// still; an edge keeps the opposite edge, the other axis about the view's centre.
	setupResize() {
		const box = document.createElement('div');
		box.id = 'miniResize';
		box.setAttribute('aria-hidden', 'true');
		for (const dir of ['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw']) {
			const zone = document.createElement('div');
			zone.dataset.dir = dir;
			zone.title = 'Drag to resize';
			box.appendChild(zone);
		}
		$('stage').appendChild(box);
		this.resizeBox = box;
		const root = document.documentElement;
		let rs = null;
		box.addEventListener('pointerdown', e => {
			const zone = e.target.closest('[data-dir]');
			if (!zone || this.mode !== 'collapsed' || e.button > 0) return;
			e.preventDefault();
			e.stopPropagation();
			zone.setPointerCapture(e.pointerId);
			const m = this.mini;
			const d = zone.dataset.dir;
			// the anchor: the opposite edge or corner; an edge's other axis keeps the view's centre
			rs = {d, id: e.pointerId, ax: d.includes('w') ? m.x + m.w : d.includes('e') ? m.x : m.x + m.w / 2, ay: d.includes('n') ? m.y + m.h : d.includes('s') ? m.y : m.y + m.h / 2};
			root.classList.add('resizing');
		});
		box.addEventListener('pointermove', e => {
			if (!rs || e.pointerId !== rs.id) return;
			this.resizeTo(rs, e.clientX, e.clientY);
			this.report();
		});
		const end = e => {
			if (!rs || e.pointerId !== rs.id) return;
			rs = null;
			root.classList.remove('resizing');
			this.saveMini();
			this.report();
		};
		box.addEventListener('pointerup', end);
		box.addEventListener('pointercancel', end);
		// not the stage's click (a user gesture) and double click (expand)
		box.addEventListener('click', e => e.stopPropagation());
		box.addEventListener('dblclick', e => e.stopPropagation());
	}

	resizeTo({d, ax, ay}, px, py) {
		const vw = window.innerWidth;
		const vh = window.innerHeight;
		const bar = this.actions.barHeight();
		const bottom = vh - bar - 8;
		const lo = GUTTER / 2;
		const [minW, maxW] = widthLimits(vw, vh, bar);
		// the width the pointer asks for, and the room on the side the view grows to
		const fromX = d.includes('e') ? px - ax : d.includes('w') ? ax - px : null;
		const fromY = d.includes('s') ? (py - ay) * ASPECT : d.includes('n') ? (ay - py) * ASPECT : null;
		const want = fromX !== null && fromY !== null ? Math.max(fromX, fromY) : fromX !== null ? fromX : fromY;
		const roomX = d.includes('e') ? vw - lo - ax : d.includes('w') ? ax - lo : 2 * Math.min(ax - lo, vw - lo - ax);
		const roomY = (d.includes('s') ? bottom - ay : d.includes('n') ? ay - lo : 2 * Math.min(ay - lo, bottom - ay)) * ASPECT;
		const w = Math.round(Math.max(minW, Math.min(maxW, roomX, roomY, want)));
		const h = Math.round(w / ASPECT);
		const m = this.mini;
		m.x = d.includes('e') ? ax : d.includes('w') ? ax - w : ax - w / 2;
		m.y = d.includes('s') ? ay : d.includes('n') ? ay - h : ay - h / 2;
		m.rw = w / vw;
		this.clampMini();
	}

	schedule() {
		if (!this.enabled || this.scheduled) return;
		this.scheduled = true;
		requestAnimationFrame(() => {
			this.scheduled = false;
			this.report();
		});
	}

	regions() {
		const vw = window.innerWidth;
		const vh = window.innerHeight;
		this.moving = false;
		if (this.mode === 'closed') return [];
		if (this.mode === 'expanded') return [{id: 'player', x: 0, y: 0, w: vw, h: vh, r: 0}];
		const out = [];
		// `pad`: px around the box (a pseudo-element backdrop outside it); `look`: the element that draws it (a card's
		// inner box), whose corner radius (r null) and glass the region takes; `movePad`: px more while it moves
		const add = (id, el, r = 0, pad = 0, look = el, movePad = MOVE_PAD) => {
			if (!el) return;
			const b = el.getBoundingClientRect();
			if (b.width < 1 || b.height < 1) return;
			const moving = movePad > 0 && (running(el) || (look !== el && running(look)));
			const p = pad + (moving ? movePad : 0);
			const x = Math.max(0, Math.floor(b.left - p));
			const y = Math.max(0, Math.floor(b.top - p));
			const w = Math.min(vw, Math.ceil(b.right + p)) - x;
			const h = Math.min(vh, Math.ceil(b.bottom + p)) - y;
			if (r === null) r = look ? Math.min(parseFloat(getComputedStyle(look).borderTopLeftRadius) || 0, w / 2, h / 2) : 0;
			const region = {id, x, y, w, h, r};
			const glass = this.hostGlass && look ? this.glassFor(look) : null;
			if (glass) {
				region.glass = glass;
				if (moving) {
					const lb = look.getBoundingClientRect();
					region.glass = {...glass, opacity: Math.round(parseFloat(getComputedStyle(look).opacity) * 1000) / 1000, box: {x: tenth(lb.left), y: tenth(lb.top), w: tenth(lb.width), h: tenth(lb.height)}};
				}
				// the host's glass becomes the only blur of the host's page
				look.classList.add('hostGlassed');
			}
			if (moving) this.moving = true;
			out.push(region);
		};
		add('bar', $('controls'));
		// the timeline's raised graph (part of its hover zone) until it has faded, with its ::before backdrop and the 6 px
		// it rises into place
		const timeline = $('timeline');
		const graph = $('timelineGraph');
		if (timeline.matches(':hover') || timeline.classList.contains('active') || getComputedStyle(graph).visibility === 'visible') {
			add('graph', graph, 0, 24, null, 0);
			if (running(graph)) this.moving = true;
			if ($('timelineHover').getClientRects().length) add('label', $('timelineHover'), 9, 0, null, 8);
		}
		add('mini', $('stage'), 14, 0, null, 0);
		for (const el of this.ui.shownPanels()) add(el.id || 'panel', el, null, 0, el.classList.contains('card') ? el.querySelector('.cardInner') : el);
		const skip = $('skipIntro');
		if (skip.style.display !== 'none') add('skipIntro', skip, null);
		// also while it sinks out (visibility hidden once it has faded)
		const note = document.querySelector('.hotkey-notification');
		if (note && getComputedStyle(note).visibility === 'visible') add('notification', note, null);
		const help = document.querySelector('.hotkey-help-overlay');
		const helpStyle = help && getComputedStyle(help);
		if (helpStyle && helpStyle.visibility === 'visible') {
			// the F2 help covers the viewport and keeps its own blur (a same-site iframe then blurs the host's page twice,
			// under its 60 % black)
			const whole = {id: 'help', x: 0, y: 0, w: vw, h: vh, r: 0};
			const glass = this.hostGlass ? glassOf(helpStyle) : null;
			if (glass) whole.glass = glass;
			if (running(help)) {
				this.moving = true;
				if (glass) whole.glass = {...glass, opacity: Math.round(parseFloat(helpStyle.opacity) * 1000) / 1000};
			}
			return [whole];
		}
		return out;
	}

	report() {
		if (!this.enabled) return;
		const regions = this.regions();
		const viewport = {w: window.innerWidth, h: window.innerHeight};
		if (this.moving) this.schedule();
		const key = JSON.stringify([this.mode, regions, viewport]);
		if (key === this.layoutKey) return;
		this.layoutKey = key;
		this.lastLayout = {mode: this.mode, regions, viewport};
		this.placePatches(regions);
		this.send({type: 'layout', ...this.lastLayout});
	}

	// Sent when the replay or its details change.
	reportScore() {
		if (!this.enabled) return;
		const source = this.actions.source();
		const message = {type: 'score', source: source ? {scoreId: source.scoreId || null, link: source.link || null, playlistId: source.playlistId || null} : null, info: this.actions.summary()};
		const key = JSON.stringify(message);
		if (key === this.scoreKey) return;
		this.scoreKey = key;
		this.send(message);
	}

	// true: the host routes it
	navigate(url) {
		if (!this.enabled || !this.hostOrigin) return false;
		this.send({type: 'navigate', url});
		return true;
	}
}
