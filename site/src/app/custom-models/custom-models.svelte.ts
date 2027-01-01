import {
  pageModels,
  type BrowseState,
  type CustomModelsView,
  type Kind,
  type KindInfo,
  type KindView,
  type ProfilesView,
} from "../../islands/panel/custom-model-views.svelte.ts";
import {
  CustomModelError,
  CustomSession,
  custom_model_max_bytes,
  custom_model_md5,
  custom_profile_apply,
  custom_profile_check,
  custom_profile_options,
  custom_profile_remove,
  custom_profile_rename,
  custom_profile_save,
  custom_choice_settings,
  custom_url_name,
  custom_use_settings,
} from "../pkg/bsr_web.js";
import { defaults } from "../settings/settings.ts";
import { beatModsList, type BeatModsCard } from "./beatmods.ts";
import {
  LIBRARY_EVENT,
  addFile,
  findEntry,
  libraryEntries,
  loadLibrary,
  nameEntry,
  removeFile,
  type LibraryEntry,
} from "./library.ts";
import {
  acquire,
  convert,
  failure,
  fetchUrl,
  messageOf,
  release,
} from "./packs.ts";
import { sealedPack } from "./sealed.ts";
import {
  sourceBytes,
  sourceOf,
  type Progress,
  type Source,
  type Stage,
} from "./sources.ts";
import { PROFILE, PROFILES, wasmTables } from "./tables.ts";

// The model a replay names for its player, such as a TournamentAssistant player's shared saber.
export interface RecordedModel {
  // a ref as the saber settings take it: a file's URL or a sealed one
  source: string;
  fileName?: string;
}

interface ModelPlayer {
  custom_begin(source: number, kind: string, pack: Uint8Array): void;
  custom_step(source: number, budget: number): number;
  custom_parts(source: number, mask: number): void;
  custom_report(source: number): string;
  custom_cancel(source: number): void;
  custom_clear(source: number): void;
}

interface ModelSettings {
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

type Command =
  | { op: "load"; file: number; kind: Kind; source: Source }
  | { op: "forget"; file: number }
  | { op: "begin"; slot: number; file: number; kind: Kind }
  | { op: "parts"; slot: number; mask: number }
  | { op: "clear"; slot: number };

interface SlotFile {
  kind: Kind;
  source: Source;
  name: string;
  author: string;
}

const STEP_MS = 6;
const SETUP_MS = 120000;
const STEP_DRAWS = 2;

const pause = () => new Promise((resolve) => setTimeout(resolve, 0));

function newBrowse(): BrowseState {
  return {
    query: { search: "", platform: 0, tags: [], sort: "newest", page: 1 },
    page: null,
    loading: false,
    error: "",
  };
}

export class CustomModels implements CustomModelsView {
  readonly #player: ModelPlayer;
  readonly #settings: ModelSettings;
  readonly #session = new CustomSession();
  readonly #onActiveChange: () => void;
  readonly #packs = new Map<number, ArrayBuffer>();
  readonly #loads = new Map<number, symbol>();
  readonly #keys = new Map<number, string>();
  readonly #since = new Map<number, number>();
  readonly #browses: Record<Kind, number> = { saber: 0, note: 0, wall: 0 };
  #recorded: RecordedModel | null = null;
  #stepping = false;
  #gone = false;
  #version = $state(0);
  #library = $state.raw<LibraryEntry[]>(libraryEntries());
  readonly browsing = $state<Record<Kind, BrowseState>>({
    saber: newBrowse(),
    note: newBrowse(),
    wall: newBrowse(),
  });
  readonly adding = $state<Record<Kind, { line: string; error: boolean }>>({
    saber: { line: "", error: false },
    note: { line: "", error: false },
    wall: { line: "", error: false },
  });
  readonly #libraryChanged = () => {
    this.#library = libraryEntries();
    this.#session.retry();
    this.#run();
  };

