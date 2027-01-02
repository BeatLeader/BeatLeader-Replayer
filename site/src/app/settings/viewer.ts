// The viewer's settings applied to the player as they change (crates/bsr-shell-play's settings_apply in the engine package).
import { Camera, type Notify } from "./camera.ts";
import { Colors } from "./colors.ts";
import { asIs, type Reactive } from "../library/custom-levels.ts";
import { Jump } from "./note-jump.ts";
import { NoteStyle } from "./notes.ts";
import { SongView } from "./song-view.ts";
import {
  ViewerSettings as Shell,
  environment_names,
  side_views,
} from "../pkg/bsr_web.js";
import type { PanelViews } from "../../islands/panel/views.ts";

type Call = [string, unknown[]];

export interface EnvPart {
  key: string;
  name: string;
  group: string;
  count?: number;
}

export interface PartsView {
  list: EnvPart[];
  hidden: string[];
}

export type ViewName = "Back" | "Right" | "Top" | "Main";

export interface SideViewsView {
  enabled: Record<ViewName, boolean>;
  fullscreen: ViewName;
}

interface Done {
  calls: Call[];
  writes: Record<string, unknown>;
  notice: [string, string] | null;
}

export interface ViewerStore {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  num(key: string): number;
  set(key: string, value: unknown): void;
  sync(key?: string | null): void;
  applyMap(on: boolean): unknown;
  onChange(
    listener: (settings: Record<string, unknown>, key: string | null) => void,
  ): void;
}

export interface ViewerPanel {
  views: PanelViews;
  setShown(id: string, on: boolean): void;
  setClass(id: string, name: string, on: boolean): void;
  setOptionText(key: string, value: string, text: string): void;
  setRowTitle(key: string, title: string): void;
  setHint(id: string, hint: { text?: string; hidden?: boolean }): void;
}

export interface ViewerHooks {
  chromaMap?(on: boolean): void;
  objects?(mask: number): void;
  mapScene?(): string | null;
}

interface ChromaCapability {
  required?: boolean;
  suggested?: boolean;
  legacy?: boolean;
  active?: boolean;
}

type ViewerPlayer = Record<string, (...args: unknown[]) => unknown> & {
  set_free_camera(
    x: number,
    y: number,
    z: number,
    yaw: number,
    pitch: number,
    fov: number,
  ): void;
  snap_camera(): void;
  set_jump(kind: number, value: number): void;
  jump_info(time: number): Float32Array;
  set_headset_model(obj: string): void;
  env_parts(): string;
  map_chroma_capability(): string;
  has_eye_tracking(): boolean;
  has_tricks(): boolean;
};

interface Options {
  gameView?: boolean;
  headless?: boolean;
  notify?: Notify;
  hooks?: ViewerHooks;
  panel?: ViewerPanel | null;
  reactive?: Reactive;
}

export class ViewerSettings {
  readonly camera: Camera | null;
  readonly jump: Jump | null;
  readonly colors: Colors;
  readonly notes: NoteStyle | null;
  readonly songView: SongView | null;
  readonly parts: PartsView;
  readonly sideViews: SideViewsView;
  readonly #shell: Shell;
  readonly #player: ViewerPlayer;
  readonly #settings: ViewerStore;
  readonly #hooks: ViewerHooks;
  readonly #panel: ViewerPanel | null;
  readonly #headless: boolean;
  readonly #views: ViewName[] = JSON.parse(side_views());
  #pack: string | null = null;
  #chroma: ChromaCapability | null = null;

