// The Clip tool: a rectangle of the view and a range of the timeline made into a looping WebP or GIF
// (app/render/clip.ts).
import { downloadFile } from "../../app/render/download.ts";
import { storedNumber, storedString } from "../../app/render/prefs.ts";
import {
  CLIP_FILES,
  CLIP_FORMATS,
  CLIP_RATES,
  CLIP_SIZES,
  clipSize,
  type ClipFormat,
  type ClipRect,
} from "../../app/render/spec.ts";
import { clamp, stamp } from "./format.ts";

const FORMAT_KEY = "bsr.clip.format";
const SIZE_KEY = "bsr.clip.size";
const FPS_KEY = "bsr.clip.fps";
// the range the tool opens with, around the current time
const BEFORE = 4;
const AFTER = 1;
const MIN_SECONDS = 0.5;
const MAX_SECONDS = 30;
// of the view's width and height
const MIN_SIDE = 0.04;

export const FULL_VIEW: ClipRect = { x0: 0, y0: 0, x1: 1, y1: 1 };

export type ClipStatus =
  | { kind: "idle" }
  | { kind: "rendering"; done: number; total: number }
  | {
      kind: "done";
      format: ClipFormat;
      file: Blob;
      url: string;
      name: string;
      width: number;
      height: number;
    }
  | { kind: "failed"; error: string };

export interface ClipRender {
  from: number;
  until: number;
  rect: ClipRect;
  format: ClipFormat;
  size: number;
  fps: number;
  signal: AbortSignal;
  onProgress: (done: number, total: number) => void;
}

export interface ClipActions {
  // the open replay, or null when there is none to clip (a map preview, a live stream)
  replay(): object | null;
  currentTime(): number;
  duration(): number;
  // the replay's start and its end (or fail)
  span(): [number, number];
  pause(): void;
  seek(time: number): void;
  // the view's width / height
  aspect(): number;
  // "Player - Song (Difficulty)", a file name's part
  title(): string;
  render(
    spec: ClipRender,
  ): Promise<{ file: Blob; width: number; height: number }>;
  // the bar stays shown while the tool is open
  changed(open: boolean): void;
}

export class ClipTool {
  open = $state(false);
  // a replay is open: the bar shows the button
  available = $state(false);
  from = $state(0);
  until = $state(0);
  rect = $state<ClipRect>({ ...FULL_VIEW });
  format = $state<ClipFormat>(storedString(FORMAT_KEY, CLIP_FORMATS, "webp"));
  size = $state<number>(storedNumber(SIZE_KEY, CLIP_SIZES, 480));
  fps = $state<number>(storedNumber(FPS_KEY, CLIP_RATES, 25));
  status = $state<ClipStatus>({ kind: "idle" });
  aspect = $state(16 / 9);
  // the song's length: the timeline's scale
  duration = $state(0);

  readonly output = $derived(clipSize(this.rect, this.aspect, this.size));
  readonly busy = $derived(this.status.kind === "rendering");

  readonly #actions: ClipActions;
  #replay: object | null = null;
  #abort: AbortController | null = null;

  constructor(actions: ClipActions) {
    this.#actions = actions;
  }

  // Per frame: the replay open now.
  update(): void {
    const replay = this.#actions.replay();
    this.available = replay !== null;
    if (replay !== this.#replay) {
      this.#replay = replay;
      if (this.open) this.close();
    }
  }

  toggle(): void {
    if (this.open) this.close();
    else this.start();
  }

