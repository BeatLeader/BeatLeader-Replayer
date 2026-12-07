// An editor's changes to the playlist: its title and description, visibility, cover, items' order and notes; a copy.
import { bodyOf, statusOf } from "../api.ts";
import type { Edit, Item, PlaylistData } from "../library.ts";
import type { PlaylistPanel } from "./playlist-panel.svelte.ts";
import type { PlaylistClient } from "./types.ts";

export class PlaylistEditing {
  editingInfo = $state(false);
  copying = $state(false);
  // the item whose note is being edited
  noteEditing = $state<number | null>(null);
  titleInput: HTMLInputElement | undefined;
  descriptionInput: HTMLTextAreaElement | undefined;
  readonly #panel: PlaylistPanel;
  readonly #client: () => PlaylistClient;
  // edits run in order
  #mutations: Promise<unknown> = Promise.resolve();

  constructor(panel: PlaylistPanel, client: () => PlaylistClient) {
    this.#panel = panel;
    this.#client = client;
  }

  get #library() {
    return this.#client().services.library;
  }

  isEditing(): boolean {
    return this.noteEditing !== null || this.editingInfo;
  }

  // after the edits sent before it
  queue(task: () => Promise<void>) {
    this.#mutations = this.#mutations.then(task);
  }

  // An edit is shown at once (`apply`) and sent after the edits before it; the playlist reloads when the answer is not
  // the next revision (someone else changed it meanwhile) or the edit failed. `file`: the cover's body.
  mutate(
    edit: Edit,
    apply?: () => void,
    file?: File,
  ): Promise<{ cover?: string } | null> {
    const panel = this.#panel;
    if (apply) {
      apply();
      panel.render();
    }
    const library = this.#library;
    const { api } = this.#client();
    const request = library.editRequest(edit);
    const playlistId = panel.playlistId;
    const result = this.#mutations.then(async () => {
      if (playlistId !== panel.playlistId || !panel.playlist) return null;
      const revision = panel.playlist.revision;
      try {
        const answer = await api(
          `/v2/playlist/${panel.playlist.id}${request.path}`,
          { method: request.method, body: file ?? request.body },
        );
        if (playlistId !== panel.playlistId) return null;
        if (library.isNextRevision(revision, answer)) {
          panel.playlist.revision = answer.revision;
          return answer;
        }
      } catch (error) {
        if (playlistId !== panel.playlistId) return null;
        panel.flash(library.saveError(statusOf(error), bodyOf(error)), true);
      }
      await panel.reload();
      return null;
    });
    this.#mutations = result;
    return result;
  }

  editInfo() {
    const playlist = this.#panel.playlist;
    if (!playlist || !this.titleInput || !this.descriptionInput) return;
    this.titleInput.value = playlist.title || "";
    this.descriptionInput.value = playlist.description || "";
    this.editingInfo = true;
    this.titleInput.focus();
  }

  submitInfo() {
    const panel = this.#panel;
    const change = this.#library.infoChange(
      this.titleInput?.value ?? "",
      this.descriptionInput?.value ?? "",
      panel.playlist?.title ?? "",
      panel.playlist?.description || "",
    );
    this.editingInfo = false;
    if (!change || !panel.playlist) return;
    const [title, description] = change;
    this.mutate({ kind: "info", title, description }, () => {
      const playlist = panel.playlist as PlaylistData;
      playlist.title = title;
      playlist.description = description;
    });
  }

  toggleVisibility() {
    const panel = this.#panel;
    if (!panel.playlist) return;
    const isPublic = !panel.playlist.isPublic;
    this.mutate(
      { kind: "visibility", public: isPublic },
      () => ((panel.playlist as PlaylistData).isPublic = isPublic),
    );
  }

  uploadCover(file: File | undefined) {
    if (!file) return;
    const panel = this.#panel;
    if (this.#library.coverTooBig(file.size)) {
      panel.flash("The cover must be smaller than 5 MB.", true);
      return;
    }
    this.mutate({ kind: "cover" }, undefined, file).then((result) => {
      if (result && panel.playlist) {
        panel.playlist.cover = result.cover;
        panel.renderHeader();
      }
    });
  }

  async copyPlaylist() {
    const library = this.#library;
    const panel = this.#panel;
    const client = this.#client();
    this.copying = true;
    try {
      const copy = await client.api<{ id: number; skipped?: number }>(
        library.readPath(panel.playlistId as string) + "/copy",
        { method: "POST" },
      );
      panel.flash(library.copyMessage(copy.skipped), false, {
        text: "Open the copy",
        href: `${client.website}/playlist/${copy.id}`,
      });
    } catch (error) {
      panel.flash(library.copyError(statusOf(error), bodyOf(error)), true);
    }
    this.copying = false;
  }

  moveItem(item: Item, target: Item, after: boolean) {
    const panel = this.#panel;
    const move = this.#library.moved(
      panel.items.length,
      panel.items.indexOf(item),
      panel.items.indexOf(target),
      after,
    );
    if (!move) return;
    const items = move.order.map((i) => panel.items[i]);
    const previous = move.after === null ? null : panel.items[move.after].id;
    this.mutate(
      { kind: "move", item: item.id, after: previous },
      () => (panel.items = items),
    );
  }

  removeItem(item: Item) {
    const panel = this.#panel;
    this.mutate({ kind: "remove", item: item.id }, () => {
      panel.items = panel.items.filter((other) => other !== item);
      (panel.playlist as PlaylistData).itemCount = panel.items.length;
    });
  }

  editNote(item: Item) {
    if (this.noteEditing !== null) this.#panel.render();
    this.noteEditing = item.id;
  }

  saveNote(item: Item, note: string) {
    const description = this.#library.noteChange(note, item.description || "");
    if (description === undefined) {
      this.#panel.render();
      return;
    }
    this.mutate({ kind: "note", item: item.id, description }, () => {
      item.description = description;
      (item.entries || []).forEach(
        (entry) => (entry.description = description),
      );
    });
  }
}
