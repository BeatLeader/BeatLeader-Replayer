// The playlist panel (#playlistPanel) on BeatLeader's playlist API; a .bplist without a sync URL plays each map's top score.
import { tick } from "svelte";
import { createApi, statusOf } from "../api.ts";
import { MapEntries, entryKey, isPlayable } from "../entries.ts";
import type {
  Entry,
  HeaderView,
  Item,
  Library,
  LocalRead,
  PlaylistData,
  ReplayRef,
} from "../library.ts";
import { PlaylistAutoplay } from "./autoplay.svelte.ts";
import { PlaylistEditing } from "./editing.svelte.ts";
import { ItemEntries } from "./item-entries.ts";
import { rowView } from "./row-view.ts";
import type {
  NavView,
  PlaylistActions,
  PlaylistClient,
  PlaylistOption,
  PlaylistServices,
  ReplaySource,
  RowView,
  StatusView,
} from "./types.ts";
import { PlaylistVote } from "./vote.svelte.ts";

const MAX_SKIPPED_MAPS = 30;
const RENDER_STEP = 200;
// the rows rendered past the playing one
const RENDER_AHEAD = 50;
const REFRESH_INTERVAL = 30000;
const STATUS_MS = 6000;
const STATUS_WITH_LINK_MS = 15000;
// a local .bplist without a BeatLeader sync URL: its id in sources (never in the URL)
const LOCAL_ID = "local";

type Timer = ReturnType<typeof setTimeout>;
type Direction = 1 | -1;

function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

export class PlaylistPanel {
  readonly vote: PlaylistVote;
  readonly editing: PlaylistEditing;
  readonly autoplayer: PlaylistAutoplay;
  readonly itemEntries: ItemEntries;
  // false on the server and until the island starts: the markup is the first paint's
  mounted = $state(false);
  collapsed = $state(false);
  hasPlaylist = $state(false);
  mapPlaylist = $state(false);
  editable = $state(false);
  header = $state.raw<HeaderView | null>(null);
  nav = $state.raw<NavView>({ position: "", previous: false, next: false });
  status = $state.raw<StatusView>({ text: "", error: false, link: null });
  rows = $state.raw<RowView[]>([]);
  more = $state.raw<{ left: number; limit: number } | null>(null);
  currentRow = $state<number | null>(null);
  failedRows = $state.raw<ReadonlySet<number>>(new Set());
  dragging = $state<number | null>(null);
  dropMark = $state.raw<{ id: number; after: boolean } | null>(null);
  // the panel's setting inputs (their ids are the settings' keys): the store's values
  autoplay = $state(true);
  pick = $state("nomods");
  difficulties = $state("top");
  itemsEl: HTMLElement | undefined;

  active = false;
  playlistId: string | null = null;
  playlist: PlaylistData | null = null;
  items: Item[] = [];
  currentId: number | null = null;
  currentEntry: string | null = null;
  currentIndex = -1;
  isLoggedIn = false;
  hash: string | null = null;
  readonly #client: PlaylistClient | null;
  #fetchId = 0;
  #navigationId = 0;
  #renderLimit = RENDER_STEP;
  #loadedAt = 0;
  #prefetchedAfter: string | null = null;
  #statusTimeout: Timer | undefined;

