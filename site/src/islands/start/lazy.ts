// The start page callable at once: the island is imported at startup when the head shows it (html.startEarly), else at
// the first show(); calls made meanwhile apply in order.
import type {
  StartActions,
  StartPage,
  StartServices,
} from "./start-page.svelte.ts";

type Island = typeof import("./mount.ts");
type Call = "show" | "hide" | "showLocal";

export class LazyStartPage {
  // the hydrated island's controller
  page: StartPage | null = null;
  readonly #target: HTMLElement;
  readonly #actions: StartActions;
  readonly #services: StartServices;
  readonly #load: () => Promise<Island>;
  readonly #calls: Call[] = [];
  #shown = false;
  #loading: Promise<void> | null = null;

  constructor(
    target: HTMLElement,
    actions: StartActions,
    services: StartServices,
    load: () => Promise<Island> = () => import("./mount.ts"),
  ) {
    this.#target = target;
    this.#actions = actions;
    this.#services = services;
    this.#load = load;
    if (document.documentElement.classList.contains("startEarly"))
      this.#loadIsland();
  }

  get visible(): boolean {
    return this.page ? this.page.visible : this.#shown;
  }

  show() {
    if (this.page) return this.page.show();
    this.#shown = true;
    document.body.classList.add("startShown");
    this.#queue("show");
  }

  hide() {
    if (this.page) return this.page.hide();
    this.#shown = false;
    document.documentElement.classList.remove("startEarly");
    document.body.classList.remove("startShown");
    if (this.#loading) this.#calls.push("hide");
  }

  showLocal() {
    if (this.page) return this.page.showLocal();
    this.#queue("showLocal");
  }

  #queue(call: Call) {
    this.#calls.push(call);
    this.#loadIsland();
  }

  #loadIsland() {
    this.#loading ??= this.#load().then(({ mountStartPage }) => {
      const page = mountStartPage(this.#target, this.#actions, this.#services);
      this.page = page;
      for (const call of this.#calls.splice(0)) page[call]();
    });
  }
}
