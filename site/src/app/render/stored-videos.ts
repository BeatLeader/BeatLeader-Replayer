// The private folder's videos still to save, their titles in localStorage.
import { privateFolder } from "./output.ts";

const STORED_KEY = "bsr.render.stored";
// a file no video names: one a page closed on mid-render, unless another tab writes it now
const LEFTOVER_MS = 600000;

type Stored = [file: string, title: string];

function storedList(): Stored[] {
  try {
    const list = JSON.parse(localStorage.getItem(STORED_KEY) || "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

function keep(list: Stored[]) {
  localStorage.setItem(STORED_KEY, JSON.stringify(list));
}

export function addStored(file: string, title: string): void {
  keep([...storedList(), [file, title]]);
}

export async function deleteStored(file: string): Promise<void> {
  keep(storedList().filter(([name]) => name !== file));
  const folder = await privateFolder();
  await folder?.removeEntry(file).catch(() => {});
}

// each stored video still there, as found; leftovers removed
export async function readStored(
  found: (file: string, title: string, video: File) => void,
): Promise<void> {
  const folder = await privateFolder(false);
  if (!folder) return;
  const titles = new Map(storedList());
  const kept: Stored[] = [];
  try {
    for await (const [name, handle] of (
      folder as unknown as {
        entries(): AsyncIterable<[string, FileSystemHandle]>;
      }
    ).entries()) {
      if (handle.kind !== "file") continue;
      const video = await (handle as FileSystemFileHandle).getFile();
      const title = titles.get(name);
      if (title === undefined) {
        if (Date.now() - video.lastModified > LEFTOVER_MS)
          await folder.removeEntry(name).catch(() => {});
        continue;
      }
      found(name, title, video);
      kept.push([name, title]);
    }
  } catch (e) {
    console.warn("render: the stored videos are not all read", e);
    return;
  }
  keep(kept);
}
