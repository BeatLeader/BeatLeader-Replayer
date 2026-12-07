// Playlists callable at once: the panel and "Add to playlist" islands load with their first use (a ?playlist= page at
// startup); until then calls answer as a panel without a playlist, the panel's apply in order once it is in.
import type { IconPaths } from "#lib/icons.ts";
import { parsePlaylistId } from "../../app/load/query.ts";
import type { Network } from "./api.ts";
import type { Library, ReplayRef, Settings } from "./library.ts";
import type { PlaylistPanel } from "./panel/playlist-panel.svelte.ts";
import type { PlaylistActions, ReplaySource } from "./panel/types.ts";
import type { PlaylistPicker } from "./picker/playlist-picker.svelte.ts";

type PanelIsland = typeof import("./mount.ts");
type PickerIsland = typeof import("./picker-mount.ts");
type Method = "open" | "onReplayUnload" | "matchMapItem";
type Call = [Method, unknown[]];

interface Loads {
  panel(): Promise<PanelIsland>;
  picker(): Promise<PickerIsland>;
  library(): Promise<Library>;
}

const LOADS: Loads = {
  panel: () => import("./mount.ts"),
  picker: () => import("./picker-mount.ts"),
  library: () => import("../../app/library/playlist-library.ts"),
};

interface LazyPlaylistServices extends Network {
  icons: IconPaths;
}

// The bar's previous / next, which follow the panel's.
interface BarButtons {
  previous: HTMLButtonElement;
  next: HTMLButtonElement;
}

export class LazyPlaylist {
  // the hydrated islands' controllers
  panel: PlaylistPanel | null = null;
  picker: PlaylistPicker | null = null;
  loggedIn = false;
  readonly #settings: Settings;
  readonly #actions: PlaylistActions;
  readonly #services: LazyPlaylistServices;
  readonly #hosts: { panel: HTMLElement; picker: HTMLElement; bar: BarButtons };
  readonly #load: Loads;
  readonly #calls: Call[] = [];
  #loading: Promise<PlaylistPanel> | null = null;
  #pickerLoading: Promise<PlaylistPicker> | null = null;
  #shown = false;
  #loginCheck: Promise<string> | null = null;

  constructor(
    settings: Settings,
    actions: PlaylistActions,
    services: LazyPlaylistServices,
    hosts: { panel: HTMLElement; picker: HTMLElement; bar: BarButtons },
    load: Loads = LOADS,
  ) {
    this.#settings = settings;
    this.#actions = actions;
    this.#services = services;
    this.#hosts = hosts;
    this.#load = load;
    this.loginId().then((id) => (this.loggedIn = !!id));
    // the panel opens as the setting left it
    hosts.panel.classList.toggle(
      "collapsed",
      !!settings.get("playlistCollapsed"),
    );
    if (parsePlaylistId(new URLSearchParams(location.search).get("playlist")))
      this.loadPanel();
  }

  get active(): boolean {
    return this.panel ? this.panel.active : this.#shown;
  }

  // The logged-in player's id ('' when logged out), asked once per page.
  loginId(): Promise<string> {
    this.#loginCheck ??= this.#services
      .fetchWithLogin(this.#services.apiUrl() + "/user/id")
      .then((response) => (response.ok ? response.text() : ""))
      .then(
        (id) => id.trim(),
        () => "",
      );
    return this.#loginCheck;
  }

  #setShown(shown: boolean) {
    this.#shown = shown;
    document.body.classList.toggle("playlistOpen", shown);
  }

  open(playlistId: string) {
    if (this.panel) return this.panel.open(playlistId);
    this.#setShown(true);
    this.#queue("open", playlistId);
  }

  // A .bplist or .bsorlist file (a read error rejects).
  async openFile(file: File): Promise<void> {
    return (await this.loadPanel()).openFile(file);
  }

  // The playlist follows the opened replay (another playlist's opens it, none closes the panel).
  onReplayUnload(source: ReplaySource) {
    if (this.panel) return this.panel.onReplayUnload(source);
    if (!source.playlistId) this.#setShown(false);
    else if (source.playlistId !== "local") this.#setShown(true);
    if (this.#loading || (source.playlistId && source.playlistId !== "local"))
      this.#queue("onReplayUnload", source);
  }

  matchMapItem(hash: string) {
    if (this.panel) this.panel.matchMapItem(hash);
    else if (this.#loading) this.#calls.push(["matchMapItem", [hash]]);
  }

  loaded() {
    this.panel?.autoplayer.loaded();
  }

  onLoadFailed() {
    this.panel?.onLoadFailed();
  }

  startCountdown() {
    this.panel?.autoplayer.startCountdown();
  }

  prefetchNext() {
    this.panel?.prefetchNext();
  }

  next(options?: { auto?: boolean }): Promise<boolean> {
    return this.panel ? this.panel.next(options) : Promise.resolve(false);
  }

  previous(): Promise<boolean> {
    return this.panel ? this.panel.previous() : Promise.resolve(false);
  }

  #queue(name: Method, ...args: unknown[]) {
    this.#calls.push([name, args]);
    this.loadPanel();
  }

  loadPanel(): Promise<PlaylistPanel> {
    this.#loading ??= Promise.all([
      this.#load.panel(),
      this.#load.library(),
    ]).then(([{ mountPlaylist }, library]) => {
      const services = {
        ...this.#services,
        library,
        settings: this.#settings,
        loginId: () => this.loginId(),
      };
      const panel = mountPlaylist(
        this.#hosts.panel,
        this.#hosts.bar,
        this.#actions,
        services,
      );
      this.panel = panel;
      for (const [name, args] of this.#calls.splice(0))
        (panel[name] as (...args: unknown[]) => void).apply(panel, args);
      return panel;
    });
    return this.#loading;
  }

  // The playlist entry playing, else the score playing (a replay link or local file has none).
  currentReplay(): ReplayRef | null {
    const fromPlaylist = this.panel && this.panel.currentReplay();
    const source = this.#actions.source();
    return (
      fromPlaylist ||
      (source && source.scoreId
        ? { replayType: "score", id: Number(source.scoreId) }
        : null)
    );
  }

  // The context menu's "Add to playlist": offered logged in, a BeatLeader replay playing.
  canAddReplay(): boolean {
    return this.loggedIn && !!this.currentReplay();
  }

  openPicker() {
    this.loadPicker().then((picker) => picker.open());
  }

  loadPicker(): Promise<PlaylistPicker> {
    this.#pickerLoading ??= Promise.all([
      this.#load.picker(),
      this.#load.library(),
    ]).then(([{ mountPlaylistPicker }, library]) => {
      const actions = {
        currentReplay: () => this.currentReplay(),
        // the panel shows that playlist: reloaded with the change
        changed: (id: number) =>
          this.panel &&
          this.panel.playlist &&
          this.panel.playlist.id === id &&
          this.panel.reload(),
      };
      const picker = mountPlaylistPicker(this.#hosts.picker, actions, {
        ...this.#services,
        library,
      });
      this.picker = picker;
      return picker;
    });
    return this.#pickerLoading;
  }
}
