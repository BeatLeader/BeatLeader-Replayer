// The map view's parts of the chrome: the seek steps in the bar's middle, the editor bookmarks under the timeline and the
// bar's environment effects button. Made by src/app/main.ts and registered on the chrome (ChromeView.mapTools); the
// rules are src/app/map-view.ts's.
import {
	EffectsButton,
	bookmarkAfter,
	bookmarkBefore,
	bookmarkLook,
	bookmarkPlaces,
	nudgedStep,
	readSeekSteps,
	scaledStep,
	seekStepValue,
	seekStepsText,
	stepLabel,
	type Bookmark,
	type EffectsState,
	type EnvironmentEffects,
	type SeekSteps as Steps,
} from '../../app/map-view.ts';
import {bookmark_title} from '../../app/pkg/bsr_web.js';
// src/app/settings.ts's store as the effects button uses it
export interface EffectsSettings {
	get(key: string): unknown;
	set(key: string, value: unknown): void;
	// 'page' or 'map' when another layer holds the key
	holder(key: string): string | null;
	onChange(listener: (settings: unknown, key: string | null) => void): void;
	onLayers(listener: () => void): void;
}

const STORAGE_KEY = 'bsr.seekPrecision';

function storageGet(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function storageSet(key: string, value: string) {
	try {
		localStorage.setItem(key, value);
	} catch {
		// private modes refuse
	}
}

export type StepPart = 0 | 1;
export type StepOp = 'half' | 'minus' | 'plus' | 'x2';

// The two precision boxes; on a touch screen read-only, a tap opens an editor with steppers.
export class SeekSteps {
	values = $state<Steps>(readSeekSteps(storageGet(STORAGE_KEY)));
	shown = $state(false);
	open = $state(false);
	readonly coarse = typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches;
	// the touch editor's step buttons: box 0 / 1, dir +1 later
	readonly #step: (box: number, dir: number) => void;

	constructor(step: (box: number, dir: number) => void) {
		this.#step = step;
	}

	show(on: boolean) {
		this.shown = on;
		if (!on) this.open = false;
	}

	// beats per step
	step(box: number): number {
		const [n, d] = this.values[box];
		return n / d;
	}

	label(box: number): string {
		return stepLabel(this.values[box]);
	}

	set(box: number, part: StepPart, value: number | null) {
		if (value === null) return;
		this.values[box][part] = value;
		storageSet(STORAGE_KEY, seekStepsText(this.values));
	}

	// a typed value; none: the box shows its own again
	commit(input: HTMLInputElement, box: number, part: StepPart) {
		const value = seekStepValue(input.value);
		if (value === null) input.value = String(this.values[box][part]);
		else this.set(box, part, value);
	}

	// over a value: x2 / ÷2, Shift + scroll ±1
	wheel(event: WheelEvent, box: number, part: StepPart) {
		event.preventDefault();
		event.stopPropagation();
		const delta = event.deltaY || (event.shiftKey ? event.deltaX : 0);
		if (!delta) return;
		const value = this.values[box][part];
		this.set(box, part, event.shiftKey ? nudgedStep(value, delta < 0) : scaledStep(value, delta < 0));
	}

	key(event: KeyboardEvent, box: number, part: StepPart) {
		const input = event.currentTarget as HTMLInputElement;
		const value = this.values[box][part];
		let next: number | null = null;
		if (event.key === 'ArrowUp' || event.key === 'ArrowDown') next = event.shiftKey ? nudgedStep(value, event.key === 'ArrowUp') : scaledStep(value, event.key === 'ArrowUp');
		else if (event.key === 'PageUp' || event.key === 'PageDown') next = scaledStep(value, event.key === 'PageUp');
		else if (event.key === 'Home') next = 1;
		else if (event.key === 'End') next = 64;
		else if (event.key === 'Enter') {
			this.commit(input, box, part);
			input.blur();
		} else if (event.key === 'Escape') {
			input.value = String(value);
			input.blur();
		} else if (event.key.length === 1 && !/[0-9]/.test(event.key) && !event.ctrlKey && !event.metaKey) event.preventDefault();
		if (next !== null) {
			event.preventDefault();
			this.set(box, part, next);
			input.value = String(next);
			input.select();
		}
	}

	// the touch editor's steppers
	change(box: number, part: StepPart, op: StepOp) {
		const value = this.values[box][part];
		this.set(box, part, op === 'x2' ? scaledStep(value, true) : op === 'half' ? scaledStep(value, false) : nudgedStep(value, op === 'plus'));
	}

	stepBy(box: number, dir: number) {
		this.#step(box, dir);
	}
}

export interface BookmarkView {
	bookmark: Bookmark;
	look: {background: string; dark: boolean};
	title: string;
	// laid out: the tick's x, the row and the name's place from the tick
	laid: boolean;
	x: number;
	row: number;
	nameLeft: number;
	nameWidth: number;
}

const LABEL_FONT = '600 11px system-ui, -apple-system, Segoe UI, sans-serif';
const LABEL_PAD = 12;
const LABEL_MAX = 180;

const escape = (text: string) => text.replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]!);

