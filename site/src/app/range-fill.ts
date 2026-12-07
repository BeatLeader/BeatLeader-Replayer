// The track's filled part up to the thumb (--fill; Firefox draws its own progress) of every input.settingRange.

export function fillRange(el: HTMLInputElement): void {
	const min = parseFloat(el.min || '0');
	const max = parseFloat(el.max || '100');
	const v = parseFloat(el.value);
	el.style.setProperty('--fill', (((v - min) / (max - min || 1)) * 100).toFixed(2) + '%');
}

export function fillRanges(root: ParentNode = document): void {
	root.querySelectorAll<HTMLInputElement>('input[type=range].settingRange').forEach(fillRange);
}

// The filled part follows every change of a range's value in one place, the input itself (its value / min / max / step
// setters, stepUp / stepDown, setAttribute and the input event), so no code path can leave it behind. Installed when
// this module evaluates, before any setting is bound.
function followRangeFills() {
	if (typeof HTMLInputElement === 'undefined') return;
	const proto = HTMLInputElement.prototype;
	const isRange = (el: HTMLInputElement) => el.type === 'range';
	for (const name of ['value', 'valueAsNumber', 'defaultValue', 'min', 'max', 'step']) {
		const d = Object.getOwnPropertyDescriptor(proto, name);
		if (!d || !d.set) continue;
		const set = d.set;
		Object.defineProperty(proto, name, {
			...d,
			set(this: HTMLInputElement, v: unknown) {
				set.call(this, v);
				if (isRange(this)) fillRange(this);
			},
		});
	}
	for (const name of ['stepUp', 'stepDown'] as const) {
		const step = proto[name];
		if (typeof step !== 'function') continue;
		proto[name] = function (this: HTMLInputElement, n?: number) {
			step.call(this, n);
			if (isRange(this)) fillRange(this);
		};
	}
	const ATTRS = new Set(['value', 'min', 'max', 'step', 'type']);
	const setAttribute = Element.prototype.setAttribute;
	Element.prototype.setAttribute = function (this: Element, name: string, value: string) {
		setAttribute.call(this, name, value);
		if (this instanceof HTMLInputElement && isRange(this) && ATTRS.has(String(name).toLowerCase())) fillRange(this);
	};
	document.addEventListener('input', e => e.target instanceof HTMLInputElement && isRange(e.target) && fillRange(e.target), true);
}
followRangeFills();
