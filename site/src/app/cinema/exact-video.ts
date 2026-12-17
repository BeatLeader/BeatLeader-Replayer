// A render's Cinema video (./cinema.ts): demuxed by ../pkg-mp4 and decoded by WebCodecs, each frame the render asks
// for, as fast as it asks and in a hidden tab, where a muted <video> is paused.
import init, { Mp4Demuxer } from "../pkg-mp4/bsr_mp4_web.js";

await init();

// a target further than this past the decoded frames decodes from the keyframe before it
const FAR_AHEAD = 3;
// samples waiting in the decoder before the next waits
const DECODE_QUEUE = 4;
// downloaded bytes held ahead of the demuxer
const HELD_AHEAD = 64 << 20;
const PATIENCE_MS = 30000;

interface Bytes {
  // the file's bytes from `position`, `size` of them (-1: to its end); fewer at its end
  read(position: number, size: number): Promise<Uint8Array>;
  // the bytes before `position` are not asked for again
  release(position: number): void;
  close(): void;
}

class BlobBytes implements Bytes {
  readonly #blob: Blob;

  constructor(blob: Blob) {
    this.#blob = blob;
  }

  async read(position: number, size: number): Promise<Uint8Array> {
    const end = size < 0 ? this.#blob.size : position + size;
    return new Uint8Array(await this.#blob.slice(position, end).arrayBuffer());
  }

  release() {}
  close() {}
}

// A download from its start, read as it arrives.
class StreamBytes implements Bytes {
  readonly #abort = new AbortController();
  #chunks: Uint8Array[] = [];
  // the file position of the first held byte, and how many are held
  #base = 0;
  #held = 0;
  #wanted = 0;
  #done = false;
  #error: Error | null = null;
  #waiters: (() => void)[] = [];

