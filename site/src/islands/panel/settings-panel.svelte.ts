// The settings panel's tabs and panes: each input bound to the settings store, the conditional rows, a map's marks.
import { flushSync } from "svelte";
import { stepSelect } from "#lib/controls.ts";
import { CameraPeek } from "./camera-peek.svelte.ts";
import {
  PanelModel,
  selectorOf,
  type Condition,
  type Control,
  type RowModel,
} from "./model.ts";
import {
  panel as data,
  type Group,
  type Header,
  type Option,
  type RowBase,
  type Select,
  type Special,
  type Tab,
} from "./panel.ts";
import {
  isLoadTab,
  type GroupView,
  type HintState,
  type LoadTab,
  type Mark,
  type PanelServices,
} from "./panel-types.ts";
import { Resets } from "./resets.svelte.ts";
import { findHits, type SearchHits } from "./search.ts";
import type { PanelViews } from "./views.ts";

const PITCH_KEYS = new Set(["pitchCompensation", "pitchCompensationTreshold"]);
const TRAIL_TYPE = "trailType";
// a wheel step faster than this after the last is dropped
const STEPPER_WHEEL_MS = 90;

// Ranges store strings ("20"), the defaults numbers; colors compare in any case.
function normalized(value: unknown): string {
  if (typeof value === "string") {
    if (/^#[0-9a-f]{6}$/i.test(value)) return value.toLowerCase();
    if (value.trim() !== "" && isFinite(Number(value)))
      return String(Number(value));
    return value;
  }
  return typeof value === "object" ? JSON.stringify(value) : String(value);
}

// The row's only control when it is a switch (a checkbox in label.switch), else null.
function rowSwitch(row: Element): HTMLInputElement | null {
  const controls = [
    ...row.querySelectorAll<HTMLInputElement>(
      "input, select, textarea, button",
    ),
  ].filter((el) => !el.classList.contains("rowReset"));
  if (controls.length !== 1) return null;
  const control = controls[0];
  return control.type === "checkbox" && control.closest(".switch")
    ? control
    : null;
}

// Safari hides pitch compensation: its <audio> ignores playbackRate once routed through Web Audio.
function isSafari(): boolean {
  const userAgent = navigator.userAgent.toLowerCase();
  return userAgent.includes("safari") && !userAgent.includes("chrome");
}

export class SettingsPanel {
  readonly model = new PanelModel(data.tabs);
  readonly tabs: Tab[] = data.tabs;
  readonly resets: Resets;
  readonly cameraPeek: CameraPeek;
  // false on the server and until the island starts: the markup is the first paint's
  mounted = $state(false);
  tab = $state(data.tabs.find((tab) => tab.active)?.id ?? "");
  hiddenTabs = $state<Record<string, boolean>>(
    Object.fromEntries(data.tabs.map((tab) => [tab.id, !!tab.hidden])),
  );
  subTabs = $state<Record<string, string>>({});
  // the map preview plays in Zen Mode
  zen = $state(false);
  // elements a page script shows or hides by id (the replay's custom data rows), or marks with classes
  shown = $state<Record<string, boolean>>({});
  classes = $state<Record<string, Record<string, boolean>>>({});
  optionTexts = $state<Record<string, string>>({});
  rowTitles = $state<Record<string, string>>({});
  hints = $state<Record<string, HintState>>({});
  marks = $state.raw<Mark[]>([]);
  content: HTMLElement | undefined;
  tabButtons = $state<Record<string, HTMLButtonElement>>({});
  search = $state("");

  readonly #services: PanelServices | null;
  readonly #subTabNames: Record<string, string[]>;
  readonly #rowElements = new Map<RowModel, HTMLElement>();
  readonly #rowsByElement = new WeakMap<Element, RowModel>();
  // the controls the panel disabled
  readonly #locked = new WeakSet<Element>();
  // bumped by every settings change: the inputs and resets read the store again
  #version = $state(0);
  #safari = false;
  #container: HTMLElement | null = null;
  #pendingLoadTabs: Partial<Record<LoadTab, boolean>> = {};
  #scroll: Record<string, number> = {};
  #pickedSubTabs = new Set<string>();
  #wheelAt = 0;
  #tabBeforeSearch: string | null = null;
  #hits = $derived.by((): SearchHits | null => {
    if (!this.mounted) return null;
    const { isSearch, searchMatches } = this.#use();
    const query = this.search;
    if (!isSearch(query)) return null;
    return findHits(this.tabs, (text) => searchMatches(query, text));
  });

  constructor(services: PanelServices | null = null) {
    this.#services = services;
    this.resets = new Resets(this, () => this.#use());
    this.cameraPeek = new CameraPeek(
      (el) => this.#rowsByElement.get(el),
      (key) => this.#use().settings.get(key),
    );
    this.#subTabNames = this.model.subTabs(data.tabs);
    this.subTabs = Object.fromEntries(
      Object.entries(this.#subTabNames).map(([tab, subs]) => [tab, subs[0]]),
    );
  }

  // The browser's state over the first paint's: the saved tab, the store's values and the page's conditions.
  start(host: HTMLElement) {
    const { settings } = this.#use();
    this.#container = host.closest("#settingsContainer");
    this.#safari = isSafari();
    if (this.#hasPane("rendering"))
      this.hiddenTabs.rendering = !this.views.render;
    const tab = settings.get("settingsTab");
    if (typeof tab === "string" && isLoadTab(tab))
      this.#pendingLoadTabs[tab] = true;
    else if (
      typeof tab === "string" &&
      this.tabs.some((t) => t.id === tab) &&
      !this.hiddenTabs[tab]
    )
      this.showTab(tab);
    settings.onChange((_, key) => {
      this.#version++;
      if (
        key &&
        /^orthographic(Back|Right|Top)Enabled$/.test(key) &&
        !this.cameraPeek.peek
      )
        this.cameraPeek.frame = null;
    });
    settings.onLayers(() => this.#version++);
    this.mounted = true;
    $effect.root(() => {
      $effect(() => {
        const peeking = !!this.cameraPeek.peek;
        this.#container?.classList.toggle("peek", peeking);
        // the bar too: it covers the Back and Top views' lower part
        document.body.classList.toggle("peeking", peeking);
      });
    });
  }

  get open(): boolean {
    return !!this.#container?.classList.contains("settingsActive");
  }

  // none on the server
  get views(): PanelViews {
    return this.#services?.views ?? {};
  }

  // ---- values

  value(key: string): unknown {
    void this.#version;
    return this.#services?.settings.get(key);
  }

  // none on the server
  defaultValue(key: string): unknown {
    return this.#services?.defaults[key];
  }

  // as an input shows it
  text(key: string): string {
    return String(this.value(key));
  }

  // The value an input shows before hydration: the wasm defaults (client) or empty (server); the panel is hidden until the island is in, and hydration replaces the values at once.
  initial(key: string): string {
    if (this.mounted) return this.text(key);
    return this.#services
      ? String(this.#services.defaults[key] ?? "")
      : "";
  }

  // A bound input's change, as the user made it (capture: the store has it before the page's own listeners run).
  write(event: Event) {
    const input = event.target as HTMLInputElement;
    const row = input.id ? this.model.bound.get(input.id) : undefined;
    if (!row || !row.bound || !this.#rowElements.get(row)?.contains(input))
      return;
    const { key, kind } = row.bound;
    const { settings } = this.#use();
    if (event.type === "input" && kind === "checkbox")
      settings.set(key, input.checked);
    else if (event.type === "input" && kind === "range")
      settings.set(key, input.value);
    else if (event.type === "change" && kind === "select" && key === TRAIL_TYPE)
      for (const [k, value] of this.#use().trails.pick(this.#get, input.value))
        settings.set(k, value);
    else if (event.type === "change" && kind === "select")
      settings.set(key, input.value);
  }

  readonly #get = (key: string) => this.value(key);

  #trailRow() {
    return this.#use().trails.typeRow(this.#get);
  }

  selectOptions(item: Select): Option[] {
    if (!this.mounted || item.select !== TRAIL_TYPE) return item.options;
    const { options } = this.#trailRow();
    return options.length ? options : item.options;
  }

  // A range's value typed: stored as the range stores its own.
  enter(key: string, value: number) {
    this.#use().settings.set(key, String(value));
  }

  // A select shows its setting's value as settings.ts showed it (a value no option has selects none).
  selectValue(key: string) {
    return (select: HTMLSelectElement) => {
      if (!this.mounted) return;
      select.value =
        key === TRAIL_TYPE ? this.#trailRow().value : this.text(key);
    };
  }

  rangeUnit(key: string): string {
    return this.mounted ? this.#use().rangeUnit(key) : "";
  }

  optionText(key: string, value: string, text: string): string {
    return this.optionTexts[key + "\n" + value] ?? text;
  }

  // Compares the value a change of the control would write: the page's when the page holds the key, else the user's.
  changed(key: string): boolean {
    void this.#version;
    const { settings, defaults } = this.#use();
    const value =
      settings.holder(key) === "page"
        ? settings.get(key)
        : settings.userValue(key);
    return normalized(value) !== normalized(defaults[key]);
  }

  controlKeys(control: Control): string[] {
    return control.key === TRAIL_TYPE ? this.#trailRow().keys : [control.key];
  }

  controlChanged(control: Control): boolean {
    return this.controlKeys(control).some((key) => this.changed(key));
  }

  controlDefault(control: Control): unknown {
    const reset = control.key === TRAIL_TYPE ? this.#trailRow().reset : null;
    return reset ?? this.#use().defaults[control.key];
  }

  // ---- rows

  row(item: RowBase): RowModel {
    return this.model.row(item);
  }

  // the rows a special renders
  specialRows(item: Special): RowBase[] {
    const rows = this.model.specialRows.get(item);
    if (!rows)
      throw new Error("settings panel: a special of no rows: " + item.special);
    return rows;
  }

  attachRow(row: RowModel) {
    return (el: HTMLElement) => {
      this.#rowElements.set(row, el);
      this.#rowsByElement.set(el, row);
      return () => {
        this.#rowElements.delete(row);
      };
    };
  }

  controlElement(control: Control): HTMLInputElement | null {
    const root = control.row
      ? this.#rowElements.get(control.row)
      : this.content;
    return root?.querySelector<HTMLInputElement>(selectorOf(control)) ?? null;
  }

  shows(condition: Condition): boolean {
    const trails = () => this.#use().trails.rows(this.#get);
    switch (condition) {
      case "zen":
        return this.zen;
      case "uprightOn":
        return !!this.value("forceForwardLookDirection");
      case "uprightOff":
        return !this.value("forceForwardLookDirection");
      case "trailGame":
        return trails().bright;
      case "trailStyled":
        return trails().styled;
      case "trailAny":
        return trails().any;
      case "tdColor":
        return trails().timeDependence;
      case "customSabers":
        return trails().customSabers;
      case "previewStatic":
        return this.value("timelinePreviewLane") !== "animated";
      case "previewSpeed":
        return (
          this.shows("previewStatic") && !this.value("timelinePreviewAccurate")
        );
    }
  }

  hidden(
    item: { hidden?: boolean },
    condition: Condition | null,
  ): boolean | undefined {
    if (!this.mounted || !condition) return item.hidden;
    return !this.shows(condition);
  }

  rowStyle(row: RowModel): string | undefined {
    const { item } = row;
    if (!this.mounted) return item.style;
    if (item.id && item.id in this.shown)
      return this.shown[item.id] ? undefined : "display: none";
    if (this.#safari && row.bound && PITCH_KEYS.has(row.bound.key))
      return "display: none";
    return item.style;
  }

  rowTitle(row: RowModel): string | undefined {
    const { item } = row;
    if (!this.mounted) return item.title;
    const key = row.bound?.key;
    const title = (key && this.rowTitles[key]) ?? item.title;
    const reason = key && this.#use().unsupported[key];
    return reason
      ? `${title ? title + "\n" : ""}Not available yet (needs ${reason})`
      : title;
  }

  rowClasses(row: RowModel): Record<string, boolean> {
    if (!this.mounted) return {};
    const jump = row.item.jump;
    const type = this.value("noteJumpType");
    return {
      on:
        !!jump && (jump === type || (jump === "distance" && type === "replay")),
      changed: this.resets.rowChanged(row),
      peekRow: this.cameraPeek.peek?.row === row,
      unsupported: this.isUnsupported(row),
      mapHeld: this.held(row),
      hlInactive: !!row.category && !this.value(row.category),
    };
  }

  // a highlight row's paint mode (its colour or its gradient swatch shows)
  paintMode(row: RowModel): string | undefined {
    return this.mounted && row.bound
      ? String(this.value(row.bound.key))
      : undefined;
  }

  isUnsupported(row: RowModel): boolean {
    return !!row.bound && row.bound.key in this.#use().unsupported;
  }

  // ---- a map's marks

  rowMarks(row: RowModel): Mark[] {
    if (!this.mounted) return [];
    return this.marks.filter((mark) => {
      if (mark.id !== undefined)
        return row.controls.some((control) => control.id === mark.id);
      if (mark.key !== undefined)
        return row.controls.some(
          (control) => control.id === mark.key || control.dataKey === mark.key,
        );
      return mark.tab === row.tab && mark.sub === row.sub;
    });
  }

  held(row: RowModel): boolean {
    return this.rowMarks(row).some((mark) => mark.lock);
  }

  // The row's controls disabled while it is held (or its setting is unsupported); only those it disabled come back
  // (another script may disable one too).
  lockRow(row: RowModel) {
    return (el: HTMLElement) => {
      if (!this.held(row) && !this.isUnsupported(row)) return;
      const locked = [
        ...el.querySelectorAll<HTMLInputElement>(
          "input, select, button:not(.rowReset)",
        ),
      ].filter((control) => !control.disabled);
      for (const control of locked) {
        control.disabled = true;
        this.#locked.add(control);
      }
      return () => {
        for (const control of locked) {
          control.disabled = false;
          this.#locked.delete(control);
        }
      };
    };
  }

  lockedHere(el: Element): boolean {
    return this.#locked.has(el);
  }

  // ---- the rows' switches, steppers

  // A click anywhere on a switch row toggles it.
  toggleRow(event: MouseEvent) {
    const target = event.target as Element;
    const row = target.closest(".row");
    if (!row || !this.content?.contains(row)) return;
    if (target.closest("input, select, textarea, button, a, label, [tabindex]"))
      return;
    const input = rowSwitch(row);
    if (!input || input.disabled) return;
    input.click();
  }

  step(select: HTMLSelectElement | undefined, direction: number) {
    if (select) stepSelect(select, direction);
  }

  // The wheel steps a stepper only while it has the focus (a panel scroll passing over it changes nothing).
  stepperWheel(select: () => HTMLSelectElement | undefined) {
    return (box: HTMLElement) => {
      const wheel = (event: WheelEvent) => {
        if (!box.contains(document.activeElement) || !event.deltaY) return;
        event.preventDefault();
        const now = performance.now();
        if (now - this.#wheelAt < STEPPER_WHEEL_MS) return;
        this.#wheelAt = now;
        this.step(select(), event.deltaY > 0 ? 1 : -1);
      };
      box.addEventListener("wheel", wheel, { passive: false });
      return () => box.removeEventListener("wheel", wheel);
    };
  }

  // ---- tabs

  tabActive(id: string): boolean {
    return this.tab === id;
  }

  tabHidden(tab: Tab): boolean | undefined {
    if (!this.mounted) return tab.hidden;
    const hits = this.#hits;
    return this.hiddenTabs[tab.id] || (!!hits && !hits.tabs.has(tab.id));
  }

  showTab(name: string) {
    const open = this.open;
    if (open && this.#hasPane(this.tab) && this.content)
      this.#scroll[this.tab] = this.content.scrollTop;
    this.tab = name;
    if (open) this.opened();
  }

  // A tab chosen by the user (its button, a link): the next Cinema or Chroma map or map view does not take it over.
  selectTab(id: string) {
    this.#tabBeforeSearch = null;
    this.showTab(id);
    this.#use().settings.set("settingsTab", id);
    this.#pendingLoadTabs = {};
  }

  goto(id: string) {
    if (this.tabs.some((tab) => tab.id === id) && !this.hiddenTabs[id])
      this.selectTab(id);
  }

  // A tab shown only for some loads: while it is hidden the panel shows Graphics, and the tab opens again when it
  // comes back.
  showLoadTab(id: LoadTab, on: boolean) {
    if (!this.tabs.some((tab) => tab.id === id)) return;
    this.hiddenTabs[id] = !on;
    if (on && this.#pendingLoadTabs[id]) {
      this.#pendingLoadTabs[id] = false;
      this.showTab(id);
    } else if (!on && this.tab === id) {
      this.#pendingLoadTabs[id] = true;
      this.showTab("graphics");
    }
  }

  // The panel opened: the active tab scrolled into the (phone width) tab strip, its own scroll position back.
  opened() {
    flushSync();
    this.tabButtons[this.tab]?.scrollIntoView({
      block: "nearest",
      inline: "nearest",
    });
    if (this.content)
      this.content.scrollTop =
        (this.#hasPane(this.tab) && this.#scroll[this.tab]) || 0;
  }

  // The tabs share one scroll box; each keeps its own position.
  scrolled() {
    if (this.open && this.#hasPane(this.tab) && this.content)
      this.#scroll[this.tab] = this.content.scrollTop;
  }

  #hasPane(id: string): boolean {
    return this.tabs.some((tab) => tab.id === id);
  }

  // ---- the search: the tabs with a match and, unless a tab's label matches, only the matching rows and sections

  setSearch(text: string) {
    this.search = text;
    const back = this.#tabBeforeSearch;
    if (!this.#hits) {
      this.#tabBeforeSearch = null;
      if (back && !this.hiddenTabs[back]) {
        this.showTab(back);
        return;
      }
    } else if (!this.#tabShown(this.tab)) {
      const first = this.tabs.find((tab) => !this.tabHidden(tab));
      if (first) {
        this.#tabBeforeSearch ??= this.tab;
        this.showTab(first.id);
      }
    }
    if (this.content) this.content.scrollTop = 0;
  }

  searchKey(event: KeyboardEvent) {
    if (event.key !== "Escape" || !this.search) return;
    event.preventDefault();
    event.stopPropagation();
    this.setSearch("");
  }

  get searchEmpty(): boolean {
    return !!this.#hits && this.tabs.every((tab) => this.tabHidden(tab));
  }

  searchHides(item: object): boolean {
    return !!this.#hits?.hidden.has(item);
  }

  searchFilters(tab: string): boolean {
    return !!this.#hits?.filtered.has(tab);
  }

  searchFirst(item: Header): boolean {
    return !!this.#hits?.first.has(item);
  }

  #tabShown(id: string): boolean {
    const tab = this.tabs.find((t) => t.id === id);
    return !!tab && !this.tabHidden(tab);
  }

  // A mod's hint shows with its tab (on Cinema / Chroma maps), a group of them while one shows.
  modHidden(mods: string[], initial: boolean | undefined): boolean | undefined {
    if (!this.mounted) return initial;
    return !mods.some((mod) => !this.hiddenTabs[mod]);
  }

  // A group's attributes: the JSON's, and as the page's state changes them: an inner tab's pane shows with its tab, a
  // group of mod hints with one of their tabs, one a page script shows, hides or marks with classes.
  group(item: Group, tab: string): GroupView {
    const text = (value: string | true | undefined) =>
      typeof value === "string" ? value : undefined;
    const { group } = item;
    const id = text(group.id);
    const sub = text(group["data-sub"]);
    const view: GroupView = {
      id,
      class: text(group.class),
      sub,
      hidden: group.hidden === true,
      style: text(group.style),
    };
    if (!this.mounted) return view;
    const mods = item.items.flatMap((child) =>
      "hint" in child && child.mod ? [child.mod] : [],
    );
    if (sub !== undefined) view.hidden = this.subTabs[tab] !== sub;
    else if (mods.length)
      view.hidden = !mods.some((mod) => !this.hiddenTabs[mod]);
    if (this.searchFilters(tab))
      view.hidden =
        (sub === undefined && view.hidden) || this.searchHides(item);
    if (id === undefined) return view;
    if (id in this.shown)
      view.style = this.shown[id] ? undefined : "display: none";
    const classes = Object.entries(this.classes[id] ?? {}).flatMap(
      ([name, on]) => (on ? [name] : []),
    );
    if (classes.length)
      view.class = [view.class, ...classes].filter(Boolean).join(" ");
    return view;
  }

  // ---- inner tabs: a pick stays for the page's life; until then autoSubTab may open one, though not while the tab
  // shows (its content would change under the viewer)

  subTab(tab: string): string | undefined {
    return this.subTabs[tab];
  }

  showSub(tab: string, sub: string, picked = false) {
    if (picked) this.#pickedSubTabs.add(tab);
    const changed = this.subTabs[tab] !== sub;
    this.subTabs[tab] = sub;
    if (changed && this.tab === tab && this.content) this.content.scrollTop = 0;
  }

  // ← / → move between the inner tabs; `buttons`: the strip's, by name
  subKey(
    event: KeyboardEvent,
    tab: string,
    buttons: Record<string, HTMLButtonElement>,
  ) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const subs = this.#subTabNames[tab];
    const at = subs.indexOf(this.subTabs[tab]);
    const next =
      subs[
        (at + (event.key === "ArrowRight" ? 1 : subs.length - 1)) % subs.length
      ];
    this.showSub(tab, next, true);
    buttons[next]?.focus();
  }

  autoSubTab(tab: string, sub: string) {
    const shown = this.tab === tab && this.open;
    if (!this.#pickedSubTabs.has(tab) && this.subTabs[tab] !== sub && !shown)
      this.showSub(tab, sub);
  }

  // ---- the page's state

  setZen(on: boolean) {
    this.zen = on;
  }

  setShown(id: string, on: boolean) {
    this.shown[id] = on;
  }

  setClass(id: string, name: string, on: boolean) {
    this.classes[id] ??= {};
    this.classes[id][name] = on;
  }

  setOptionText(key: string, value: string, text: string) {
    this.optionTexts[key + "\n" + value] = text;
  }

  setRowTitle(key: string, title: string) {
    this.rowTitles[key] = title;
  }

  setHint(id: string, hint: HintState) {
    this.hints[id] = { ...this.hints[id], ...hint };
  }

  // a hint's state a page script set, once the island is in
  hint(id: string | undefined): HintState | undefined {
    return this.mounted && id ? this.hints[id] : undefined;
  }

  setMarks(marks: Mark[]) {
    this.marks = marks;
  }

  #use(): PanelServices {
    if (!this.#services)
      throw new Error("the settings panel runs in the browser only");
    return this.#services;
  }
}
