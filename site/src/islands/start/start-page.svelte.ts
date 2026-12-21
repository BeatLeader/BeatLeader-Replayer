// The start page on an empty URL: Replays / Maps / Editor tabs with a query field; a trending list (or My maps), Random
// replay; the Editor tab's new map.
import type { IconPaths } from "#lib/icons.ts";
import type { NewMapRequest, VideoSongView } from "#lib/new-map.ts";
import type { Shot, ShotLayer } from "../../app/start/env-shots.ts";
import type { MapsFolder } from "../../app/library/maps-folder.svelte.ts";
import {
  describeEdit,
  describeMap,
  describeReplay,
  type MapQuery,
  type PreviewSource,
  type QueryError,
  type ReplayQuery,
} from "./queries.ts";
import {
  attributeText,
  type ListName,
  type MapItem,
  type ScoreItem,
  type TrendingRules,
} from "./trending.ts";

export type Tab = ListName | "editor";
export const TABS: Tab[] = ["replays", "maps", "editor"];
type MapSource = "trending" | "local";

// What the start page asks of the page.
export interface StartActions {
  openQuery(query: ReplayQuery): void;
  openPreview(
    source: PreviewSource,
    options: { difficulty?: string | null; mode?: string | null },
  ): void;
  openFiles(files: File[]): void;
  random(): void;
  // the Editor tab's: the page's edit mode on a map, on chosen files, or on a new map from a song
  editMap(
    source: PreviewSource,
    options: { difficulty?: string | null; mode?: string | null },
  ): void;
  editFiles(files: File[]): void;
  newMap(request: NewMapRequest): void;
  // a YouTube video's song for a new map, its audio requested now
  videoSong(id: string): VideoSongView;
  // the Maps tab's "My maps" (MapsFolderView in #startLocal)
  mapsFolder?: MapsFolder | null;
}

// The page's modules the start page uses, passed in at mount.
export interface StartServices {
  icons: IconPaths;
  parseReplayQuery(text: string): ReplayQuery | QueryError;
  parseMapQuery(text: string): MapQuery | QueryError;
  youtubeVideoId(text: string): string | null;
  apiUrl(): string;
  net(url: string): string;
  difficultyName(difficulty: string | undefined): string;
  trending: TrendingRules;
  randomShot(): Promise<Shot | null>;
  showShot(layer: ShotLayer, shot: Shot): Promise<boolean>;
}

type Loaded<Item> = Item[] | "loading" | "failed";

type ShownList =
  | { state: "loading" | "failed" | "empty" }
  | { state: "replays"; scores: ScoreItem[] }
  | { state: "maps"; maps: MapItem[] };

type Parsed =
  | { tab: "replays"; query: ReplayQuery }
  | { tab: "maps" | "editor"; query: MapQuery };

interface Client {
  actions: StartActions;
  services: StartServices;
}

const TAB_KEY = "bsr.startTab";
const SOURCE_KEY = "bsr.startMapSource";
// the lists' sessionStorage cache
const CACHE_PREFIX = "bsr.start.";
const CACHE_MS = 5 * 60 * 1000;

const HINTS: Record<Tab, string> = {
  replays:
    "A score id, a BeatLeader score link, a replay link (this player or replay.beatleader), a .bsor or .tarf link or a playlist",
  maps: "A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash or a zip link",
  editor:
    "A map to edit: a bsr code, a BeatSaver or BeatLeader map page, a map hash or a zip link; or a map zip or folder from this computer",
};

