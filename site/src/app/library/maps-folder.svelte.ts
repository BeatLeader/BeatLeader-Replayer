// "My maps" on the start page and the editor's: the viewer's CustomLevels / CustomWIPLevels; the editor saves into CustomWIPLevels.
import {
  CUSTOM_LEVELS_DB_NAME,
  CUSTOM_LEVELS_DB_VERSION,
  CUSTOM_LEVELS_STORE_NAME,
  dbGet,
  dbPut,
  virtualTree,
  type DirEntry,
  type FileEntry,
  type WritableDir,
} from "./custom-levels.ts";
import type { MapInfo } from "./maps-library.ts";

type Library = typeof import("./maps-library.ts");
type Kind = "levels" | "wip";

const HANDLE_KEYS = {
  root: "beatSaberDirectory",
  wip: "customWipLevelsDirectory",
};
const KIND_KEY = "bsr.mapsKind";
const SHOWN = 120;
const DIFF_SHORT: Record<string, string> = {
  Easy: "E",
  Normal: "N",
  Hard: "H",
  Expert: "Ex",
  ExpertPlus: "E+",
};

export interface LocalMap {
  dir: DirEntry;
  folder: string;
  kind: string;
  watch: boolean;
}

export interface MapsActions {
  open(local: LocalMap): void;
  edit(local: LocalMap): void;
}

export interface LevelsFolder {
  loading: Promise<unknown> | null;
  handle: DirEntry | null;
  setHandle(handle: DirEntry | null): Promise<void>;
}

interface Item {
  folder: string;
  dir: DirEntry;
  info: MapInfo;
  modified: number;
}

export interface MapCard {
  key: string;
  folder: string;
  song: string;
  sub: string;
  byline: string;
  diffs: { name: string; short: string }[];
  others: number;
  ago: string;
  cover: string | null;
  item: Item;
}

export interface Need {
  need: "pick" | "grant" | "missing";
  name?: string;
}

type Readable = { dir: DirEntry } | Need;

function storageGet(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // private modes refuse
  }
}

async function childNames(dir: DirEntry): Promise<string[]> {
  const names: string[] = [];
  for await (const [name] of dir.entries()) names.push(name);
  return names;
}

async function child(dir: DirEntry, name: string): Promise<DirEntry | null> {
  for await (const [n, h] of dir.entries())
    if (n.toLowerCase() === name.toLowerCase() && h.kind === "directory")
      return h;
  return null;
}

