// The page's side of ./clip-worker.ts.
import type { ClipAnswer, ClipRequest } from "./clip-worker.ts";
import type { ClipFormat } from "./spec.ts";

export class ClipEncoder {
  readonly #worker: Worker;
  #failure: Error | null = null;
  #encoded = 0;
  #file: ArrayBuffer | null = null;
  #wake: (() => void) | null = null;

  constructor(format: ClipFormat, width: number, height: number, fps: number) {
    this.#worker = new Worker(new URL("./clip-worker.ts", import.meta.url), {
      type: "module",
    });
    this.#worker.onmessage = (event: MessageEvent<ClipAnswer>) => {
      const answer = event.data;
      if (answer.kind === "frame") this.#encoded++;
      else if (answer.kind === "done") this.#file = answer.file;
      else this.#failure ??= new Error(answer.error);
      this.#wake?.();
    };
    this.#worker.onerror = (event) => {
      this.#failure ??= new Error(
        event.message || "The clip's encoder did not load.",
      );
      this.#wake?.();
    };
    this.#send({ kind: "start", format, width, height, fps });
  }

  // the frames in the file so far
  get encoded(): number {
    return this.#encoded;
  }

  get failure(): Error | null {
    return this.#failure;
  }

  // `rgba` is transferred
  frame(rgba: ArrayBuffer, index: number) {
    this.#send({ kind: "frame", rgba, index }, [rgba]);
  }

  // until at most `count` of the `sent` frames are on their way, or a failure
  async inFlight(sent: number, count: number): Promise<void> {
    await this.#until(() => sent - this.#encoded <= count);
  }

  async finish(): Promise<ArrayBuffer> {
    this.#send({ kind: "finish" });
    await this.#until(() => this.#file !== null);
    if (this.#failure) throw this.#failure;
    return this.#file!;
  }

  terminate() {
    this.#worker.terminate();
  }

  #send(request: ClipRequest, transfer: Transferable[] = []) {
    this.#worker.postMessage(request, transfer);
  }

  #until(ready: () => boolean): Promise<void> {
    return new Promise((resolve) => {
      const check = () => {
        if (!ready() && !this.#failure) return;
        this.#wake = null;
        resolve();
      };
      this.#wake = check;
      check();
    });
  }
}
