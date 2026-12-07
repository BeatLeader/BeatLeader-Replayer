// The settings panel (#settingsContainer's tabs and panes): the tabs and the tabs' inner tabs, each setting's input
// bound to the settings store, the rows shown for some settings only, the resets to the defaults, a map's marks, the
// links between tabs and the camera peek. The panel's opening and closing are ui.js's.
import {flushSync, getContext} from 'svelte';
import {pickOption, stepSelect} from '#lib/controls.ts';
import type {IconPaths} from '#lib/icons.ts';
import {PanelModel, selectorOf, type Condition, type Control, type RowModel} from './model.ts';
import {panel as data, type Group, type Header, type RowBase, type Special, type Tab} from './panel.ts';
import type {PanelViews} from './views.ts';

// src/app/settings.ts's Settings: the effective values, the layers, the listeners.
export interface SettingsStore {
	get(key: string): unknown;
	userValue(key: string): unknown;
	// 'page' or 'map' when another layer holds the key
	holder(key: string): string | null;
	set(key: string, value: unknown): void;
	onChange(listener: (settings: unknown, key: string | null) => void): void;
	onLayers(listener: () => void): void;
}

// The page's modules the panel uses, passed in by ./lazy.ts.
export interface PanelServices {
	settings: SettingsStore;
	// settings.ts's defaults and the object switches (query.ts), shown by default
	defaults: Readonly<Record<string, unknown>>;
	// settings.ts UNSUPPORTED: the settings without a feature yet and what each needs
	unsupported: Readonly<Record<string, string>>;
	// settings.ts: a range's value as its label shows it
	rangeLabel(key: string, value: unknown): string;
	// the trail types the engine draws as the JS player's styles
	trailStyles: readonly string[];
	// the page's states its specials draw
	views: PanelViews;
	icons: IconPaths;
}

// A hint a page script writes (by its id): its text, its hidden state.
export interface HintState {
	text?: string;
	hidden?: boolean;
}

// A map's request or its Vivify content holding a setting: tagged on the rows of the setting's controls (`key`: the
// input of that id, else those naming it in data-key; `id`: that input only) or on every row of a tab's inner tab,
// locked when `lock`.
export interface Mark {
	key?: string;
	id?: string;
	tab?: string;
	sub?: string;
	tag: string;
	title: string;
	lock: boolean;
}

export interface GroupView {
	id?: string;
	class?: string;
	sub?: string;
	hidden: boolean;
	style?: string;
}

export interface Rect {
	left: number;
	top: number;
	width: number;
	height: number;
}

interface Toast {
	text: string;
	undo: () => void;
}

const NAV = new Set(['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown']);
// The tabs shown only for some loads (ui.js showLoadTab): a saved one opens once a load shows it.
const LOAD_TABS = new Set(['cinema', 'chroma', 'mapview']);
const PITCH_KEYS = new Set(['pitchCompensation', 'pitchCompensationTreshold']);

