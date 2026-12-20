import type { VideoSongView } from "#lib/new-map.ts";
import { IS_SAFARI } from "../../app/audio/browser.ts";
import { coverCrop, thumbnailImage } from "../../app/cinema/cinema-files.ts";
import { proxyText } from "../../app/cinema/proxy-text.ts";
import { songNames } from "./meta.ts";

const PROXY = "https://ytproxy.beatleader.pro/";
// 251: Opus in WebM; 140: AAC in M4A, the one Safari's decodeAudioData takes
const OPUS = 251;
const AAC = 140;
const COVER_SIZE = 512;

export class VideoSong implements VideoSongView {
  readonly id: string;
  title = $state<string | null>(null);
  channel = $state<string | null>(null);
  stage = $state<VideoSongView["stage"]>("waiting");
  loaded = $state(0);
  total = $state(0);
  error = $state<string | null>(null);
  itag = 0;
  // ms
  readonly times: Record<string, number> = {};
  readonly audio: Promise<Uint8Array>;
  readonly named: Promise<void>;
  readonly #abort = new AbortController();

  constructor(id: string) {
    this.id = id;
    this.audio = this.#download();
    this.audio.catch(() => {});
    this.named = this.#names();
  }

  get thumbnail(): string {
    return `https://i.ytimg.com/vi/${this.id}/mqdefault.jpg`;
  }

  get link(): string {
    return `https://www.youtube.com/watch?v=${this.id}`;
  }

  cancel() {
    this.#abort.abort();
  }

  songNames() {
    return this.title ? songNames(this.title, this.channel) : null;
  }

  async #names() {
    try {
      const response = await fetch(
        `https://www.youtube.com/oembed?format=json&url=${encodeURIComponent(this.link)}`,
        { signal: this.#abort.signal },
      );
      if (!response.ok) return;
      const json = await response.json();
      if (typeof json.title === "string") this.title = json.title;
      if (typeof json.author_name === "string") this.channel = json.author_name;
    } catch {}
  }

  async #download(): Promise<Uint8Array> {
    const signal = this.#abort.signal;
    const itags = IS_SAFARI ? [AAC] : [OPUS, AAC];
    const start = performance.now();
    let retried = false;
    try {
      for (;;) {
        const itag = itags[0];
        let response: Response;
        try {
          response = await fetch(`${PROXY}${this.id}?itag=${itag}`, { signal });
        } catch (e) {
          if (signal.aborted) throw e;
          if (retried)
            throw new Error(
              "the YouTube proxy (ytproxy.beatleader.pro) did not answer",
            );
          retried = true;
          continue;
        }
        if (!response.ok) {
          const text = proxyText(await response.text(), response.status);
          if (
            response.status === 404 &&
            /format not found/i.test(text) &&
            itags.length > 1
          ) {
            itags.shift();
            continue;
          }
          if (response.status >= 500 && !retried) {
            retried = true;
            continue;
          }
          throw new Error(text);
        }
        this.itag = itag;
        this.times.lookup = performance.now() - start;
        const bytes = await this.#read(response);
        this.times.download = performance.now() - start;
        return bytes;
      }
    } catch (e) {
      this.stage = "failed";
      this.error = signal.aborted
        ? "cancelled"
        : (e as Error).message || String(e);
      throw new Error(this.error);
    }
  }

  async #read(response: Response): Promise<Uint8Array> {
    this.stage = "downloading";
    this.total = Number(response.headers.get("content-length")) || 0;
    const reader = response.body!.getReader();
    const parts: Uint8Array[] = [];
    let loaded = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      parts.push(value);
      loaded += value.length;
      this.loaded = loaded;
    }
    const bytes = new Uint8Array(loaded);
    let at = 0;
    for (const part of parts) {
      bytes.set(part, at);
      at += part.length;
    }
    this.stage = "done";
    return bytes;
  }

  async cover(): Promise<Uint8Array | null> {
    const still = await thumbnailImage(this.id);
    if (!still) return null;
    const square = await coverCrop(still.image, 1);
    const size = Math.min(COVER_SIZE, square.width);
    const canvas = new OffscreenCanvas(size, size);
    const context = canvas.getContext("2d")!;
    context.imageSmoothingQuality = "high";
    context.drawImage(square, 0, 0, size, size);
    square.close();
    if (square !== still.image) still.image.close();
    const blob = await canvas.convertToBlob({
      type: "image/jpeg",
      quality: 0.9,
    });
    return new Uint8Array(await blob.arrayBuffer());
  }
}
