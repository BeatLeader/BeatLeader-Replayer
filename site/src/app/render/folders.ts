// The folder the user chose for videos (File System Access), kept in IndexedDB across visits.
import { dbGet, dbPut } from "../library/custom-levels.ts";

const DB_NAME = "bsr-render";
const DB_VERSION = 1;
const DB_STORE = "handles";
const FOLDER_KEY = "folder";

type Permission = "granted" | "denied" | "prompt";
export type FolderHandle = FileSystemDirectoryHandle & {
  queryPermission?(options: { mode: "readwrite" }): Promise<Permission>;
  requestPermission?(options: { mode: "readwrite" }): Promise<Permission>;
};
type FolderPicker = (options: {
  id: string;
  mode: "readwrite";
}) => Promise<FolderHandle>;

export function folderPicker(): FolderPicker | null {
  const picker = (window as unknown as { showDirectoryPicker?: FolderPicker })
    .showDirectoryPicker;
  return typeof picker === "function" && typeof indexedDB !== "undefined"
    ? picker.bind(window)
    : null;
}

export async function keptFolder(): Promise<FolderHandle | null> {
  try {
    return await dbGet<FolderHandle>(DB_NAME, DB_VERSION, DB_STORE, FOLDER_KEY);
  } catch (e) {
    console.warn("render: no kept folder", e);
    return null;
  }
}

export function keepFolder(folder: FolderHandle | null): void {
  dbPut(DB_NAME, DB_VERSION, DB_STORE, FOLDER_KEY, folder).catch((e) =>
    console.warn("render: the folder is not kept", e),
  );
}

// asking needs a click
export async function mayWrite(folder: FolderHandle): Promise<boolean> {
  const permission =
    (await folder.queryPermission?.({ mode: "readwrite" })) ?? "granted";
  return permission === "granted";
}
