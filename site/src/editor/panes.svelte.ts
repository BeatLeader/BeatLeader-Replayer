import { readStored, writeStored } from "./storage.ts";

const SIDE_WIDTH = "bsrEditor.sideWidth";
const SIDE_OPEN = "bsrEditor.sideOpen";
const TIMELINE_HEIGHT = "bsrEditor.timelineHeight";
const TIMELINE_OPEN = "bsrEditor.timelineOpen";
const STEM_MARKS = "bsrEditor.stemMarks";

export const SIDE_MIN = 320;
export const SIDE_DEFAULT = 400;

export const clampSide = (w: number, viewport: number) =>
  Math.round(
    Math.max(SIDE_MIN, Math.min(Math.max(SIDE_MIN, viewport * 0.6), w)),
  );

export const clampTimeline = (h: number, min: number, viewport: number) =>
  Math.round(Math.max(min, Math.min(Math.max(min, viewport * 0.7), h)));

export class Panes {
  sideOpen = $state(readStored(SIDE_OPEN) !== "0");
  timelineOpen = $state(readStored(TIMELINE_OPEN) !== "0");
  stemMarksOpen = $state(readStored(STEM_MARKS) !== "0");
  viewport = $state({ width: innerWidth, height: innerHeight });
  #side = $state(+(readStored(SIDE_WIDTH) ?? 0) || SIDE_DEFAULT);
  // null: its natural height
  #timeline = $state<number | null>(
    +(readStored(TIMELINE_HEIGHT) ?? 0) || null,
  );
  natural = $state(326);
  least = $state(230);

  constructor() {
    addEventListener("resize", () => {
      this.viewport = { width: innerWidth, height: innerHeight };
    });
  }

  get sideWidth() {
    return clampSide(this.#side, this.viewport.width);
  }
  set sideWidth(w: number) {
    this.#side = clampSide(w, this.viewport.width);
  }

  get timelineHeight() {
    return clampTimeline(
      this.#timeline ?? this.natural,
      this.least,
      this.viewport.height,
    );
  }
  set timelineHeight(h: number) {
    this.#timeline = clampTimeline(h, this.least, this.viewport.height);
  }

  resetTimeline() {
    this.#timeline = null;
    this.saveTimeline();
  }

  saveSide() {
    writeStored(SIDE_WIDTH, String(this.#side));
  }
  saveTimeline() {
    writeStored(
      TIMELINE_HEIGHT,
      this.#timeline === null ? null : String(this.#timeline),
    );
  }

  toggleSide() {
    this.sideOpen = !this.sideOpen;
    writeStored(SIDE_OPEN, this.sideOpen ? null : "0");
  }
  toggleTimeline() {
    this.timelineOpen = !this.timelineOpen;
    writeStored(TIMELINE_OPEN, this.timelineOpen ? null : "0");
  }
  toggleStemMarks() {
    this.stemMarksOpen = !this.stemMarksOpen;
    writeStored(STEM_MARKS, this.stemMarksOpen ? "1" : "0");
  }
}

let shared: Panes | null = null;
export const sharedPanes = () => (shared ??= new Panes());
