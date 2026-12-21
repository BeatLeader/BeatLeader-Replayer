// A map asked for by its hash is looked up in the viewer's CustomLevels folder (File System Access) before it is downloaded.
import {
  LevelHashes,
  LevelStep,
  custom_level_hash,
  custom_levels_order,
  songcore_hash,
  songcore_hash_inputs,
} from "../pkg/bsr_web.js";

export const CUSTOM_LEVELS_DB_NAME = "beatleader-web-replays";
export const CUSTOM_LEVELS_DB_VERSION = 1;
export const CUSTOM_LEVELS_STORE_NAME = "fileSystemHandles";
const CUSTOM_LEVELS_HANDLE_KEY = "customLevelsDirectory";
const LOCAL_HASH_CACHE_DB_NAME = "beatleader-web-replays-local-map-cache";
const LOCAL_HASH_CACHE_DB_VERSION = 1;
const LOCAL_HASH_CACHE_STORE_NAME = "hashCache";
const INFO_DAT_FILE_NAME = "info.dat";

type Permission = "granted" | "denied" | "prompt";
type Access = { mode: "read" | "readwrite" };

export interface FileEntry {
  kind: "file";
  name: string;
  getFile(): Promise<File>;
}

export interface DirEntry {
  kind: "directory";
  name: string;
  entries(): AsyncIterable<[string, FileEntry | DirEntry]>;
  queryPermission?(options: Access): Promise<Permission>;
  requestPermission?(options: Access): Promise<Permission>;
  // some browsers' handles know where they are
  path?: string;
  fullPath?: string;
  _path?: string;
}

export interface WritableFile extends FileEntry {
  createWritable(): Promise<{
    write(data: BlobPart): Promise<void>;
    close(): Promise<void>;
  }>;
}

export interface WritableDir extends DirEntry {
  getDirectoryHandle(
    name: string,
    options?: { create?: boolean },
  ): Promise<WritableDir>;
  getFileHandle(
    name: string,
    options?: { create?: boolean },
  ): Promise<WritableFile>;
}

export type MapFiles = Record<string, FileEntry>;

export type Reactive = <T extends object>(value: T) => T;

export const asIs: Reactive = (value) => value;

export interface CustomLevelsView {
  status: string;
  title: string;
  selectDisabled: boolean;
  clearDisabled: boolean;
}

export interface FolderSettings {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  sync(key?: string | null): void;
}

declare global {
  interface Window {
    showDirectoryPicker?(options?: {
      id?: string;
      mode?: "read" | "readwrite";
    }): Promise<DirEntry>;
  }
}

export function supportsCustomLevelsLookup(): boolean {
  return (
    typeof window.showDirectoryPicker === "function" &&
    typeof window.indexedDB !== "undefined"
  );
}

export function getDirectoryHandlePath(handle: DirEntry | null): string {
  if (!handle) return "";
  for (const value of [handle.path, handle.fullPath, handle._path]) {
    if (typeof value === "string" && value.length) return value;
  }
  return "";
}

