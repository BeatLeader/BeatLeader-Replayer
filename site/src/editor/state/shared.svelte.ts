import { readJson, writeJson } from "../storage.ts";
import type { ClipboardPart, Kind, Obj } from "./model.ts";

const CLIPBOARD_KEY = "bsrEditor.clipboard";
const PRESETS_KEY = "bsrEditor.presets";

// localStorage: every editor tab of the site shares them
export class Shared {
  #clipboard = $state.raw<ClipboardPart[]>(readJson(CLIPBOARD_KEY, []));
  #presets = $state.raw<Partial<Record<Kind, Obj[]>>>(
    readJson(PRESETS_KEY, {}),
  );

  constructor() {
    addEventListener("storage", (e) => {
      if (e.key === CLIPBOARD_KEY)
        this.#clipboard = readJson(CLIPBOARD_KEY, []);
      else if (e.key === PRESETS_KEY) this.#presets = readJson(PRESETS_KEY, {});
    });
  }

  get clipboard() {
    return this.#clipboard;
  }
  set clipboard(parts: ClipboardPart[]) {
    this.#clipboard = parts;
    writeJson(CLIPBOARD_KEY, parts);
  }

  get presets() {
    return this.#presets;
  }

  savePreset(kind: Kind, boxes: Obj[]) {
    this.#presets = { ...this.#presets, [kind]: boxes };
    writeJson(PRESETS_KEY, this.#presets);
  }
}
