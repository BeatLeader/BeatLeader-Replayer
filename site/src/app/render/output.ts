// Where a video's bytes go: a file (one the user picked, or the origin's private one) written as they come, or memory.
// Appends are buffered; `patch` writes over bytes already out (the MP4's head, at the end).

const FLUSH_BYTES = 8 << 20;
const PRIVATE_FOLDER = "renders";

export type VideoDestination = FileSystemFileHandle | "opfs" | "memory";

// the origin's private folder of videos (OPFS), null where there is none (or none yet, without `create`)
export async function privateFolder(
  create = true,
): Promise<FileSystemDirectoryHandle | null> {
  try {
    const root = await navigator.storage.getDirectory();
    return await root.getDirectoryHandle(PRIVATE_FOLDER, { create });
  } catch (e) {
    if (create) console.warn("render: no private folder", e);
    return null;
  }
}

interface Target {
  write(at: number, bytes: Uint8Array): Promise<void>;
  close(): Promise<Blob>;
  abort(): Promise<void>;
}

class FileTarget implements Target {
  #handle: FileSystemFileHandle;
  #stream: FileSystemWritableFileStream;

  constructor(
    handle: FileSystemFileHandle,
    stream: FileSystemWritableFileStream,
  ) {
    this.#handle = handle;
    this.#stream = stream;
  }

  write(at: number, bytes: Uint8Array): Promise<void> {
    return this.#stream.write({
      type: "write",
      position: at,
      data: bytes as Uint8Array<ArrayBuffer>,
    });
  }

  async close(): Promise<Blob> {
    await this.#stream.close();
    return this.#handle.getFile();
  }

  abort(): Promise<void> {
    return this.#stream.abort();
  }
}

class MemoryTarget implements Target {
  #parts: { at: number; bytes: Uint8Array }[] = [];
  #size = 0;

  async write(at: number, bytes: Uint8Array): Promise<void> {
    if (at === this.#size) {
      this.#parts.push({ at, bytes });
      this.#size += bytes.length;
      return;
    }
    const part = this.#parts.find(
      (p) => p.at <= at && at + bytes.length <= p.at + p.bytes.length,
    );
    if (!part) throw new Error(`memory video: no part holds ${at}`);
    part.bytes.set(bytes, at - part.at);
  }

  async close(): Promise<Blob> {
    return new Blob(
      this.#parts.map((p) => p.bytes as Uint8Array<ArrayBuffer>),
      { type: "video/mp4" },
    );
  }

  async abort() {
    this.#parts = [];
  }
}

export class VideoOutput {
  #target: Target;
  #pending: Uint8Array[] = [];
  #pendingBytes = 0;
  #flushedTo = 0;
  size = 0;
  readonly memory: boolean;

  private constructor(target: Target) {
    this.#target = target;
    this.memory = target instanceof MemoryTarget;
  }

  // "opfs": the private folder's file `name`, else memory
  static async open(to: VideoDestination, name: string): Promise<VideoOutput> {
    let handle: FileSystemFileHandle | null = null;
    if (to === "opfs") {
      const folder = await privateFolder();
      try {
        if (folder) handle = await folder.getFileHandle(name, { create: true });
      } catch (e) {
        console.warn("render: no private file", e);
      }
    } else if (to !== "memory") handle = to;
    if (handle && "createWritable" in handle) {
      try {
        const stream = await handle.createWritable({ keepExistingData: false });
        return new VideoOutput(new FileTarget(handle, stream));
      } catch (e) {
        if (to !== "opfs") throw e;
        console.warn("render: the private file is not writable", e);
      }
    }
    return new VideoOutput(new MemoryTarget());
  }

  append(bytes: Uint8Array) {
    this.#pending.push(bytes);
    this.#pendingBytes += bytes.length;
    this.size += bytes.length;
  }

  get full(): boolean {
    return this.#pendingBytes >= FLUSH_BYTES;
  }

  async flush() {
    if (!this.#pendingBytes) return;
    const joined = new Uint8Array(this.#pendingBytes);
    let at = 0;
    for (const part of this.#pending) {
      joined.set(part, at);
      at += part.length;
    }
    this.#pending = [];
    this.#pendingBytes = 0;
    const from = this.#flushedTo;
    this.#flushedTo += joined.length;
    await this.#target.write(from, joined);
  }

  async patch(at: number, bytes: Uint8Array) {
    await this.flush();
    await this.#target.write(at, bytes);
    this.size = Math.max(this.size, at + bytes.length);
    this.#flushedTo = Math.max(this.#flushedTo, at + bytes.length);
  }

  async close(): Promise<Blob> {
    await this.flush();
    return this.#target.close();
  }

  // a render that stopped: the file is left as it was opened (empty)
  async abort() {
    this.#pending = [];
    this.#pendingBytes = 0;
    try {
      await this.#target.abort();
    } catch (e) {
      console.warn("render: abort", e);
    }
  }
}
