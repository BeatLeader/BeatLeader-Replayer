import {
  custom_library_add,
  custom_library_find,
  custom_library_with_files,
} from "../pkg/bsr_web.js";

export interface LibraryEntry {
  md5: string;
  kind: string;
  file: string;
  name: string;
  author: string;
  size: number;
  added: number;
  beatmods?: { id: number; name: string; icon: string; uploader: string };
}

const DATABASE = "replayx-custom-models";
const ENTRIES = "entries";
const FILES = "files";
export const LIBRARY_EVENT = "replayx-custom-library";

let entries: LibraryEntry[] = [];
let loaded: Promise<LibraryEntry[]> | null = null;
const unkept = new Map<string, ArrayBuffer>();
let persistAsked = false;

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DATABASE, 2);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (db.objectStoreNames.contains("selection"))
        db.deleteObjectStore("selection");
      if (!db.objectStoreNames.contains(ENTRIES))
        db.createObjectStore(ENTRIES, { keyPath: "md5" });
      if (!db.objectStoreNames.contains(FILES)) db.createObjectStore(FILES);
    };
    request.onerror = () => reject(request.error);
    request.onsuccess = () => resolve(request.result);
  });
}

function run<T>(
  stores: string[],
  mode: IDBTransactionMode,
  work: (tx: IDBTransaction) => IDBRequest<T> | void,
): Promise<T | undefined> {
  return open().then(
    (db) =>
      new Promise((resolve, reject) => {
        const tx = db.transaction(stores, mode);
        const request = work(tx);
        tx.oncomplete = () => {
          db.close();
          resolve(request ? request.result : undefined);
        };
        tx.onerror = () => {
          db.close();
          reject(tx.error);
        };
        tx.onabort = tx.onerror;
      }),
  );
}

const withFiles = (list: unknown[], files: IDBValidKey[]): LibraryEntry[] =>
  JSON.parse(
    custom_library_with_files(JSON.stringify(list), [
      ...files.map(String),
      ...unkept.keys(),
    ]),
  );

function changed(next: LibraryEntry[]) {
  entries = next;
  window.dispatchEvent(new Event(LIBRARY_EVENT));
}

export function libraryEntries(): LibraryEntry[] {
  return entries;
}

export function loadLibrary(): Promise<LibraryEntry[]> {
  let files: IDBRequest<IDBValidKey[]> | undefined;
  loaded ??= run<unknown[]>([ENTRIES, FILES], "readonly", (tx) => {
    files = tx.objectStore(FILES).getAllKeys();
    return tx.objectStore(ENTRIES).getAll();
  })
    .then((list) =>
      withFiles([...entries, ...(list ?? [])], files?.result ?? []),
    )
    .catch(() => entries)
    .then((list) => {
      changed(list);
      return list;
    });
  return loaded;
}

export function findEntry(kind: string, source: string): LibraryEntry | null {
  return JSON.parse(custom_library_find(JSON.stringify(entries), kind, source));
}

export async function readFile(md5: string): Promise<ArrayBuffer | null> {
  const kept = unkept.get(md5);
  if (kept) return kept.slice(0);
  try {
    return (
      (await run<ArrayBuffer>([FILES], "readonly", (tx) =>
        tx.objectStore(FILES).get(md5),
      )) ?? null
    );
  } catch {
    return null;
  }
}

export async function addFile(
  entry: LibraryEntry,
  bytes: ArrayBuffer,
): Promise<boolean> {
  await loadLibrary();
  if (!persistAsked) {
    persistAsked = true;
    navigator.storage?.persist?.().catch(() => {});
  }
  changed(
    JSON.parse(
      custom_library_add(JSON.stringify(entries), JSON.stringify(entry)),
    ),
  );
  const stored = entries.find((e) => e.md5 === entry.md5)!;
  try {
    await run([ENTRIES, FILES], "readwrite", (tx) => {
      tx.objectStore(ENTRIES).put(stored);
      tx.objectStore(FILES).put(bytes, entry.md5);
    });
    unkept.delete(entry.md5);
    return true;
  } catch {
    unkept.set(entry.md5, bytes);
    return false;
  }
}

export async function nameEntry(md5: string, name: string, author: string) {
  const entry = entries.find((e) => e.md5 === md5);
  if (!entry || (entry.name === name && entry.author === author)) return;
  const next = { ...entry, name, author };
  changed(entries.map((e) => (e.md5 === md5 ? next : e)));
  if (unkept.has(md5)) return;
  await run([ENTRIES], "readwrite", (tx) => {
    tx.objectStore(ENTRIES).put(next);
  }).catch(() => {});
}

export async function removeFile(md5: string) {
  changed(entries.filter((e) => e.md5 !== md5));
  unkept.delete(md5);
  await run([ENTRIES, FILES], "readwrite", (tx) => {
    tx.objectStore(ENTRIES).delete(md5);
    tx.objectStore(FILES).delete(md5);
  }).catch(() => {});
}
