// The page's controls (the settings panel, the popovers, the playlist panel): key isolation from the player's shortcuts
// and select stepping and picking as the page's dropdown list (./select-menu.svelte.ts) does them. No DOM at import:
// the islands' server render imports it.

const NAV = new Set(['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown']);
const TEXT_TYPES = new Set(['text', 'search', 'url', 'email', 'number', 'password', 'tel', 'date', 'time']);
const PANELS = '#settingsContainer, .popover, #playlistPanel, #playlistPicker, #selectMenu';

// Whether the key belongs to the focused control, so no player shortcut may take it: inside the settings panel every
// key but Esc and the F keys; elsewhere the keys the focused control uses.
export function controlOwnsKey(e: KeyboardEvent): boolean {
	const t = e.target as Element | null;
	if (!t || t.nodeType !== 1) return false;
	if (e.key === 'Escape' || /^F\d+$/.test(e.key) || e.ctrlKey || e.metaKey) return false;
	if (t.closest('#settingsContainer')) return true;
	const tag = t.tagName;
	const space = e.key === ' ' || e.key === 'Enter';
	if ((t as HTMLElement).isContentEditable || tag === 'TEXTAREA') return true;
	if (tag === 'INPUT') {
		const type = ((t as HTMLInputElement).type || 'text').toLowerCase();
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

// On <html>: after the control's own handlers, before the document's, where every shortcut listens.
export function isolateControlKeys() {
	document.documentElement.addEventListener('keydown', e => controlOwnsKey(e) && e.stopPropagation());
}

// The select a page's list opens for: a select.settingSelect, enabled, single.
export function menuSelect(target: EventTarget | null): HTMLSelectElement | null {
	const s = target && (target as Element).closest ? (target as Element).closest('select') : null;
	return s && s.classList.contains('settingSelect') && !s.disabled && !s.multiple ? s : null;
}

// iOS / iPadOS (iPadOS Safari names itself a Mac with touch points): a select focused while a tap or click is handled
// shows the system picker too, so the page's list must open without moving the focus there.
export function focusOpensPicker(nav: Pick<Navigator, 'platform' | 'maxTouchPoints'> | null = typeof navigator !== 'undefined' ? navigator : null): boolean {
	if (!nav) return false;
	return /^(iPhone|iPad|iPod)/.test(nav.platform || '') || (nav.platform === 'MacIntel' && nav.maxTouchPoints > 1);
}

function fire(el: EventTarget, ...types: string[]) {
	types.forEach(type => el.dispatchEvent(new Event(type, {bubbles: true})));
}

// As a pick in the native list would: input + change.
export function pickOption(sel: HTMLSelectElement, value: string) {
	if (sel.value === value) return;
	sel.value = value;
	fire(sel, 'input', 'change');
}

// Skips disabled options and the select's data-step-skip value. A select whose options load on first use gets them
// first.
export async function stepSelect(sel: HTMLSelectElement, dir: number, wrap = true) {
	if (sel.dataset.stepSkip && sel.options.length <= 2) {
		sel.dispatchEvent(new Event('pointerdown'));
		await new Promise<void>(resolve => {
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
