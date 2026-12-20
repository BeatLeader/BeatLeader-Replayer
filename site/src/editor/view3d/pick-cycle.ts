export class PickCycle {
  #last: { x: number; y: number; ids: string; at: number } | null = null;

  repeats(x: number, y: number, ids: string): boolean {
    const last = this.#last;
    const at = performance.now();
    this.#last = { x, y, ids, at };
    return (
      !!last &&
      last.ids === ids &&
      Math.hypot(last.x - x, last.y - y) < 4 &&
      at - last.at < 4000
    );
  }

  reset() {
    this.#last = null;
  }
}
