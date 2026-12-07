// The Colors tab: the game's color override, the JS player's own colors and the replay player's BeatLeader profile scheme.
import { asIs, type Reactive } from "../library/custom-levels.ts";
import { currentUser, fetchWithLogin, getApiUrl } from "../net/net.ts";
import {
  bright_color,
  colors_reset,
  profile_keys,
  profile_role,
  profile_unset_color,
  scheme_keys,
  type ViewerSettings as Shell,
} from "../pkg/bsr_web.js";

const SAVE_DELAY = 1000;
const PRESETS_URL = "assets/color-schemes.json";

const SHOWN_KEYS = [
  "redBGColor",
  "blueBGColor",
  "bombColor",
  "backgroundColor",
  "colorOverride",
  "colorOverrideType",
  "colorPreset",
  "applyPlayerSettings",
];

export interface ColorSettings {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  sync(key?: string | null): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

export interface ColorsPanel {
  setClass(id: string, name: string, on: boolean): void;
  setHint(id: string, hint: { text?: string; hidden?: boolean }): void;
}

export type PresetOption = [string, string, string];

export interface ColorsView {
  keys: string[];
  profile: (string | null)[];
  unset: string[];
  presets: PresetOption[];
  preset: string;
  resetShown: boolean;
}

interface Preset {
  id: string;
  name: string;
  also?: string[];
  [key: string]: unknown;
}

interface ReplayPlayer {
  id: string | number;
  profileSettings?: Record<string, unknown> | null;
}

// the server's role gate for profile colors (and the selected hit score config)
export const hasProfileRole = (role: unknown): boolean =>
  profile_role(String(role || ""));

let keys: { profile: string[]; scheme: string[] } | null = null;

function colorKeys(): { profile: string[]; scheme: string[] } {
  return (keys ??= {
    profile: JSON.parse(profile_keys()),
    scheme: JSON.parse(scheme_keys()),
  });
}

export class Colors {
  readonly view: ColorsView;
  readonly #headless: boolean;
  readonly #shell: Shell;
  readonly #settings: ColorSettings;
  readonly #run: (result: string) => void;
  readonly #panel: ColorsPanel | null;
  #replayPlayerId: string | null = null;
  #currentPlayerId: string | null = null;
  #saves: Record<string, ReturnType<typeof setTimeout>> = {};
  #presets: Preset[] | null = null;
  #presetsLoading: Promise<void> | null = null;
  patchUser = (query: string) =>
    fetchWithLogin(`${getApiUrl()}/user?${query}`, { method: "PATCH" });

  constructor(
    shell: Shell,
    settings: ColorSettings,
    run: (result: string) => void,
    {
      headless = false,
      panel = null,
      reactive = asIs,
    }: {
      headless?: boolean;
      panel?: ColorsPanel | null;
      reactive?: Reactive;
    } = {},
  ) {
    this.#shell = shell;
    this.#settings = settings;
    this.#run = run;
    this.#panel = panel;
    this.#headless = headless;
    const presets: PresetOption[] = [["custom", "Custom", ""]];
    if (headless) {
      this.view = {
        keys: [],
        profile: [],
        unset: [],
        presets,
        preset: "custom",
        resetShown: false,
      };
      return;
    }
    const keys = colorKeys().profile;
    this.view = reactive({
      keys,
      profile: [],
      unset: keys.map((_, i) => profile_unset_color(i)),
      presets,
      preset: "custom",
      resetShown: false,
    });
    currentUser().then(
      (data: { player?: { id: string; role?: string } } | null) => {
        if (data && data.player && hasProfileRole(data.player.role))
          this.#currentPlayerId = data.player.id;
        this.#refreshProfile();
      },
    );
    settings.onChange((_, key) => {
      if (key === null || key === "applyPlayerSettings") this.#refreshProfile();
      if (
        key === null ||
        colorKeys().scheme.includes(key) ||
        SHOWN_KEYS.includes(key)
      )
        this.#refreshShown();
      if (key === null || key === "colorPreset") this.#refreshPreset();
    });
    this.#refreshPreset();
    this.#refreshProfile();
    this.#refreshShown();
  }

  apply() {
    this.#run(this.#shell.colors());
    this.#refreshShown();
  }

  // Recorded colors are the base scheme; explicit viewer overrides and BeatLeader profile settings still win.
  recordedColors(colors: unknown = null) {
    this.#run(
      this.#shell.recorded_colors(colors ? JSON.stringify(colors) : undefined),
    );
  }

