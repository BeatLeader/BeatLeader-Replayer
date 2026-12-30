// The settings panel callable at once: the island loads at the first opening; the calls made meanwhile apply in order.
import { OBJECT_KINDS } from "../../app/load/query.ts";
import {
  defaults,
  isSettingsQuery,
  rangeUnit,
  settingsSearchMatches,
  UNSUPPORTED,
} from "../../app/settings/settings.ts";
import { trailRules } from "../../app/settings/trails.ts";
import type { IconPaths } from "#lib/icons.ts";
import type {
  HintState,
  LoadTab,
  Mark,
  PanelServices,
  SettingsStore,
} from "./panel-types.ts";
import type { SettingsPanel } from "./settings-panel.svelte.ts";
import type { PanelViews } from "./views.ts";

type Island = typeof import("./mount.ts");
type Method =
  | "showTab"
  | "showLoadTab"
  | "autoSubTab"
  | "setZen"
  | "setShown"
  | "setClass"
  | "setOptionText"
  | "setRowTitle"
  | "setHint"
  | "setMarks";
type Call = [Method, unknown[]];

export class LazySettingsPanel {
  // the page's states the specials draw (./views.ts), registered before the island is in
  readonly views: PanelViews = {};
  // the hydrated island's controller
  page: SettingsPanel | null = null;
  readonly #target: Element;
  readonly #services: PanelServices;
  readonly #load: () => Promise<Island>;
  #loading: Promise<void> | null = null;
  readonly #calls: Call[] = [];
  readonly #states = new Map<string, Call>();
  // setOptionText's, by key and value
  readonly #optionTexts: Record<string, string> = {};

  // target: #settingsContainer .tab-container
  constructor(
    target: Element,
    settings: SettingsStore,
    icons: IconPaths,
    load: () => Promise<Island> = () => import("./mount.ts"),
  ) {
    this.#target = target;
    this.#services = {
      settings,
      // the object switches are page values, shown by default
      defaults: {
        ...defaults(),
        ...Object.fromEntries(
          OBJECT_KINDS.map(([, key]) => [String(key), true]),
        ),
      },
      unsupported: UNSUPPORTED,
      rangeUnit,
      isSearch: isSettingsQuery,
      searchMatches: settingsSearchMatches,
      trails: trailRules,
      views: this.views,
      icons,
    };
    this.#load = load;
  }

  // Resolves once the island is in.
  load(): Promise<void> {
    this.#loading ??= this.#load().then(({ mountSettingsPanel }) => {
      const page = mountSettingsPanel(
        this.#target as HTMLElement,
        this.#services,
      );
      this.page = page;
      for (const call of this.#calls.splice(0)) this.#apply(page, call);
      for (const call of this.#states.values()) this.#apply(page, call);
      this.#states.clear();
    });
    return this.#loading;
  }

  showTab(name: string) {
    this.#call("showTab", name);
  }

  // the cinema, chroma and map view tabs show only for the loads they apply to
  showLoadTab(tab: LoadTab, on: boolean) {
    this.#call("showLoadTab", tab, on);
  }

  // the chrome: the panel opened (the island is in)
  opened() {
    this.page!.opened();
  }

  autoSubTab(tab: string, sub: string) {
    this.#state(`autoSubTab ${tab}`, "autoSubTab", tab, sub);
  }

  setZen(on: boolean) {
    this.#state("setZen", "setZen", on);
  }

  // an element a page script shows or hides (the replay's custom data rows)
  setShown(id: string, on: boolean) {
    this.#state(`setShown ${id}`, "setShown", id, on);
  }

  setClass(id: string, name: string, on: boolean) {
    this.#state(`setClass ${id} ${name}`, "setClass", id, name, on);
  }

  setOptionText(key: string, value: string, text: string) {
    this.#optionTexts[key + "\n" + value] = text;
    this.#state(
      `setOptionText ${key} ${value}`,
      "setOptionText",
      key,
      value,
      text,
    );
  }

  // an option's text as the page changed it, else `text`
  optionText(key: string, value: string, text: string): string {
    return this.#optionTexts[key + "\n" + value] ?? text;
  }

  setRowTitle(key: string, title: string) {
    this.#state(`setRowTitle ${key}`, "setRowTitle", key, title);
  }

  // a hint's {text, hidden} (by its id); fields left out stay
  setHint(id: string, hint: HintState) {
    if (this.page) this.page.setHint(id, hint);
    else
      this.#states.set(`setHint ${id}`, [
        "setHint",
        [
          id,
          {
            ...(this.#states.get(`setHint ${id}`)?.[1][1] as
              HintState | undefined),
            ...hint,
          },
        ],
      ]);
  }

  setMarks(marks: Mark[]) {
    this.#state("setMarks", "setMarks", marks);
  }

  #apply(page: SettingsPanel, [name, args]: Call) {
    (page[name] as (...args: unknown[]) => void).apply(page, args);
  }

  #call(name: Method, ...args: unknown[]) {
    if (this.page) this.#apply(this.page, [name, args]);
    else this.#calls.push([name, args]);
  }

  #state(id: string, name: Method, ...args: unknown[]) {
    if (this.page) this.#apply(this.page, [name, args]);
    else this.#states.set(id, [name, args]);
  }
}
