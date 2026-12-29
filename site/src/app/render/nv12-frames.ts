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

// Firefox reads a buffer's planes packed, whatever its layout says
let layoutRead: Promise<boolean> | null = null;
function readsLayout(): Promise<boolean> {
  layoutRead ??= (async () => {
    const frame = new VideoFrame(
      new Uint8Array([0, 0, 0, 0, 1, 1, 0, 0, 2, 2, 0, 0]),
      {
        format: "NV12",
        codedWidth: 2,
        codedHeight: 2,
        timestamp: 0,
        layout: [
          { offset: 0, stride: 4 },
          { offset: 8, stride: 4 },
        ],
      },
    );
    try {
      const read = new Uint8Array(6);
      await frame.copyTo(read);
      return read[2] === 1;
    } finally {
      frame.close();
    }
  })().catch(() => false);
  return layoutRead;
}

export class Nv12Frames {
  readonly #drawn: Drawn[] = [];
  readonly #width: number;
  readonly #height: number;
  readonly #duration: number;
  readonly #row: number;
  readonly #layout: PlaneLayout[];
  readonly #packs: Promise<boolean>;
  #packed: Uint8Array | null = null;

  constructor(width: number, height: number, fps: number) {
    page.player.start_video_frames(BUFFERS);
    const row = page.player.video_frame_row();
    this.#width = width;
    this.#height = height;
    this.#duration = Math.round(1e6 / fps);
    this.#row = row;
    this.#layout = [
      { offset: 0, stride: row },
      { offset: row * height, stride: row },
    ];
    this.#packs =
      row === width
        ? Promise.resolve(false)
        : readsLayout().then((reads) => !reads);
  }

  #pack(mapped: Uint8Array): Uint8Array {
    const width = this.#width;
    const rows = (this.#height * 3) / 2;
    this.#packed ??= new Uint8Array(width * rows);
    for (let row = 0; row < rows; row++)
      this.#packed.set(
        mapped.subarray(row * this.#row, row * this.#row + width),
        row * width,
      );
    return this.#packed;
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
    const packs = await this.#packs;
    await drawn.mapped;
    try {
      const mapped = new Uint8Array(drawn.buffer.getMappedRange());
      const frame = new VideoFrame(packs ? this.#pack(mapped) : mapped, {
        format: "NV12",
        codedWidth: this.#width,
        codedHeight: this.#height,
        ...(packs ? {} : { layout: this.#layout }),
        timestamp: drawn.timestamp,
        duration: this.#duration,
        colorSpace: {
          primaries: "bt709",
          transfer: "bt709",
          matrix: "bt709",
          fullRange: false,
        },
      });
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