function openDb(
  name: string,
  version: number,
  store: string,
): Promise<IDBDatabase | null> {
  return new Promise((resolve, reject) => {
    if (typeof window.indexedDB === "undefined") {
      resolve(null);
      return;
    }
    const request = window.indexedDB.open(name, version);
    request.onupgradeneeded = () => {
      const database = request.result;
      if (!database.objectStoreNames.contains(store))
        database.createObjectStore(store);
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export async function dbGet<T>(
  name: string,
  version: number,
  store: string,
  key: string,
): Promise<T | null> {
  const database = await openDb(name, version, store);
  if (!database) return null;
  try {
    return await new Promise<T | null>((resolve, reject) => {
      const request = database
        .transaction(store, "readonly")
        .objectStore(store)
        .get(key);
      request.onsuccess = () => resolve(request.result || null);
      request.onerror = () => reject(request.error);
    });
  } finally {
    database.close();
  }
}

// a falsy value deletes the key
export async function dbPut(
  name: string,
  version: number,
  store: string,
  key: string,
  value: unknown,
): Promise<void> {
  const database = await openDb(name, version, store);
  if (!database) return;
  try {
    await new Promise<void>((resolve, reject) => {
      const transaction = database.transaction(store, "readwrite");
      const objects = transaction.objectStore(store);
      if (value) objects.put(value, key);
      else objects.delete(key);
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
      transaction.onabort = () => reject(transaction.error);
    });
  } finally {
    database.close();
  }
}

function normalizeFilePath(path: string): string {
  return path.replace(/\\/g, "/").replace(/^\/+/, "").toLowerCase();
}

export function findInfoFilePath(files: MapFiles): string {
  let preferred = "";
  for (const path of Object.keys(files)) {
    if (normalizeFilePath(path).split("/").pop() !== INFO_DAT_FILE_NAME)
      continue;
    if (path.indexOf("/") === -1) return path;
    if (!preferred || preferred.split("/").length > path.split("/").length)
      preferred = path;
  }
  return preferred;
}

export async function collectDirectoryFiles(
  directory: DirEntry,
): Promise<MapFiles> {
  const files: MapFiles = {};
  const walk = async (dir: DirEntry, relative: string) => {
    for await (const [name, handle] of dir.entries()) {
      const path = relative ? `${relative}/${name}` : name;
      if (handle.kind === "file") files[path] = handle;
      else if (handle.kind === "directory") await walk(handle, path);
    }
  };
  await walk(directory, "");
  return files;
}

export function virtualTree(files: File[]): DirEntry {
  type Node = DirEntry & { children: Map<string, Node | FileEntry> };
  const dir = (name: string): Node => {
    const node: Node = {
      kind: "directory",
      name,
      children: new Map(),
      async *entries() {
        for (const [, child] of node.children) yield [child.name, child];
      },
    };
    return node;
  };
  let root: Node | null = null;
  for (const file of files) {
    const parts = (file.webkitRelativePath || file.name)
      .split("/")
      .filter(Boolean);
    root ??= dir(parts.length > 1 ? parts[0] : "");
    let node = root;
    for (let i = 1; i < parts.length - 1; i++) {
      const key = parts[i].toLowerCase();
      let next = node.children.get(key);
      if (!next || next.kind !== "directory")
        node.children.set(key, (next = dir(parts[i])));
      node = next as Node;
    }
    const name = parts[parts.length - 1];
    node.children.set(name.toLowerCase(), {
      kind: "file",
      name,
      getFile: async () => file,
    });
  }
  return root || dir("");
}

export async function readMapFile(
  files: MapFiles,
  name: string,
): Promise<Uint8Array | null> {
  const want = normalizeFilePath(name);
  const path = Object.keys(files).find((p) => normalizeFilePath(p) === want);
  if (!path) return null;
  return new Uint8Array(await (await files[path].getFile()).arrayBuffer());
}

// SongCore's hash of a map folder: the info and the files it names; '' when it has none.
async function levelHash(files: MapFiles): Promise<string> {
  const infoPath = findInfoFilePath(files);
  if (!infoPath) return "";
  const info = await readMapFile(files, infoPath);
  const names: string[] | null = info && JSON.parse(songcore_hash_inputs(info));
  if (!info || !names) return "";
  const read = new Map<string, Uint8Array>();
  for (const name of names) {
    const bytes = await readMapFile(files, name);
    if (bytes) read.set(name, bytes);
  }
  return songcore_hash(info, (name: string) => read.get(name)) ?? "";
}

interface HashCache {
  key: string;
  hashes: LevelHashes;
}

export class CustomLevels {
  handle: DirEntry | null = null;
  loading: Promise<DirEntry | null> | null;
  readonly view: CustomLevelsView;
  readonly #settings: FolderSettings;
  #localHashCache: Record<string, DirEntry> = {};
  #rootName = "";
  #persistent: HashCache | null = null;

  constructor(
    settings: FolderSettings,
    { reactive = asIs }: { reactive?: Reactive } = {},
  ) {
    this.#settings = settings;
    this.view = reactive({
      status: "No CustomLevels folder selected.",
      title: "",
      selectDisabled: false,
      clearDisabled: false,
    });
    this.loading = this.#loadHandle();
    this.#update();
  }

  async #loadHandle(): Promise<DirEntry | null> {
    if (!supportsCustomLevelsLookup()) return null;
    try {
      this.handle = await dbGet<DirEntry>(
        CUSTOM_LEVELS_DB_NAME,
        CUSTOM_LEVELS_DB_VERSION,
        CUSTOM_LEVELS_STORE_NAME,
        CUSTOM_LEVELS_HANDLE_KEY,
      );
      const name = this.handle && this.handle.name ? this.handle.name : "";
      const path = getDirectoryHandlePath(this.handle);
      if (
        this.#settings.get("customLevelsFolderName") !== name ||
        this.#settings.get("customLevelsFolderPath") !== path
      ) {
        this.#settings.settings.customLevelsFolderName = name;
        this.#settings.settings.customLevelsFolderPath = path;
        this.#settings.sync("customLevelsFolderName");
      }
    } catch (error) {
      console.warn("Could not load saved CustomLevels directory handle", error);
      this.handle = null;
    }
    return this.handle;
  }

  // with `requestPermission` the browser may ask (needs a user gesture)
  async getHandle(requestPermission = false): Promise<DirEntry | null> {
    if (!supportsCustomLevelsLookup()) return null;
    if (this.loading) {
      await this.loading;
      this.loading = null;
    }
    const handle = this.handle;
    if (!handle) return null;
    let permission: Permission = "prompt";
    try {
      permission =
        (await handle.queryPermission?.({ mode: "read" })) ?? "prompt";
      if (permission !== "granted" && requestPermission)
        permission =
          (await handle.requestPermission?.({ mode: "read" })) ?? "prompt";
    } catch {
      return null;
    }
    return permission === "granted" ? handle : null;
  }

  async setHandle(handle: DirEntry | null): Promise<void> {
    this.handle = handle || null;
    this.#settings.settings.customLevelsFolderName =
      handle && handle.name ? handle.name : "";
    this.#settings.settings.customLevelsFolderPath =
      getDirectoryHandlePath(handle);
    this.#settings.sync("customLevelsFolderName");
    if (!supportsCustomLevelsLookup()) return;
    try {
      await dbPut(
        CUSTOM_LEVELS_DB_NAME,
        CUSTOM_LEVELS_DB_VERSION,
        CUSTOM_LEVELS_STORE_NAME,
        CUSTOM_LEVELS_HANDLE_KEY,
        this.handle,
      );
    } catch (e) {
      console.warn("Could not save CustomLevels directory handle", e);
    }
    await this.#update();
  }

  clear() {
    this.setHandle(null);
  }

  async select() {
    try {
      await this.setHandle(await window.showDirectoryPicker!());
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      console.warn("Could not select CustomLevels directory", error);
      alert("Could not read the selected CustomLevels directory.");
    }
  }

  async #update() {
    const view = this.view;
    if (!supportsCustomLevelsLookup()) {
      view.selectDisabled = view.clearDisabled = true;
      view.status = "CustomLevels scan is not supported in this browser.";
      view.title = "";
      return;
    }
    view.selectDisabled = false;
    if (this.loading) await this.loading;
    const handle = this.handle;
    const savedName = this.#settings.get("customLevelsFolderName") as string;
    const savedPath = this.#settings.get("customLevelsFolderPath") as string;
    let granted = false;
    try {
      granted =
        !!handle &&
        (await handle.queryPermission?.({ mode: "read" })) === "granted";
    } catch {}
    if (handle && granted) {
      const full = getDirectoryHandlePath(handle) || savedPath;
      view.status =
        full && full !== handle.name
          ? `Using: ${full}`
          : `Using: ${savedName || handle.name} (full path unavailable in browser)`;
      view.title = full || savedName || handle.name;
      view.clearDisabled = false;
    } else if (savedName) {
      const label = savedPath || savedName;
      view.status = `Saved: ${label} (reselect to re-authorize)`;
      view.title = label;
      view.clearDisabled = false;
    } else {
      view.status = "No CustomLevels folder selected.";
      view.title = "";
      view.clearDisabled = true;
    }
  }

  async #persistentCache(root: DirEntry): Promise<HashCache> {
    const key = root && root.name ? root.name.toLowerCase() : "";
    if (this.#persistent && this.#persistent.key === key)
      return this.#persistent;
    let stored: unknown = null;
    if (key) {
      try {
        stored = await dbGet(
          LOCAL_HASH_CACHE_DB_NAME,
          LOCAL_HASH_CACHE_DB_VERSION,
          LOCAL_HASH_CACHE_STORE_NAME,
          key,
        );
      } catch (e) {
        console.warn("Could not load persisted local hash cache", e);
      }
    }
    this.#persistent = {
      key,
      hashes: new LevelHashes(JSON.stringify(stored ?? null)),
    };
    return this.#persistent;
  }

  async #flushCache() {
    const cache = this.#persistent;
    if (!cache || !cache.hashes.dirty || !cache.key) return;
    cache.hashes.dirty = false;
    try {
      await dbPut(
        LOCAL_HASH_CACHE_DB_NAME,
        LOCAL_HASH_CACHE_DB_VERSION,
        LOCAL_HASH_CACHE_STORE_NAME,
        cache.key,
        JSON.parse(cache.hashes.stored()),
      );
    } catch (e) {
      console.warn("Could not persist local hash cache", e);
    }
  }

  async find(
    hash: string,
    { requestPermission = false } = {},
  ): Promise<{ files: MapFiles | null; attempted: boolean }> {
    const target = typeof hash === "string" ? custom_level_hash(hash) : "";
    if (!target || !supportsCustomLevelsLookup())
      return { files: null, attempted: false };
    const root = await this.getHandle(requestPermission);
    if (!root) return { files: null, attempted: false };
    if (this.#rootName !== root.name) {
      this.#localHashCache = {};
      this.#rootName = root.name;
    }
    try {
      return { files: await this.#findMap(root, target), attempted: true };
    } catch (error) {
      console.warn("Error while scanning CustomLevels directory", error);
      return { files: null, attempted: true };
    }
  }

  async #findMap(root: DirEntry, target: string): Promise<MapFiles | null> {
    const known = this.#localHashCache[target];
    if (known) {
      try {
        return await collectDirectoryFiles(known);
      } catch {
        delete this.#localHashCache[target];
      }
    }
    const cache = await this.#persistentCache(root);
    const dirs: DirEntry[] = [];
    const byName: Record<string, DirEntry> = {};
    for await (const [, handle] of root.entries()) {
      if (handle.kind !== "directory") continue;
      dirs.push(handle);
      byName[handle.name.toLowerCase()] = handle;
    }
    cache.hashes.prune(JSON.stringify(Object.keys(byName)));
    const cachedFolder = cache.hashes.folder_of(target);
    if (cachedFolder && byName[cachedFolder]) {
      const files = await collectDirectoryFiles(byName[cachedFolder]);
      this.#localHashCache[target] = byName[cachedFolder];
      await this.#flushCache();
      return files;
    }
    for (const i of custom_levels_order(
      JSON.stringify(dirs.map((dir) => dir.name)),
      target,
    )) {
      const dir = dirs[i];
      const name = dir.name.toLowerCase();
      try {
        const step = cache.hashes.step(name, target);
        if (step === LevelStep.Skip) continue;
        const files = await collectDirectoryFiles(dir);
        if (step === LevelStep.Found) {
          this.#localHashCache[target] = dir;
          await this.#flushCache();
          return files;
        }
        const computed = await levelHash(files);
        if (!computed) continue;
        cache.hashes.set(name, computed);
        this.#localHashCache[computed] = dir;
        if (computed === target) {
          await this.#flushCache();
          return files;
        }
      } catch (e) {
        console.warn("Could not read map folder from CustomLevels", e);
      }
    }
    await this.#flushCache();
    return null;
  }
}