function storageGet(store: Storage, key: string): string | null {
  try {
    return store.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(store: Storage, key: string, value: string) {
  try {
    store.setItem(key, value);
  } catch {}
}

// A card opens in place unless opened in another tab (middle click, a modifier).
function opensInPlace(event: MouseEvent): boolean {
  return (
    event.button === 0 &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.shiftKey &&
    !event.altKey
  );
}

export class StartPage {
  // false on the server and until the island starts: the markup is the first paint's
  mounted = $state(false);
  tab = $state<Tab>("replays");
  source = $state<MapSource>("trending");
  visible = $state(false);
  // undefined until the field changes: the server renders no value
  query = $state<string>();
  // a submitted text's error, shown until the text or the tab changes
  errorShown = $state(false);
  // what #startItems shows: the list of the tab it was shown for
  shown = $state.raw<ShownList | null>(null);
  input: HTMLInputElement | undefined;
  // the environment screenshot behind the page
  background = $state<ShotLayer>({ shown: false });
  readonly hasMapsFolder: boolean;

  readonly #client: Client | null;
  #lists: Partial<Record<ListName, Loaded<ScoreItem> | Loaded<MapItem>>> = {};

  // the Maps tab's own maps instead of the trending ones
  local = $derived.by(
    () => this.tab === "maps" && this.source === "local" && this.hasMapsFolder,
  );

  #parsed = $derived.by((): Parsed | QueryError | null => {
    const text = (this.query ?? "").trim();
    if (!text || !this.#client) return null;
    const { services } = this.#client;
    if (this.tab === "replays") {
      const query = services.parseReplayQuery(text);
      return "error" in query ? query : { tab: "replays", query };
    }
    const query = services.parseMapQuery(text);
    return "error" in query ? query : { tab: this.tab, query };
  });

  // The line under the field: what the text names, else the tab's hint.
  hint = $derived.by((): { text: string; error: boolean } => {
    if (!this.mounted) return { text: "", error: false };
    const parsed = this.#parsed;
    if (!parsed) return { text: HINTS[this.tab], error: false };
    if ("error" in parsed)
      return this.errorShown
        ? { text: parsed.error, error: true }
        : { text: HINTS[this.tab], error: false };
    return {
      text:
        parsed.tab === "replays"
          ? describeReplay(parsed.query)
          : parsed.tab === "editor"
            ? describeEdit(parsed.query)
            : describeMap(parsed.query),
      error: false,
    };
  });

  constructor(client: Client | null = null) {
    this.#client = client;
    this.hasMapsFolder = !!client?.actions.mapsFolder;
  }

  // My maps, once the island is in
  get mapsFolder(): MapsFolder | null {
    return this.mounted ? (this.#client?.actions.mapsFolder ?? null) : null;
  }

  // The browser's state over the first paint's: the stored tab and Maps list; #startPage's data-tab.
  start(host: HTMLElement) {
    const stored = storageGet(localStorage, TAB_KEY) as Tab | null;
    this.tab = stored && TABS.includes(stored) ? stored : "replays";
    this.source =
      storageGet(localStorage, SOURCE_KEY) === "local" ? "local" : "trending";
    this.mounted = true;
    $effect.root(() => {
      $effect(() => {
        host.dataset.tab = this.tab;
      });
    });
  }

  show() {
    if (this.visible) return;
    this.visible = true;
    document.body.classList.add("startShown");
    this.#showBackground();
    this.#showList();
    // not on a phone: the keyboard would cover the lists
    if (matchMedia("(pointer: fine)").matches)
      this.input?.focus({ preventScroll: true });
  }

  hide() {
    // the page's head shows the start page from the first paint on the empty URL
    document.documentElement.classList.remove("startEarly");
    if (!this.visible) return;
    this.visible = false;
    document.body.classList.remove("startShown");
  }

  setTab(tab: Tab, user: boolean) {
    this.tab = tab;
    if (user) storageSet(localStorage, TAB_KEY, tab);
    this.errorShown = false;
    this.#showList();
  }

  setSource(source: MapSource, user: boolean) {
    this.source = source;
    if (user) storageSet(localStorage, SOURCE_KEY, source);
    this.#showList();
  }

  showLocal() {
    this.setTab("maps", true);
    this.setSource("local", true);
  }

  submit() {
    const parsed = this.#parsed;
    if (!parsed) {
      this.input?.focus();
      return;
    }
    if ("error" in parsed) {
      this.errorShown = true;
      return;
    }
    this.#open(parsed);
  }

  // a paste that names something opens it at once
  openPasted() {
    const parsed = this.#parsed;
    if (parsed && !("error" in parsed)) this.#open(parsed);
  }

  openScore(event: MouseEvent, score: ScoreItem) {
    if (!opensInPlace(event)) return;
    event.preventDefault();
    this.#use().actions.openQuery({
      kind: "score",
      scoreId: attributeText(score.id),
    });
  }

  openMap(event: MouseEvent, map: MapItem) {
    if (!opensInPlace(event)) return;
    event.preventDefault();
    this.#use().actions.openPreview({ hash: attributeText(map.hash) }, {});
  }

  openFiles(files: File[]) {
    if (!files.length) return;
    const { actions } = this.#use();
    if (this.tab === "editor") actions.editFiles(files);
    else actions.openFiles(files);
  }

  newMap(request: NewMapRequest) {
    this.#use().actions.newMap(request);
  }

  videoId = (text: string): string | null =>
    this.#client ? this.#client.services.youtubeVideoId(text) : null;
  videoSong = (id: string): VideoSongView => this.#use().actions.videoSong(id);

  random() {
    this.#use().actions.random();
  }

  difficultyName = (difficulty: string | undefined): string =>
    this.#use().services.difficultyName(difficulty);
  // the cards' texts
  compact = (value: unknown): string =>
    this.#use().services.trending.compact(value);
  accuracy = (accuracy: number | undefined): string =>
    this.#use().services.trending.accuracy(accuracy);
  difficulties = (count: number): string =>
    this.#use().services.trending.difficulties(count);

  #use(): Client {
    if (!this.#client)
      throw new Error("the start page runs in the browser only");
    return this.#client;
  }

  #open(parsed: Parsed) {
    const { actions } = this.#use();
    if (parsed.tab === "replays") {
      actions.openQuery(parsed.query);
      return;
    }
    const query = parsed.query;
    const edit = parsed.tab === "editor";
    const open = (
      source: PreviewSource,
      options: { difficulty?: string | null; mode?: string | null },
    ) =>
      edit
        ? actions.editMap(source, options)
        : actions.openPreview(source, options);
    if (query.kind === "page")
      open(query.load.source, {
        difficulty: query.load.difficulty,
        mode: query.load.mode,
      });
    else if (query.kind === "key") open({ key: query.key }, {});
    else if (query.kind === "hash") open({ hash: query.hash }, {});
    else if (query.kind === "zip") open({ zip: query.url }, {});
    else if (query.kind === "leaderboard") open({ leaderboard: query.id }, {});
  }

  #showBackground() {
    const { services } = this.#use();
    services
      .randomShot()
      .then((shot) => shot && services.showShot(this.background, shot))
      .catch(() => {});
  }

  #showList() {
    if (!this.visible) return;
    if (this.local || this.tab === "editor")
      this.#use().actions.mapsFolder?.show();
    else this.#loadList(this.tab);
  }

  async #loadList(name: ListName) {
    if (this.#lists[name]) return this.#render(name);
    const key = CACHE_PREFIX + name;
    let cached = null;
    try {
      cached = JSON.parse(storageGet(sessionStorage, key) || "null");
    } catch {}
    if (
      cached &&
      Date.now() - cached.at < CACHE_MS &&
      Array.isArray(cached.items)
    ) {
      this.#lists[name] = cached.items;
      return this.#render(name);
    }
    this.#lists[name] = "loading";
    this.#render(name);
    const { services } = this.#use();
    let items = null;
    try {
      const response = await fetch(
        services.net(services.trending.url(name, services.apiUrl())),
      );
      items = response.ok
        ? services.trending.items(name, await response.text())
        : null;
    } catch {}
    this.#lists[name] = items || "failed";
    if (items)
      storageSet(
        sessionStorage,
        key,
        JSON.stringify({ at: Date.now(), items }),
      );
    this.#render(name);
  }

  #render(name: ListName) {
    if (name !== this.tab) return;
    const list = this.#lists[name];
    if (list === "loading" || list === "failed") this.shown = { state: list };
    else if (!Array.isArray(list) || !list.length)
      this.shown = { state: "empty" };
    else
      this.shown =
        name === "replays"
          ? { state: "replays", scores: list as ScoreItem[] }
          : { state: "maps", maps: list as MapItem[] };
  }
}