  constructor(
    actions: PlaylistActions | null = null,
    services: PlaylistServices | null = null,
  ) {
    this.vote = new PlaylistVote(this, () => this.#use());
    this.editing = new PlaylistEditing(this, () => this.#use());
    this.autoplayer = new PlaylistAutoplay(this, () => this.#use());
    this.itemEntries = new ItemEntries(this, () => this.#use());
    if (!actions || !services) {
      this.#client = null;
      return;
    }
    const api = createApi(services);
    const entries = new MapEntries({
      api,
      library: services.library,
      settings: services.settings,
      loginId: () => services.loginId(),
    });
    this.#client = {
      actions,
      services,
      api,
      entries,
      website: services.library.websiteUrl(location.host),
    };
  }

  // The browser's state over the first paint's: the collapsed setting, the panel's classes, the bar's previous / next.
  start(
    host: HTMLElement,
    bar: { previous: HTMLButtonElement; next: HTMLButtonElement },
  ) {
    const { services } = this.#use();
    this.collapsed = !!services.settings.get("playlistCollapsed");
    this.#readOptions();
    this.itemEntries.start();
    this.mounted = true;
    $effect.root(() => {
      $effect(() => {
        const classes = {
          collapsed: this.collapsed,
          loaded: this.hasPlaylist,
          mapPlaylist: this.mapPlaylist,
          editable: this.editable,
          editingInfo: this.editing.editingInfo,
          countingDown: this.autoplayer.counting,
        };
        for (const [name, on] of Object.entries(classes))
          host.classList.toggle(name, on);
      });
      $effect(() => {
        bar.previous.disabled = this.nav.previous;
        bar.next.disabled = this.nav.next;
      });
    });
    // keeps focus in text fields, so typing doesn't trigger hotkeys and Space doesn't re-press buttons
    host.addEventListener("mousedown", (event) => {
      if ((event.target as Element).closest("button, .playlistToggleLabel"))
        event.preventDefault();
    });
    host.addEventListener("keydown", (event) => {
      if (
        (event.target as Element).closest(
          "textarea, select, input:not([type=checkbox])",
        )
      )
        event.stopPropagation();
    });
    services.settings.onChange((_, key) => {
      if (key === null || /^playlist(Autoplay|Pick|Difficulties)$/.test(key))
        this.#readOptions();
      if (key === null || /^playlist(Pick|Difficulties)$/.test(key))
        this.itemEntries.settingsChanged();
    });
    document.addEventListener(
      "visibilitychange",
      () => !document.hidden && this.refreshIfStale(),
    );
    document.addEventListener("keydown", (event) => this.#hotkey(event));
    services.loginId().then((id) => {
      this.isLoggedIn = !!id;
      if (this.playlist) this.renderHeader();
    });
  }

  #use(): PlaylistClient {
    if (!this.#client)
      throw new Error("the playlist panel runs in the browser only");
    return this.#client;
  }

  get #library(): Library {
    return this.#use().services.library;
  }

  toggleCollapsed() {
    this.collapsed = !this.collapsed;
    this.#use().services.settings.set("playlistCollapsed", this.collapsed);
  }

  setOption(key: PlaylistOption, value: boolean | string) {
    this.#use().services.settings.set(key, value);
  }

  // Shift+N / Shift+P: the next / previous replay
  #hotkey(event: KeyboardEvent) {
    if (
      !this.active ||
      !event.shiftKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey
    )
      return;
    if (
      (event.target as Element | null)?.closest?.("input[type=text], textarea")
    )
      return;
    const { actions } = this.#use();
    if (event.code === "KeyN")
      this.next().then(
        (found) => found && actions.notify("Next replay", "forward-step"),
      );
    else if (event.code === "KeyP")
      this.previous().then(
        (found) => found && actions.notify("Previous replay", "backward-step"),
      );
  }

  #readOptions() {
    const { settings } = this.#use().services;
    this.autoplay = !!settings.get("playlistAutoplay");
    this.pick = String(settings.get("playlistPick"));
    this.difficulties = String(settings.get("playlistDifficulties"));
  }

  // ---- opening

  reset(id: string) {
    this.vote.close();
    this.playlistId = String(id);
    this.playlist = null;
    this.items = [];
    this.setCurrent(null);
    this.#renderLimit = RENDER_STEP;
    this.setActive(true);
    this.render();
  }

  open(playlistId: string) {
    this.reset(playlistId);
    this.setStatus("Loading the playlist...");
    this.fetchPlaylist().then(
      (loaded) => loaded && this.onLoaded(),
      (error) =>
        this.setStatus(
          this.#library.openError(statusOf(error), this.isGuid()),
          true,
        ),
    );
  }

  openLocal({ playlist, items }: { playlist: PlaylistData; items: Item[] }) {
    this.reset(LOCAL_ID);
    this.playlist = playlist;
    this.items = items;
    this.#loadedAt = Date.now();
    this.onLoaded();
  }

  // A .bplist or .bsorlist: a BeatLeader playlist by its sync URL opens by its id.
  async openFile(file: File) {
    const read: LocalRead = this.#library.readBplist(
      await file.text(),
      file.name,
    );
    if ("id" in read) return this.#use().actions.openPlaylist(read.id);
    this.openLocal(read);
  }

  isLocal(): boolean {
    return this.playlistId === LOCAL_ID;
  }

  isGuid(): boolean {
    return this.#library.isGuid(this.playlistId ?? "");
  }