  constructor(url: string) {
    this.#pump(url).catch((error) => {
      this.#error ??= error instanceof Error ? error : new Error(String(error));
      this.#notify();
    });
  }

  #notify() {
    for (const wake of this.#waiters.splice(0)) wake();
  }

  #changed(): Promise<void> {
    return new Promise((resolve) => this.#waiters.push(resolve));
  }

  async #pump(url: string) {
    const response = await fetch(url, { signal: this.#abort.signal });
    if (!response.ok || !response.body)
      throw new Error(
        `the video's download failed (${response.status}${response.ok ? "" : ": " + (await response.text()).slice(0, 200)})`,
      );
    const reader = response.body.getReader();
    for (;;) {
      while (this.#base + this.#held - this.#wanted > HELD_AHEAD)
        await this.#changed();
      const { done, value } = await reader.read();
      if (done) break;
      this.#chunks.push(value);
      this.#held += value.length;
      this.#notify();
    }
    this.#done = true;
    this.#notify();
  }

  async read(position: number, size: number): Promise<Uint8Array> {
    if (position < this.#base)
      throw new Error("the video's file was read backwards");
    const end = size < 0 ? Infinity : position + size;
    this.#wanted = Math.max(this.#wanted, Math.min(end, position + 1));
    this.#notify();
    while (!this.#error && !this.#done && this.#base + this.#held < end) {
      const timer = setTimeout(() => {
        this.#error ??= new Error(
          `the video's download stalled for ${PATIENCE_MS / 1000} s`,
        );
        this.#notify();
      }, PATIENCE_MS);
      await this.#changed();
      clearTimeout(timer);
    }
    if (this.#error) throw this.#error;
    return this.#slice(position, Math.min(end, this.#base + this.#held));
  }

  #slice(from: number, to: number): Uint8Array {
    const out = new Uint8Array(Math.max(0, to - from));
    let at = this.#base;
    for (const chunk of this.#chunks) {
      const start = Math.max(from, at);
      const stop = Math.min(to, at + chunk.length);
      if (start < stop)
        out.set(chunk.subarray(start - at, stop - at), start - from);
      at += chunk.length;
      if (at >= to) break;
    }
    return out;
  }

  release(position: number) {
    while (
      this.#chunks.length &&
      this.#base + this.#chunks[0].length <= position
    ) {
      const chunk = this.#chunks.shift()!;
      this.#base += chunk.length;
      this.#held -= chunk.length;
    }
    this.#notify();
  }

  close() {
    this.#abort.abort();
    this.#chunks = [];
  }
}

interface Sample {
  chunk: EncodedVideoChunk;
  // s
  time: number;
  keyframe: boolean;
  config: VideoDecoderConfig | null;
}

export class ExactVideo {
  readonly #open: () => Promise<Bytes>;
  #bytes!: Bytes;
  #demuxer!: Mp4Demuxer;
  #decoder: VideoDecoder | null = null;
  // the first sample, read to learn the size
  #first: Sample | null = null;
  #config: VideoDecoderConfig | null = null;
  // decoded, in presentation order
  #frames: VideoFrame[] = [];
  #shown: VideoFrame | null = null;
  #demuxed = false;
  #flushed = false;
  // decoding resumes at the keyframe before this time (s)
  #skipTo: number | null = null;
  #skipped: Sample[] = [];
  // the newest configuration among the samples skipped
  #skipConfig: VideoDecoderConfig | null = null;
  #decodedUntil = 0;
  // where the demuxer last got no bytes: the file's end
  #emptyAt = -1;
  #error: Error | null = null;
  #wake: (() => void) | null = null;
  width = 0;
  height = 0;
  // s; 0 when the file does not say
  duration = 0;

  private constructor(open: () => Promise<Bytes>) {
    this.#open = open;
  }

  // `url`: a download or a blob: URL
  static async open(url: string): Promise<ExactVideo> {
    const video = new ExactVideo(async () => {
      if (url.startsWith("blob:"))
        return new BlobBytes(await (await fetch(url)).blob());
      return new StreamBytes(url);
    });
    await video.#start();
    return video;
  }

  get aspect(): number {
    return this.width / Math.max(1, this.height);
  }

  async #start() {
    this.#bytes = await this.#open();
    this.#demuxer = new Mp4Demuxer();
    this.#first = await this.#nextSample();
    if (!this.#first || !this.#first.config)
      throw new Error("the video's file has no frames");
    this.duration = this.#demuxer.duration();
  }

  #notify() {
    const wake = this.#wake;
    this.#wake = null;
    if (wake) wake();
  }

  #decoderOf(config: VideoDecoderConfig): VideoDecoder {
    const decoder = new VideoDecoder({
      output: (frame) => {
        let at = this.#frames.length;
        while (at > 0 && this.#frames[at - 1].timestamp > frame.timestamp) at--;
        this.#frames.splice(at, 0, frame);
        this.#decodedUntil = Math.max(
          this.#decodedUntil,
          (frame.timestamp + (frame.duration ?? 0)) / 1e6,
        );
        this.#notify();
      },
      error: (error) => {
        this.#error ??= new Error(
          `the video's decoder failed: ${error.message}`,
        );
        this.#notify();
      },
    });
    decoder.addEventListener("dequeue", () => this.#notify());
    decoder.configure(config);
    return decoder;
  }

  async #nextSample(): Promise<Sample | null> {
    if (this.#first) {
      const first = this.#first;
      this.#first = null;
      return first;
    }
    for (;;) {
      const step = this.#demuxer.step();
      if (step[0] === 2) return null;
      if (step[0] === 0) {
        const bytes = await this.#bytes.read(step[1], step[2]);
        if (!bytes.length) {
          if (this.#emptyAt === step[1])
            throw new Error("the video's file ends early");
          this.#emptyAt = step[1];
        }
        this.#demuxer.input(step[1], bytes);
        continue;
      }
      const [, time, duration, keyframe, offset, size, changed] = step;
      const data = await this.#bytes.read(offset, size);
      if (data.length < size) throw new Error("the video's file ends early");
      this.#bytes.release(offset);
      let config: VideoDecoderConfig | null = null;
      if (changed) {
        const description = this.#demuxer.description();
        config = {
          codec: this.#demuxer.codec(),
          codedWidth: this.#demuxer.width(),
          codedHeight: this.#demuxer.height(),
          ...(description ? { description } : {}),
        };
        this.width ||= this.#demuxer.width();
        this.height ||= this.#demuxer.height();
      }
      return {
        chunk: new EncodedVideoChunk({
          type: keyframe ? "key" : "delta",
          timestamp: Math.round(time * 1e6),
          duration: Math.round(duration * 1e6),
          data,
        }),
        time,
        keyframe: !!keyframe,
        config,
      };
    }
  }

  #decode(sample: Sample) {
    if (sample.config) {
      this.#config = sample.config;
      if (this.#decoder) this.#decoder.configure(sample.config);
    }
    this.#decoder ??= this.#decoderOf(this.#config!);
    this.#decoder.decode(sample.chunk);
  }

  // One more sample into the decoder (the GOP of a skip, when it ends), or a wait for it to take the ones it has.
  async #feed() {
    const decoder = this.#decoder;
    if (decoder && decoder.decodeQueueSize > DECODE_QUEUE)
      return this.#settle();
    if (this.#demuxed) {
      if (!this.#flushed && decoder) {
        this.#flushed = true;
        await decoder.flush();
      }
      this.#flushed = true;
      return;
    }
    const sample = await this.#nextSample();
    if (!sample) {
      this.#demuxed = true;
      this.#decodeSkipped();
      return;
    }
    if (this.#skipTo !== null) {
      if (!sample.keyframe || sample.time <= this.#skipTo) {
        if (sample.config) this.#skipConfig = sample.config;
        if (sample.keyframe) this.#skipped = [];
        this.#skipped.push(sample);
        return;
      }
      this.#decodeSkipped();
    }
    this.#decode(sample);
  }

  // The GOP the skip ended in, from its keyframe, with the configuration it is in.
  #decodeSkipped() {
    const gop = this.#skipped.splice(0);
    if (gop.length && this.#skipConfig && !gop[0].config)
      gop[0].config = this.#skipConfig;
    this.#skipConfig = null;
    this.#skipTo = null;
    for (const sample of gop) this.#decode(sample);
  }

  #settle(): Promise<void> {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(
        () =>
          reject(
            (this.#error ??= new Error(
              `the video's decoder gave nothing for ${PATIENCE_MS / 1000} s`,
            )),
          ),
        PATIENCE_MS,
      );
      this.#wake = () => {
        clearTimeout(timer);
        resolve();
      };
    });
  }

  async #restart() {
    this.#close();
    this.#first = null;
    this.#config = null;
    this.#demuxed = false;
    this.#flushed = false;
    this.#decodedUntil = 0;
    this.#emptyAt = -1;
    this.#skipped = [];
    this.#skipConfig = null;
    this.#skipTo = null;
    await this.#start();
  }

  // The frame showing at `t` (s), decoded first; null when the shown one stays. It stays the caller's to draw until
  // the next call.
  async frameAt(t: number): Promise<VideoFrame | null> {
    if (this.#error) throw this.#error;
    const at = t * 1e6 + 100;
    if (this.#shown && at < this.#shown.timestamp) await this.#restart();
    if (t - this.#decodedUntil > FAR_AHEAD && !this.#demuxed) {
      this.#skipTo = t;
      for (const frame of this.#frames.splice(0)) frame.close();
    }
    let shown: VideoFrame | null = null;
    for (;;) {
      if (this.#error) throw this.#error;
      while (this.#frames.length && this.#frames[0].timestamp <= at) {
        shown?.close();
        shown = this.#frames.shift()!;
      }
      const current = shown ?? this.#shown;
      const covered =
        this.#frames.length > 0 ||
        this.#flushed ||
        (!!current &&
          current.duration !== null &&
          current.timestamp + current.duration > at);
      if (covered) break;
      await this.#feed();
    }
    // the first frame shows from the start, as a loaded element's poster frame
    if (!shown && !this.#shown && this.#frames.length)
      shown = this.#frames.shift()!;
    if (!shown) return null;
    this.#shown?.close();
    this.#shown = shown;
    return shown;
  }

  #close() {
    for (const frame of this.#frames.splice(0)) frame.close();
    this.#shown?.close();
    this.#shown = null;
    if (this.#decoder && this.#decoder.state !== "closed")
      this.#decoder.close();
    this.#decoder = null;
    this.#demuxer?.free();
    this.#bytes?.close();
  }

  close() {
    this.#error ??= new Error("closed");
    this.#close();
  }
}
