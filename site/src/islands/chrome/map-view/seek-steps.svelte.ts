import {
  nudgedStep,
  readSeekSteps,
  scaledStep,
  seekStepValue,
  seekStepsText,
  stepLabel,
  type SeekSteps as Steps,
} from "../../../app/map-view/map-view.ts";

const STORAGE_KEY = "bsr.seekPrecision";
const LONGEST_STEP = 64;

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

// a step's numerator or denominator
export type StepPart = 0 | 1;
export type StepOp = "half" | "minus" | "plus" | "x2";

// The map view's two seek precision boxes in the bar's middle; on a touch screen read-only, a tap opens an editor with
// steppers.
export class SeekSteps {
  values = $state<Steps>(readSeekSteps(storageGet(STORAGE_KEY)));
  shown = $state(false);
  open = $state(false);
  readonly coarse =
    typeof matchMedia === "function" && matchMedia("(pointer: coarse)").matches;
  readonly #step: (box: number, direction: number) => void;

  // `step`: the touch editor's step buttons (box 0 / 1, direction +1 later)
  constructor(step: (box: number, direction: number) => void) {
    this.#step = step;
  }

  show(on: boolean) {
    this.shown = on;
    if (!on) this.open = false;
  }

  // beats per step
  step(box: number): number {
    const [numerator, denominator] = this.values[box];
    return numerator / denominator;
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
    this.set(
      box,
      part,
      event.shiftKey
        ? nudgedStep(value, delta < 0)
        : scaledStep(value, delta < 0),
    );
  }

  key(event: KeyboardEvent, box: number, part: StepPart) {
    const input = event.currentTarget as HTMLInputElement;
    const value = this.values[box][part];
    let next: number | null = null;
    if (event.key === "ArrowUp" || event.key === "ArrowDown")
      next = event.shiftKey
        ? nudgedStep(value, event.key === "ArrowUp")
        : scaledStep(value, event.key === "ArrowUp");
    else if (event.key === "PageUp" || event.key === "PageDown")
      next = scaledStep(value, event.key === "PageUp");
    else if (event.key === "Home") next = 1;
    else if (event.key === "End") next = LONGEST_STEP;
    else if (event.key === "Enter") {
      this.commit(input, box, part);
      input.blur();
    } else if (event.key === "Escape") {
      input.value = String(value);
      input.blur();
    } else if (
      event.key.length === 1 &&
      !/[0-9]/.test(event.key) &&
      !event.ctrlKey &&
      !event.metaKey
    )
      event.preventDefault();
    if (next !== null) {
      event.preventDefault();
      this.set(box, part, next);
      input.value = String(next);
      input.select();
    }
  }

  change(box: number, part: StepPart, op: StepOp) {
    const value = this.values[box][part];
    this.set(
      box,
      part,
      op === "x2"
        ? scaledStep(value, true)
        : op === "half"
          ? scaledStep(value, false)
          : nudgedStep(value, op === "plus"),
    );
  }

  stepBy(box: number, direction: number) {
    this.#step(box, direction);
  }
}