  async fetchPlaylist(): Promise<boolean> {
    if (this.isLocal()) return false;
    const { api } = this.#use();
    const fetchId = ++this.#fetchId;
    const path = this.#library.readPath(this.playlistId as string);
    const [playlist, replays] = await Promise.all([
      api<PlaylistData>(path),
      api<Item[]>(path + "/replays").catch((error) =>
        error.status === 400 ? null : Promise.reject(error),
      ),
    ]);
    if (fetchId !== this.#fetchId) return false;
    if (this.isMapPlaylist()) {
      const entries = new Map(
        this.items.map((item) => [item.id, item.entries]),
      );
      playlist.items.forEach((item) => (item.entries = entries.get(item.id)));
    }
    this.playlist = playlist;
    this.items = replays || playlist.items;
    this.#loadedAt = Date.now();
    return true;
  }

  onLoaded() {
    this.setStatus("");
    const source = this.#use().actions.source();
    if (source && source.playlistId === this.playlistId) {
      const item = this.findItem(source);
      this.setCurrent(item, item && source.playlistEntry);
      this.render();
      this.updateCurrent(true);
      if (!item && this.hash) this.matchMapItem(this.hash);
      this.itemEntries.prefetchNext();
    } else {
      this.render();
      this.go(1, { replaceUrl: true }).then((found) => {
        if (!found && this.currentId == null && !this.status.text)
          this.setStatus(
            "There are no replays to watch in this playlist.",
            true,
          );
      });
    }
  }

  async reload() {
    try {
      if (await this.fetchPlaylist()) {
        this.vote.pollSoon();
        this.render();
      }
    } catch {
      this.flash("Couldn't reload the playlist.", true);
    }
  }

  refreshIfStale() {
    if (
      !this.active ||
      !this.playlist ||
      this.isLocal() ||
      this.editing.isEditing() ||
      Date.now() - this.#loadedAt < REFRESH_INTERVAL
    )
      return;
    this.#loadedAt = Date.now();
    this.editing.queue(() => this.reload());
  }

  setActive(active: boolean) {
    this.active = active;
    document.body.classList.toggle("playlistOpen", active);
    if (!active) this.autoplayer.stopCountdown();
  }

  isMapPlaylist(): boolean {
    return !!this.playlist && this.playlist.type === "maps";
  }

  canEdit(): boolean {
    return (
      !!this.playlist &&
      (this.playlist.role === "owner" || this.playlist.role === "editor")
    );
  }

  // ---- entries

  findItem(source: ReplaySource): Item | undefined {
    if (source.playlistItemId) {
      const item = this.items.find((item) => item.id === source.playlistItemId);
      if (item) return item;
    }
    if (this.isMapPlaylist()) return undefined;
    if (source.scoreId)
      return this.items.find(
        (item) =>
          !item.hidden && String(item.scoreId) === String(source.scoreId),
      );
    if (source.link)
      return this.items.find(
        (item) => !item.hidden && !item.scoreId && item.replay === source.link,
      );
    return undefined;
  }

  // A shared map playlist link has only the score id, so its map is found by the replay's hash.
  matchMapItem(hash: string | null) {
    this.hash = hash;
    const source = this.#use().actions.source();
    if (
      !this.active ||
      !this.isMapPlaylist() ||
      this.currentId != null ||
      !hash ||
      !source ||
      source.playlistId !== this.playlistId
    )
      return;
    const mapHash = hash.toLowerCase().replace("custom_level_", "");
    const item = this.items.find(
      (item) => item.hash && item.hash.toLowerCase() === mapHash,
    );
    if (!item) return;
    this.setCurrent(item);
    this.updateCurrent(true);
    this.itemEntries.load(item).then(
      (entries) => {
        const entry = entries.find(
          (entry) => String(entry.scoreId) === String(source.scoreId),
        );
        if (entry && this.currentId === item.id) {
          this.currentEntry = entryKey(entry);
          this.renderRow(item);
          this.updateCurrent();
        }
      },
      () => {},
    );
  }

  // The playing entry's replay as the playlist API names it, null when none.
  currentReplay(): ReplayRef | null {
    const item =
      this.active && this.items.find((item) => item.id === this.currentId);
    const entry =
      item &&
      (this.itemEntries.of(item) || []).find(
        (entry) => entryKey(entry) === this.currentEntry,
      );
    return entry && entry.replayId
      ? { replayType: entry.replayType as string, id: entry.replayId }
      : null;
  }

  setCurrent(item: Item | null | undefined, entry?: string | null) {
    this.currentId = item ? item.id : null;
    this.currentEntry = entry || null;
    this.currentIndex = item ? this.items.indexOf(item) : -1;
  }

  // ---- navigation

  // an entry search still running finds nothing
  cancelNavigation() {
    this.#navigationId++;
  }

  nextIndex(direction: Direction): number {
    const index = this.items.findIndex((item) => item.id === this.currentId);
    if (index >= 0) return index + direction;
    return direction > 0
      ? Math.max(this.currentIndex, 0)
      : this.currentIndex - 1;
  }

  stepWithinItem(direction: Direction): { item: Item; entry: Entry } | null {
    const item = this.items.find((item) => item.id === this.currentId);
    const entries = item && this.itemEntries.of(item);
    const position = entries
      ? entries.findIndex((entry) => entryKey(entry) === this.currentEntry)
      : -1;
    if (!item || !entries || position < 0) return null;
    for (
      let i = position + direction;
      i >= 0 && i < entries.length;
      i += direction
    ) {
      if (isPlayable(entries[i])) return { item, entry: entries[i] };
    }
    return null;
  }

  hasNeighbor(direction: Direction): boolean {
    if (this.stepWithinItem(direction)) return true;
    for (
      let i = this.nextIndex(direction);
      i >= 0 && i < this.items.length;
      i += direction
    ) {
      const entries = this.itemEntries.of(this.items[i]);
      if (!entries || entries.some(isPlayable)) return true;
    }
    return false;
  }

  async find(
    direction: Direction,
    navigate = true,
  ): Promise<{ item: Item; entry: Entry } | null> {
    const withinItem = this.stepWithinItem(direction);
    if (withinItem) return withinItem;
    const navigationId = navigate ? ++this.#navigationId : this.#navigationId;
    let skipped = 0;
    for (
      let i = this.nextIndex(direction);
      i >= 0 && i < this.items.length && skipped < MAX_SKIPPED_MAPS;
      i += direction
    ) {
      const item = this.items[i];
      const entries = (await this.itemEntries.load(item)).filter(isPlayable);
      if (navigationId !== this.#navigationId) return null;
      if (entries.length)
        return {
          item,
          entry: direction > 0 ? entries[0] : entries[entries.length - 1],
        };
      skipped++;
    }
    return null;
  }

  async go(
    direction: Direction,
    options?: { auto?: boolean; replaceUrl?: boolean },
  ): Promise<boolean> {
    try {
      const target = await this.find(direction);
      if (target) {
        this.playItem(target.item, target.entry, options);
        return true;
      }
    } catch (error) {
      const pick = this.#use().services.settings.get("playlistPick");
      this.flash(
        this.#library.scoresFailedMessage(statusOf(error), pick),
        true,
      );
    }
    return false;
  }

  // the song started: the next entry's score is fetched ahead
  async prefetchNext() {
    const current = `${this.currentId}/${this.currentEntry}`;
    if (!this.active || !this.playlist || this.#prefetchedAfter === current)
      return;
    this.#prefetchedAfter = current;
    const target = await this.find(1, false).catch(() => null);
    if (target && target.entry.scoreId && this.#prefetchedAfter === current)
      this.#use().actions.prefetch(target.entry.scoreId);
  }

  async prefetchEntry(item: Item, key: string | undefined) {
    if (item.hidden || (!key && item.id === this.currentId)) return;
    const entries = await this.itemEntries
      .load(item)
      .catch(() => [] as Entry[]);
    const entry = key
      ? entries.find((entry) => entryKey(entry) === key)
      : entries.find(isPlayable);
    if (entry && isPlayable(entry) && entry.scoreId)
      this.#use().actions.prefetch(entry.scoreId);
  }

  next(options?: { auto?: boolean }): Promise<boolean> {
    return this.active && this.playlist
      ? this.go(1, options)
      : Promise.resolve(false);
  }

  previous(): Promise<boolean> {
    return this.active && this.playlist ? this.go(-1) : Promise.resolve(false);
  }

  playFirst(item: Item) {
    this.itemEntries.load(item).then(
      (entries) => {
        const entry = entries.find(isPlayable);
        if (entry) this.playItem(item, entry);
        else this.flash("There is no score to watch on this map.", true);
      },
      () => this.flash("Couldn't load the scores for this map.", true),
    );
  }

  playItem(
    item: Item,
    entry: Entry,
    { auto = false, replaceUrl = false } = {},
  ) {
    this.#navigationId++;
    const source = entry.scoreId
      ? { scoreId: String(entry.scoreId) }
      : { link: entry.replay as string };
    this.#use().actions.openReplay(
      {
        ...source,
        playlistId: this.playlistId as string,
        playlistItemId: item.id,
        playlistEntry: entryKey(entry) || undefined,
      },
      { replaceUrl, auto },
    );
    this.autoplayer.opened(auto);
  }

  // The playlist follows the opened replay (another playlist's opens it, none closes the panel).
  onReplayUnload(source: ReplaySource) {
    this.autoplayer.cancel();
    this.hash = null;
    if (!source.playlistId) {
      this.setActive(false);
    } else if (source.playlistId !== this.playlistId) {
      if (source.playlistId !== LOCAL_ID) this.open(source.playlistId);
    } else {
      this.setActive(true);
      if (this.playlist) {
        const previous = this.items.find((item) => item.id === this.currentId);
        const item = this.findItem(source);
        this.setCurrent(item, item && source.playlistEntry);
        if (this.isMapPlaylist())
          [previous, item].forEach(
            (changed) => changed && this.renderRow(changed),
          );
        this.updateCurrent(true);
        this.itemEntries.prefetchNext();
      }
    }
  }

  onLoadFailed() {
    const item =
      this.active && this.items.find((item) => item.id === this.currentId);
    if (!item) return;
    item.failed = true;
    this.updateCurrent();
    this.autoplayer.failed();
  }

  setStatus(text: string, isError = false, link: StatusView["link"] = null) {
    clearTimeout(this.#statusTimeout);
    this.status = { text, error: !!isError, link };
  }

  flash(text: string, isError = false, link: StatusView["link"] = null) {
    this.setStatus(text, isError, link);
    this.#statusTimeout = setTimeout(
      () => this.setStatus(""),
      link ? STATUS_WITH_LINK_MS : STATUS_MS,
    );
  }

  showMore() {
    if (!this.more) return;
    this.#renderLimit = this.more.limit + RENDER_STEP;
    this.render();
  }

  // ---- the views

  render() {
    this.editing.noteEditing = null;
    this.hasPlaylist = !!this.playlist;
    this.mapPlaylist = this.isMapPlaylist();
    this.editable = this.canEdit();
    if (!this.playlist) {
      this.rows = [];
      this.more = null;
      return;
    }
    this.renderHeader();
    const limit = Math.max(this.#renderLimit, this.currentIndex + RENDER_AHEAD);
    this.rows = this.items
      .slice(0, limit)
      .map((item, index) => this.#rowView(item, index));
    this.more =
      this.items.length > limit
        ? { left: this.items.length - limit, limit }
        : null;
    this.updateCurrent();
    this.vote.sync();
  }

  renderRow(item: Item) {
    const at = this.rows.findIndex((row) => row.id === item.id);
    if (at < 0 || this.editing.noteEditing === item.id) return;
    const rows = [...this.rows];
    rows[at] = this.#rowView(item, this.items.indexOf(item));
    this.rows = rows;
  }

  renderHeader() {
    if (!this.playlist) return;
    this.header = this.#library.header(
      this.playlist,
      this.playlistId as string,
      this.isLoggedIn,
      this.#use().website,
    );
  }

  #rowView(item: Item, index: number): RowView {
    return rowView(item, index, {
      library: this.#library,
      mapPlaylist: this.isMapPlaylist(),
      editable: !!this.header?.canEditItems,
      currentId: this.currentId,
      currentEntry: this.currentEntry,
    });
  }

  updateCurrent(scroll = false) {
    const index = this.items.findIndex((item) => item.id === this.currentId);
    if (index >= 0) this.currentIndex = index;
    if (index >= this.rows.length) this.render();
    const rendered = new Set(this.rows.map((row) => row.id));
    this.currentRow =
      this.currentId !== null && rendered.has(this.currentId)
        ? this.currentId
        : null;
    this.failedRows = new Set(
      this.items
        .filter((item) => item.failed && rendered.has(item.id))
        .map((item) => item.id),
    );
    const count = this.items.length;
    this.nav = {
      position:
        index >= 0
          ? `${index + 1} / ${count}`
          : plural(count, this.isMapPlaylist() ? "map" : "replay"),
      previous: !this.hasNeighbor(-1),
      next: !this.hasNeighbor(1),
    };
    if (scroll && this.currentRow !== null) {
      const id = this.currentRow;
      tick().then(() => this.#scrollTo(id));
    }
  }

  #scrollTo(id: number) {
    const list = this.itemsEl;
    const row = list?.querySelector<HTMLElement>(
      `.playlistItem[data-id="${id}"]`,
    );
    if (!list || !row) return;
    if (row.offsetTop < list.scrollTop) list.scrollTop = row.offsetTop;
    else if (
      row.offsetTop + row.offsetHeight >
      list.scrollTop + list.clientHeight
    )
      list.scrollTop = row.offsetTop + row.offsetHeight - list.clientHeight;
  }

  rowItem(id: number): Item | undefined {
    return this.items.find((item) => item.id === id);
  }
}
