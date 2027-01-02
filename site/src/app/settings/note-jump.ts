// The note jump: noteJumpType 'replay', 'dynamic' (the game's Dynamic), 'static' or 'distance' (the JD slider).
import { asIs, type Reactive } from "../library/custom-levels.ts";
import type { ViewerSettings as Shell } from "../pkg/bsr_web.js";

// A JD change rebuilds the level's movement data (~20 ms on heavy maps): throttled while dragging, else on release.
const JD_APPLY_DELAY = 120;
const SLOW_REBUILD = 100;
const JD_MIN = 5;
const JD_MAX = 50;

export interface JumpView {
  value: number;
  label: string;
  defaultAt: number | null;
  defaultText: string;
  speedAt: number | null;
  speedText: string;
}

const jdPercent = (jd: number) =>
  Math.max(0, Math.min(100, ((jd - JD_MIN) / (JD_MAX - JD_MIN)) * 100));

export interface JumpSettings {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  sync(key?: string | null): void;
}

interface JumpPlayer {
  set_jump(kind: number, value: number): void;
  jump_info(time: number): Float32Array;
}

export class Jump {
  readonly view: JumpView;
  readonly #shell: Shell;
  readonly #player: JumpPlayer;
  readonly #settings: JumpSettings;
  readonly #run: (result: string) => void;
  #session = false;
  #slow = false;
  #jdChanged = false;
  #pending: [number, number] | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #defaultJd = 0;
  #njsEvents = false;
  #speedJd: number | null = null;
  #speedAt = 0;

  constructor(
    shell: Shell,
    player: JumpPlayer,
    settings: JumpSettings,
    run: (result: string) => void,
    reactive: Reactive = asIs,
  ) {
    this.#shell = shell;
    this.#player = player;
    this.#settings = settings;
    this.#run = run;
    this.view = reactive({
      value: JD_MIN,
      label: "-",
      defaultAt: null,
      defaultText: "0",
      speedAt: null,
      speedText: "0",
    });
  }

  slide(jd: number, done: boolean) {
    if (done) {
      if (this.#slow) this.apply(3, jd);
      return;
    }
    this.view.value = jd;
    this.view.label = jd.toFixed(2);
    this.#jdChanged = true;
    const [, [kind, value]] = this.#jumpCall(this.#shell.slider_jump(jd));
    if (this.#settings.get("noteJumpType") !== "distance") {
      this.#settings.settings.noteJumpType = "distance";
      this.#settings.sync("noteJumpType");
    }
    if (!this.#slow) this.apply(kind, value);
  }

  enter(jd: number) {
    this.slide(jd, false);
    this.slide(jd, true);
  }

  pickDefault() {
    if (!this.#defaultJd) return;
    this.view.value = this.#defaultJd;
    this.view.label = this.#defaultJd.toFixed(2);
    const [, [kind, value]] = this.#jumpCall(
      this.#shell.slider_jump(this.#defaultJd),
    );
    this.apply(kind, value);
    this.#jdChanged = false;
  }

  #jumpCall(result: string): [string, [number, number]] {
    return JSON.parse(result).calls[0];
  }

  apply(kind: number, value: number) {
    this.#pending = [kind, value];
    if (this.#timer) return;
    this.#timer = setTimeout(() => {
      this.#timer = null;
      if (!this.#session || !this.#pending) return;
      const time = performance.now();
      this.#player.set_jump(...this.#pending);
      this.#slow = performance.now() - time > SLOW_REBUILD;
      this.#showLabel();
    }, JD_APPLY_DELAY);
  }

  // A map preview's misses and cuts are synthetic: nothing to highlight.
  setPreview(on: boolean) {
    this.#run(this.#shell.set_preview(!!on));
  }

  reset(first: boolean) {
    this.#run(this.#shell.new_load(!!first));
    this.#session = false;
    this.#slow = false;
    this.#jdChanged = false;
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    this.view.label = "-";
    this.#speedJd = null;
    this.view.speedAt = null;
  }

  sessionStarted() {
    this.#session = true;
    this.#shell.set_session(true);
    const info = this.#player.jump_info(0);
    if (!info.length) return;
    const [jd, defaultJd, , njsEvents] = info;
    this.#defaultJd = defaultJd;
    this.#njsEvents = njsEvents > 0;
    this.view.value = jd;
    this.#shell.set_slider(jd);
    this.#showLabel();
    this.view.defaultAt = jdPercent(defaultJd);
    this.view.defaultText = defaultJd.toFixed(2);
  }

  #showLabel() {
    const info = this.#player.jump_info(0);
    if (!info.length) return;
    const [jd, , recorded, , override] = info;
    const type = this.#settings.get("noteJumpType");
    const set =
      override > 0
        ? override
        : type === "replay"
          ? recorded > 0
            ? recorded
            : null
          : jd;
    this.view.label = set !== null ? set.toFixed(2) : "-";
    if (type !== "distance") {
      this.view.value = jd;
      this.#shell.set_slider(jd);
    }
  }

  update(time: number, now: number) {
    if (!this.#session || !this.#njsEvents || now - this.#speedAt < 100) return;
    this.#speedAt = now;
    const jd = this.#player.jump_info(time)[0];
    if (
      jd === undefined ||
      (this.#speedJd !== null && Math.abs(jd - this.#speedJd) < 0.005)
    )
      return;
    this.#speedJd = jd;
    this.view.speedAt = jdPercent(jd);
    this.view.speedText = jd.toFixed(2);
  }

  urlParam(): string | null {
    if (this.#jdChanged) return this.view.label;
    return new URLSearchParams(location.search).get("jd") || null;
  }
}
