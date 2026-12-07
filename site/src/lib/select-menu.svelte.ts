// The page's own dropdown list for every select.settingSelect (the settings panel, the popovers, the playlist panel):
// opened by a click, a tap or the select's keys, it lists the select's options and groups (./SelectMenu.svelte) inside
// the panel holding the select or over the page, and picks as the native list would (./controls.ts pickOption).
import {flushSync, mount, unmount} from 'svelte';
import {focusOpensPicker, isolateControlKeys, menuSelect, pickOption, stepSelect} from './controls.ts';
import SelectMenuList from './SelectMenu.svelte';

export interface MenuOption {
	index: number;
	option: HTMLOptionElement;
	text: string;
	title: string;
	disabled: boolean;
	selected: boolean;
	inGroup: boolean;
}

export type MenuRow = {group: string} | MenuOption;

export class SelectMenu {
	// the list's rows: group labels and options, as the select holds them
	rows = $state.raw<MenuRow[]>([]);
	// the option the keys move (an index into `options`)
	active = $state(-1);
	label = $state('');
	// over the page (fixed) or inside the panel holding the select (absolute)
	fixed = $state(false);
	// the select the list is open for
	select: HTMLSelectElement | null = null;
	options: MenuOption[] = [];
	// SelectMenu.svelte's elements
	list: HTMLDivElement | null = null;
	optionElements: (HTMLDivElement | null)[] = [];
	#view: ReturnType<typeof mount> | null = null;
	#host: Element = document.body;
	#refocus = false;
	#observer: MutationObserver | null = null;
	#raf = 0;
	#typed = '';
	#typedAt = 0;
	readonly #focusOpensPicker = focusOpensPicker();

	constructor() {
		document.addEventListener('mousedown', e => this.#down(e), true);
		document.addEventListener('touchend', e => this.#touch(e), {capture: true, passive: false});
		document.addEventListener('keydown', e => this.#key(e), true);
		document.addEventListener(
			'pointerdown',
			e => {
				if (this.select && !this.list!.contains(e.target as Node) && !this.select.contains(e.target as Node)) this.close();
			},
			true,
		);
		document.addEventListener('scroll', e => this.select && !this.list!.contains(e.target as Node) && this.close(), true);
		window.addEventListener('resize', () => this.close());
		window.addEventListener('blur', () => this.close());
	}

	// The select takes the focus (its keys then move the list) unless that would open the system picker too.
	#down(e: MouseEvent) {
		if (e.button !== 0) return;
		const s = menuSelect(e.target);
		if (!s) return;
		e.preventDefault();
		if (!this.#focusOpensPicker) s.focus({preventScroll: true});
		if (this.select === s) this.close();
		else this.open(s);
	}

	// A tap cancels the native picker (the mouse events and click after the touch) and never focuses the select: on iOS
	// a focus inside the touch's handler shows the system picker over the page's list.
	#touch(e: TouchEvent) {
		const s = menuSelect(e.target);
		if (!s || !e.cancelable) return;
		e.preventDefault();
		if (this.select === s) this.close();
		else this.open(s);
	}

	#key(e: KeyboardEvent) {
		const s = this.select;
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
			} else if (k.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) this.#typeAhead(k);
			else handled = false;
			if (handled) {
				e.preventDefault();
				e.stopPropagation();
			}
			return;
		}
		const t = menuSelect(e.target);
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

