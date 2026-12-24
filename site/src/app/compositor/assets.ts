// The compositor's downloads, shared by its players: least recently used out past `limit` bytes.
import { fetchOk, fetchOkActive } from "../net/net.ts";
import { inflateAll } from "../load/pack.ts";
import type { Tarf } from "../live/tarf-shell.ts";

interface Entry {
  size: number;
  promise: Promise<unknown>;
}

export class CompositorAssets {
  readonly limit: number;
  readonly entries = new Map<string, Entry>();
  size = 0;
  hits = 0;
  misses = 0;
  controller = new AbortController();

  constructor(limit = 128 * 1024 * 1024) {
    this.limit = limit;
  }

  get<T>(
    key: string,
    read: () => T | Promise<T>,
    size: (value: T) => number = (value) =>
      (value as { byteLength?: number }).byteLength || 0,
  ): Promise<T> {
    const cached = this.entries.get(key);
    if (cached) {
      this.entries.delete(key);
      this.entries.set(key, cached);
      this.hits++;
      return cached.promise as Promise<T>;
    }
    this.misses++;
    const entry: Entry = { size: 0, promise: Promise.resolve() };
    entry.promise = Promise.resolve()
      .then(read)
      .then(
        (value) => {
          if (this.entries.get(key) !== entry) return value;
          entry.size = size(value);
          this.size += entry.size;
          for (const [oldKey, old] of this.entries) {
            if (this.size <= this.limit) break;
            if (!old.size) continue;
            this.entries.delete(oldKey);
            this.size -= old.size;
          }
          return value;
        },
        (error) => {
          if (this.entries.get(key) === entry) this.entries.delete(key);
          throw error;
        },
      );
    this.entries.set(key, entry);
    return entry.promise as Promise<T>;
  }

  bytes(url: string): Promise<ArrayBuffer> {
    return this.get(`bytes:${url}`, () =>
      fetchOkActive(url, { signal: this.controller.signal }).then(
        (r: Response) => r.arrayBuffer(),
      ),
    );
  }

  pack(url: string): Promise<Uint8Array> {
    return this.get(`pack:${url}`, () => inflateAll(url));
  }

  tarf(url: string) {
    return this.get(
      `tarf:${url}`,
      async () => {
        const { downloadTarf, parseTarf } =
          await import("../live/tarf-shell.ts");
        return parseTarf(
          await downloadTarf(
            await fetchOk(url, { signal: this.controller.signal }),
          ),
        );
      },
      (replay: Tarf) =>
        replay.bsor.byteLength +
        [...(replay.mapFiles || [])].reduce((n, [, b]) => n + b.byteLength, 0),
    );
  }

  clear() {
    this.controller.abort();
    this.entries.clear();
    this.size = 0;
  }

  stats() {
    return {
      entries: this.entries.size,
      bytes: this.size,
      hits: this.hits,
      misses: this.misses,
    };
  }
}
