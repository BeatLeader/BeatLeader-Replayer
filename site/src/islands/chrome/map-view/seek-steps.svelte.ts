import {
  readSeekSteps,
  seekStepsText,
  type SeekSteps as Steps,
} from "../../../app/map-view/map-view.ts";

const STORAGE_KEY = "bsr.seekPrecision";
const SLOT_KEY = "bsr.seekPrecisionSlot";
const MAX_SCROLL_DENOM = 64;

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
export type StepOp = "half" | "minus" | "plus" | "x2";

function initialSlots(): [number, number] {
  const raw = storageGet(STORAGE_KEY);
  if (raw) {
    const parsed = readSeekSteps(raw);
    const d0 = Math.max(1, Math.round(parsed[0][1] || 4));
    const d1 = Math.max(1, Math.round(parsed[1][1] || 3));
    return [d0, d1];
  }
  return [4, 3];
}

// Two snap precision slots (1/N beats) matching the map editor.
export class SeekSteps {
  slots = $state<[number, number]>(initialSlots());
  activeSlot = $state<0 | 1>(storageGet(SLOT_KEY) === "1" ? 1 : 0);
  shown = $state(false);
  open = $state(false);
  readonly coarse =
    typeof matchMedia === "function" && matchMedia("(pointer: coarse)").matches;
  readonly #step: (box: number, direction: number) => void;

  constructor(step: (box: number, direction: number) => void) {
    this.#step = step;
  }

  get values(): Steps {
    return [
      [1, this.slots[0]],
      [1, this.slots[1]],
    ];
  }

  show(on: boolean) {
    this.shown = on;
    if (!on) this.open = false;
  }

  selectSlot(slot: 0 | 1) {
    this.activeSlot = slot;
    storageSet(SLOT_KEY, String(slot));
  }

  toggleSlot() {
    this.selectSlot(this.activeSlot === 0 ? 1 : 0);
  }

  // beats per step
  step(box: number = this.activeSlot): number {
    const denom = this.slots[box === 1 ? 1 : 0] || 1;
    return 1 / denom;
  }

  label(box: number = this.activeSlot): string {
    const denom = this.slots[box === 1 ? 1 : 0] || 1;
    return `1/${denom}`;
  }

  #persist() {
    storageSet(
      STORAGE_KEY,
      seekStepsText([
        [1, this.slots[0]],
        [1, this.slots[1]],
      ]),
    );
  }

  setDenom(slot: 0 | 1, value: number) {
    if (!Number.isFinite(value)) return;
    const n = Math.max(1, Math.round(value));
    const next: [number, number] = [this.slots[0], this.slots[1]];
    next[slot] = n;
    this.slots = next;
    this.#persist();
  }

  stepDenom(slot: 0 | 1, finer: boolean, byOne: boolean) {
    const cur = this.slots[slot] || 1;
    let next: number;
    if (byOne) {
      next = Math.max(1, Math.min(MAX_SCROLL_DENOM, cur + (finer ? 1 : -1)));
    } else if (finer) {
      next = Math.min(MAX_SCROLL_DENOM, cur * 2);
    } else {
      next = Math.max(1, Math.round(cur / 2));
    }
    this.setDenom(slot, next);
  }

  commit(input: HTMLInputElement, slot: 0 | 1) {
    const n = parseInt(input.value, 10);
    if (Number.isFinite(n) && n >= 1) this.setDenom(slot, n);
    input.value = String(this.slots[slot]);
  }

  wheel(event: WheelEvent, slot: 0 | 1) {
    event.preventDefault();
    event.stopPropagation();
    const delta = event.deltaY || (event.shiftKey ? event.deltaX : 0);
    if (!delta) return;
    this.selectSlot(slot);
    this.stepDenom(slot, delta < 0, event.shiftKey);
  }

  key(event: KeyboardEvent, slot: 0 | 1) {
    const input = event.currentTarget as HTMLInputElement;
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      this.stepDenom(slot, event.key === "ArrowUp", event.shiftKey);
      input.value = String(this.slots[slot]);
      input.select();
    } else if (event.key === "Enter") {
      this.commit(input, slot);
      input.blur();
    } else if (event.key === "Escape") {
      input.value = String(this.slots[slot]);
      input.blur();
    }
  }

  change(slot: 0 | 1, op: StepOp) {
    if (op === "x2") this.stepDenom(slot, true, false);
    else if (op === "half") this.stepDenom(slot, false, false);
    else this.stepDenom(slot, op === "plus", true);
  }

  stepBy(box: number, direction: number) {
    this.#step(box, direction);
  }
}