  constructor(
    player: unknown,
    settings: ViewerStore,
    {
      gameView = false,
      headless = false,
      notify = () => {},
      hooks = {},
      panel = null,
      reactive = asIs,
    }: Options = {},
  ) {
    this.#player = player as ViewerPlayer;
    this.#settings = settings;
    this.#hooks = hooks;
    this.#panel = panel;
    this.#headless = headless;
    const shell = (this.#shell = new Shell(
      JSON.stringify(settings.settings),
      gameView,
      headless ? undefined : location.search,
    ));
    const run = (result: string) => this.#run(result);
    this.parts = reactive({ list: [], hidden: [] });
    this.sideViews = reactive({
      enabled: { Back: false, Right: false, Top: false, Main: false },
      fullscreen: "Main",
    });
    this.colors = new Colors(shell, settings, run, {
      headless,
      panel,
      reactive,
    });
    this.songView =
      panel && !headless ? new SongView(player, settings, reactive) : null;
    if (headless) {
      this.camera = null;
      this.jump = null;
      this.notes = null;
    } else {
      this.camera = new Camera(
        {
          shell,
          run,
          player: this.#player,
          savedCamera: () => !!settings.get("camera"),
          previewHint: (on) =>
            panel?.setHint("cameraPreviewHint", { hidden: !on }),
        },
        notify,
        reactive,
      );
      this.jump = new Jump(shell, this.#player, settings, run, reactive);
      this.notes = new NoteStyle(settings, reactive);
      if (panel)
        Object.assign(panel.views, {
          camera: this.camera,
          jump: this.jump,
          colors: this.colors,
          notes: this.notes,
          viewer: this,
          songView: this.songView,
        });
    }
    settings.onChange((s, key) => {
      this.#run(shell.changed(JSON.stringify(s), key ?? undefined));
      if (key === null || key === "envParts" || key === "hidePlatform")
        this.#renderParts();
      if (key === null || key.startsWith("orthographic"))
        this.#renderSideViews();
    });
    this.#run(shell.init());
    this.#renderParts();
    this.#renderSideViews();
  }

  #run(result: string): [string, string] | null {
    const done: Done = JSON.parse(result);
    for (const [method, args] of done.calls) {
      if (method === "fetch") this.#headsetModel(String(args[0]));
      else if (method === "apply_map") this.#settings.applyMap(!!args[0]);
      else if (method === "set_jump" && this.jump)
        this.jump.apply(Number(args[0]), Number(args[1]));
      else {
        const callArgs =
          method === "set_free_camera" &&
          this.camera?.fovOverride != null &&
          args.length >= 6
            ? [...args.slice(0, 5), this.camera.fovOverride]
            : args;
        this.#player[method](...callArgs);
        if (method === "set_hidden_objects")
          this.#hooks.objects?.(Number(args[0]));
        if (method === "set_side_view_fullscreen") this.#renderSideViews();
        if (method === "set_chroma" && this.#chroma) this.#chromaChanged();
      }
    }
    for (const [key, value] of Object.entries(done.writes))
      this.#settings.set(key, value);
    if (done.calls.length || Object.keys(done.writes).length)
      this.camera?.refresh();
    return done.notice;
  }

