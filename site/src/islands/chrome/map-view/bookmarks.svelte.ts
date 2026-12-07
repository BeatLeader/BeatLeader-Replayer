import {
  bookmarkAfter,
  bookmarkBefore,
  bookmarkLook,
  bookmarkPlaces,
  type Bookmark,
} from "../../../app/map-view/map-view.ts";
import { bookmark_title } from "../../../app/pkg/bsr_web.js";

interface BookmarkView {
  bookmark: Bookmark;
  look: { background: string; dark: boolean };
  title: string;
  // laid out: the tick's x, the row and the name's place from the tick
  laid: boolean;
  x: number;
  row: number;
  nameLeft: number;
  nameWidth: number;
}

const LABEL_FONT = "600 11px system-ui, -apple-system, Segoe UI, sans-serif";
const LABEL_PAD = 12;
const LABEL_MAX = 180;
const NARROW_TRACK = 600;
const NAME_MIN_WIDTH = 40;
// CSS px
const HOVER_DISTANCE = 6;
const BACK_TOLERANCE_PLAYING = 0.4;
const BACK_TOLERANCE_PAUSED = 0.01;

const HTML_ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};
const escapeHtml = (text: string) =>
  text.replace(/[&<>"']/g, (char) => HTML_ESCAPES[char]);

// The map view's editor bookmarks on the timeline: a tick and its name, on a second row only where names would overlap.
export class Bookmarks {
  items = $state.raw<BookmarkView[]>([]);
  on = $state(false);
  list: Bookmark[] = [];
  laidOutFor = 0;
  readonly #timeline: () => HTMLElement | null;
  readonly #duration: () => number;
  readonly #seekTo: (t: number) => void;
  #widths: number[] | null = null;
  #measure: CanvasRenderingContext2D | null = null;

  constructor(
    timeline: () => HTMLElement | null,
    actions: { seek(t: number): void; duration(): number },
  ) {
    this.#timeline = timeline;
    this.#duration = actions.duration;
    this.#seekTo = actions.seek;
  }

  set(list: Bookmark[] | null, on: boolean) {
    this.list = list || [];
    this.on = !!on && this.list.length > 0;
    document.body.classList.toggle("mapBookmarks", this.on);
    this.#widths = null;
    this.items = this.list.map((bookmark) => ({
      bookmark,
      look: bookmarkLook(bookmark.color),
      title: bookmark_title(bookmark.name || "", bookmark.beat, bookmark.time),
      laid: false,
      x: 0,
      row: -1,
      nameLeft: 0,
      nameWidth: 0,
    }));
    this.layout();
  }

  layout() {
    if (!this.on) return;
    const timeline = this.#timeline();
    const width = timeline
      ? Math.round(timeline.getBoundingClientRect().width)
      : 0;
    const duration = this.#duration();
    this.laidOutFor = duration;
    if (!width || !(duration > 0)) return;
    if (!this.#widths) {
      this.#measure ??= document.createElement("canvas").getContext("2d");
      const measure = this.#measure;
      if (measure) measure.font = LABEL_FONT;
      this.#widths = this.list.map((bookmark) =>
        bookmark.name && measure
          ? Math.min(
              LABEL_MAX,
              Math.ceil(measure.measureText(bookmark.name).width) + LABEL_PAD,
            )
          : 0,
      );
    }
    const xs = this.list.map(
      (bookmark) => Math.max(0, Math.min(1, bookmark.time / duration)) * width,
    );
    // a narrow track: whole names only
    const places = bookmarkPlaces(
      xs,
      this.#widths,
      width,
      width < NARROW_TRACK ? Infinity : NAME_MIN_WIDTH,
    );
    this.items = this.items.map((item, i) => ({
      ...item,
      laid: true,
      x: xs[i],
      row: places[i].row,
      nameLeft: places[i].left - xs[i],
      nameWidth: places[i].width,
    }));
  }

  seek(item: BookmarkView) {
    this.#seekTo(item.bookmark.time);
  }

  // The timeline's hover label (HTML).
  near(x: number): string {
    if (!this.on) return "";
    return this.items
      .filter((item) => item.laid && Math.abs(item.x - x) <= HOVER_DISTANCE)
      .map(
        (item) =>
          `<span class="bookmarkHover" style="--bm: ${item.look.background}">${escapeHtml(item.bookmark.name || "Bookmark")}</span>`,
      )
      .join("\n");
  }

  next(t: number, direction: number, playing: boolean): Bookmark | null {
    return direction > 0
      ? bookmarkAfter(this.list, t)
      : bookmarkBefore(
          this.list,
          t,
          playing ? BACK_TOLERANCE_PLAYING : BACK_TOLERANCE_PAUSED,
        );
  }
}
