// The map view's rules: crates/bsr-shell-play's mapview in the engine package (./pkg, crates/bsr-web): the seek steps
// (two precision boxes, each a fraction of a beat; the wheel steps by box 1, Ctrl + wheel by box 2, onto the grid of the
// BPM region holding the beat), the wheel's steps, the editor bookmarks' places and looks, the bar's beat readout and
// centred time, the environment effects button. Their state and components are the chrome island's
// (../islands/chrome/map-tools.svelte.ts).
import * as wasm from './pkg/bsr_web.js';

export type SeekSteps = [[number, number], [number, number]];

export interface Bookmark {
	time: number;
	beat: number;
	name?: string;
	// [r, g, b, a] 0..1
	color?: number[] | null;
}

export interface BookmarkLook {
	// CSS
	background: string;
	// dark text reads on it
	dark: boolean;
}

export interface LabelPlace {
	// 0 lower, 1 upper, -1 left out
	row: number;
	left: number;
	width: number;
}

export type EnvironmentEffects = 'all' | 'strobeFilter' | 'none';

export interface EffectsState {
	on: boolean;
	label: string;
	// null: a map's settings request holds the value; the button opens the settings instead
	next: EnvironmentEffects | null;
	title: string;
}

export const SEEK_STEP_MIN = 1;
export const SEEK_STEP_MAX = 64;

// the stored text (null: none) as the boxes' values, else the defaults
export function readSeekSteps(stored: string | null): SeekSteps {
	const [a, b, c, d] = wasm.seek_steps_read(stored ?? undefined);
	return [
		[a, b],
		[c, d],
	];
}

export const seekStepsText = (steps: SeekSteps): string => wasm.seek_steps_text(Uint32Array.from(steps.flat()));
// a typed value (1..64), null when there is none
export const seekStepValue = (text: string): number | null => wasm.seek_step_value(text) ?? null;
// doubled or halved (3 -> 2, 1 stays 1)
export const scaledStep = (value: number, up: boolean): number => wasm.seek_step_scaled(value, up);
export const nudgedStep = (value: number, up: boolean): number => wasm.seek_step_nudged(value, up);
export const stepLabel = ([numerator, denominator]: [number, number]): string => wasm.seek_step_label(numerator, denominator);

// One step of `step` beats (dir +1 / -1) to the next grid point of the BPM region holding the beat (`origins`: the
// regions' first beats, ascending, the first 0). Never before beat 0.
export const stepBeat = (beat: number, step: number, dir: number, origins: number[]): number => wasm.step_beat(beat, step, dir, Float64Array.from(origins));

// A mouse notch is one step; touchpad deltas add up. Wheel up = later in the song.
export class WheelSteps {
	readonly #steps = new wasm.WheelSteps();

	take(event: WheelEvent, now: number): number {
		return this.#steps.take(event.deltaY, event.deltaX, event.shiftKey, event.deltaMode, now);
	}
}

const times = (list: Bookmark[]) => Float64Array.from(list, bookmark => bookmark.time);

export function bookmarkAfter(list: Bookmark[], t: number): Bookmark | null {
	const i = wasm.bookmark_after(times(list), t);
	return i === undefined ? null : list[i];
}

// `tolerance`: how far a playing song moved on since a jump, so "previous" right after one goes one further back
export function bookmarkBefore(list: Bookmark[], t: number, tolerance = 0.01): Bookmark | null {
	const i = wasm.bookmark_before(times(list), t, tolerance);
	return i === undefined ? null : list[i];
}

// The names on two rows (`xs` ascending; `minWidth` Infinity: whole names only).
export function bookmarkPlaces(xs: number[], widths: number[], trackWidth: number, minWidth: number): LabelPlace[] {
	const flat = wasm.bookmark_places(Float64Array.from(xs), Float64Array.from(widths), trackWidth, minWidth);
	return xs.map((_, i) => ({row: flat[i * 3], left: flat[i * 3 + 1], width: flat[i * 3 + 2]}));
}

export const bookmarkLook = (color: number[] | null | undefined): BookmarkLook => JSON.parse(wasm.bookmark_look(color ? Float64Array.from(color) : undefined));

// setting beatTime: whether the bar shows the current beat
export const beatsShown = (mode: unknown, mapView: boolean): boolean => wasm.beats_shown(typeof mode === 'string' ? mode : undefined, mapView);

// three decimals ('' when not finite)
export const formatBeat = (beat: number): string => wasm.format_beat(beat);

// Whether the bar's middle (#barMid, `mid` px) goes in the centre of the row: when asked (barCenterTime) and when each
// half beside it fits the right buttons and the left group's least width.
export function centerLayout(on: boolean, {row, mid, right, left}: {row: number; mid: number; right: number; left: number}): boolean {
	return wasm.bar_centered(on, row, mid, right, left);
}

// environmentEffects: a click turns effects off, and on again to what they were
export class EffectsButton {
	readonly #button = new wasm.EffectsButton();

	// `held`: a map's settings request holds the value
	state(value: unknown, held: boolean): EffectsState {
		return JSON.parse(this.#button.state(typeof value === 'string' ? value : undefined, held));
	}
}