  #headsetModel(url: string) {
    fetch(url)
      .then((r) => (r.ok ? r.text() : Promise.reject(r.status)))
      .then(
        (text) => this.#player.set_headset_model(text),
        (e) => console.warn("headset model", e),
      );
  }

  environment(pack: string | null, scene: string | null) {
    this.#pack = pack || null;
    // hidePlatform names the part by pack, known only now
    this.#run(this.#shell.environment(pack || ""));
    this.#refreshParts();
    this.#environmentLabel(scene);
  }

  // "Player's environment" names the scene the replay recorded, which it plays in
  recordedEnvironment(scene: string | null = null) {
    if (!this.#panel) return;
    const name = scene
      ? (JSON.parse(environment_names(scene)) as { name: string | null }).name
      : null;
    this.#panel.setOptionText(
      "environment",
      "player",
      name ? `Player’s environment (${name})` : "Player’s environment",
    );
  }

  // The replay's own environment effects preset (0 all, 1 strobe filter, 2 none), for environmentEffects 'player'
  recordedEffects(preset: number | null = null) {
    this.#run(this.#shell.recorded_effects(preset ?? undefined));
  }

  reset() {
    this.#chroma = null;
    this.#hooks.chromaMap?.(false);
  }

  session() {
    this.songView?.loaded();
    const panel = this.#panel;
    const show = (id: string, on: boolean) => {
      panel?.setShown(id, on);
      return on;
    };
    show(
      "replayExtras",
      [
        show("EyeTracking", this.#player.has_eye_tracking()),
        show("reesabers:tricks-replay", this.#player.has_tricks()),
      ].some(Boolean),
    );
    // the Chroma tab stays while Disable Chroma events turns it off, to turn it on again
    const chroma: ChromaCapability | null = JSON.parse(
      this.#player.map_chroma_capability() || "null",
    );
    this.#chroma =
      chroma && (chroma.required || chroma.suggested || chroma.legacy)
        ? chroma
        : null;
    this.#hooks.chromaMap?.(!!this.#chroma);
    this.#chromaStatus();
    // a Chroma map's geometry joins the parts once its light show is bound
    this.#refreshParts();
    if (this.#hooks.mapScene) this.#environmentLabel(this.#hooks.mapScene());
  }

  #chromaChanged() {
    this.#chroma = JSON.parse(this.#player.map_chroma_capability() || "null");
    this.#chromaStatus();
  }

  #chromaStatus() {
    const c = this.#chroma;
    if (!c || !this.#panel) return;
    let text;
    if (c.required)
      text =
        "This difficulty requires Chroma, so Disable Chroma events doesn’t change it.";
    else if (c.suggested)
      text = c.active
        ? "This difficulty suggests Chroma."
        : "This difficulty suggests Chroma; Disable Chroma events turns it off.";
    else
      text = c.active
        ? "This difficulty uses Chroma’s legacy lighting events."
        : "This difficulty uses Chroma’s legacy lighting events; Disable Chroma events turns them off.";
    this.#panel.setHint("chromaStatus", { text });
  }

  #environmentLabel(scene: string | null) {
    if (!this.#panel) return;
    const names: { option: string; title: string } = JSON.parse(
      environment_names(scene ?? undefined),
    );
    this.#panel.setOptionText("environment", "map", names.option);
    this.#panel.setRowTitle("environment", names.title);
  }

  #refreshParts() {
    if (this.#headless) return;
    try {
      this.parts.list = this.#pack
        ? JSON.parse(this.#player.env_parts() || "[]")
        : [];
    } catch {
      this.parts.list = [];
    }
    this.#renderParts();
  }

  #renderParts() {
    if (!this.#headless) this.parts.hidden = [...this.#hidden()];
  }

  #hidden(): Set<string> {
    const map = (this.#settings.get("envParts") || {}) as Record<
      string,
      unknown
    >;
    const keys = this.#pack ? map[this.#pack] : null;
    return new Set(Array.isArray(keys) ? (keys as string[]) : []);
  }

  #setHidden(keys: string[]) {
    if (!this.#pack) return;
    const map = {
      ...((this.#settings.get("envParts") || {}) as Record<string, unknown>),
    };
    const list = [...new Set(keys)].sort();
    if (list.length) map[this.#pack] = list;
    else delete map[this.#pack];
    this.#settings.set("envParts", map);
  }

  showParts(keys: string[], on: boolean) {
    const hidden = this.#hidden();
    keys.forEach((k) => (on ? hidden.delete(k) : hidden.add(k)));
    this.#setHidden([...hidden]);
  }

  hideAllParts(on: boolean) {
    const list = this.parts.list;
    this.#setHidden(on ? [...this.#hidden(), ...list.map((p) => p.key)] : []);
  }

  toggleFullscreen(view: ViewName) {
    this.#run(
      this.#shell.toggle_fullscreen(
        view === "Main" ? undefined : this.#views.indexOf(view),
      ),
    );
  }

  #renderSideViews() {
    const views = this.sideViews;
    if (this.#headless) return;
    for (const view of this.#views)
      views.enabled[view] = !!this.#settings.get(
        "orthographic" + view + "Enabled",
      );
    const fullscreen = this.#shell.fullscreen();
    views.fullscreen =
      fullscreen === undefined ? "Main" : this.#views[fullscreen];
  }
}