async function infoHandle(dir: DirEntry): Promise<FileEntry | null> {
  for await (const [n, h] of dir.entries())
    if (h.kind === "file" && n.toLowerCase() === "info.dat") return h;
  return null;
}

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export class MapsFolder {
  readonly supported = typeof window.showDirectoryPicker === "function";
  kind = $state<Kind>(storageGet(KIND_KEY) === "wip" ? "wip" : "levels");
  filter = $state("");
  status = $state("");
  // the preview's reload on save, after the status
  reload = $state("");
  where = $state("");
  grantShown = $state(false);
  noteShown = $state(false);
  cards = $state.raw<MapCard[]>([]);
  more = $state(0);
  readonly #levels: LevelsFolder;
  readonly #actions: MapsActions;
  readonly #handles: {
    levels: DirEntry | null;
    wip: DirEntry | null;
    root: DirEntry | null;
  } = { levels: null, wip: null, root: null };
  #virtual: { levels: DirEntry | null; wip: DirEntry | null } | null = null;
  #items: Record<Kind, Item[] | null> = { levels: null, wip: null };
  #limit = SHOWN;
  #scan = 0;
  #library: Promise<Library> | null = null;
  #loading: Promise<void>;

  constructor(levels: LevelsFolder, actions: MapsActions) {
    this.#levels = levels;
    this.#actions = actions;
    this.#loading = this.#loadHandles();
  }

  async #loadHandles() {
    if (!this.supported) return;
    try {
      this.#handles.root = await dbGet<DirEntry>(
        CUSTOM_LEVELS_DB_NAME,
        CUSTOM_LEVELS_DB_VERSION,
        CUSTOM_LEVELS_STORE_NAME,
        HANDLE_KEYS.root,
      );
      this.#handles.wip = await dbGet<DirEntry>(
        CUSTOM_LEVELS_DB_NAME,
        CUSTOM_LEVELS_DB_VERSION,
        CUSTOM_LEVELS_STORE_NAME,
        HANDLE_KEYS.wip,
      );
      if (this.#levels.loading) await this.#levels.loading;
      this.#handles.levels = this.#levels.handle;
    } catch (e) {
      console.warn("maps folders", e);
    }
  }

  #libraryModule(): Promise<Library> {
    return (this.#library ??= import("./maps-library.ts"));
  }

  async #store(key: string, handle: DirEntry | null) {
    try {
      await dbPut(
        CUSTOM_LEVELS_DB_NAME,
        CUSTOM_LEVELS_DB_VERSION,
        CUSTOM_LEVELS_STORE_NAME,
        key,
        handle,
      );
    } catch (e) {
      console.warn("maps folders", e);
    }
  }

  // CustomLevels is read once per page view, WIP every time.
  async show() {
    await this.#loading;
    this.#renderBar();
    if (!this.#items[this.kind] || this.kind === "wip") this.refresh();
    else this.#render();
  }

  setKind(kind: Kind) {
    this.kind = kind;
    storageSet(KIND_KEY, kind);
    this.#limit = SHOWN;
    this.show();
  }

  setFilter(filter: string) {
    this.filter = filter;
    this.#limit = SHOWN;
    this.#render();
  }

  showMore() {
    this.#limit += SHOWN;
    this.#render();
  }

  async #folder(kind: Kind, request = false): Promise<Readable> {
    if (this.#virtual) {
      const dir = this.#virtual[kind];
      return dir ? { dir } : { need: "pick" };
    }
    if (!this.supported) return { need: "pick" };
    const h = this.#handles;
    const base = h.root || (kind === "wip" ? h.wip : h.levels);
    if (!base) return { need: "pick" };
    let permission = "prompt";
    try {
      permission = (await base.queryPermission?.({ mode: "read" })) ?? "prompt";
      if (permission !== "granted" && request)
        permission =
          (await base.requestPermission?.({ mode: "read" })) ?? "prompt";
    } catch {
      return { need: "pick" };
    }
    if (permission !== "granted") return { need: "grant", name: base.name };
    if (!h.root) return { dir: base };
    try {
      const data = await child(h.root, "Beat Saber_Data");
      const dir =
        data &&
        (await child(
          data,
          kind === "wip" ? "CustomWIPLevels" : "CustomLevels",
        ));
      return dir
        ? { dir }
        : {
            need: "missing",
            name: kind === "wip" ? "CustomWIPLevels" : "CustomLevels",
          };
    } catch {
      return { need: "pick" };
    }
  }

  // without folder access the view's file input picks instead; the editor asks to write too
  async pick(edit = false) {
    if (!this.supported) return;
    let handle: DirEntry;
    try {
      handle = await window.showDirectoryPicker!({
        id: "bsr-maps",
        mode: edit ? "readwrite" : "read",
      });
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError"))
        this.status = `The folder could not be opened: ${errorText(error)}`;
      return;
    }
    await this.#picked(handle, false, edit);
  }

  pickedFiles(files: File[], edit = false) {
    if (files.length) this.#picked(virtualTree(files), true, edit);
  }

  async #picked(dir: DirEntry, virtual: boolean, edit: boolean) {
    const { classifyFolder } = await this.#libraryModule();
    const kind = classifyFolder(dir.name, await childNames(dir));
    if (kind === "map") {
      const local = {
        dir,
        folder: dir.name,
        kind: "map",
        watch: this.supported && !virtual && !this.#virtual,
      };
      if (edit) this.#actions.edit(local);
      else this.#actions.open(local);
      return;
    }
    let levels: DirEntry | null = null;
    let wip: DirEntry | null = null;
    if (kind === "game" || kind === "data") {
      const data = kind === "game" ? await child(dir, "Beat Saber_Data") : dir;
      levels = data && (await child(data, "CustomLevels"));
      wip = data && (await child(data, "CustomWIPLevels"));
    } else if (kind === "wip") wip = dir;
    else levels = dir;
    if (virtual) {
      this.#virtual = {
        levels: levels || this.#virtual?.levels || null,
        wip: wip || this.#virtual?.wip || null,
      };
    } else if (kind === "game" || kind === "data") {
      this.#handles.root = dir;
      await this.#store(HANDLE_KEYS.root, dir);
      if (levels) await this.#levels.setHandle(levels);
      this.#handles.levels = levels;
      this.#handles.wip = wip;
      await this.#store(HANDLE_KEYS.wip, wip);
    } else {
      this.#handles.root = null;
      await this.#store(HANDLE_KEYS.root, null);
      if (kind === "wip") {
        this.#handles.wip = dir;
        await this.#store(HANDLE_KEYS.wip, dir);
      } else {
        this.#handles.levels = dir;
        await this.#levels.setHandle(dir);
      }
    }
    this.#items = { levels: null, wip: null };
    this.kind = kind === "wip" || (!levels && wip) ? "wip" : this.kind;
    this.show();
  }

  async grant() {
    const folder = await this.#folder(this.kind, true);
    if ("dir" in folder) this.refresh();
    else this.#renderBar(folder);
  }

  #renderBar(state: Readable | null = null) {
    const h = this.#handles;
    const where = this.#virtual
      ? "a one-time pick"
      : h.root
        ? h.root.name
        : this.kind === "wip"
          ? h.wip?.name || ""
          : h.levels?.name || "";
    this.where = where ? `Folder: ${where}` : "";
    this.grantShown = !!state && "need" in state && state.need === "grant";
    if (!this.supported) this.noteShown = true;
  }

  async refresh() {
    const kind = this.kind;
    const scan = ++this.#scan;
    const folder = await this.#folder(kind);
    this.#renderBar(folder);
    this.reload = "";
    if (!("dir" in folder)) {
      this.#items[kind] = null;
      this.#setCards([]);
      this.more = 0;
      this.status =
        folder.need === "grant"
          ? `Allow the page to read ${folder.name} again (the browser asks once per visit).`
          : folder.need === "missing"
            ? `This Beat Saber folder has no ${folder.name}.`
            : this.supported
              ? `Choose your Beat Saber folder (or CustomLevels / CustomWIPLevels itself, or one map's folder).`
              : `Choose your Beat Saber folder, CustomLevels or CustomWIPLevels, or one map's folder.`;
      return;
    }
    const { readMapInfo } = await this.#libraryModule();
    const items: Item[] = [];
    this.#items[kind] = items;
    this.status = "Reading the maps…";
    let last = performance.now();
    try {
      for await (const [name, handle] of folder.dir.entries()) {
        if (scan !== this.#scan) return;
        if (handle.kind !== "directory") continue;
        try {
          const info = await infoHandle(handle);
          if (!info) continue;
          const file = await info.getFile();
          const map = readMapInfo(await file.text());
          if (!map) continue;
          items.push({
            folder: name,
            dir: handle,
            info: map,
            modified: file.lastModified,
          });
        } catch {}
        if (performance.now() - last > 300) {
          last = performance.now();
          this.status = `Reading the maps… ${items.length}`;
          this.#render();
        }
      }
    } catch (e) {
      this.status = `The folder could not be read: ${errorText(e)}`;
    }
    if (scan !== this.#scan) return;
    this.#render();
  }

  async #render() {
    const all = this.#items[this.kind];
    if (!all) return;
    const { mapMatches, modifiedAgo, sortMaps } = await this.#libraryModule();
    sortMaps(all);
    const matched = all.filter((item) =>
      mapMatches(item.folder, item.info, this.filter),
    );
    const shown = matched.slice(0, this.#limit);
    const kind = this.kind === "wip" ? "WIP map" : "map";
    const reload =
      this.supported && !this.#virtual
        ? " · reloaded in the preview when you save"
        : this.#virtual
          ? " · a one-time pick: no reload on save"
          : "";
    this.status = `${all.length} ${kind}${all.length === 1 ? "" : "s"}${this.filter ? `, ${matched.length} matching` : ""}`;
    this.reload = reload;
    this.#setCards(
      shown.map((item, i) => ({
        key: `${i} ${item.folder}`,
        folder: item.folder,
        song: item.info.song || item.folder,
        sub: item.info.sub,
        byline: [item.info.artist, item.info.mapper]
          .filter(Boolean)
          .join(" · "),
        diffs: item.info.badges.list.map((name) => ({
          name,
          short: DIFF_SHORT[name] || name,
        })),
        others: item.info.badges.others,
        ago: modifiedAgo(item.modified),
        cover: null,
        item,
      })),
    );
    this.more = matched.length - shown.length;
  }

  #setCards(cards: MapCard[]) {
    for (const card of this.cards)
      if (card.cover) URL.revokeObjectURL(card.cover);
    this.cards = cards;
  }

  async cover(card: MapCard) {
    const name = card.item.info.cover.toLowerCase();
    if (!name) return;
    try {
      let file: FileEntry | null = null;
      for await (const [n, h] of card.item.dir.entries())
        if (h.kind === "file" && n.toLowerCase() === name) file = h;
      if (!file) return;
      const url = URL.createObjectURL(await file.getFile());
      if (!this.cards.includes(card)) {
        URL.revokeObjectURL(url);
        return;
      }
      this.cards = this.cards.map((c) =>
        c === card ? { ...c, cover: url } : c,
      );
    } catch {}
  }

  #local(card: MapCard): LocalMap {
    return {
      dir: card.item.dir,
      folder: card.item.folder,
      kind: this.kind,
      watch: this.supported && !this.#virtual,
    };
  }

  open(card: MapCard) {
    this.#actions.open(this.#local(card));
  }

  edit(card: MapCard) {
    this.#actions.edit(this.#local(card));
  }

  // CustomWIPLevels, made when the game folder has none; asking needs a user gesture
  async wipDir(request = false): Promise<{ dir: WritableDir } | Need> {
    await this.#loading;
    const h = this.#handles;
    const base = (h.root || h.wip) as WritableDir | null;
    if (this.#virtual || !this.supported || !base) return { need: "pick" };
    const access = { mode: "readwrite" } as const;
    let permission = "prompt";
    try {
      permission = (await base.queryPermission?.(access)) ?? "prompt";
      if (permission !== "granted" && request)
        permission = (await base.requestPermission?.(access)) ?? "prompt";
    } catch {
      return { need: "pick" };
    }
    if (permission !== "granted") return { need: "grant", name: base.name };
    if (!h.root) return { dir: base };
    try {
      const data = (await child(base, "Beat Saber_Data")) as WritableDir | null;
      if (!data) return { need: "missing", name: "Beat Saber_Data" };
      const wip = (await child(data, "CustomWIPLevels")) as WritableDir | null;
      return {
        dir:
          wip ??
          (await data.getDirectoryHandle("CustomWIPLevels", { create: true })),
      };
    } catch {
      return { need: "pick" };
    }
  }
}
