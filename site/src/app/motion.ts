// The root's class picks ui.css's motion: motion-full, motion-soft (short fades in place of slides, scales and raises)
// or motion-none. 'system' follows prefers-reduced-motion. Applied when this module evaluates, before anything can
// animate.

const REDUCE = typeof matchMedia === 'function' ? matchMedia('(prefers-reduced-motion: reduce)') : null;
const CLASSES = ['motion-full', 'motion-soft', 'motion-none'];

export function motionClass(setting: unknown): string {
	if (setting === 'always') return 'motion-full';
	if (setting === 'never') return 'motion-none';
	return REDUCE && REDUCE.matches ? 'motion-soft' : 'motion-full';
}

export function applyMotion(setting: unknown): void {
	const cls = motionClass(setting);
	for (const c of CLASSES) document.documentElement.classList.toggle(c, c === cls);
}

// `setting()`: the uiAnimations setting now, applied again when the system's preference changes
export function followMotion(setting: () => unknown): void {
	applyMotion(setting());
	REDUCE?.addEventListener('change', () => applyMotion(setting()));
}

applyMotion(
	(() => {
		try {
			return (JSON.parse(localStorage.getItem('settings')!) || {}).uiAnimations;
		} catch {
			return undefined;
		}
	})(),
);
