// The map view's rules: crates/bsr-shell-play's mapview in the engine package.
import * as wasm from "../pkg/bsr_web.js";

export type SeekSteps = [[number, number], [number, number]];

export interface Bookmark {
  time: number;
  beat: number;
  name?: string;
  color?: number[] | null;
}

export interface BookmarkLook {
  background: string;
  dark: boolean;
}

export interface LabelPlace {
  row: number;
  left: number;
  width: number;
}

export type EnvironmentEffects = "all" | "strobeFilter" | "none";

export interface EffectsState {
  on: boolean;
  label: string;
  next: EnvironmentEffects | null;
  title: string;
}

export function readSeekSteps(stored: string | null): SeekSteps {
  const [a, b, c, d] = wasm.seek_steps_read(stored ?? undefined);
  return [
    [a, b],
    [c, d],
  ];
}

export const seekStepsText = (steps: SeekSteps): string =>
  wasm.seek_steps_text(Uint32Array.from(steps.flat()));
export const seekStepValue = (text: string): number | null =>
  wasm.seek_step_value(text) ?? null;
export const scaledStep = (value: number, up: boolean): number =>
  wasm.seek_step_scaled(value, up);
export const nudgedStep = (value: number, up: boolean): number =>
  wasm.seek_step_nudged(value, up);
export const stepLabel = ([numerator, denominator]: [number, number]): string =>
  wasm.seek_step_label(numerator, denominator);

export const stepBeat = (
  beat: number,
  step: number,
  dir: number,
  origins: number[],
): number => wasm.step_beat(beat, step, dir, Float64Array.from(origins));

// A mouse notch is one step; touchpad deltas add up. Wheel up = later in the song.
export class WheelSteps {
  readonly #steps = new wasm.WheelSteps();

  take(event: WheelEvent, now: number): number {
    return this.#steps.take(
      event.deltaY,
      event.deltaX,
      event.shiftKey,
      event.deltaMode,
      now,
    );
  }
}

const times = (list: Bookmark[]) =>
  Float64Array.from(list, (bookmark) => bookmark.time);

export function bookmarkAfter(list: Bookmark[], time: number): Bookmark | null {
  const i = wasm.bookmark_after(times(list), time);
  return i === undefined ? null : list[i];
}

export function bookmarkBefore(
  list: Bookmark[],
  time: number,
  tolerance = 0.01,
): Bookmark | null {
  const i = wasm.bookmark_before(times(list), time, tolerance);
  return i === undefined ? null : list[i];
}

export function bookmarkPlaces(
  xs: number[],
  widths: number[],
  trackWidth: number,
  minWidth: number,
): LabelPlace[] {
  const flat = wasm.bookmark_places(
    Float64Array.from(xs),
    Float64Array.from(widths),
    trackWidth,
    minWidth,
  );
  return xs.map((_, i) => ({
    row: flat[i * 3],
    left: flat[i * 3 + 1],
    width: flat[i * 3 + 2],
  }));
}

export const bookmarkLook = (
  color: number[] | null | undefined,
): BookmarkLook =>
  JSON.parse(wasm.bookmark_look(color ? Float64Array.from(color) : undefined));

export const beatsShown = (mode: unknown, mapView: boolean): boolean =>
  wasm.beats_shown(typeof mode === "string" ? mode : undefined, mapView);

export const formatBeat = (beat: number): string => wasm.format_beat(beat);

export function centerLayout(
  on: boolean,
  {
    row,
    mid,
    right,
    left,
  }: { row: number; mid: number; right: number; left: number },
): boolean {
  return wasm.bar_centered(on, row, mid, right, left);
}

export class EffectsButton {
  readonly #button = new wasm.EffectsButton();

  state(value: unknown, held: boolean): EffectsState {
    return JSON.parse(
      this.#button.state(typeof value === "string" ? value : undefined, held),
    );
  }
}
