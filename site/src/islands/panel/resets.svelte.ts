// The rows' and sections' resets to the defaults, with an Undo toast for a section's.
import { pickOption } from "#lib/controls.ts";
import type { Control, RowModel } from "./model.ts";
import type { Header } from "./panel.ts";
import type { PanelServices } from "./panel-types.ts";
import type { SettingsPanel } from "./settings-panel.svelte.ts";

const TOAST_MS = 8000;

interface Toast {
  text: string;
  undo: () => void;
}

function fire(el: Element, ...types: string[]) {
  for (const type of types)
    el.dispatchEvent(new Event(type, { bubbles: true }));
}

export class Resets {
  toast = $state.raw<Toast | null>(null);
  toastShown = $state(false);
  readonly #panel: SettingsPanel;
  readonly #services: () => PanelServices;
  #toastTimer = 0;

  constructor(panel: SettingsPanel, services: () => PanelServices) {
    this.#panel = panel;
    this.#services = services;
  }

  #settingControls(controls: Control[]): Control[] {
    const { defaults } = this.#services();
    return controls.filter((control) => control.key in defaults);
  }

  rowControls(row: RowModel): Control[] {
    return this.#panel.mounted ? this.#settingControls(row.controls) : [];
  }

  sectionControls(header: Header): Control[] {
    return this.#panel.mounted
      ? this.#settingControls(this.#panel.model.sections.get(header) ?? [])
      : [];
  }

  rowChanged(row: RowModel): boolean {
    return this.rowControls(row).some((control) =>
      this.#panel.changed(control.key),
    );
  }

  // rows locked by a map's settings request don't count
  sectionChanged(header: Header): boolean {
    return this.sectionControls(header).some(
      (control) => this.#panel.changed(control.key) && !this.#disabled(control),
    );
  }

  // held or unsupported here, else disabled by another script (one the panel locked counts as it now is)
  #disabled(control: Control): boolean {
    const panel = this.#panel;
    if (
      control.row &&
      (panel.held(control.row) || panel.isUnsupported(control.row))
    )
      return true;
    const el = panel.controlElement(control);
    return !!el && el.disabled && !panel.lockedHere(el);
  }

  title(row: RowModel): string | undefined {
    if (!this.rowChanged(row)) return undefined;
    return (
      "Reset to default (" +
      this.rowControls(row)
        .map((control) => this.#describe(control))
        .join(", ") +
      ")"
    );
  }

  #describe(control: Control): string {
    const value = this.#services().defaults[control.key];
    const el = this.#panel.controlElement(control);
    if (el?.type === "checkbox") return value ? "on" : "off";
    if (el?.tagName === "SELECT") {
      const option = [...(el as unknown as HTMLSelectElement).options].find(
        (option) => option.value === String(value),
      );
      return option ? option.textContent : String(value);
    }
    if (control.key === "volumeMixed") return value ? "Mixer" : "Simple";
    // a hidden input (the Notes tab's gradients) names its default
    if (el?.type === "hidden" && el.dataset.defaultName)
      return el.dataset.defaultName;
    return String(value);
  }

  resetRow(event: MouseEvent, row: RowModel) {
    event.stopPropagation();
    this.#apply(this.rowControls(row));
  }

  resetSection(header: Header) {
    this.#apply(this.sectionControls(header), header.header);
  }

  // a slider's double-click
  resetRange(event: MouseEvent) {
    const el = (event.target as Element).closest<HTMLInputElement>(
      "input[type=range]",
    );
    const row = el?.id ? this.#panel.model.bound.get(el.id) : undefined;
    if (!el || !row || el.disabled || el.dataset.key) return;
    const control = row.controls.find((control) => control.key === el.id);
    if (control) this.#apply(this.#settingControls([control]));
  }

  // Sets each control as the user would (through its own events), selects last: a preset select re-applies what it
  // stands for.
  #apply(controls: Control[], title: string | null = null) {
    const { settings, defaults } = this.#services();
    const todo = controls.flatMap((control) => {
      const el = this.#panel.controlElement(control);
      return el && this.#panel.changed(control.key) && !el.disabled
        ? [{ control, el }]
        : [];
    });
    if (!todo.length) return;
    const before = todo.map(({ control, el }) => ({
      control,
      el,
      value: settings.get(control.key),
    }));
    const order = [...todo].sort(
      (a, b) =>
        Number(a.el.tagName === "SELECT") - Number(b.el.tagName === "SELECT"),
    );
    for (const { control, el } of order)
      this.#set(control, el, defaults[control.key]);
    if (title) {
      const count = `${todo.length} setting${todo.length > 1 ? "s" : ""}`;
      this.#notify(`"${title}" back to its defaults (${count}).`, () => {
        for (const { control, el, value } of before)
          this.#set(control, el, value);
      });
    }
  }

  #set(control: Control, el: HTMLInputElement, value: unknown) {
    if (control.key === "volumeMixed") {
      el.querySelector<HTMLButtonElement>(
        `button[data-mixed="${!!value}"]`,
      )?.click();
    } else if (el.type === "checkbox") {
      if (el.checked === !!value) return;
      el.checked = !!value;
      fire(el, "input", "change");
    } else if (el.tagName === "SELECT") {
      pickOption(el as unknown as HTMLSelectElement, String(value));
    } else {
      el.value = String(value);
      fire(el, "input", "change");
    }
  }

  #notify(text: string, undo: () => void) {
    this.toast = { text, undo };
    this.toastShown = true;
    clearTimeout(this.#toastTimer);
    this.#toastTimer = window.setTimeout(
      () => (this.toastShown = false),
      TOAST_MS,
    );
  }

  undo() {
    this.toast?.undo();
    this.toastShown = false;
  }
}
