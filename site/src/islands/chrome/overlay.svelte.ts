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
import {flushSync, mount} from 'svelte';
import GlassPatches from './GlassPatches.svelte';
import MiniChrome from './MiniChrome.svelte';
import type {Summary} from './info.svelte.ts';
import type {Ui} from './ui.svelte.ts';
import type {OverlayMode} from './view.svelte.ts';

export const PROTOCOL = 'bsr-overlay';
export const VERSION = 1;
export const ALLOWED_ORIGIN = /^(https:\/\/([a-z0-9-]+\.)*beatleader\.(com|xyz|net)|https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?)$/;
const CAPABILITIES = ['open', 'collapse', 'expand', 'close', 'regions', 'navigate', 'remember', 'resize'];

// {rx, ry}: position as fractions of the free space; rw: width as a fraction of the page's (absent: the default)
const MINI_KEY = 'bsrOverlayMini';
// 'collapsed' | 'expanded'
const MODE_KEY = 'bsrOverlayMode';
const GUTTER = 16;
const ASPECT = 16 / 9;
// ui.css transforms move an entering or leaving element up to ~20 px
const MOVE_PAD = 24;
// the bar's height before it is laid out (ui.css --bar-h)
const BAR_H = 70;
export const RESIZE_DIRECTIONS = ['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw'] as const;

interface Mini {
	rw: number;
	x: number;
	y: number;
	w: number;
	h: number;
}

interface Glass {
	blur: number;
	saturate: number;
	opacity?: number;
	box?: {x: number; y: number; w: number; h: number};
}

interface Region {
	id: string;
	x: number;
	y: number;
	w: number;
	h: number;
	r: number;
	glass?: Glass;
}

// a blur patch over the mini view, where a glass region overlaps it
export interface GlassPatch {
	id: string;
	x: number;
	y: number;
	w: number;
	h: number;
	radius: string;
	opacity: number | null;
	filter: string;
}

export interface HostOpen {
	type: 'open';
	scoreId?: string;
	link?: string;
	playlist?: string;
	live?: string;
	preview?: {id?: string; hash?: string; difficulty?: string; mode?: string};
	time?: number;
	mode?: string;
}

interface OverlayActions {
	open(message: HostOpen): void;
	close(): void;
	source(): {scoreId?: string; link?: string; playlistId?: string} | null;
	summary(): Summary;
	barHeight(): number;
}

function originOf(url: string): string | null {
	try {
		return new URL(url).origin;
	} catch {
		return null;
	}
}