  replayPlayer(p: ReplayPlayer | null) {
    if (!p) {
      this.#replayPlayerId = null;
      this.#run(this.#shell.replay_player(undefined));
    } else {
      if (!p.profileSettings) return;
      this.#run(this.#shell.replay_player(JSON.stringify(p.profileSettings)));
      this.#replayPlayerId = String(p.id);
    }
    this.#refreshProfile();
    this.#refreshShown();
  }

  #own(): boolean {
    return !!(
      this.#currentPlayerId &&
      this.#replayPlayerId &&
      String(this.#currentPlayerId) === String(this.#replayPlayerId)
    );
  }

  #profile(): (string | null)[] {
    return JSON.parse(this.#shell.profile());
  }

  input(key: string, value: string) {
    const s = this.#settings.settings;
    s[key] = value;
    if (key === "redBGColor" || key === "blueBGColor")
      s[key.replace("BG", "BrightBG")] = bright_color(value);
    if (key === "redEventColor" || key === "blueEventColor")
      s[key.replace("Event", "BrightEvent")] = bright_color(value);
    if (colorKeys().scheme.includes(key)) s.colorPreset = "custom";
    this.#settings.sync(key);
    this.#refreshPreset();
  }

  setProfile(index: number, value: string | null) {
    if (value === null && this.#profile()[index] === null) return;
    this.#run(this.#shell.set_profile_color(index, value ?? undefined));
    this.#refreshProfile();
    this.#refreshShown();
    this.#changeColor(colorKeys().profile[index], value ?? "");
  }

  #refreshProfile() {
    const view = this.view;
    if (this.#headless) return;
    view.profile = this.#profile();
    this.#panel?.setClass(
      "profileColors",
      "notApplied",
      !this.#shell.profile_applies(),
    );
    this.#panel?.setHint("profileColorsNote", {
      text: this.#shell.profile_note(this.#own()),
    });
  }

  // Debounced per key (a single timer lost the first of two quick changes). The server does not store pure black.
  #changeColor(key: string, color: string) {
    if (!this.#own()) return;
    if (color && /^#0{6}(0{2})?$/i.test(color)) return;
    clearTimeout(this.#saves[key]);
    this.#saves[key] = setTimeout(() => {
      delete this.#saves[key];
      this.patchUser(`${key}=${encodeURIComponent(color)}`).catch(() => {});
    }, SAVE_DELAY);
  }

  loadPresets() {
    this.#presetsLoading ??= (async () => {
      try {
        const response = await fetch(PRESETS_URL);
        this.#presets = response.ok ? await response.json() : [];
      } catch {
        this.#presets = [];
      }
      this.#refreshPreset();
    })();
  }

  usePreset(id: string) {
    const preset = (this.#presets || []).find((p) => p.id === id);
    if (!preset) return;
    const s = this.#settings.settings;
    colorKeys().scheme.forEach((k) => (s[k] = preset[k]));
    s.redBrightEventColor = bright_color(String(s.redEventColor));
    s.blueBrightEventColor = bright_color(String(s.blueEventColor));
    s.colorPreset = id;
    this.#settings.sync("colorPreset");
  }

  reset() {
    const s = this.#settings.settings;
    Object.assign(s, JSON.parse(colors_reset()));
    this.#profile().forEach((color, i) => {
      if (color === null) return;
      this.#run(this.#shell.set_profile_color(i, undefined));
      this.#changeColor(colorKeys().profile[i], "");
    });
    this.#refreshProfile();
    this.#settings.sync();
  }

  #refreshPreset() {
    const view = this.view;
    if (this.#headless) return;
    const saved = String(this.#settings.get("colorPreset") || "custom");
    const options: PresetOption[] = [["custom", "Custom", ""]];
    if (this.#presets)
      for (const p of this.#presets)
        options.push([
          p.id,
          p.name,
          p.also ? "Also: " + p.also.join(", ") : "",
        ]);
    else if (saved !== "custom")
      options.push([saved, saved === "thefirst" ? "The First" : saved, ""]);
    view.presets = options;
    view.preset = options.some(([id]) => id === saved) ? saved : "custom";
  }

  #refreshShown() {
    const settings = this.#settings;
    if (this.#headless) return;
    // the overlay mode keeps the page transparent over the website
    if (!document.documentElement.classList.contains("overlay"))
      document.body.style.backgroundColor = String(
        settings.get("backgroundColor") || "#000000",
      );
    this.#panel?.setClass(
      "colorOverrideDetails",
      "off",
      !settings.get("colorOverride"),
    );
    this.#panel?.setClass(
      "colorOverrideDetails",
      "notesOnly",
      settings.get("colorOverrideType") === "notes",
    );
    this.view.resetShown = this.#shell.colors_changed();
  }
}
