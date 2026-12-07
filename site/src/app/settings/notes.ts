// The Notes tab: note scale and the miss / bad cut / 115 highlights' paints (off, a color or a gradient).
import { asIs, type Reactive } from "../library/custom-levels.ts";
import {
  gradient_css,
  gradient_label,
  gradient_preset,
  gradient_presets,
  gradient_stop_limits,
  gradient_stops,
} from "../pkg/bsr_web.js";

export interface NoteSettings {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  sync(key?: string | null): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

export interface NotesView {
  editing: string | null;
}

export class NoteStyle {
  readonly view: NotesView;
  readonly presets: [string, string, string][] = JSON.parse(gradient_presets());
  readonly minStops: number;
  readonly maxStops: number;
  readonly #settings: NoteSettings;

  constructor(settings: NoteSettings, reactive: Reactive = asIs) {
    this.#settings = settings;
    this.view = reactive({ editing: null });
    [this.minStops, this.maxStops] = gradient_stop_limits();
    settings.onChange(() => {
      if (this.view.editing && settings.get(this.view.editing) !== "gradient")
        this.close();
    });
  }

  stops(text: string): string[] {
    return JSON.parse(gradient_stops(text));
  }

  presetOf(stops: string[]): string {
    return gradient_preset(JSON.stringify(stops));
  }

  name(text: string): string {
    return gradient_label(text);
  }

  css(stops: string[]): string {
    return gradient_css(JSON.stringify(stops));
  }

  input(key: string, value: string) {
    this.#settings.settings[key] = value;
    this.#settings.sync(key);
  }

  toggle(key: string) {
    this.view.editing = this.view.editing === key ? null : key;
  }

  close() {
    this.view.editing = null;
  }
}
