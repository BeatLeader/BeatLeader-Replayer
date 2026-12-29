// The timeline on the bar's top edge: seeking, the buffered part and the accuracy graph (or spectrogram) on hover.
import { flushSync } from "svelte";
import type { TimelineGraphData } from "../../../app/pkg/bsr_web.js";
import {
  GRAPH_H,
  TimelineGraph,
  type PlacedMarker,
  type TimelineCanvases,
} from "../../../app/chrome/timeline.ts";
import type { ChromeRules, ChromeSettings } from "../types.ts";
import type {
  PreviewLane,
  TimelinePreviewTarget,
} from "../../../lib/grid-preview/viewport.ts";

// longer than ui.css's 160 ms sink-out transition
const LEAVE_MS = 260;
// a quick click seeks while playing: a hold suspends the context, which stops and restarts the audio output
const HOLD_MS = 200;
const DRAG_PX = 4;

function groupMarkerLines(markers: PlacedMarker[]): string[] {
  const counts = new Map<string, number>();
  for (const marker of markers) {
    counts.set(marker.text, (counts.get(marker.text) ?? 0) + 1);
  }
  const lines: string[] = [];
  for (const [text, count] of counts) {
    lines.push(count > 1 ? `${count}x ${text}` : text);
  }
  return lines;
}

interface TimelineActions {
  loaded(): boolean;
  duration(): number;
  currentTime(): number;
  seek(t: number): void;
  hold(pressed: boolean): void;
  speed(): number;
  // the label shows beats (milliseconds on the time)
  beats(): boolean;
  timeToBeat(t: number): number;
}

interface HoverLabel {
  time: string;
  // the map view's spectrogram: the beat under the cursor
  beat: string | null;
  // the next note's beat (with beats shown) and accuracy
  noteBeat: string | null;
  noteAccuracy: string | null;
  markers: string[];
  // the map view's bookmarks (HTML)
  extra: string;
}

interface TimelineElements extends TimelineCanvases {
  timeline: HTMLElement;
  graph: HTMLElement;
  label: HTMLElement;
}

export class Timeline {
  // the playhead, the knob and the played graph's clip, percent
  percent = $state(0);
  // the playable prefix while files stream; done: everything is in
  bufferedWidth = $state("");
  bufferedDone = $state(false);
  bufferedTitle = $state("");
  active = $state(false);
  trackWidth = $state(0);
  // the hover label's last content: it fades out with it
  label = $state<HoverLabel | null>(null);
  labelActive = $state(false);
  labelLeft = $state(0);
  hoverTime = $state<number | null>(null);
  previewTarget = $state.raw<TimelinePreviewTarget | null>(null);
  previewDisabled = $state(false);
  previewMode = $state<"auto" | "on" | "off">("auto");
  previewResolution = $state(1);
  #laneAnimated = $state(false);
  // metres; 0: accurate
  #laneSpeed = $state(0);
  #lanePerSecond = $state(false);
  readonly previewLane: PreviewLane = $derived({
    animated: this.#laneAnimated,
    speed: this.#laneSpeed,
    perSecond: this.#lanePerSecond,
  });

  get previewShown(): boolean {
    if (this.previewMode === "off") return false;
    if (this.previewMode === "on") return true;
    return !this.previewDisabled;
  }
  // the map view's bookmarks under the cursor (HTML), set by the page
  extraLabel: ((x: number) => string) | null = null;
  // #timeline, once hydrated
  element: HTMLElement | null = null;

  #graph: TimelineGraph | null = null;
  #elements: TimelineElements | null = null;
  #down = false;
  #holding = false;
  #holdTimer: ReturnType<typeof setTimeout> | undefined;
  #downX = 0;
  #pressedAt = 0;
  #bufferedKey = "";
  #leaveTimer: ReturnType<typeof setTimeout> | undefined;
  #activeTimer: ReturnType<typeof setTimeout> | undefined;
  readonly #settings: ChromeSettings;
  readonly #actions: TimelineActions;
  readonly #rules: ChromeRules | null;