  start(): void {
    if (!this.#actions.replay()) return;
    this.#actions.pause();
    const [start, end] = this.#actions.span();
    const t = clamp(this.#actions.currentTime(), start, end);
    let [from, until] = [t - BEFORE, t + AFTER];
    if (until > end) [from, until] = [from - (until - end), end];
    if (from < start)
      [from, until] = [start, Math.min(end, until + start - from)];
    [this.from, this.until] = [from, until];
    this.duration = this.#actions.duration();
    this.aspect = this.#actions.aspect();
    this.#clearResult();
    this.open = true;
    this.#actions.changed(true);
  }

  close(): void {
    this.cancel();
    this.#clearResult();
    if (!this.open) return;
    this.open = false;
    this.#actions.changed(false);
  }

  // The range's start, the end kept within MAX_SECONDS; the view shows it.
  setFrom(time: number): void {
    const [start] = this.#actions.span();
    this.from = clamp(time, start, Math.max(start, this.until - MIN_SECONDS));
    this.until = Math.min(this.until, this.from + MAX_SECONDS);
    this.#actions.seek(this.from);
  }

  setUntil(time: number): void {
    const [, end] = this.#actions.span();
    this.until = clamp(time, Math.min(end, this.from + MIN_SECONDS), end);
    this.from = Math.max(this.from, this.until - MAX_SECONDS);
    this.#actions.seek(this.until);
  }

  setRect(rect: ClipRect): void {
    const x0 = clamp(Math.min(rect.x0, rect.x1), 0, 1 - MIN_SIDE);
    const y0 = clamp(Math.min(rect.y0, rect.y1), 0, 1 - MIN_SIDE);
    this.rect = {
      x0,
      y0,
      x1: clamp(Math.max(rect.x0, rect.x1), x0 + MIN_SIDE, 1),
      y1: clamp(Math.max(rect.y0, rect.y1), y0 + MIN_SIDE, 1),
    };
  }

  setFormat(format: ClipFormat): void {
    this.format = format;
    localStorage.setItem(FORMAT_KEY, format);
  }

  setSize(size: number): void {
    this.size = size;
    localStorage.setItem(SIZE_KEY, String(size));
  }

  setFps(fps: number): void {
    this.fps = fps;
    localStorage.setItem(FPS_KEY, String(fps));
  }

  async make(): Promise<void> {
    if (this.busy || !this.#actions.replay()) return;
    this.#clearResult();
    this.aspect = this.#actions.aspect();
    const abort = new AbortController();
    this.#abort = abort;
    const { from, format } = this;
    this.status = { kind: "rendering", done: 0, total: 1 };
    try {
      const { file, width, height } = await this.#actions.render({
        from,
        until: this.until,
        rect: { ...this.rect },
        format,
        size: this.size,
        fps: this.fps,
        signal: abort.signal,
        onProgress: (done, total) => {
          if (this.#abort === abort)
            this.status = { kind: "rendering", done, total };
        },
      });
      if (this.#abort !== abort) return;
      this.status = {
        kind: "done",
        format,
        file,
        url: URL.createObjectURL(file),
        name: `${this.#actions.title()} ${stamp(from)}.${format}`,
        width,
        height,
      };
    } catch (e) {
      if (this.#abort !== abort) return;
      this.status =
        (e as Error)?.name === "AbortError"
          ? { kind: "idle" }
          : { kind: "failed", error: String((e as Error)?.message || e) };
    } finally {
      if (this.#abort === abort) this.#abort = null;
    }
  }

  cancel(): void {
    if (!this.#abort) return;
    this.#abort.abort();
    this.#abort = null;
    this.status = { kind: "idle" };
  }

  // Back to the range and the rectangle, the file dropped.
  again(): void {
    this.#clearResult();
  }

  save(): void {
    const status = this.status;
    if (status.kind === "done") downloadFile(status.file, status.name);
  }

  canShare(): boolean {
    const status = this.status;
    return (
      status.kind === "done" &&
      typeof navigator.canShare === "function" &&
      navigator.canShare({ files: [this.#shared(status)] })
    );
  }

  async share(): Promise<void> {
    const status = this.status;
    if (status.kind !== "done") return;
    try {
      await navigator.share({ files: [this.#shared(status)] });
    } catch {
      // dismissed
    }
  }

  #shared(status: Extract<ClipStatus, { kind: "done" }>): File {
    return new File([status.file], status.name, {
      type: CLIP_FILES[status.format].type,
    });
  }

  #clearResult(): void {
    if (this.status.kind === "done") URL.revokeObjectURL(this.status.url);
    if (this.status.kind !== "rendering") this.status = { kind: "idle" };
  }
}
