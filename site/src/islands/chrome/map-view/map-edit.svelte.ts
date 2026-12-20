import type { ChromeView } from "../view.svelte.ts";

interface MapEditActions {
  href(): string | null;
  edit(): void;
  prefetch(): void;
}

const EDITOR = "editor";

export class MapEdit {
  shown = $state(false);
  href = $state(EDITOR);
  readonly #actions: MapEditActions;

  constructor(ui: ChromeView, actions: MapEditActions) {
    this.#actions = actions;
    ui.mapEdit = this;
  }

  show(on: boolean) {
    this.shown = on;
  }

  refresh() {
    this.href = this.#actions.href() ?? EDITOR;
    this.#actions.prefetch();
  }

  click(event: MouseEvent) {
    if (
      event.button ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.altKey
    )
      return;
    event.preventDefault();
    this.#actions.edit();
  }
}
