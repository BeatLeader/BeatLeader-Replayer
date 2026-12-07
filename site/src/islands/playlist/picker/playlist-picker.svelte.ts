// The context menu's "Add to playlist": the replay into or out of the viewer's replay playlists, with a note, or a new one.
import type { IconPaths } from "#lib/icons.ts";
import { bodyOf, createApi, statusOf, type Api, type Network } from "../api.ts";
import type {
  Library,
  PickerRow,
  ReplayRef,
  UserPlaylist,
} from "../library.ts";

const NOTE_SAVE_DELAY = 700;

// What the picker asks of ./lazy.ts.
export interface PickerActions {
  // the replay playing as the playlist API names it: the panel's entry, else the score playing; null for none
  currentReplay(): ReplayRef | null;
  // the picker changed the playlist: the panel reloads it if it shows it
  changed(playlistId: number): void;
}

export interface PickerServices extends Network {
  icons: IconPaths;
  library: Library;
}

interface Client {
  actions: PickerActions;
  services: PickerServices;
  api: Api;
  website: string;
}

export class PlaylistPicker {
  shown = $state(false);
  creating = $state(false);
  status = $state("");
  noteHint = $state("");
  notePlaceholder = $state<string>();
  // null while the viewer's playlists load
  rows = $state.raw<(PickerRow & { id: number })[] | null>(null);
  busyId = $state<number | null>(null);
  note: HTMLTextAreaElement | undefined;
  titleInput: HTMLInputElement | undefined;

  readonly #client: Client | null;
  #replay: ReplayRef | null = null;
  #playlists: UserPlaylist[] | null = null;
  #noteTimer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    actions: PickerActions | null = null,
    services: PickerServices | null = null,
  ) {
    this.#client =
      actions && services
        ? {
            actions,
            services,
            api: createApi(services),
            website: services.library.websiteUrl(location.host),
          }
        : null;
  }

  // #playlistPicker's `open` follows the dialog; a click on its backdrop closes it.
  start(host: HTMLElement) {
    $effect.root(() => {
      $effect(() => {
        host.classList.toggle("open", this.shown);
      });
    });
    host.addEventListener("click", (e) => {
      if (e.target === host) this.close();
    });
    // the page's hotkeys stay off while the dialog is open
    document.addEventListener(
      "keydown",
      (e) => {
        if (!this.shown) return;
        if (e.key === "Escape") this.close();
        e.stopPropagation();
      },
      true,
    );
  }

  #use(): Client {
    if (!this.#client)
      throw new Error('"Add to playlist" runs in the browser only');
    return this.#client;
  }

  get #library(): Library {
    return this.#use().services.library;
  }

  async open() {
    const replay = this.#use().actions.currentReplay();
    this.#replay = replay;
    if (!replay) return;
    const library = this.#library;
    this.#playlists = null;
    if (this.note) this.note.value = "";
    this.notePlaceholder = library.pickerNote([], replay).placeholder;
    this.noteHint = "";
    this.status = "Loading your playlists...";
    this.creating = false;
    this.shown = true;
    this.render();
    try {
      const playlists =
        await this.#use().api<UserPlaylist[]>("/v2/user/playlists");
      this.#playlists = library.editablePlaylists(playlists);
      this.status = "";
      this.loadNote();
    } catch {
      this.status = "Couldn't load your playlists.";
    }
    this.render();
  }

  close() {
    this.flushNote();
    this.shown = false;
  }

  loadNote() {
    const note = this.#library.pickerNote(
      this.#playlists || [],
      this.#replay as ReplayRef,
    );
    if (this.note) this.note.value = note.value;
    this.notePlaceholder = note.placeholder;
    this.noteHint = this.#hint(false);
  }

  #hint(saved: boolean): string {
    return this.#library.noteHint(
      this.#playlists || [],
      this.#replay as ReplayRef,
      saved,
    );
  }

  noteInput() {
    this.noteHint = this.#hint(false);
    if (this.#noteTimer) clearTimeout(this.#noteTimer);
    this.#noteTimer = setTimeout(() => this.saveNote(), NOTE_SAVE_DELAY);
  }

  flushNote() {
    if (this.#noteTimer) this.saveNote();
  }

  // The note to every playlist that has the replay, where it differs.
  async saveNote() {
    if (this.#noteTimer) clearTimeout(this.#noteTimer);
    this.#noteTimer = null;
    const library = this.#library;
    const playlists = this.#playlists || [];
    const note = this.note?.value ?? "";
    const targets = library
      .noteTargets(playlists, this.#replay as ReplayRef, note)
      .map(([playlist, item]) => ({
        playlist: playlists[playlist],
        entry: playlists[playlist].items[item],
      }));
    if (!targets.length) return;
    const description = note.trim();
    try {
      await Promise.all(
        targets.map(({ playlist, entry }) => {
          entry.description = description;
          const request = library.editRequest({
            kind: "note",
            item: entry.id,
            description,
          });
          return this.#use().api(`/v2/playlist/${playlist.id}${request.path}`, {
            method: request.method,
            body: request.body,
          });
        }),
      );
      this.noteHint = this.#hint(true);
    } catch (error) {
      this.status = library.errorText(
        statusOf(error),
        bodyOf(error),
        "Couldn't save the note.",
      );
    }
    targets.forEach(({ playlist }) => this.#use().actions.changed(playlist.id));
  }

  async toggle(index: number) {
    const playlist = (this.#playlists || [])[index];
    if (!playlist) return;
    const library = this.#library;
    const { api, actions } = this.#use();
    const replay = this.#replay as ReplayRef;
    this.busyId = playlist.id;
    this.status = "";
    this.render();
    const at = library.entryIndex(playlist, replay);
    try {
      if (at !== undefined) {
        const entry = playlist.items[at];
        const request = library.editRequest({ kind: "remove", item: entry.id });
        await api(`/v2/playlist/${playlist.id}${request.path}`, {
          method: request.method,
        });
        playlist.items = playlist.items.filter((item) => item !== entry);
      } else {
        const result = await api<{ items: UserPlaylist["items"] }>(
          `/v2/playlist/${playlist.id}/items`,
          {
            method: "POST",
            body: library.addBody(replay, this.note?.value ?? ""),
          },
        );
        playlist.items.push(result.items[0]);
      }
      actions.changed(playlist.id);
    } catch (error) {
      this.status = library.errorText(
        statusOf(error),
        bodyOf(error),
        "Couldn't change the playlist.",
      );
    }
    this.busyId = null;
    this.noteHint = this.#hint(false);
    this.render();
  }

  newPlaylist() {
    this.creating = true;
    this.titleInput?.focus();
  }

  async create() {
    const title = (this.titleInput?.value ?? "").trim();
    if (!title) return;
    const library = this.#library;
    this.status = "";
    try {
      const playlist = await this.#use().api<UserPlaylist>(
        "/v2/playlist?type=replays",
        {
          method: "POST",
          body: library.createBody(
            title,
            this.#replay as ReplayRef,
            this.note?.value ?? "",
          ),
        },
      );
      (this.#playlists as UserPlaylist[]).unshift(playlist);
      this.creating = false;
    } catch (error) {
      this.status = library.errorText(
        statusOf(error),
        bodyOf(error),
        "Couldn't create the playlist.",
      );
    }
    this.noteHint = this.#hint(false);
    this.render();
  }

  render() {
    const playlists = this.#playlists;
    this.rows =
      playlists && this.#replay
        ? this.#library
            .pickerRows(playlists, this.#replay, this.#use().website)
            .map((row, i) => ({ ...row, id: playlists[i].id }))
        : null;
  }
}
