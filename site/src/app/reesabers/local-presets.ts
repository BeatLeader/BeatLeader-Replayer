// Local ReeSabers presets kept in IndexedDB by their (negative) ids: a file's record with its bytes, a URL's record alone
// (its link is fetched again each visit).
import type { PresetRecord } from "./types.ts";

export interface StoredPreset {
  record: PresetRecord;
  bytes?: ArrayBuffer;
}

const DATABASE = "replayx-reesabers-local";
const STORE = "presets";

function transact<T>(
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore) => IDBRequest<T> | void,
): Promise<T | undefined> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open(DATABASE, 1);
    open.onupgradeneeded = () => open.result.createObjectStore(STORE);
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const database = open.result;
      const tx = database.transaction(STORE, mode);
      const request = run(tx.objectStore(STORE));
      tx.oncomplete = () => {
        database.close();
        resolve(request ? request.result : undefined);
      };
      tx.onerror = () => {
        database.close();
        reject(tx.error);
      };
      tx.onabort = tx.onerror;
    };
  });
}

export const storedPresets = (): Promise<StoredPreset[]> =>
  transact("readonly", (store) => store.getAll()).then(
    (all) => (all as StoredPreset[] | undefined) ?? [],
  );

export const storedBytes = (id: number): Promise<ArrayBuffer | undefined> =>
  transact("readonly", (store) => store.get(id)).then(
    (stored) => (stored as StoredPreset | undefined)?.bytes,
  );

export const storePreset = (preset: StoredPreset): Promise<unknown> =>
  transact("readwrite", (store) => store.put(preset, preset.record.id));

export const forgetPresets = (ids: number[]): Promise<unknown> =>
  transact("readwrite", (store) => {
    for (const id of ids) store.delete(id);
  });
