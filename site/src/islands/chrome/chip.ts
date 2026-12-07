import type {Attachment} from 'svelte/attachments';
import {on} from 'svelte/events';
import type {ChipId} from './info.svelte.ts';
import type {ChromeView} from './view.svelte.ts';

// The chips' cards: hover / focus on a mouse; on touch a tap on the chip toggles, but not one inside the open card (a
// press to select its text must not close it). The card's content is made when it is about to show.
export function chipEvents(ui: ChromeView, id: ChipId): Attachment<HTMLElement> {
	return chip => {
		const fill = () => ui.info.showCard(id);
		const panels = () => requestAnimationFrame(() => ui.emitPanels());
		const offs = [
			...['pointerenter', 'pointerdown', 'focusin'].map(type => on(chip, type, fill)),
			on(chip, 'pointerup', (event: PointerEvent) => {
				if (event.pointerType === 'mouse' || (event.target as Element).closest('a, button, .card')) return;
				ui.toggleChip(id);
			}),
			...['mouseenter', 'mouseleave', 'focusin', 'focusout'].map(type => on(chip, type, panels)),
		];
		return () => offs.forEach(off => off());
	};
}
