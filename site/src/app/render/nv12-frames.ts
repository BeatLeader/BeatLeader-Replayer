// The render's frames as NV12 from the player (each drawn frame converted on the GPU into the next of a few buffers),
// mapped while the next ones draw: frames in memory go to the encoder as they are, where a canvas frame is read back
// by the browser first (synchronously on Android).
import { page } from "../page/state.ts";

const BUFFERS = 3;

declare const GPUMapMode: { readonly READ: number };

interface MappableBuffer {
  mapAsync(mode: number): Promise<void>;
  getMappedRange(): ArrayBuffer;
  unmap(): void;
}

interface Drawn {
  buffer: MappableBuffer;
  mapped: Promise<void>;
  timestamp: number;
  keyFrame: boolean;
}

export interface Nv12Frame {
  frame: VideoFrame;
  keyFrame: boolean;
}

export class Nv12Frames {
  readonly #drawn: Drawn[] = [];
  readonly #width: number;
  readonly #height: number;
  readonly #duration: number;
  readonly #layout: PlaneLayout[];

  // From the next frame drawn, `width` x `height` (the canvas's), `fps` frames a second.
  constructor(width: number, height: number, fps: number) {
    page.player.start_video_frames(BUFFERS);
    const row = page.player.video_frame_row();
    this.#width = width;
    this.#height = height;
    this.#duration = Math.round(1e6 / fps);
    this.#layout = [
      { offset: 0, stride: row },
      { offset: row * height, stride: row },
    ];
  }

  // The next frame's buffer is still mapped or on its way.
  get full(): boolean {
    return this.#drawn.length >= BUFFERS;
  }

  get pending(): number {
    return this.#drawn.length;
  }

  // After a frame is drawn.
  drawn(timestamp: number, keyFrame: boolean) {
    const buffer = page.player.take_video_frame() as MappableBuffer | null;
    if (!buffer) throw new Error("The player converted no frame.");
    const mapped = buffer.mapAsync(GPUMapMode.READ);
    // a render that stops leaves its last maps to fail
    mapped.catch(() => {});
    this.#drawn.push({ buffer, mapped, timestamp, keyFrame });
  }

  // The oldest drawn frame, its buffer free again.
  async next(): Promise<Nv12Frame> {
    const drawn = this.#drawn.shift();
    if (!drawn) throw new Error("No frame was drawn.");
    await drawn.mapped;
    try {
      const frame = new VideoFrame(
        new Uint8Array(drawn.buffer.getMappedRange()),
        {
          format: "NV12",
          codedWidth: this.#width,
          codedHeight: this.#height,
          layout: this.#layout,
          timestamp: drawn.timestamp,
          duration: this.#duration,
          colorSpace: {
            primaries: "bt709",
            transfer: "bt709",
            matrix: "bt709",
            fullRange: false,
          },
        },
      );
      return { frame, keyFrame: drawn.keyFrame };
    } finally {
      drawn.buffer.unmap();
    }
  }

  stop() {
    this.#drawn.length = 0;
    page.player.stop_video_frames();
  }
}
