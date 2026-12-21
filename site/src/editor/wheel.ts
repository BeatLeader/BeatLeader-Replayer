export type WheelDelta = Pick<
  WheelEvent,
  "deltaX" | "deltaY" | "deltaMode" | "timeStamp"
> & { wheelDeltaX?: number; wheelDeltaY?: number };

const DOM_DELTA_PIXEL = 0;
// a mouse-wheel notch in Chrome and Edge
export const NOTCH_PX = 100;
export const QUIET_MS = 400;

// trackpads and pinches send many small pixel deltas: they add up to a notch before a step
export class WheelSteps {
  #sum = 0;
  #action = "";
  #last = -Infinity;

  steps(e: WheelDelta, action = ""): number {
    // Firefox gives a mouse wheel in lines only when deltaMode is read before the deltas
    const mode = e.deltaMode;
    const vertical = Math.abs(e.deltaY) >= Math.abs(e.deltaX);
    const delta = vertical ? e.deltaY : e.deltaX;
    if (
      action !== this.#action ||
      Math.sign(delta) !== Math.sign(this.#sum) ||
      e.timeStamp - this.#last > QUIET_MS
    )
      this.#sum = 0;
    this.#action = action;
    this.#last = e.timeStamp;
    if (!delta) return 0;
    if (mode !== DOM_DELTA_PIXEL) return Math.sign(delta);
    const notches = wheelNotches(
      delta,
      vertical ? e.wheelDeltaY : e.wheelDeltaX,
    );
    if (notches) {
      this.#sum = 0;
      return Math.sign(delta) * notches;
    }
    if (Math.abs(delta) >= NOTCH_PX / 2) {
      this.#sum = 0;
      return (
        Math.sign(delta) * Math.max(1, Math.round(Math.abs(delta) / NOTCH_PX))
      );
    }
    this.#sum += delta;
    const steps = Math.trunc(this.#sum / NOTCH_PX);
    if (!steps) return 0;
    this.#sum -= steps * NOTCH_PX;
    return steps;
  }
}

// macOS Chrome and Safari send a mouse notch as accelerated fractional pixels
// (4.000244140625 at the slowest) and a trackpad as whole ones; wheelDelta
// counts the notches, unaccelerated, in 120s
function wheelNotches(delta: number, wheelDelta = 0): number {
  if (Number.isInteger(delta) || !wheelDelta || wheelDelta % 120) return 0;
  return Math.abs(wheelDelta) / 120;
}
