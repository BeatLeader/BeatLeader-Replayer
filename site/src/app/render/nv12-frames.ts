// the player's NV12 frames skip a canvas frame's read-back (synchronous on Android)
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

  get full(): boolean {
    return this.#drawn.length >= BUFFERS;
  }

  get pending(): number {
    return this.#drawn.length;
  }

  drawn(timestamp: number, keyFrame: boolean) {
    const buffer = page.player.take_video_frame() as MappableBuffer | null;
    if (!buffer) throw new Error("The player converted no frame.");
    const mapped = buffer.mapAsync(GPUMapMode.READ);
    // a render that stops leaves its last maps to fail
    mapped.catch(() => {});
    this.#drawn.push({ buffer, mapped, timestamp, keyFrame });
  }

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