  constructor(
    settings: ChromeSettings,
    actions: TimelineActions,
    rules: ChromeRules | null,
  ) {
    this.#settings = settings;
    this.#actions = actions;
    this.#rules = rules;
    const readMode = () => {
      const v = settings.get("timelineNotePreview");
      this.previewMode = v === "on" || v === "off" ? v : "auto";
      this.#laneAnimated = settings.get("timelinePreviewLane") === "animated";
      this.#laneSpeed = settings.get("timelinePreviewAccurate")
        ? 0
        : settings.num("timelinePreviewSpeed");
      this.#lanePerSecond = settings.get("timelinePreviewUnit") === "second";
      this.previewResolution = settings.num("timelinePreviewResolution") || 1;
      if (!this.previewShown) this.previewTarget?.clearTimelinePreview();
    };
    readMode();
    settings.onChange((_all, key) => {
      if (
        !key ||
        key === "timelineNotePreview" ||
        key.startsWith("timelinePreview")
      )
        readMode();
    });
  }

  // The component's elements, once hydrated. No measure here: it would force a layout during the load; the observer's
  // first callback sizes it.
  attach(elements: TimelineElements): void {
    this.#elements = elements;
    this.element = elements.timeline;
    const { base, played, overlay, markers } = elements;
    this.#graph = new TimelineGraph(
      { base, played, overlay, markers },
      () => this.#actions.duration(),
      (m) => this.#shown(m),
    );
    window.addEventListener("resize", () => this.measure());
    elements.timeline.addEventListener("lostpointercapture", (e) =>
      this.pointerUp(e),
    );
    new ResizeObserver(() => this.measure()).observe(elements.timeline);
  }

  #shown(m: PlacedMarker): boolean {
    return !!this.#settings.get(m.setting);
  }

  measure(): void {
    if (!this.#elements || !this.#graph) return;
    const w = Math.round(this.#elements.timeline.getBoundingClientRect().width);
    if (!this.#graph.resize(w, window.devicePixelRatio || 1)) return;
    this.trackWidth = w;
    this.#graph.drawGraphs();
    this.#graph.drawMarkers();
  }

  // The map view's spectrogram canvas in place of the accuracy graph; null: none.
  setSpectrum(image: CanvasImageSource | null): void {
    if (!this.#graph) return;
    this.#graph.spectrum = image;
    this.#graph.drawGraphs();
  }

  reset(): void {
    this.#graph?.reset();
    this.previewTarget?.clearTimelinePreview();
    this.hoverTime = null;
    this.setProgress(0, 0);
    this.setBuffered(null);
  }

  setPreviewTarget(target: TimelinePreviewTarget | null): void {
    this.previewTarget = target;
  }

  setData(data: TimelineGraphData): void {
    if (!this.#graph) return;
    this.#graph.setData(data);
    this.#graph.drawGraphs();
    this.#graph.drawMarkers();
  }

  drawMarkers(): void {
    this.#graph?.drawMarkers();
  }

  setProgress(t: number, duration: number): void {
    const fraction = duration > 0 ? Math.max(0, Math.min(1, t / duration)) : 0;
    const percent = Math.round(fraction * 100000) / 1000;
    if (percent !== this.percent) this.percent = percent;
  }

  // The playable prefix while files stream, as a fraction of the duration; null: everything is in.
  setBuffered(fraction: number | null, title = ""): void {
    const key =
      fraction === null ? "done" : `${Math.round(fraction * 1000)}|${title}`;
    if (key === this.#bufferedKey) return;
    this.#bufferedKey = key;
    this.bufferedDone = fraction === null;
    if (fraction !== null)
      this.bufferedWidth =
        (Math.max(0, Math.min(1, fraction)) * 100).toFixed(2) + "%";
    this.bufferedTitle = title;
  }

  #updateLabel(x: number | null) {
    const duration = this.#actions.duration();
    const graph = this.#graph!;
    if (x === null || !(duration > 0) || !this.#actions.loaded()) {
      this.labelActive = false;
      return;
    }
    const seconds = (x / graph.width) * duration;
    this.hoverTime = seconds;
    const beats = this.#actions.beats();
    const note = graph.nextNote(x);
    const extra = this.extraLabel ? this.extraLabel(x) : "";
    const texts = this.#rules!.timeline_hover(
      seconds,
      beats,
      graph.spectrum ? this.#actions.timeToBeat(seconds) : undefined,
      note ? note[1] : undefined,
      note && beats ? this.#actions.timeToBeat(note[0]) : undefined,
    );
    this.label = {
      time: texts.time,
      beat: texts.beat ?? null,
      noteBeat: texts.note_beat ?? null,
      noteAccuracy: texts.note_accuracy ?? null,
      markers: groupMarkerLines(graph.markersNear(x, null, 4, 0)),
      extra,
    };
    texts.free();
    flushSync();
    const w = this.#elements!.label.offsetWidth || 120;
    this.labelLeft = Math.max(w / 2 - 2, Math.min(graph.width - w / 2 + 2, x));
    this.labelActive = true;
  }

  #hover(x: number) {
    clearTimeout(this.#leaveTimer);
    this.#graph!.hoverX = x;
    this.#graph!.drawOverlay();
    this.#updateLabel(x);
  }

  // The graph sinks out (ui.css) with the cursor still drawn; the cursor goes once it is hidden.
  #leave() {
    clearTimeout(this.#leaveTimer);
    const graph = this.#graph!;
    graph.hoverX = null;
    this.#updateLabel(null);
    this.#leaveTimer = setTimeout(
      () => graph.hoverX === null && graph.drawOverlay(),
      LEAVE_MS,
    );
  }

  #xOf(e: PointerEvent): number {
    return Math.max(
      0,
      Math.min(
        this.#graph!.width,
        e.clientX - this.#elements!.timeline.getBoundingClientRect().left,
      ),
    );
  }

  #timeAt(x: number): number {
    return (x / (this.#graph!.width || 1)) * this.#actions.duration();
  }

  #seek(t: number) {
    this.#actions.seek(Math.max(0, Math.min(this.#actions.duration(), t)));
  }

  pointerDown(e: PointerEvent): void {
    if (!this.#graph || !this.#actions.loaded() || e.button > 0) return;
    this.#elements!.timeline.setPointerCapture(e.pointerId);
    this.#down = true;
    clearTimeout(this.#activeTimer);
    this.active = true;
    const x = this.#xOf(e);
    // a marker on the raised graph seeks to its time - 0.3
    const gy = e.clientY - this.#elements!.graph.getBoundingClientRect().top;
    const marker =
      e.pointerType === "mouse" && gy >= 0 && gy <= GRAPH_H
        ? this.#graph.markersNear(x, gy, 7.5, 7.5)[0]
        : null;
    this.#downX = x;
    this.#pressedAt = marker
      ? marker.time >= 0.3
        ? marker.time - 0.3
        : 0
      : this.#timeAt(x);
    clearTimeout(this.#holdTimer);
    this.#holdTimer = setTimeout(() => {
      this.#hold();
      this.#seek(this.#pressedAt);
    }, HOLD_MS);
    this.#seek(this.#pressedAt);
    this.#hover(x);
  }

  #hold() {
    clearTimeout(this.#holdTimer);
    if (this.#holding || !this.#down) return;
    this.#holding = true;
    this.#actions.hold(true);
  }

  pointerMove(e: PointerEvent): void {
    if (!this.#graph) return;
    const x = this.#xOf(e);
    if (this.#down && Math.abs(x - this.#downX) > DRAG_PX) this.#hold();
    if (this.#down && this.#actions.loaded()) this.#seek(this.#timeAt(x));
    if (e.pointerType === "mouse" || this.#down) this.#hover(x);
  }

  pointerUp(e: PointerEvent): void {
    if (!this.#down) return;
    this.#down = false;
    clearTimeout(this.#holdTimer);
    if (this.#holding) {
      this.#holding = false;
      this.#actions.hold(false);
    }
    try {
      this.#elements!.timeline.releasePointerCapture(e.pointerId);
    } catch {
      // not captured
    }
    // touch: the graph stays a moment after the finger lifts
    this.#activeTimer = setTimeout(
      () => {
        this.active = false;
        if (e.pointerType !== "mouse") this.#leave();
      },
      e.pointerType === "mouse" ? 0 : 700,
    );
  }

  mouseLeave(): void {
    if (this.#graph && !this.#down) this.#leave();
  }

  wheel(e: WheelEvent): void {
    e.preventDefault();
    e.stopPropagation();
    if (!this.#actions.loaded() || !this.#rules) return;
    this.#seek(
      this.#rules.wheel_seek_time(
        this.#actions.currentTime(),
        e.deltaY,
        e.deltaX,
        e.shiftKey,
        this.#actions.speed(),
      ),
    );
  }
}
