// Yields that a hidden tab does not throttle (its timers may fire once a second).

export function nextTask(): Promise<void> {
  return new Promise((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = () => {
      channel.port1.close();
      resolve();
    };
    channel.port2.postMessage(0);
  });
}

const DEQUEUE_FALLBACK_MS = 20;

interface Queued {
  readonly encodeQueueSize: number;
  addEventListener(type: "dequeue", listener: () => void): void;
  removeEventListener(type: "dequeue", listener: () => void): void;
}

// Until the encoder holds at most `size` inputs.
export async function dequeued(encoder: Queued, size: number): Promise<void> {
  while (encoder.encodeQueueSize > size) {
    await new Promise<void>((resolve) => {
      // an encoder without dequeue events: checked again a little later
      const timer = setTimeout(() => done(), DEQUEUE_FALLBACK_MS);
      const done = () => {
        clearTimeout(timer);
        encoder.removeEventListener("dequeue", done);
        resolve();
      };
      encoder.addEventListener("dequeue", done);
    });
  }
}