	open(s: HTMLSelectElement) {
		this.close();
		this.select = s;
		// a pick gives the focus back only when the select had it: on iOS a focus there would open the system picker
		this.#refocus = document.activeElement === s;
		this.#host = s.closest('#settingsContainer, #playlistPanel') || document.body;
		this.label = s.getAttribute('aria-label') || s.title;
		this.fixed = this.#host === document.body;
		this.#read();
		this.#view = mount(SelectMenuList, {target: this.#host, props: {menu: this}});
		flushSync();
		s.setAttribute('aria-expanded', 'true');
		s.setAttribute('aria-controls', 'selectMenu');
		this.#place();
		this.#scrollToActive();
		// options may arrive later (the color presets load on first use)
		this.#observer = new MutationObserver(() => {
			this.#read();
			flushSync();
			this.#place();
		});
		this.#observer.observe(s, {childList: true, subtree: true, characterData: true});
		const watch = () => {
			if (!this.select) return;
			if (!s.isConnected || !s.getClientRects().length) return this.close();
			this.#place();
			this.#raf = requestAnimationFrame(watch);
		};
		this.#raf = requestAnimationFrame(watch);
	}

	close() {
		const s = this.select;
		if (!s) return;
		cancelAnimationFrame(this.#raf);
		if (this.#observer) this.#observer.disconnect();
		s.setAttribute('aria-expanded', 'false');
		s.removeAttribute('aria-activedescendant');
		if (this.#view) unmount(this.#view);
		this.#view = null;
		this.select = null;
		this.list = null;
		this.options = [];
		this.rows = [];
	}

	// The select's groups and options, the active one its selected option
	#read() {
		const s = this.select!;
		const rows: MenuRow[] = [];
		const options: MenuOption[] = [];
		const add = (o: HTMLOptionElement, inGroup: boolean) => {
			if (o.hidden) return;
			const option: MenuOption = {index: options.length, option: o, text: o.textContent || '', title: o.title, disabled: o.disabled, selected: o.value === s.value, inGroup};
			options.push(option);
			rows.push(option);
		};
		for (const child of s.children) {
			if (child.tagName === 'OPTGROUP') {
				rows.push({group: (child as HTMLOptGroupElement).label});
				for (const o of child.children) add(o as HTMLOptionElement, true);
			} else if (child.tagName === 'OPTION') add(child as HTMLOptionElement, false);
		}
		this.options = options;
		this.rows = rows;
		this.setActive(Math.max(0, options.findIndex(x => x.option.value === s.value)), false);
	}

	setActive(i: number, scroll = true) {
		if (!this.options.length) return;
		this.active = Math.max(0, Math.min(this.options.length - 1, i));
		this.select!.setAttribute('aria-activedescendant', 'selectMenuOption' + this.active);
		if (scroll) this.#scrollToActive();
	}

	#scrollToActive() {
		const el = this.optionElements[this.active];
		const list = this.list;
		if (!el || !list) return;
		if (el.offsetTop < list.scrollTop) list.scrollTop = el.offsetTop - 4;
		else if (el.offsetTop + el.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = el.offsetTop + el.offsetHeight - list.clientHeight + 4;
	}

	move(d: number) {
		const n = this.options.length;
		if (!n) return;
		let i = d === -Infinity ? -1 : d === Infinity ? n : this.active;
		const dir = d > 0 ? 1 : -1;
		let steps = Number.isFinite(d) ? Math.abs(d) : 1;
		let last = this.active;
		while (steps > 0) {
			i += dir;
			if (i < 0 || i >= n) break;
			if (!this.options[i].option.disabled) {
				last = i;
				steps--;
			}
		}
		this.setActive(last);
	}

	#typeAhead(ch: string) {
		const now = performance.now();
		this.#typed = now - this.#typedAt < 700 ? this.#typed + ch.toLowerCase() : ch.toLowerCase();
		this.#typedAt = now;
		const n = this.options.length;
		const start = this.#typed.length > 1 ? this.active : this.active + 1;
		for (let k = 0; k < n; k++) {
			const i = (start + k) % n;
			const x = this.options[i];
			if (!x.option.disabled && (x.option.textContent || '').trim().toLowerCase().startsWith(this.#typed)) return this.setActive(i);
		}
	}

	choose(i: number) {
		const x = this.options[i];
		const s = this.select;
		if (!x || x.option.disabled || !s) return;
		const refocus = this.#refocus;
		this.close();
		if (refocus) s.focus({preventScroll: true});
		pickOption(s, x.option.value);
	}

	// Under the select (above when there is more room), inside the panel holding it or the viewport, right edges aligned.
	#place() {
		const s = this.select!;
		const list = this.list!;
		const r = s.getBoundingClientRect();
		const body = this.fixed;
		const hr = body ? {left: 0, top: 0, right: innerWidth, bottom: innerHeight, width: innerWidth} : this.#host.getBoundingClientRect();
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
			left -= hr.left + this.#host.clientLeft;
			top -= hr.top + this.#host.clientTop;
		}
		list.style.left = Math.round(left) + 'px';
		list.style.top = Math.round(top) + 'px';
	}
}

// The page's controls: their keys isolated from the player's shortcuts, the page's list for their selects.
export function setupControls() {
	isolateControlKeys();
	new SelectMenu();
}