function readStore(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function writeStore(key: string, value: string) {
	try {
		localStorage.setItem(key, value);
	} catch {
		// storage refused
	}
}

function rememberedMode(): OverlayMode | null {
	const m = readStore(MODE_KEY);
	return m === 'collapsed' || m === 'expanded' ? m : null;
}

function startMode(): OverlayMode {
	const m = new URLSearchParams(location.search).get('overlayMode');
	return m === 'collapsed' || m === 'expanded' ? m : rememberedMode() || 'expanded';
}

function readMini(): {rx?: number; ry?: number; rw?: number} | null {
	try {
		const s = JSON.parse(readStore(MINI_KEY)!);
		return s && typeof s === 'object' ? s : null;
	} catch {
		return null;
	}
}

// [min, max] width in CSS px: at most the page's width and the height above the bar
function widthLimits(vw: number, vh: number, bar: number): [number, number] {
	const max = Math.max(1, Math.min(vw - GUTTER, (vh - bar - 8 - GUTTER / 2) * ASPECT));
	return [Math.min(max, vw < 640 ? 160 : 240), max];
}

function defaultWidth(vw: number): number {
	return Math.max(Math.min(240, vw - 2 * GUTTER), Math.min(480, vw * (vw < 640 ? 0.6 : 0.3)));
}

// Clamps the box inside the page above the bar and writes it to the root's --mini-*.
function fitMini(m: Mini, bar: number) {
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
function loadMini(bar: number): Mini {
	const saved = readMini();
	const vw = window.innerWidth;
	const vh = window.innerHeight;
	const m: Mini = {rw: saved && saved.rw! > 0 && isFinite(saved.rw!) ? saved.rw! : 0, x: 0, y: 0, w: 0, h: 0};
	fitMini(m, bar);
	if (saved && isFinite(saved.rx!) && isFinite(saved.ry!)) {
		m.x = saved.rx! * (vw - m.w);
		m.y = saved.ry! * (vh - m.h);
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
function glassOf(style: CSSStyleDeclaration): Glass | null {
	const f = style.backdropFilter || (style as CSSStyleDeclaration & {webkitBackdropFilter?: string}).webkitBackdropFilter || 'none';
	const blur = /blur\(([\d.]+)px\)/.exec(f);
	if (!blur) return null;
	const sat = /saturate\(([\d.]+)(%?)\)/.exec(f);
	return {blur: +blur[1], saturate: sat ? (sat[2] ? +sat[1] / 100 : +sat[1]) : 1};
}

// entering or leaving
function running(el: Element | null): boolean {
	return !!el && el.getAnimations().some(a => a.playState === 'running');
}

const tenth = (v: number) => Math.round(v * 10) / 10;

// the elements whose transitions move a region
const MOVING = '#controls, #settingsContainer, .popover, .card, #ctxMenu, .hotkey-notification, .hotkey-help-overlay, #timelineGraph, #timelineHover';

export class Overlay {
	readonly enabled = ENABLED;
	mode: OverlayMode = 'expanded';
	hostOrigin: string | null = null;
	// the mini view's resize grip: the corner facing the page's centre
	grip = $state('se');
	patches = $state<GlassPatch[]>([]);
	// the mini view's chrome shows while touched
	touched = $state(false);

	readonly #ui: Ui;
	readonly #actions: OverlayActions;
	#layoutKey = '';
	#scoreKey = '';
	#hostGlass = false;
	readonly #glassCache = new WeakMap<Element, Glass | null>();
	// 'collapsed' while a fullscreen entered from the mini view lasts
	#fullscreenFrom: OverlayMode | null = null;
	// a region was entering or leaving in the last report: the next frame reports again
	#moving = false;
	#scheduled = false;
	#mini: Mini = {rw: 0, x: 0, y: 0, w: 0, h: 0};
	#touchTimer: ReturnType<typeof setTimeout> | undefined;
	#drag: {x: number; y: number} | null = null;
	#resize: {d: string; id: number; ax: number; ay: number} | null = null;

	constructor(ui: Ui, actions: OverlayActions) {
		this.#ui = ui;
		this.#actions = actions;
		if (!this.enabled) return;
		ui.overlay = this;
		const root = document.documentElement;
		root.classList.add('overlay');
		mount(GlassPatches, {target: document.body, props: {overlay: this}});
		const stage = document.getElementById('stage')!;
		mount(MiniChrome, {target: stage, props: {overlay: this, icons: ui.icons}});
		flushSync();
		// the embedding page's origin when the browser tells it, else the first allowed host message's; after the page
		// reloaded itself (src/app/page/navigation.ts reloadInOverlay) the referrer is its own URL, so the host's origin comes along as ?overlayHost=
		const ancestor = location.ancestorOrigins && location.ancestorOrigins.length ? location.ancestorOrigins[0] : new URLSearchParams(location.search).get('overlayHost') || originOf(document.referrer);
		this.hostOrigin = ancestor && ALLOWED_ORIGIN.test(ancestor) ? ancestor : null;
		this.#mini = loadMini(this.#actions.barHeight());
		window.addEventListener('message', e => this.#receive(e));
		window.addEventListener('resize', () => {
			this.#clampMini();
			this.#schedule();
		});
		ui.onPanels(() => this.#schedule());
		const timeline = document.getElementById('timeline')!;
		for (const ev of ['mouseenter', 'mouseleave', 'pointerdown', 'pointerup']) timeline.addEventListener(ev, () => this.#schedule());
		// an element starting to enter or leave (also a notification's timed exit) is reported from its first frame
		document.addEventListener('transitionrun', e => (e.target as Element).closest?.(MOVING) && this.#schedule(), true);
		stage.addEventListener('dblclick', () => this.mode === 'collapsed' && this.setMode('expanded', true));
		stage.addEventListener(
			'touchstart',
			() => {
				this.touched = true;
				clearTimeout(this.#touchTimer);
				this.#touchTimer = setTimeout(() => (this.touched = false), 2500);
			},
			{passive: true},
		);
		this.#setupFullscreen();
		this.setMode(startMode());
		// checked 10 times a second, sent only when they changed
		setInterval(() => this.#report(), 100);
		this.#sendReady();
	}

	#send(message: Record<string, unknown>) {
		if (!this.enabled || !this.hostOrigin) return;
		window.parent.postMessage({protocol: PROTOCOL, version: VERSION, ...message}, this.hostOrigin);
	}

	#sendReady() {
		this.#send({type: 'ready', capabilities: CAPABILITIES, mode: this.mode === 'closed' ? rememberedMode() || 'expanded' : this.mode});
	}

	#receive(e: MessageEvent) {
		if (e.source !== window.parent || !ALLOWED_ORIGIN.test(e.origin)) return;
		const m = e.data;
		if (!m || m.protocol !== PROTOCOL || m.version !== VERSION || typeof m.type !== 'string') return;
		// once fixed, another origin cannot take over
		if (!this.hostOrigin) this.hostOrigin = e.origin;
		else if (e.origin !== this.hostOrigin) return;
		switch (m.type) {
			case 'ping':
				this.#sendReady();
				this.#layoutKey = '';
				this.#report();
				this.#scoreKey = '';
				this.reportScore();
				break;
			case 'open':
				if (m.mode === 'collapsed' || m.mode === 'expanded') {
					this.#fullscreenFrom = null;
					this.setMode(m.mode);
				} else if (this.mode === 'closed') this.setMode(rememberedMode() || 'expanded');
				this.#actions.open(m);
				break;
			case 'collapse':
				this.#fullscreenFrom = null;
				this.setMode('collapsed');
				break;
			case 'expand':
				this.#fullscreenFrom = null;
				this.setMode('expanded');
				break;
			case 'close':
				this.#actions.close();
				this.setMode('closed');
				this.#send({type: 'closed'});
				break;
			case 'host':
				this.#setHostGlass(Array.isArray(m.capabilities) && m.capabilities.includes('glass'));
				break;
		}
	}

	// With a glass host the panels are as translucent as on the player's own page and lose their own backdrop-filter
	// (.hostGlassed): Chrome composites a same-site iframe with its parent, which would blur the host's page twice; a
	// cross-site iframe's blur sees nothing there.
	#setHostGlass(on: boolean) {
		if (on === this.#hostGlass) return;
		this.#hostGlass = on;
		document.documentElement.classList.toggle('hostGlass', on);
		if (!on) document.querySelectorAll('.hostGlassed').forEach(el => el.classList.remove('hostGlassed'));
		this.#layoutKey = '';
		this.#report();
	}

	// Read once while its own blur is still on (before .hostGlassed): its backdrop-filter, else its ::before's (the bar's).
	#glassFor(el: Element): Glass | null {
		if (!this.#glassCache.has(el)) this.#glassCache.set(el, el.classList.contains('hostGlassed') ? null : glassOf(getComputedStyle(el)) || glassOf(getComputedStyle(el, '::before')));
		return this.#glassCache.get(el)!;
	}

	// The host's glass is hidden under the opaque mini view, so there a patch per overlapping glass region blurs the
	// scene in the iframe itself (not the bar, which never overlaps, nor the F2 help, which keeps its own blur). A corner
	// takes the region's or the view's radius where their corners coincide.
	#placePatches(regions: Region[]) {
		const mini = regions.find(r => r.id === 'mini');
		const patches: GlassPatch[] = [];
		if (this.#hostGlass && this.mode === 'collapsed' && mini) {
			for (const region of regions) {
				if (!region.glass || region.id === 'bar' || region.id === 'help') continue;
				const r = region.glass.box ? {...region.glass.box, r: region.r} : region;
				const x0 = Math.max(r.x, mini.x);
				const y0 = Math.max(r.y, mini.y);
				const x1 = Math.min(r.x + r.w, mini.x + mini.w);
				const y1 = Math.min(r.y + r.h, mini.y + mini.h);
				if (x1 - x0 < 1 || y1 - y0 < 1) continue;
				const corner = (x: number, y: number, rx: number, ry: number, mx: number, my: number) => (x === rx && y === ry ? r.r : x === mx && y === my ? mini.r : 0);
				const radius = [
					corner(x0, y0, r.x, r.y, mini.x, mini.y),
					corner(x1, y0, r.x + r.w, r.y, mini.x + mini.w, mini.y),
					corner(x1, y1, r.x + r.w, r.y + r.h, mini.x + mini.w, mini.y + mini.h),
					corner(x0, y1, r.x, r.y + r.h, mini.x, mini.y + mini.h),
				];
				const opacity = typeof region.glass.opacity === 'number' ? region.glass.opacity : null;
				patches.push({id: region.id, x: x0, y: y0, w: x1 - x0, h: y1 - y0, radius: radius.map(v => v + 'px').join(' '), opacity, filter: `blur(${region.glass.blur}px) saturate(${region.glass.saturate})`});
			}
		}
		this.patches = patches;
	}

	// The bar's collapse button: the viewer's own choice.
	toggleCollapsed(): void {
		this.setMode(this.mode === 'collapsed' ? 'expanded' : 'collapsed', true);
	}

	// The bar's close button: the host decides.
	closeRequest(): void {
		this.#send({type: 'closeRequest'});
	}

	// `remember`: the viewer's own choice. Leaving the expanded view ends a fullscreen first (a clipped iframe in
	// fullscreen would show the bar and the mini view on black).
	setMode(mode: OverlayMode, remember = false): void {
		if (!this.enabled) return;
		if (remember && (mode === 'collapsed' || mode === 'expanded')) writeStore(MODE_KEY, mode);
		if (mode !== 'expanded' && this.#ui.inFullscreen()) {
			this.#fullscreenFrom = null;
			this.#ui.exitFullscreen();
		}
		this.mode = mode;
		this.#ui.overlayMode = mode;
		const root = document.documentElement;
		root.classList.toggle('collapsed', mode === 'collapsed');
		root.classList.toggle('closedOverlay', mode === 'closed');
		this.#ui.placeDetails(mode === 'collapsed');
		this.#ui.keepShown = mode === 'collapsed';
		this.#ui.updateShowControls();
		if (mode === 'collapsed') this.#clampMini();
		flushSync();
		this.#layoutKey = '';
		this.#report();
		// the canvas resized: report again once laid out
		requestAnimationFrame(() => this.#report());
	}

	// Fullscreen from the mini view expands it first and collapses it back when fullscreen ends or is refused; neither is
	// kept as the viewer's mode, and a mode set meanwhile cancels the way back.
	#setupFullscreen() {
		this.#ui.beforeFullscreen = () => {
			if (this.mode !== 'collapsed') return null;
			this.#fullscreenFrom = 'collapsed';
			this.setMode('expanded');
			return () => this.#fullscreenEnded();
		};
		this.#ui.onFullscreenChange(on => !on && this.#fullscreenEnded());
	}

	#fullscreenEnded() {
		const from = this.#fullscreenFrom;
		this.#fullscreenFrom = null;
		if (from === 'collapsed' && this.mode === 'expanded') this.setMode('collapsed');
	}

	#saveMini() {
		const m = this.#mini;
		const kept: {rx: number; ry: number; rw?: number} = {rx: m.x / Math.max(1, window.innerWidth - m.w), ry: m.y / Math.max(1, window.innerHeight - m.h)};
		if (m.rw > 0) kept.rw = m.rw;
		writeStore(MINI_KEY, JSON.stringify(kept));
	}

	#clampMini() {
		const m = this.#mini;
		const bar = this.#actions.barHeight();
		fitMini(m, bar);
		const right = m.x + m.w / 2 < window.innerWidth / 2;
		const down = m.y + m.h / 2 < (window.innerHeight - bar) / 2;
		this.grip = (down ? 's' : 'n') + (right ? 'e' : 'w');
	}

	expand(): void {
		this.setMode('expanded', true);
	}

	dragStart(e: PointerEvent): void {
		if (this.mode !== 'collapsed' || e.button > 0) return;
		e.preventDefault();
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		this.#drag = {x: e.clientX - this.#mini.x, y: e.clientY - this.#mini.y};
		document.documentElement.classList.add('dragging');
	}

	dragMove(e: PointerEvent): void {
		if (!this.#drag) return;
		this.#mini.x = e.clientX - this.#drag.x;
		this.#mini.y = e.clientY - this.#drag.y;
		this.#clampMini();
		this.#report();
	}

	dragEnd(e: PointerEvent): void {
		if (!this.#drag) return;
		this.#drag = null;
		try {
			(e.currentTarget as Element).releasePointerCapture(e.pointerId);
		} catch {
			// not captured
		}
		document.documentElement.classList.remove('dragging');
		this.#saveMini();
		this.#report();
	}

	// Resize zones on the four edges and corners. 16:9 is kept: the camera frames the play area for a wide view (a tall
	// view would cut the outer lanes off). A corner follows the larger of the pointer's two moves with the opposite corner
	// still; an edge keeps the opposite edge, the other axis about the view's centre.
	resizeStart(e: PointerEvent, d: string): void {
		if (this.mode !== 'collapsed' || e.button > 0) return;
		e.preventDefault();
		e.stopPropagation();
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		const m = this.#mini;
		// the anchor: the opposite edge or corner; an edge's other axis keeps the view's centre
		this.#resize = {d, id: e.pointerId, ax: d.includes('w') ? m.x + m.w : d.includes('e') ? m.x : m.x + m.w / 2, ay: d.includes('n') ? m.y + m.h : d.includes('s') ? m.y : m.y + m.h / 2};
		document.documentElement.classList.add('resizing');
	}

	resizeMove(e: PointerEvent): void {
		if (!this.#resize || e.pointerId !== this.#resize.id) return;
		this.#resizeTo(this.#resize, e.clientX, e.clientY);
		this.#report();
	}

	resizeEnd(e: PointerEvent): void {
		if (!this.#resize || e.pointerId !== this.#resize.id) return;
		this.#resize = null;
		document.documentElement.classList.remove('resizing');
		this.#saveMini();
		this.#report();
	}

	#resizeTo({d, ax, ay}: {d: string; ax: number; ay: number}, px: number, py: number) {
		const vw = window.innerWidth;
		const vh = window.innerHeight;
		const bar = this.#actions.barHeight();
		const bottom = vh - bar - 8;
		const lo = GUTTER / 2;
		const [minW, maxW] = widthLimits(vw, vh, bar);
		// the width the pointer asks for, and the room on the side the view grows to
		const fromX = d.includes('e') ? px - ax : d.includes('w') ? ax - px : null;
		const fromY = d.includes('s') ? (py - ay) * ASPECT : d.includes('n') ? (ay - py) * ASPECT : null;
		const want = fromX !== null && fromY !== null ? Math.max(fromX, fromY) : fromX !== null ? fromX : fromY!;
		const roomX = d.includes('e') ? vw - lo - ax : d.includes('w') ? ax - lo : 2 * Math.min(ax - lo, vw - lo - ax);
		const roomY = (d.includes('s') ? bottom - ay : d.includes('n') ? ay - lo : 2 * Math.min(ay - lo, bottom - ay)) * ASPECT;
		const w = Math.round(Math.max(minW, Math.min(maxW, roomX, roomY, want)));
		const h = Math.round(w / ASPECT);
		const m = this.#mini;
		m.x = d.includes('e') ? ax : d.includes('w') ? ax - w : ax - w / 2;
		m.y = d.includes('s') ? ay : d.includes('n') ? ay - h : ay - h / 2;
		m.rw = w / vw;
		this.#clampMini();
	}

	#schedule() {
		if (!this.enabled || this.#scheduled) return;
		this.#scheduled = true;
		requestAnimationFrame(() => {
			this.#scheduled = false;
			this.#report();
		});
	}

	#regions(): Region[] {
		const vw = window.innerWidth;
		const vh = window.innerHeight;
		this.#moving = false;
		if (this.mode === 'closed') return [];
		if (this.mode === 'expanded') return [{id: 'player', x: 0, y: 0, w: vw, h: vh, r: 0}];
		const out: Region[] = [];
		// `pad`: px around the box (a pseudo-element backdrop outside it); `look`: the element that draws it (a card's
		// inner box), whose corner radius (r null) and glass the region takes; `movePad`: px more while it moves
		const add = (id: string, el: Element | null, r: number | null = 0, pad = 0, look: Element | null = el, movePad = MOVE_PAD) => {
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
			const region: Region = {id, x, y, w, h, r};
			const glass = this.#hostGlass && look ? this.#glassFor(look) : null;
			if (glass && look) {
				region.glass = glass;
				if (moving) {
					const lb = look.getBoundingClientRect();
					region.glass = {...glass, opacity: Math.round(parseFloat(getComputedStyle(look).opacity) * 1000) / 1000, box: {x: tenth(lb.left), y: tenth(lb.top), w: tenth(lb.width), h: tenth(lb.height)}};
				}
				// the host's glass becomes the only blur of the host's page
				look.classList.add('hostGlassed');
			}
			if (moving) this.#moving = true;
			out.push(region);
		};
		add('bar', document.getElementById('controls'));
		// the timeline's raised graph (part of its hover zone) until it has faded, with its ::before backdrop and the 6 px
		// it rises into place
		const timeline = document.getElementById('timeline')!;
		const graph = document.getElementById('timelineGraph')!;
		if (timeline.matches(':hover') || timeline.classList.contains('active') || getComputedStyle(graph).visibility === 'visible') {
			add('graph', graph, 0, 24, null, 0);
			if (running(graph)) this.#moving = true;
			const label = document.getElementById('timelineHover')!;
			if (label.getClientRects().length) add('label', label, 9, 0, null, 8);
		}
		add('mini', document.getElementById('stage'), 14, 0, null, 0);
		for (const el of this.#ui.shownPanels()) add(el.id || 'panel', el, null, 0, el.classList.contains('card') ? el.querySelector('.cardInner') : el);
		const skip = document.getElementById('skipIntro')!;
		if (skip.style.display !== 'none') add('skipIntro', skip, null);
		// also while it sinks out (visibility hidden once it has faded)
		const note = document.querySelector('.hotkey-notification');
		if (note && getComputedStyle(note).visibility === 'visible') add('notification', note, null);
		const help = document.querySelector('.hotkey-help-overlay');
		const helpStyle = help && getComputedStyle(help);
		if (help && helpStyle && helpStyle.visibility === 'visible') {
			// the F2 help covers the viewport and keeps its own blur (a same-site iframe then blurs the host's page twice,
			// under its 60 % black)
			const whole: Region = {id: 'help', x: 0, y: 0, w: vw, h: vh, r: 0};
			const glass = this.#hostGlass ? glassOf(helpStyle) : null;
			if (glass) whole.glass = glass;
			if (running(help)) {
				this.#moving = true;
				if (glass) whole.glass = {...glass, opacity: Math.round(parseFloat(helpStyle.opacity) * 1000) / 1000};
			}
			return [whole];
		}
		return out;
	}

	#report() {
		if (!this.enabled) return;
		const regions = this.#regions();
		const viewport = {w: window.innerWidth, h: window.innerHeight};
		if (this.#moving) this.#schedule();
		const key = JSON.stringify([this.mode, regions, viewport]);
		if (key === this.#layoutKey) return;
		this.#layoutKey = key;
		this.#placePatches(regions);
		this.#send({type: 'layout', mode: this.mode, regions, viewport});
	}

	// Sent when the replay or its details change.
	reportScore(): void {
		if (!this.enabled) return;
		const source = this.#actions.source();
		const message = {type: 'score', source: source ? {scoreId: source.scoreId || null, link: source.link || null, playlistId: source.playlistId || null} : null, info: this.#actions.summary()};
		const key = JSON.stringify(message);
		if (key === this.#scoreKey) return;
		this.#scoreKey = key;
		this.#send(message);
	}

	// true: the host routes it
	navigate(url: string): boolean {
		if (!this.enabled || !this.hostOrigin) return false;
		this.#send({type: 'navigate', url});
		return true;
	}
}
