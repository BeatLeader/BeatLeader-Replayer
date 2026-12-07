import {
  EffectsButton,
  type EffectsState,
  type EnvironmentEffects,
} from "../../../app/map-view/map-view.ts";

interface EffectsSettings {
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  // 'page' or 'map' when another layer holds the key
  holder(key: string): string | null;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
  onLayers(listener: () => void): void;
}

// The map view's All effects / No effects button in the bar (environmentEffects 'all' | 'strobeFilter' | 'none').
export class EffectsToggle {
  state = $state.raw<EffectsState | null>(null);
  shown = $state(false);
  readonly #button = new EffectsButton();
  readonly #settings: EffectsSettings;
  readonly #openSettings: () => void;

  constructor(settings: EffectsSettings, openSettings: () => void) {
    this.#settings = settings;
    this.#openSettings = openSettings;
    settings.onChange(
      (_, key) =>
        (key === null || key === "environmentEffects") && this.#render(),
    );
    settings.onLayers(() => this.#render());
    this.#render();
  }

  show(on: boolean) {
    this.shown = on;
  }

  click() {
    const next = this.state?.next;
    if (next === null || next === undefined) this.#openSettings();
    else
      this.#settings.set(
        "environmentEffects",
        next satisfies EnvironmentEffects,
      );
  }

  #render() {
    this.state = this.#button.state(
      this.#settings.get("environmentEffects"),
      this.#settings.holder("environmentEffects") === "map",
    );
  }
}
