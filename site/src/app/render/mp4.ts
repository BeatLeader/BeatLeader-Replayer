// The MP4 (./pkg-mp4) written as the video encoder's chunks come, the audio's between them.
import init, { Mp4Writer } from "../pkg-mp4/bsr_mp4_web.js";
import type { EncodedAudio } from "./audio-encoder.ts";
import { bytesOf } from "./codecs.ts";
import type { VideoOutput } from "./output.ts";
import { AUDIO_BITRATE, AUDIO_RATE } from "./spec.ts";

await init();

// the audio goes this far ahead of the video in the file
const AUDIO_LEAD = 0.5;

export interface Mp4Video {
  width: number;
  height: number;
  fps: number;
  frames: number;
}

export class Mp4Muxer {
  readonly #out: VideoOutput;
  readonly #audio: EncodedAudio | null;
  readonly #video: Mp4Video;
  readonly #timescale: number;
  readonly #ticks: number;
  #writer: Mp4Writer | null = null;
  #firstTimestamp = 0;
  #videoNext = 0;
  #audioNext = 0;
  #audioTicks = 0;
  reordered = 0;

  constructor(out: VideoOutput, audio: EncodedAudio | null, video: Mp4Video) {
    this.#out = out;
    this.#audio = audio;
    this.#video = video;
    this.#timescale = 90000 % video.fps === 0 ? 90000 : video.fps * 1000;
    this.#ticks = this.#timescale / video.fps;
  }

  get started(): boolean {
    return this.#writer !== null;
  }

  // in decode order
  video(chunk: EncodedVideoChunk, metadata?: EncodedVideoChunkMetadata) {
    const out = this.#out;
    const audio = this.#audio;
    const { width, height, fps, frames } = this.#video;
    const data = new Uint8Array(chunk.byteLength);
    chunk.copyTo(data);
    if (!this.#writer) {
      const description = metadata && metadata.decoderConfig?.description;
      if (!description) throw new Error("The encoder gave no avcC.");
      this.#writer = new Mp4Writer(
        bytesOf(description),
        data,
        width,
        height,
        this.#timescale,
        audio ? audio.codec : "",
        audio ? audio.config : new Uint8Array(),
        AUDIO_BITRATE,
        frames,
        audio ? audio.chunks.length : 0,
        Date.now(),
      );
      out.append(this.#writer.head());
      this.#firstTimestamp = chunk.timestamp;
    }
    // B-frames come before the frames they are shown after; Firefox's timestamps are a frame late
    const shown = Math.round(
      ((chunk.timestamp - this.#firstTimestamp) * fps) / 1e6,
    );
    if (shown !== this.#videoNext) this.reordered++;
    const offset = this.#writer.video(
      data.length,
      this.#ticks,
      chunk.type === "key",
      (shown - this.#videoNext) * this.#ticks,
    );
    this.#videoNext++;
    if (offset !== out.size) throw new Error("MP4 video offset");
    out.append(data);
    this.#writeAudio(shown / fps + AUDIO_LEAD);
  }

  // the audio left, and the sizes over the head
  async finish() {
    const writer = this.#writer!;
    this.#writeAudio(Infinity);
    for (const [offset, bytes] of writer.finish() as [number, Uint8Array][])
      await this.#out.patch(offset, bytes);
  }

  free() {
    this.#writer?.free();
    this.#writer = null;
  }

  #writeAudio(until: number) {
    const audio = this.#audio;
    if (!audio) return;
    while (
      this.#audioNext < audio.chunks.length &&
      this.#audioTicks <= until * AUDIO_RATE
    ) {
      const [data, duration] = audio.chunks[this.#audioNext++];
      if (this.#writer!.audio(data.length, duration) !== this.#out.size)
        throw new Error("MP4 audio offset");
      this.#out.append(data);
      this.#audioTicks += duration;
    }
  }
}