// The map's editor bookmarks on the timeline: a tick and its name, on a second row only where names would overlap.
export class Bookmarks {
	items = $state.raw<BookmarkView[]>([]);
	on = $state(false);
	list: Bookmark[] = [];
	// the song length the layout was made for
	laidOutFor = 0;
	readonly #timeline: () => HTMLElement | null;
	readonly #duration: () => number;
	readonly #seekTo: (t: number) => void;
	#widths: number[] | null = null;
	#measure: CanvasRenderingContext2D | null = null;

	constructor(timeline: () => HTMLElement | null, actions: {seek(t: number): void; duration(): number}) {
		this.#timeline = timeline;
		this.#duration = actions.duration;
		this.#seekTo = actions.seek;
	}

	set(list: Bookmark[] | null, on: boolean) {
		this.list = list || [];
		this.on = !!on && this.list.length > 0;
		document.body.classList.toggle('mapBookmarks', this.on);
		this.#widths = null;
		this.items = this.list.map(bookmark => ({
			bookmark,
			look: bookmarkLook(bookmark.color),
			title: bookmark_title(bookmark.name || '', bookmark.beat, bookmark.time),
			laid: false,
			x: 0,
			row: -1,
			nameLeft: 0,
			nameWidth: 0,
		}));
		this.layout();
	}

	layout() {
		if (!this.on) return;
		const timeline = this.#timeline();
		const width = timeline ? Math.round(timeline.getBoundingClientRect().width) : 0;
		const d = this.#duration();
		this.laidOutFor = d;
		if (!width || !(d > 0)) return;
		if (!this.#widths) {
			this.#measure ??= document.createElement('canvas').getContext('2d');
			const measure = this.#measure;
			if (measure) measure.font = LABEL_FONT;
			this.#widths = this.list.map(m => (m.name && measure ? Math.min(LABEL_MAX, Math.ceil(measure.measureText(m.name).width) + LABEL_PAD) : 0));
		}
		const xs = this.list.map(m => Math.max(0, Math.min(1, m.time / d)) * width);
		// a narrow track: whole names only
		const places = bookmarkPlaces(xs, this.#widths, width, width < 600 ? Infinity : 40);
		this.items = this.items.map((item, i) => ({...item, laid: true, x: xs[i], row: places[i].row, nameLeft: places[i].left - xs[i], nameWidth: places[i].width}));
	}

	seek(item: BookmarkView) {
		this.#seekTo(item.bookmark.time);
	}

	// The timeline's hover label (HTML): the bookmarks within 6 CSS px of x.
	near(x: number): string {
		if (!this.on) return '';
		return this.items
			.filter(item => item.laid && Math.abs(item.x - x) <= 6)
			.map(item => `<span class="bookmarkHover" style="--bm: ${item.look.background}">${escape(item.bookmark.name || 'Bookmark')}</span>`)
			.join('\n');
	}

	next(t: number, dir: number, playing: boolean): Bookmark | null {
		return dir > 0 ? bookmarkAfter(this.list, t) : bookmarkBefore(this.list, t, playing ? 0.4 : 0.01);
	}
}

// The bar's All effects / No effects toggle (environmentEffects 'all' | 'strobeFilter' | 'none').
export class EffectsToggle {
	state = $state.raw<EffectsState | null>(null);
	shown = $state(false);
	readonly #button = new EffectsButton();
	readonly #settings: EffectsSettings;
	readonly #openSettings: () => void;

	constructor(settings: EffectsSettings, openSettings: () => void) {
		this.#settings = settings;
		this.#openSettings = openSettings;
		settings.onChange((_, key) => (key === null || key === 'environmentEffects') && this.#render());
		settings.onLayers(() => this.#render());
		this.#render();
	}

	show(on: boolean) {
		this.shown = on;
	}

	click() {
		const next = this.state?.next;
		if (next === null || next === undefined) this.#openSettings();
		else this.#settings.set('environmentEffects', next satisfies EnvironmentEffects);
	}

	#render() {
		this.state = this.#button.state(this.#settings.get('environmentEffects'), this.#settings.holder('environmentEffects') === 'map');
	}
}

export class MapTools {
	readonly seekSteps: SeekSteps;
	readonly bookmarks: Bookmarks;
	readonly effects: EffectsToggle;

	constructor(seekSteps: SeekSteps, bookmarks: Bookmarks, effects: EffectsToggle) {
		this.seekSteps = seekSteps;
		this.bookmarks = bookmarks;
		this.effects = effects;
	}
}
