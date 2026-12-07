// The hotkeys' notification (the latest only, 1.5 s, a 150 ms gap when one replaces another) and the F2 help.
import type {NoteLink} from './types.ts';

const GAP_MS = 150;

export class HotkeyNotification {
	visible = $state(false);
	icon = $state('');
	text = $state('');
	// a link after the text, shown 8 s
	link = $state<NoteLink | null>(null);
	// a line in place of the F2 hint, shown 6 s
	note = $state<string | null>(null);
	// shown, or in the gap before the next one
	showing = false;
	// a note shows: it goes at the first tap or click anywhere
	noted = false;
	readonly #changed: () => void;
	#timeout: ReturnType<typeof setTimeout> | undefined;

	constructor(changed: () => void) {
		this.#changed = changed;
	}

	show(text: string, icon: string, link: NoteLink | null = null, note: string | null = null): void {
		const display = () => {
			this.showing = true;
			Object.assign(this, {icon, text, link, note: note || null, noted: !!note, visible: true});
			clearTimeout(this.#timeout);
			this.#changed();
			this.#timeout = setTimeout(() => {
				this.visible = false;
				this.showing = false;
				this.noted = false;
				this.#changed();
			}, link ? 8000 : note ? 6000 : 1500);
		};
		if (this.showing) {
			clearTimeout(this.#timeout);
			this.visible = false;
			this.#changed();
			setTimeout(display, GAP_MS);
		} else {
			display();
		}
	}

	hide(): void {
		if (!this.showing) return;
		clearTimeout(this.#timeout);
		this.visible = false;
		this.showing = false;
		this.noted = false;
		this.#changed();
	}
}

export interface HelpSection {
	title: string;
	icon: string;
	hotkeys: [string[], string][];
}

export const HELP_SECTIONS: HelpSection[] = [
	{
		title: 'Playback Controls',
		icon: 'play',
		hotkeys: [
			[['Space', 'K'], 'Play / Pause'],
			[['←', 'J'], 'Skip backward (hold Shift for the short step; both steps in Playback settings)'],
			[['→', 'L'], 'Skip forward (hold Shift for the short step)'],
			[[','], 'Previous beat (hold Shift for 0.1 beat)'],
			[['.'], 'Next beat (hold Shift for 0.1 beat)'],
			[['I'], 'Skip intro / outro'],
			[['Shift', 'N'], 'Next replay in the playlist'],
			[['Shift', 'P'], 'Previous replay in the playlist'],
			[['Scroll'], 'Scroll over the scene or the timeline to seek (hold Shift for fine adjust; the scene: "Mouse wheel seeks" in Playback settings)'],
			[['Ctrl', 'Scroll'], "The browser's zoom (the cameras do not use the wheel)"],
		],
	},
	{
		title: 'Map view',
		icon: 'bookmark',
		hotkeys: [
			[['Scroll'], 'Over the scene: step the song by the first seek box (beats, on its grid)'],
			[['Ctrl', 'Scroll'], 'Over the scene: step by the second seek box'],
			[['['], 'Previous bookmark'],
			[[']'], 'Next bookmark'],
		],
	},
	{
		title: 'Speed & Settings',
		icon: 'gauge-simple',
		hotkeys: [
			[['+', '='], 'Increase playback speed'],
			[['-'], 'Decrease playback speed'],
			[['U'], 'Toggle auto speed controls'],
			[['O'], 'Toggle loop replays'],
		],
	},
	{
		title: 'Audio Controls',
		icon: 'volume-up',
		hotkeys: [
			[['↑'], 'Increase volume (hold Shift for fine adjust)'],
			[['↓'], 'Decrease volume (hold Shift for fine adjust)'],
			[['M'], 'Mute / Unmute'],
		],
	},
	{
		title: 'Display Controls',
		icon: 'display',
		hotkeys: [
			[['F'], 'Toggle fullscreen'],
			[['H'], 'Show / Hide controls'],
			[['F2'], 'Show this help guide'],
		],
	},
	{
		title: 'Camera Controls',
		icon: 'video',
		hotkeys: [
			[['Shift', 'F'], 'Toggle POV / Free camera'],
			[['Shift', 'Q'], 'Move camera to left view'],
			[['Shift', 'R'], 'Move camera to center view'],
			[['Shift', 'E'], 'Move camera to right view'],
			[['W', 'A', 'S', 'D'], 'Move the free camera (X / C: down / up), drag to look'],
		],
	},
];

// The F2 overlay: F2 toggles it, Esc closes it.
export class HotkeyHelp {
	visible = $state(false);
	readonly #shown: () => void;
	readonly #hidden: () => void;

	// shown: it opened (the page notifies); hidden: it closed
	constructor(shown: () => void, hidden: () => void) {
		this.#shown = shown;
		this.#hidden = hidden;
		document.addEventListener('keydown', e => {
			if (e.keyCode === 113) {
				e.preventDefault();
				if (this.visible) this.hide();
				else this.show();
			}
			if (e.keyCode === 27 && this.visible) {
				e.preventDefault();
				this.hide();
			}
		});
	}

	show(): void {
		this.visible = true;
		this.#shown();
	}

	hide(): void {
		this.visible = false;
		this.#hidden();
	}
}
