// The browser's fullscreen where it has one, else the page's own (its controls hide while idle, paused or not).
import {
  fullscreenWay,
  homeScreenHint,
} from "../../../app/chrome/fullscreen.ts";

interface FullscreenHooks {
  changed(on: boolean): void;
  pageChanged(): void;
  // the page's own fullscreen entered on an iPhone, where only a Home Screen app gets the whole screen
  homeScreenHint(): void;
  // right before entering; the function it returns undoes that when the browser refuses
  beforeEnter(): (() => void) | null;
}

export class Fullscreen {
  readonly #way = fullscreenWay(document, document.body);
  readonly #hooks: FullscreenHooks;
  readonly #listeners: ((on: boolean) => void)[] = [];
  readonly #needsHint: boolean;
  #hinted = false;
  #page = false;

  constructor(hooks: FullscreenHooks) {
    this.#hooks = hooks;
    this.#needsHint = homeScreenHint(
      navigator as Navigator & { standalone?: boolean },
      typeof matchMedia === "function" ? (query) => matchMedia(query) : null,
    );
    const events = this.#way.events;
    if (events) document.addEventListener(events.change, () => this.#mark());
    document.addEventListener(
      "keydown",
      (event) =>
        event.key === "Escape" && this.#page && this.setPageFullscreen(false),
    );
  }

  get on(): boolean {
    return !!this.#way.element() || this.#page;
  }

  get page(): boolean {
    return this.#page;
  }

  #mark() {
    const on = this.on;
    this.#hooks.changed(on);
    document.documentElement.classList.toggle("pageFullscreen", this.#page);
    this.#listeners.forEach((listener) => listener(on));
  }

  setPageFullscreen(on: boolean): void {
    if (this.#page === !!on) return;
    this.#page = !!on;
    this.#mark();
    this.#hooks.pageChanged();
    if (on && this.#needsHint && !this.#hinted) {
      this.#hinted = true;
      this.#hooks.homeScreenHint();
    }
  }

  exit(): void {
    if (this.#way.element()) this.#way.exit().catch(() => {});
    else this.setPageFullscreen(false);
  }

  toggle(): void {
    if (this.on) return this.exit();
    const undo = this.#hooks.beforeEnter();
    if (this.#way.kind === "page") this.setPageFullscreen(true);
    else this.#way.request().catch(() => undo && undo());
  }

  onChange(listener: (on: boolean) => void): void {
    this.#listeners.push(listener);
  }
}