  constructor(
    player: ModelPlayer,
    settings: ModelSettings,
    { onActiveChange = () => {} }: { onActiveChange?: () => void } = {},
  ) {
    this.#player = player;
    this.#settings = settings;
    this.#onActiveChange = onActiveChange;
    settings.onChange((_, key) => {
      if (key === null || wasmTables().watchedKeys.has(key)) this.#select();
    });
    window.addEventListener(LIBRARY_EVENT, this.#libraryChanged);
    loadLibrary().then(() => this.#select());
  }

  info(kind: Kind): KindInfo {
    return wasmTables().info[kind];
  }

  #values(
    keys: string[] = wasmTables().profileKeys,
  ): Record<string, unknown> {
    return Object.fromEntries(
      keys.map((key) => [key, this.#settings.get(key)]),
    );
  }

  #profilesText(): string {
    return JSON.stringify(this.#settings.get(PROFILES) ?? {});
  }

  #select() {
    if (this.#gone) return;
    const { profileKeys, playerSaberKeys } = wasmTables();
    this.#session.select(
      JSON.stringify(this.#values([...profileKeys, ...playerSaberKeys])),
      this.#recorded?.source,
    );
    this.#run();
  }

  // The saber the replay names for its player: drawn while the viewer uses no custom sabers and the player's settings
  // and saber apply.
  recordedSaber(saber: RecordedModel | null) {
    if (this.#recorded?.source === saber?.source) return;
    this.#recorded = saber;
    this.#select();
  }

  #run() {
    if (this.#gone) return;
    let drawn = false;
    for (;;) {
      const commands: Command[] = JSON.parse(this.#session.commands());
      if (!commands.length) break;
      for (const command of commands) {
        try {
          switch (command.op) {
            case "load":
              this.#load(command.file, command.kind, command.source);
              break;
            case "forget":
              this.#forget(command.file);
              break;
            case "begin":
              this.#player.custom_begin(
                command.slot,
                command.kind,
                new Uint8Array(this.#packs.get(command.file)!),
              );
              this.#since.set(command.slot, performance.now());
              break;
            case "parts":
              this.#player.custom_parts(command.slot, command.mask);
              drawn = true;
              break;
            case "clear":
              this.#player.custom_clear(command.slot);
              drawn = true;
              break;
          }
        } catch (error) {
          if (command.op === "begin")
            this.#session.installFailed(command.slot, messageOf(error));
          else console.warn("custom models", command, error);
        }
      }
    }
    this.#version++;
    if (drawn) this.#onActiveChange();
    if (this.#session.installing().length) this.#step();
  }

  #forget(file: number) {
    this.#loads.delete(file);
    this.#packs.delete(file);
    const key = this.#keys.get(file);
    this.#keys.delete(file);
    if (key) release(key);
  }

  async #load(file: number, kind: Kind, source: Source) {
    const load = Symbol();
    this.#loads.set(file, load);
    const live = () => !this.#gone && this.#loads.get(file) === load;
    const key = `${kind}|${source.text}`;
    this.#keys.set(file, key);
    const progress: Progress = (stage, name, author, icon) =>
      this.#progress(file, stage, name, author, icon);
    try {
      const pack = await acquire(key, async () =>
        source.type === "sealed"
          ? sealedPack(kind, String(source.value), progress)
          : convert(
              kind,
              await sourceBytes(
                kind,
                source,
                progress,
                this.#recordedName(source),
              ),
            ),
      );
      if (!live()) return;
      this.#loads.delete(file);
      this.#packs.set(file, pack);
      this.#session.converted(file);
    } catch (error) {
      if (!live()) return;
      this.#loads.delete(file);
      this.#keys.delete(file);
      release(key);
      console.warn(`${kind} from ${source.text}:`, error);
      this.#session.failed(file, messageOf(error));
    }
    this.#run();
  }

  #recordedName(source: Source): string | undefined {
    return source.type === "url" && source.value === this.#recorded?.source
      ? this.#recorded.fileName
      : undefined;
  }

  #progress(file: number, stage: Stage, name: string, author = "", icon = "") {
    this.#session.progress(file, stage, name, author, icon);
    this.#version++;
  }

  async #step() {
    if (this.#stepping) return;
    this.#stepping = true;
    try {
      for (;;) {
        if (this.#gone) return;
        const slots = [...this.#session.installing()];
        if (!slots.length) return;
        for (const slot of slots) {
          try {
            if (performance.now() - (this.#since.get(slot) ?? 0) > SETUP_MS)
              throw failure(this.#slotKind(slot), CustomModelError.GpuTimeout);
            if (this.#player.custom_step(slot, STEP_MS) === STEP_DRAWS) {
              this.#session.installed(slot, this.#player.custom_report(slot));
              this.#named(slot);
              this.#run();
            }
          } catch (error) {
            this.#session.installFailed(slot, messageOf(error));
            this.#run();
          }
        }
        await pause();
      }
    } finally {
      this.#stepping = false;
    }
  }

  #slotFile(slot: number): SlotFile | null {
    return JSON.parse(this.#session.slotFile(slot));
  }

  #slotKind(slot: number): Kind {
    return this.#slotFile(slot)?.kind ?? "saber";
  }

  #named(slot: number) {
    const file = this.#slotFile(slot);
    if (!file || !file.name) return;
    const entry = findEntry(file.kind, file.source.text);
    if (entry) nameEntry(entry.md5, file.name, file.author);
  }

  view(kind: Kind): KindView {
    void this.#version;
    return JSON.parse(
      this.#session.view(kind, JSON.stringify(this.#library)),
    ) as KindView;
  }

  enabled(kind: Kind): boolean {
    void this.#version;
    return !!this.#settings.get(wasmTables().info[kind].enabledKey);
  }

  choose(part: string, value: string) {
    this.#apply(JSON.parse(custom_choice_settings(part, value)));
  }

  use(kind: Kind, button: number, source: string) {
    this.#apply(JSON.parse(custom_use_settings(kind, button, source)));
  }

  #apply(pairs: [string, unknown][]) {
    for (const [key, value] of pairs) this.#settings.set(key, value);
    this.#session.retry();
    this.#run();
  }

  cardActive(kind: Kind, source: string): boolean[] {
    void this.#version;
    return [...this.#session.active(kind, source)].map(Boolean);
  }

  async add(kind: Kind, file: File) {
    const add = this.#addStart(kind, `Adding ${file.name}…`);
    try {
      if (file.size > custom_model_max_bytes())
        throw failure(kind, CustomModelError.TooBig);
      if (!file.size) throw failure(kind, CustomModelError.Unconvertible);
      await this.#keep(kind, add, file.name, await file.arrayBuffer());
    } catch (error) {
      this.#addFailed(kind, messageOf(error));
    }
  }

  async addUrl(kind: Kind, url: string) {
    const name = custom_url_name(url) || wasmTables().info[kind].unnamed;
    const add = this.#addStart(kind, `Downloading ${name}…`);
    try {
      await this.#keep(kind, add, name, await fetchUrl(kind, url.trim()));
    } catch (error) {
      this.#addFailed(kind, messageOf(error));
    }
  }

  #addStart(kind: Kind, line: string): number {
    if (this.#gone) return 0;
    const add = this.#session.addStart(kind, line);
    this.#addLine(kind);
    return add;
  }

  #addFailed(kind: Kind, error: string) {
    if (this.#gone) return;
    this.#session.addFailed(kind, error);
    this.#addLine(kind);
  }

  #addLine(kind: Kind) {
    const { line, error } = JSON.parse(this.#session.addLine(kind));
    const state = this.adding[kind];
    state.line = line;
    state.error = error;
  }

  async #keep(kind: Kind, add: number, name: string, bytes: ArrayBuffer) {
    const md5 = custom_model_md5(new Uint8Array(bytes));
    const kept = await addFile(
      {
        md5,
        kind,
        file: name,
        name: "",
        author: "",
        size: bytes.byteLength,
        added: Date.now(),
      },
      bytes,
    );
    if (!this.#gone) {
      const used = this.#session.addKept(kind, add, kept);
      this.#addLine(kind);
      if (!used) return;
    }
    const entry = findEntry(kind, md5);
    this.use(
      kind,
      wasmTables().info[kind].addButton,
      entry ? sourceOf(entry) : md5,
    );
  }

  async remove(kind: Kind, md5: string) {
    const entry = libraryEntries().find((e) => e.md5 === md5);
    if (!entry) return;
    const refs = new Set([md5, sourceOf(entry)]);
    for (const part of wasmTables().info[kind].parts)
      if (refs.has(String(this.#settings.get(part.key) ?? "")))
        this.#settings.set(part.key, "");
    await removeFile(md5);
  }

  async browse(kind: Kind) {
    const state = this.browsing[kind];
    const platforms = wasmTables().info[kind].platforms;
    const type = (platforms[state.query.platform] ?? platforms[0]).type;
    const request = ++this.#browses[kind];
    const latest = () => request === this.#browses[kind];
    state.loading = true;
    try {
      const list = await beatModsList(type);
      if (!latest()) return;
      state.page = JSON.parse(list.browse(JSON.stringify(state.query)));
      state.query.page = state.page!.page;
      state.error = "";
    } catch (error) {
      if (!latest()) return;
      state.error = messageOf(error);
      state.page = null;
    } finally {
      if (latest()) state.loading = false;
    }
  }

  useCard(kind: Kind, button: number, card: BeatModsCard) {
    this.use(kind, button, card.source);
  }

  profiles(): ProfilesView {
    void this.#version;
    const current = String(this.#settings.get(PROFILE) ?? "");
    const options: [string, string][] = JSON.parse(
      custom_profile_options(
        this.#profilesText(),
        current,
        JSON.stringify(this.#values()),
        JSON.stringify(profileDefaults()),
      ),
    );
    return {
      options,
      current: options.some(([name]) => name === current) ? current : "",
    };
  }

  checkProfile(
    name: string,
    renaming?: string,
  ): { name?: string; error?: string } {
    return JSON.parse(
      custom_profile_check(this.#profilesText(), name, renaming),
    );
  }

  applyProfile(name: string) {
    if (!name) {
      this.#settings.set(PROFILE, "");
      return;
    }
    const pairs: [string, unknown][] | null = JSON.parse(
      custom_profile_apply(
        this.#profilesText(),
        name,
        JSON.stringify(profileDefaults()),
      ),
    );
    if (pairs) this.#apply(pairs);
  }

  saveProfile(name: string) {
    const profiles = custom_profile_save(
      this.#profilesText(),
      name,
      JSON.stringify(this.#values()),
    );
    this.#settings.set(PROFILES, JSON.parse(profiles));
    this.#settings.set(PROFILE, name);
  }

  renameProfile(from: string, to: string) {
    const profiles = custom_profile_rename(this.#profilesText(), from, to);
    this.#settings.set(PROFILES, JSON.parse(profiles));
    if (this.#settings.get(PROFILE) === from) this.#settings.set(PROFILE, to);
  }

  deleteProfile(name: string) {
    const profiles = custom_profile_remove(this.#profilesText(), name);
    this.#settings.set(PROFILES, JSON.parse(profiles));
    if (this.#settings.get(PROFILE) === name) this.#settings.set(PROFILE, "");
  }

  snapshot(kind: Kind) {
    void this.#version;
    return JSON.parse(this.#session.snapshot(kind));
  }

  slots(): { slot: number; kind: Kind; source: string; name: string }[] {
    void this.#version;
    const out = [];
    for (let slot = 0; slot < 8; slot++) {
      const file = this.#slotFile(slot);
      if (file)
        out.push({
          slot,
          kind: file.kind,
          source: file.source.text,
          name: file.name,
        });
    }
    return out;
  }

  uploads(): string[] {
    void this.#version;
    return this.#session.uploads();
  }

  get settled(): boolean {
    void this.#version;
    return this.#session.settled();
  }

  dispose() {
    this.#gone = true;
    for (const file of [...this.#keys.keys(), ...this.#loads.keys()])
      this.#forget(file);
    this.#packs.clear();
    window.removeEventListener(LIBRARY_EVENT, this.#libraryChanged);
    if (pageModels.models === this) delete pageModels.models;
    this.#session.free();
  }
}

function profileDefaults(): Record<string, unknown> {
  const all = defaults();
  return Object.fromEntries(
    wasmTables().profileKeys.map((key) => [key, all[key]]),
  );
}

export function customModels(
  player: ModelPlayer,
  settings: ModelSettings,
  {
    headless = false,
    onActiveChange,
  }: { headless?: boolean; onActiveChange?: () => void } = {},
): CustomModels {
  const models = new CustomModels(player, settings, { onActiveChange });
  if (!headless) pageModels.models = models;
  return models;
}
