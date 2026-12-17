// The page's side of ./gif-worker.ts.
import type { GifAnswer, GifRequest } from "./gif-worker.ts";

export class GifEncoder {
  readonly #worker: Worker;
  #failure: Error | null = null;
  #encoded = 0;
  #gif: ArrayBuffer | null = null;
  #wake: (() => void) | null = null;

  constructor(width: number, height: number, fps: number) {
    this.#worker = new Worker(new URL("./gif-worker.ts", import.meta.url), {
      type: "module",
    });
    this.#worker.onmessage = (event: MessageEvent<GifAnswer>) => {
      const answer = event.data;
      if (answer.kind === "frame") this.#encoded++;
      else if (answer.kind === "done") this.#gif = answer.gif;
      else this.#failure ??= new Error(answer.error);
      this.#wake?.();
    };
    this.#worker.onerror = (event) => {
      this.#failure ??= new Error(
        event.message || "The GIF encoder did not load.",
      );
      this.#wake?.();
    };
    this.#send({ kind: "start", width, height, fps });
  }

  // the frames in the GIF so far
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
    await this.#until(() => this.#gif !== null);
    if (this.#failure) throw this.#failure;
    return this.#gif!;
  }

  terminate() {
    this.#worker.terminate();
  }

  #send(request: GifRequest, transfer: Transferable[] = []) {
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
