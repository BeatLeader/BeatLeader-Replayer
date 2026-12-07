// What the items play: a map item one entry per difficulty (loaded ENTRY_BATCH items at a time for the pick settings), a
// replay item itself.
import type { Entry, Item } from "../library.ts";
import type { PlaylistPanel } from "./playlist-panel.svelte.ts";
import type { PlaylistClient } from "./types.ts";

const ENTRY_BATCH = 3;

export class ItemEntries {
  readonly #panel: PlaylistPanel;
  readonly #client: () => PlaylistClient;
  // the pick and difficulty settings the loaded entries are for
  #pickSettings = "";

  constructor(panel: PlaylistPanel, client: () => PlaylistClient) {
    this.#panel = panel;
    this.#client = client;
  }

  start() {
    this.#pickSettings = this.#currentPickSettings();
  }

  of(item: Item): Entry[] | undefined {
    if (this.#panel.isMapPlaylist()) return item.entries;
    return item.hidden ? [] : [item];
  }

  #currentPickSettings(): string {
    const { services } = this.#client();
    return `${services.settings.get("playlistPick")}/${services.library.difficultyMode(services.settings.get("playlistDifficulties"))}`;
  }

  load(item: Item): Promise<Entry[]> {
    const panel = this.#panel;
    const entries = this.of(item);
    if (entries) return Promise.resolve(entries);
    if (!item.loading) {
      const { entries: mapEntries } = this.#client();
      const index = panel.items.indexOf(item);
      const batch = panel.items
        .slice(index, index + ENTRY_BATCH)
        .filter((other) => !other.entries && !other.loading);
      const pickSettings = this.#pickSettings;
      const request = (
        panel.isLocal()
          ? mapEntries.local(batch)
          : mapEntries.remote(panel.playlistId as string, batch)
      ).then(
        (entries) => {
          if (pickSettings !== this.#pickSettings) return;
          batch.forEach((other) => {
            other.entries = entries.filter(
              (entry) => entry.itemId === other.id,
            );
            other.loading = null;
            panel.renderRow(other);
          });
          panel.updateCurrent();
        },
        (error) => {
          batch.forEach((other) => (other.loading = null));
          throw error;
        },
      );
      batch.forEach((other) => {
        other.loading = request.then(() => other.entries || []);
        other.loading.catch(() => {});
      });
    }
    return item.loading as Promise<Entry[]>;
  }

  // the next map's entries, ahead of its turn
  prefetchNext() {
    const panel = this.#panel;
    const next =
      panel.isMapPlaylist() &&
      panel.currentIndex >= 0 &&
      panel.items[panel.currentIndex + 1];
    if (next) this.load(next).catch(() => {});
  }

  settingsChanged() {
    const panel = this.#panel;
    const pickSettings = this.#currentPickSettings();
    if (pickSettings === this.#pickSettings) return;
    this.#pickSettings = pickSettings;
    if (!panel.isMapPlaylist()) return;
    panel.cancelNavigation();
    panel.items.forEach((item) => {
      item.entries = undefined;
      item.loading = null;
    });
    panel.render();
    const current = panel.items[panel.currentIndex];
    if (current) this.load(current).catch(() => {});
  }
}