// Ranges store strings ("20"), the defaults numbers; colors compare in any case.
function norm(value: unknown): string {
	if (typeof value === 'string') {
		if (/^#[0-9a-f]{6}$/i.test(value)) return value.toLowerCase();
		if (value.trim() !== '' && isFinite(Number(value))) return String(Number(value));
		return value;
	}
	return typeof value === 'object' ? JSON.stringify(value) : String(value);
}

function fire(el: Element, ...types: string[]) {
	for (const type of types) el.dispatchEvent(new Event(type, {bubbles: true}));
}

// The row's only control when it is a switch (a checkbox in label.switch), else null.
function rowSwitch(row: Element): HTMLInputElement | null {
	const controls = [...row.querySelectorAll<HTMLInputElement>('input, select, textarea, button')].filter(el => !el.classList.contains('rowReset'));
	if (controls.length !== 1) return null;
	const control = controls[0];
	return control.type === 'checkbox' && control.closest('.switch') ? control : null;
}

// Safari hides pitch compensation: its <audio> ignores playbackRate once routed through Web Audio.
function safari(): boolean {
	const ua = navigator.userAgent.toLowerCase();
	return ua.includes('safari') && !ua.includes('chrome');
}

export class SettingsPanel {
	readonly model = new PanelModel(data.tabs);
	readonly tabs: Tab[] = data.tabs;
	// false on the server and until the island starts: the markup is the first paint's
	mounted = $state(false);
	tab = $state(data.tabs.find(tab => tab.active)?.id ?? '');
	hiddenTabs = $state<Record<string, boolean>>(Object.fromEntries(data.tabs.map(tab => [tab.id, !!tab.hidden])));
	subTabs = $state<Record<string, string>>({});
	// the map preview plays in Zen Mode
	zen = $state(false);
	// elements a page script shows or hides by id (the replay's custom data rows), or marks with classes
	shown = $state<Record<string, boolean>>({});
	classes = $state<Record<string, Record<string, boolean>>>({});
	optionTexts = $state<Record<string, string>>({});
	rowTitles = $state<Record<string, string>>({});
	hints = $state<Record<string, HintState>>({});
	marks = $state.raw<Mark[]>([]);
	toast = $state.raw<Toast | null>(null);
	toastShown = $state(false);
	peek = $state.raw<{row: RowModel; camera: string} | null>(null);
	frame = $state.raw<Rect | null>(null);
	content: HTMLElement | undefined;
	tabButtons = $state<Record<string, HTMLButtonElement>>({});

	readonly #services: PanelServices | null;
	readonly #subTabNames: Record<string, string[]>;
	readonly #rowElements = new Map<RowModel, HTMLElement>();
	readonly #rowsByElement = new WeakMap<Element, RowModel>();
	// the controls the island disabled
	readonly #locked = new WeakSet<Element>();
	// bumped by every settings change: the inputs and resets read the store again
	#version = $state(0);
	#safari = false;
	#container: HTMLElement | null = null;
	#pending: Record<string, boolean> = {};
	#scroll: Record<string, number> = {};
	#picked = new Set<string>();
	#toastTimer = 0;
	#peekEnd = 0;
	#wheelAt = 0;

	constructor(services: PanelServices | null = null) {
		this.#services = services;
		this.#subTabNames = this.model.subTabs(data.tabs);
		this.subTabs = Object.fromEntries(Object.entries(this.#subTabNames).map(([tab, subs]) => [tab, subs[0]]));
	}

	// The browser's state over the first paint's: the saved tab, the store's values and the page's conditions.
	start(host: HTMLElement) {
		const {settings} = this.#use();
		this.#container = host.closest('#settingsContainer');
		this.#safari = safari();
		const tab = settings.get('settingsTab');
		if (typeof tab === 'string' && LOAD_TABS.has(tab)) this.#pending[tab] = true;
		else if (typeof tab === 'string' && this.tabs.some(t => t.id === tab)) this.showTab(tab);
		settings.onChange((_, key) => {
			this.#version++;
			if (key && /^orthographic(Back|Right|Top)Enabled$/.test(key) && !this.peek) this.frame = null;
		});
		settings.onLayers(() => this.#version++);
		this.mounted = true;
		$effect.root(() => {
			$effect(() => {
				const peeking = !!this.peek;
				this.#container?.classList.toggle('peek', peeking);
				// the bar too: it covers the Back and Top views' lower part
				document.body.classList.toggle('peeking', peeking);
			});
		});
	}

	get open(): boolean {
		return !!this.#container?.classList.contains('settingsActive');
	}

	// the page's states its specials draw (none on the server)
	get views(): PanelViews {
		return this.#services?.views ?? {};
	}

	// ---- values

	value(key: string): unknown {
		void this.#version;
		return this.#services?.settings.get(key);
	}

	// a setting's default (none on the server)
	defaultValue(key: string): unknown {
		return this.#services?.defaults[key];
	}

	// as an input shows it
	text(key: string): string {
		return String(this.value(key));
	}

	// A bound input's change, as the user made it (capture: the store has it before the page's own listeners run).
	write(event: Event) {
		const input = event.target as HTMLInputElement;
		const row = input.id ? this.model.bound.get(input.id) : undefined;
		if (!row || !row.bound || !this.#rowElements.get(row)?.contains(input)) return;
		const {key, kind} = row.bound;
		const {settings} = this.#use();
		if (event.type === 'input' && kind === 'checkbox') settings.set(key, input.checked);
		else if (event.type === 'input' && kind === 'range') settings.set(key, input.value);
		else if (event.type === 'change' && kind === 'select') settings.set(key, input.value);
	}

	// A select shows its setting's value as settings.ts showed it (a value no option has selects none).
	selectValue(key: string) {
		return (select: HTMLSelectElement) => {
			if (this.mounted) select.value = this.text(key);
		};
	}

	rangeText(key: string, initial: string): string {
		return this.mounted ? this.#use().rangeLabel(key, this.value(key)) : initial;
	}

	optionText(key: string, value: string, text: string): string {
		return this.optionTexts[key + '\n' + value] ?? text;
	}

	// ---- rows

	row(item: RowBase): RowModel {
		return this.model.row(item);
	}

	// the rows a special renders
	specialRows(item: Special): RowBase[] {
		const rows = this.model.specialRows.get(item);
		if (!rows) throw new Error('settings panel: a special of no rows: ' + item.special);
		return rows;
	}

	attachRow(row: RowModel) {
		return (el: HTMLElement) => {
			this.#rowElements.set(row, el);
			this.#rowsByElement.set(el, row);
			return () => {
				this.#rowElements.delete(row);
			};
		};
	}

	shows(condition: Condition): boolean {
		const trail = this.value('trailType');
		switch (condition) {
			case 'zen':
				return this.zen;
			case 'uprightOn':
				return !!this.value('forceForwardLookDirection');
			case 'uprightOff':
				return !this.value('forceForwardLookDirection');
			case 'trailGame':
				return trail === 'bright';
			case 'trailStyled':
				return this.#use().trailStyles.includes(String(trail));
			case 'trailAny':
				return trail !== 'none';
			case 'tdColor':
				return trail === 'timeDependence';
		}
	}

	hidden(item: {hidden?: boolean}, condition: Condition | null): boolean | undefined {
		if (!this.mounted || !condition) return item.hidden;
		return !this.shows(condition);
	}

	rowStyle(row: RowModel): string | undefined {
		const {item} = row;
		if (!this.mounted) return item.style;
		if (item.id && item.id in this.shown) return this.shown[item.id] ? undefined : 'display: none';
		if (this.#safari && row.bound && PITCH_KEYS.has(row.bound.key)) return 'display: none';
		return item.style;
	}

	rowTitle(row: RowModel): string | undefined {
		const {item} = row;
		if (!this.mounted) return item.title;
		const key = row.bound?.key;
		const title = (key && this.rowTitles[key]) ?? item.title;
		const reason = key && this.#use().unsupported[key];
		return reason ? `${title ? title + '\n' : ''}Not available yet (needs ${reason})` : title;
	}

	rowClasses(row: RowModel): Record<string, boolean> {
		if (!this.mounted) return {};
		const jump = row.item.jump;
		const type = this.value('noteJumpType');
		return {
			on: !!jump && (jump === type || (jump === 'distance' && type === 'replay')),
			changed: this.rowChanged(row),
			peekRow: this.peek?.row === row,
			unsupported: this.#unsupported(row),
			mapHeld: this.held(row),
			hlInactive: !!row.category && !this.value(row.category),
		};
	}

	// a highlight row's paint mode (its colour or its gradient swatch shows)
	paintMode(row: RowModel): string | undefined {
		return this.mounted && row.bound ? String(this.value(row.bound.key)) : undefined;
	}

	#unsupported(row: RowModel): boolean {
		return !!row.bound && row.bound.key in this.#use().unsupported;
	}

	// ---- a map's marks

	rowMarks(row: RowModel): Mark[] {
		if (!this.mounted) return [];
		return this.marks.filter(mark => {
			if (mark.id !== undefined) return row.controls.some(control => control.id === mark.id);
			if (mark.key !== undefined) return row.controls.some(control => control.id === mark.key || control.dataKey === mark.key);
			return mark.tab === row.tab && mark.sub === row.sub;
		});
	}

	held(row: RowModel): boolean {
		return this.rowMarks(row).some(mark => mark.lock);
	}

	// The row's controls disabled while it is held (or its setting is unsupported); only those it disabled come back
	// (another script may disable one too).
	lockRow(row: RowModel) {
		return (el: HTMLElement) => {
			if (!this.held(row) && !this.#unsupported(row)) return;
			const locked = [...el.querySelectorAll<HTMLInputElement>('input, select, button:not(.rowReset)')].filter(control => !control.disabled);
			for (const control of locked) {
				control.disabled = true;
				this.#locked.add(control);
			}
			return () => {
				for (const control of locked) {
					control.disabled = false;
					this.#locked.delete(control);
				}
			};
		};
	}

	// ---- resets

	#settingControls(controls: Control[]): Control[] {
		const {defaults} = this.#use();
		return controls.filter(control => control.key in defaults);
	}

	rowControls(row: RowModel): Control[] {
		return this.mounted ? this.#settingControls(row.controls) : [];
	}

	sectionControls(header: Header): Control[] {
		return this.mounted ? this.#settingControls(this.model.sections.get(header) ?? []) : [];
	}

	// Compares the value a change of the control would write: the page's when the page holds the key, else the user's.
	changed(key: string): boolean {
		void this.#version;
		const {settings, defaults} = this.#use();
		const value = settings.holder(key) === 'page' ? settings.get(key) : settings.userValue(key);
		return norm(value) !== norm(defaults[key]);
	}

	rowChanged(row: RowModel): boolean {
		return this.rowControls(row).some(control => this.changed(control.key));
	}

	// rows locked by a map's settings request don't count
	sectionChanged(header: Header): boolean {
		return this.sectionControls(header).some(control => this.changed(control.key) && !this.#disabled(control));
	}

	// held or unsupported here, else disabled by another script (one the island locked counts as it now is)
	#disabled(control: Control): boolean {
		if (control.row && (this.held(control.row) || this.#unsupported(control.row))) return true;
		const el = this.#element(control);
		return !!el && el.disabled && !this.#locked.has(el);
	}

	#element(control: Control): HTMLInputElement | null {
		const root = control.row ? this.#rowElements.get(control.row) : this.content;
		return root?.querySelector<HTMLInputElement>(selectorOf(control)) ?? null;
	}

	resetTitle(row: RowModel): string | undefined {
		if (!this.rowChanged(row)) return undefined;
		return 'Reset to default (' + this.rowControls(row).map(control => this.#describe(control)).join(', ') + ')';
	}

	#describe(control: Control): string {
		const value = this.#use().defaults[control.key];
		const el = this.#element(control);
		if (el?.type === 'checkbox') return value ? 'on' : 'off';
		if (el?.tagName === 'SELECT') {
			const option = [...(el as unknown as HTMLSelectElement).options].find(o => o.value === String(value));
			return option ? option.textContent : String(value);
		}
		if (control.key === 'volumeMixed') return value ? 'Mixer' : 'Simple';
		// a hidden input (the Notes tab's gradients) names its default
		if (el?.type === 'hidden' && el.dataset.defaultName) return el.dataset.defaultName;
		return String(value);
	}

	resetRow(event: MouseEvent, row: RowModel) {
		event.stopPropagation();
		this.#apply(this.rowControls(row));
	}

	resetSection(header: Header) {
		this.#apply(this.sectionControls(header), header.header);
	}

	// a slider's double-click resets it
	resetRange(event: MouseEvent) {
		const el = (event.target as Element).closest<HTMLInputElement>('input[type=range]');
		const row = el?.id ? this.model.bound.get(el.id) : undefined;
		if (!el || !row || el.disabled || el.dataset.key) return;
		const control = row.controls.find(c => c.key === el.id);
		if (control) this.#apply(this.#settingControls([control]));
	}

	// Sets each control as the user would (through its own events), selects last: a preset select re-applies what it
	// stands for.
	#apply(controls: Control[], title: string | null = null) {
		const {settings, defaults} = this.#use();
		const todo = controls.flatMap(control => {
			const el = this.#element(control);
			return el && this.changed(control.key) && !el.disabled ? [{control, el}] : [];
		});
		if (!todo.length) return;
		const before = todo.map(({control, el}) => ({control, el, value: settings.get(control.key)}));
		const order = [...todo].sort((a, b) => Number(a.el.tagName === 'SELECT') - Number(b.el.tagName === 'SELECT'));
		for (const {control, el} of order) this.#set(control, el, defaults[control.key]);
		if (title) {
			const count = `${todo.length} setting${todo.length > 1 ? 's' : ''}`;
			this.#notify(`"${title}" back to its defaults (${count}).`, () => {
				for (const {control, el, value} of before) this.#set(control, el, value);
			});
		}
	}

	#set(control: Control, el: HTMLInputElement, value: unknown) {
		if (control.key === 'volumeMixed') {
			el.querySelector<HTMLButtonElement>(`button[data-mixed="${!!value}"]`)?.click();
		} else if (el.type === 'checkbox') {
			if (el.checked === !!value) return;
			el.checked = !!value;
			fire(el, 'input', 'change');
		} else if (el.tagName === 'SELECT') {
			pickOption(el as unknown as HTMLSelectElement, String(value));
		} else {
			el.value = String(value);
			fire(el, 'input', 'change');
		}
	}

	#notify(text: string, undo: () => void) {
		this.toast = {text, undo};
		this.toastShown = true;
		clearTimeout(this.#toastTimer);
		this.#toastTimer = window.setTimeout(() => (this.toastShown = false), 8000);
	}

	undo() {
		this.toast?.undo();
		this.toastShown = false;
	}

	// ---- the rows' switches, steppers

	// A click anywhere on a switch row toggles it.
	toggleRow(event: MouseEvent) {
		const target = event.target as Element;
		const row = target.closest('.row');
		if (!row || !this.content?.contains(row)) return;
		if (target.closest('input, select, textarea, button, a, label, [tabindex]')) return;
		const input = rowSwitch(row);
		if (!input || input.disabled) return;
		input.click();
	}

	step(select: HTMLSelectElement | undefined, direction: number) {
		if (select) stepSelect(select, direction);
	}

	// The wheel steps a stepper only while it has the focus (a panel scroll passing over it changes nothing).
	stepperWheel(select: () => HTMLSelectElement | undefined) {
		return (box: HTMLElement) => {
			const wheel = (event: WheelEvent) => {
				if (!box.contains(document.activeElement) || !event.deltaY) return;
				event.preventDefault();
				const now = performance.now();
				if (now - this.#wheelAt < 90) return;
				this.#wheelAt = now;
				this.step(select(), event.deltaY > 0 ? 1 : -1);
			};
			box.addEventListener('wheel', wheel, {passive: false});
			return () => box.removeEventListener('wheel', wheel);
		};
	}

	// ---- tabs

	tabActive(id: string): boolean {
		return this.tab === id;
	}

	tabHidden(tab: Tab): boolean | undefined {
		return this.mounted ? this.hiddenTabs[tab.id] : tab.hidden;
	}

	showTab(name: string) {
		const open = this.open;
		if (open && this.#hasPane(this.tab) && this.content) this.#scroll[this.tab] = this.content.scrollTop;
		this.tab = name;
		if (open) this.opened();
	}

	// A tab chosen by the user (its button, a link): the next Cinema or Chroma map or map view does not take it over.
	selectTab(id: string) {
		this.showTab(id);
		this.#use().settings.set('settingsTab', id);
		this.#pending = {};
	}

	goto(id: string) {
		if (this.tabs.some(tab => tab.id === id) && !this.hiddenTabs[id]) this.selectTab(id);
	}

	// A tab shown only for some loads: while it is hidden the panel shows Graphics, and the tab opens again when it
	// comes back.
	showLoadTab(id: string, on: boolean) {
		if (!this.tabs.some(tab => tab.id === id)) return;
		this.hiddenTabs[id] = !on;
		if (on && this.#pending[id]) {
			this.#pending[id] = false;
			this.showTab(id);
		} else if (!on && this.tab === id) {
			this.#pending[id] = true;
			this.showTab('graphics');
		}
	}

	// The panel opened: the active tab scrolled into the (phone width) tab strip, its own scroll position back.
	opened() {
		flushSync();
		this.tabButtons[this.tab]?.scrollIntoView({block: 'nearest', inline: 'nearest'});
		if (this.content) this.content.scrollTop = (this.#hasPane(this.tab) && this.#scroll[this.tab]) || 0;
	}

	// The tabs share one scroll box; each keeps its own position.
	scrolled() {
		if (this.open && this.#hasPane(this.tab) && this.content) this.#scroll[this.tab] = this.content.scrollTop;
	}

	#hasPane(id: string): boolean {
		return this.tabs.some(tab => tab.id === id);
	}

	// A mod's hint shows with its tab (on Cinema / Chroma maps), a group of them while one shows.
	modHidden(mods: string[], initial: boolean | undefined): boolean | undefined {
		if (!this.mounted) return initial;
		return !mods.some(mod => !this.hiddenTabs[mod]);
	}

	// A group's attributes: the JSON's, and as the page's state changes them: an inner tab's pane shows with its tab, a
	// group of mod hints with one of their tabs, one a page script shows, hides or marks with classes.
	group(item: Group, tab: string): GroupView {
		const text = (value: string | true | undefined) => (typeof value === 'string' ? value : undefined);
		const {group} = item;
		const id = text(group.id);
		const sub = text(group['data-sub']);
		const view: GroupView = {id, class: text(group.class), sub, hidden: group.hidden === true, style: text(group.style)};
		if (!this.mounted) return view;
		const mods = item.items.flatMap(child => ('hint' in child && child.mod ? [child.mod] : []));
		if (sub !== undefined) view.hidden = this.subTabs[tab] !== sub;
		else if (mods.length) view.hidden = !mods.some(mod => !this.hiddenTabs[mod]);
		if (id === undefined) return view;
		if (id in this.shown) view.style = this.shown[id] ? undefined : 'display: none';
		const classes = Object.entries(this.classes[id] ?? {}).flatMap(([name, on]) => (on ? [name] : []));
		if (classes.length) view.class = [view.class, ...classes].filter(Boolean).join(' ');
		return view;
	}

	// ---- inner tabs: a pick stays for the page's life; until then autoSubTab may open one, though not while the tab
	// shows (its content would change under the viewer)

	subTab(tab: string): string | undefined {
		return this.subTabs[tab];
	}

	showSub(tab: string, sub: string, picked = false) {
		if (picked) this.#picked.add(tab);
		const changed = this.subTabs[tab] !== sub;
		this.subTabs[tab] = sub;
		if (changed && this.tab === tab && this.content) this.content.scrollTop = 0;
	}

	// ← / → move between the inner tabs; `buttons`: the strip's, by name
	subKey(event: KeyboardEvent, tab: string, buttons: Record<string, HTMLButtonElement>) {
		if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
		event.preventDefault();
		const subs = this.#subTabNames[tab];
		const at = subs.indexOf(this.subTabs[tab]);
		const next = subs[(at + (event.key === 'ArrowRight' ? 1 : subs.length - 1)) % subs.length];
		this.showSub(tab, next, true);
		buttons[next]?.focus();
	}

	autoSubTab(tab: string, sub: string) {
		const shown = this.tab === tab && this.open;
		if (!this.#picked.has(tab) && this.subTabs[tab] !== sub && !shown) this.showSub(tab, sub);
	}

	// ---- the page's state

	setZen(on: boolean) {
		this.zen = on;
	}

	setShown(id: string, on: boolean) {
		this.shown[id] = on;
	}

	setClass(id: string, name: string, on: boolean) {
		this.classes[id] ??= {};
		this.classes[id][name] = on;
	}

	setOptionText(key: string, value: string, text: string) {
		this.optionTexts[key + '\n' + value] = text;
	}

	setRowTitle(key: string, title: string) {
		this.rowTitles[key] = title;
	}

	setHint(id: string, hint: HintState) {
		this.hints[id] = {...this.hints[id], ...hint};
	}

	// a hint's state a page script set, once the island is in
	hint(id: string | undefined): HintState | undefined {
		return this.mounted && id ? this.hints[id] : undefined;
	}

	setMarks(marks: Mark[]) {
		this.marks = marks;
	}

	// ---- the camera peek: while a camera setting is adjusted only its row stays and the side view's frame is outlined

	#cameraOf(target: EventTarget | null): {row: RowModel; camera: string} | null {
		const el = (target as Element | null)?.closest?.('.row');
		const row = el ? this.#rowsByElement.get(el) : undefined;
		return row?.camera ? {row, camera: row.camera} : null;
	}

	peekPointer(event: PointerEvent) {
		const hit = (event.target as Element).closest('input[type=range]') && this.#cameraOf(event.target);
		if (hit) this.#peekStart(hit);
	}

	peekKey(event: KeyboardEvent) {
		if (!NAV.has(event.key) || !(event.target as Element).matches('input[type=range]')) return;
		const hit = this.#cameraOf(event.target);
		if (!hit) return;
		this.#peekStart(hit);
		this.peekEnd(900);
	}

	// hovering a side view's section outlines its view (no peek)
	peekHover(event: PointerEvent) {
		if (this.peek) return;
		const hit = this.#cameraOf(event.target);
		if (hit) this.#showFrame(hit.camera);
		else this.frame = null;
	}

	peekLeave() {
		if (!this.peek) this.frame = null;
	}

	peekEnd(delay = 250) {
		clearTimeout(this.#peekEnd);
		this.#peekEnd = window.setTimeout(() => {
			if (!this.peek) return;
			this.peek = null;
			this.frame = null;
		}, delay);
	}

	#peekStart(hit: {row: RowModel; camera: string}) {
		clearTimeout(this.#peekEnd);
		this.peek = hit;
		this.#showFrame(hit.camera);
	}

	#showFrame(camera: string) {
		const name = camera !== 'fpv' ? 'orthographic' + camera[0].toUpperCase() + camera.slice(1) + 'Enabled' : null;
		this.frame = name && this.#use().settings.get(name) ? viewRect(camera) : null;
	}

	#use(): PanelServices {
		if (!this.#services) throw new Error('the settings panel runs in the browser only');
		return this.#services;
	}
}

// As bsr_engine::side_views lays them out: a quarter of the canvas wide, 1.333 wide per high, in its corner (the whole
// canvas while fullscreen); null for the first person view.
function viewRect(camera: string): Rect | null {
	const canvas = document.getElementById('view') as HTMLCanvasElement | null;
	if (!canvas || camera === 'fpv') return null;
	const c = canvas.getBoundingClientRect();
	const name = camera[0].toUpperCase() + camera.slice(1);
	const full = document.getElementById('orthographic' + name + 'Fullscreen');
	if (full && full.classList.contains('inFullscreen')) return {left: c.left, top: c.top, width: c.width, height: c.height};
	const px = canvas.width / (c.width || 1);
	const width = Math.round(canvas.width / 4) / px;
	const height = Math.round(Math.round(canvas.width / 4) / 1.333) / px;
	const right = camera === 'back' || camera === 'right';
	const bottom = camera === 'back' || camera === 'top';
	return {left: right ? c.right - width : c.left, top: bottom ? c.bottom - height : c.top, width, height};
}

const PANEL = Symbol('settings panel');

// The island's components' panel: the context its render or hydration gets.
export function panelContext(panel: SettingsPanel): Map<symbol, SettingsPanel> {
	return new Map([[PANEL, panel]]);
}

export function usePanel(): SettingsPanel {
	return getContext<SettingsPanel>(PANEL);
}
