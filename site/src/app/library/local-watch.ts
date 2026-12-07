// Watches an open local map's files for the editor's saves (FileSystemObserver, else polling); an editor writes several files.
import type { DirEntry, FileEntry } from "./custom-levels.ts";

const POLL_MS = 1000;
const QUIET_MS = 400;

interface ObserverRecord {
  relativePathComponents?: string[];
}

interface FileSystemObserver {
  observe(dir: DirEntry): Promise<void>;
  disconnect(): void;
}

declare global {
  interface Window {
    FileSystemObserver?: new (
      callback: (records: ObserverRecord[]) => void,
    ) => FileSystemObserver;
  }
}

export function watchNames(
  infoName: string,
  files: [string, ...unknown[]][],
): string[] {
  return [infoName, ...files.map((f) => f[0])]
    .filter(Boolean)
    .map((n) => n.replace(/\\/g, "/").toLowerCase());
}

export class LocalWatch {
  readonly dir: DirEntry;
  readonly names: Set<string>;
  readonly onChange: () => void;
  mode: "observer" | "poll";
  folder = "";
  #stopped = false;
  #stamps: Record<string, string> = {};
  #observer: FileSystemObserver | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #quiet: ReturnType<typeof setTimeout> | undefined;

  constructor(
    dir: DirEntry,
    names: string[],
    onChange: () => void,
    { poll = false } = {},
  ) {
    this.dir = dir;
    this.names = new Set(names);
    this.onChange = onChange;
    this.mode =
      !poll && typeof window.FileSystemObserver === "function"
        ? "observer"
        : "poll";
    this.#start();
  }

  async #files(): Promise<FileEntry[]> {
    const out: FileEntry[] = [];
    for await (const [name, handle] of this.dir.entries())
      if (handle.kind === "file" && this.names.has(name.toLowerCase()))
        out.push(handle);
    return out;
  }

  async #stampAll(): Promise<Record<string, string>> {
    const out: Record<string, string> = {};
    for (const handle of await this.#files()) {
      try {
        const file = await handle.getFile();
        out[handle.name.toLowerCase()] = `${file.lastModified}:${file.size}`;
      } catch {
        out[handle.name.toLowerCase()] = "gone";
      }
    }
    return out;
  }

  async #start() {
    this.#stamps = await this.#stampAll();
    if (this.#stopped) return;
    if (this.mode === "observer") {
      try {
        this.#observer = new window.FileSystemObserver!((records) => {
          if (
            records.some(
              (r) =>
                r.relativePathComponents &&
                this.names.has(
                  String(
                    r.relativePathComponents[
                      r.relativePathComponents.length - 1
                    ] || "",
                  ).toLowerCase(),
                ),
            )
          )
            this.#changed();
        });
        await this.#observer.observe(this.dir);
        return;
      } catch (error) {
        console.warn("FileSystemObserver: polling instead", error);
        this.mode = "poll";
      }
    }
    const tick = async () => {
      if (this.#stopped) return;
      const now = await this.#stampAll();
      if (this.#stopped) return;
      const keys = Object.keys(now);
      if (
        keys.length !== Object.keys(this.#stamps).length ||
        keys.some((k) => now[k] !== this.#stamps[k])
      ) {
        this.#stamps = now;
        this.#changed();
      }
      this.#timer = setTimeout(tick, POLL_MS);
    };
    this.#timer = setTimeout(tick, POLL_MS);
  }

  #changed() {
    clearTimeout(this.#quiet);
    this.#quiet = setTimeout(() => !this.#stopped && this.onChange(), QUIET_MS);
  }

  stop() {
    this.#stopped = true;
    clearTimeout(this.#timer);
    clearTimeout(this.#quiet);
    this.#observer?.disconnect();
  }
}
