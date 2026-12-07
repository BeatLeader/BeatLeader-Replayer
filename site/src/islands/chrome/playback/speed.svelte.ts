// The replay speed: the base speed, and the speed the song runs at, slowed around the chosen mistakes.
import type {
  SpeedState,
  TimelineGraphData,
} from "../../../app/pkg/bsr_web.js";
import type { ChromeSettings } from "../types.ts";

interface SpeedPreset {
  label: string;
  value: number;
  // the replay's own SS / FS / SF
  modifier: boolean;
  title: string;
  active: boolean;
}

// SpeedState.view(): the presets, the bar's button (a modifier's name at its speed), the popover's label and the title
export interface SpeedView {
  presets: SpeedPreset[];
  button: string;
  label: string;
  title: string;
}

interface SpeedActions {
  setSpeed(rate: number): void;
  currentTime(): number;
}

export interface ReplaySpeedInfo {
  speed?: number;
  modifiers?: string;
}

export class Speed {
  base = $state(1);
  // the effective speed while in a mistake's window, else ''
  effective = $state("");
  view = $state<SpeedView>({ presets: [], button: "", label: "", title: "" });

  get presets(): SpeedPreset[] {
    return this.view.presets;
  }

  get buttonLabel(): string {
    return this.view.button;
  }

  get label(): string {
    return this.view.label;
  }

  get title(): string {
    return this.view.title;
  }

  readonly #settings: ChromeSettings;
  readonly #actions: SpeedActions;
  readonly #shell: SpeedState | null;

  // `shell` null: `view` only (the server's)
  constructor(
    settings: ChromeSettings,
    actions: SpeedActions,
    shell: SpeedState | null,
    view: SpeedView | null = null,
  ) {
    this.#settings = settings;
    this.#actions = actions;
    this.#shell = shell;
    if (shell) shell.set_settings(this.#slowMoSettings());
    this.view = view ?? this.#shellView();
  }

  #shellView(): SpeedView {
    return JSON.parse(this.#shell!.view());
  }

  #changed() {
    this.base = this.#shell!.base;
    this.view = this.#shellView();
  }

  #slowMoSettings(): string {
    const values = this.#settings.settings;
    return JSON.stringify(
      Object.fromEntries(
        this.#shell!.setting_keys().map((key) => [key, values[key]]),
      ),
    );
  }

  set(value: number | string): void {
    this.#actions.setSpeed(
      this.#shell!.set(String(value), this.#actions.currentTime()),
    );
    this.#changed();
  }

  // the wheel over a slider (0.01) or the bar's button (0.05)
  wheel(from: number, up: boolean, step: number): void {
    this.set(this.#shell!.wheeled(from, up, step));
  }

  reset(): void {
    this.#shell!.reset();
    this.#changed();
  }

  // Without ?speed: the replay's own speed (info.speed, else its SS / FS / SF modifier's, marked among the presets).
  setReplaySpeed(info: ReplaySpeedInfo, fromUrl: boolean): void {
    const speed = this.#shell!.replay(
      info.speed,
      info.modifiers || "",
      fromUrl,
    );
    if (speed !== undefined) this.set(speed);
  }

  // the settings or the timeline changed: the windows around the chosen mistakes
  computeMissWindows(data: TimelineGraphData | null): void {
    const shell = this.#shell!;
    shell.set_settings(this.#slowMoSettings());
    if (data) shell.set_markers(data);
    else shell.clear_markers();
  }

  effectiveSpeed(): number {
    return this.#shell!.effective_speed(this.#actions.currentTime());
  }

  update(t: number): void {
    const shell = this.#shell!;
    const speed = shell.update(t, this.#actions.currentTime());
    if (speed !== undefined) this.#actions.setSpeed(speed);
    const label = shell.effective;
    if (label !== this.effective) this.effective = label;
  }
}
