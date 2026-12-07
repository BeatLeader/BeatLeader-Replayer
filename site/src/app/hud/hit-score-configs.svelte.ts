// The Hit scores tab's configs (HitScoreVisualizer by Eris, MIT, github.com/ErisApps/HitScoreVisualizer): built-ins, the viewer's, BeatLeader's.
import { currentUser, fetchWithLogin, getApiUrl, net } from "../net/net.ts";
import * as hsv from "./hsv-config.ts";
import type { HsvJson } from "./hsv-edit.ts";
import {
  hsv_clip_name,
  hsv_created_message,
  hsv_deleted_message,
  hsv_entry,
  hsv_local_id,
  hsv_local_name,
  hsv_new_name,
  hsv_playing,
  hsv_restored_message,
  hsv_rows,
  hsv_save_name,
  hsv_server_id,
  hsv_server_name,
} from "../pkg/bsr_web.js";

export const loadHsvEdit = () => import("./hsv-edit.ts");

const SAVE_DELAY = 1000;
export const MAX_BYTES = 64 * 1024;

export type EntryKind = "game" | "master" | "hsv";

interface Playing {
  plays: "shared" | "player" | "recorded" | "game" | "master" | "hsv";
  label: string;
  load: string | null;
}

interface Place {
  local?: number;
  server?: number;
}

export interface ConfigSettings {
  settings: { hitScoreConfigs?: LocalConfig[] };
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  sync(key?: string | null): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

export interface HitScoresLook {
  player: unknown;
  setEntry(entry: { kind: EntryKind; config: unknown }): void;
}

export interface LocalConfig {
  id: string;
  name: string;
  config: HsvJson;
  updated: number;
  from?: string;
}

export interface ServerConfig {
  id: number | string;
  name: string;
  isPublic?: boolean;
  selected?: boolean;
  size?: number;
}

export interface Entry {
  id: string;
  name: string;
  kind: EntryKind;
  json: HsvJson | null;
  editable: boolean;
  note?: string;
  local?: LocalConfig;
  server?: ServerConfig;
}

export interface ListRow {
  id: string;
  name: string;
  note: string;
  tag: string;
  local?: LocalConfig;
  server?: ServerConfig;
}

export interface Message {
  text: string;
  error: boolean;
  action: { label: string; run: () => void } | null;
}

interface Shared {
  id: string;
  name: string;
  config: unknown;
  json: HsvJson;
}

type Loaded = ReturnType<typeof hsv.loadConfig>;
type Fetched = Loaded & { name: string; info: ServerConfig; json: HsvJson };

const utf8Bytes = (s: string) => new TextEncoder().encode(s).length;
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value));
const asJson = (v: unknown) => JSON.stringify(v) ?? "null";

// The text's contents replace the object's, which stays the same object.
export function replaceContents(target: HsvJson, source: HsvJson) {
  for (const key of Object.keys(target)) delete target[key];
  Object.assign(target, source);
}

export class HitScoreConfigs {
  readonly hitScores: HitScoresLook;
  readonly settings: ConfigSettings;
  readonly gameView: boolean;
  user = $state<{ role?: string } | null | undefined>(undefined);
  server = $state<ServerConfig[] | null>(null);
  serverError = $state("");
  urlConfig = $state.raw<Shared | null>(null);
  message = $state<Message>({ text: "", error: false, action: null });
  active = $state("");
  creating = $state(false);
  importMode = $state<"paste" | "url" | null>(null);
  scrollTo = $state<"start" | "editor" | null>(null);
  #version = $state(0);
  #serverConfigs = new Map<string, HsvJson>();
  #loadingServer = new Set<string>();
  #builtinJson = new Map<string, HsvJson | null>();
  #saveTimers: Record<string, number> = {};
  #playerConfig: { id: string; name: string; config: unknown } | null = null;
  #playerConfigId: string | null = null;
  #recordedConfig: unknown = null;

  constructor(
    hitScores: HitScoresLook,
    settings: ConfigSettings,
    { gameView = false, headless = false } = {},
  ) {
    this.hitScores = hitScores;
    this.settings = settings;
    this.gameView = gameView;
    const values = settings.settings;
    if (!Array.isArray(values.hitScoreConfigs)) values.hitScoreConfigs = [];
    if (headless) {
      settings.onChange(() => this.resolve());
      this.resolve();
      return;
    }
    settings.onChange((_, key) => {
      if (
        key === null ||
        key === "applyPlayerSettings" ||
        key === "hitScores" ||
        key === "hitScoreItalics"
      )
        this.resolve();
      if (
        key === null ||
        key === "hitScoreItalics" ||
        key === "hitScoreConfig" ||
        key === "hitScoreConfigs"
      )
        this.#version++;
    });
    currentUser().then((data: { player?: { role?: string } } | null) => {
      this.user = data && data.player ? data.player : null;
      if (this.user) this.loadServer();
    });
    const shared = new URLSearchParams(location.search).get("hsvConfig");
    if (shared && !gameView) this.#openShared(shared);
    this.resolve();
  }

  async #openShared(text: string) {
    const id = (await loadHsvEdit()).configIdOf(text);
    if (!id) return;
    try {
      const fetched = await this.fetchConfig(id, false);
      if (!fetched.usable)
        throw new Error(
          fetched.error || hsv.stateDescription(fetched.state, fetched.config),
        );
      this.urlConfig = {
        id,
        name: fetched.name,
        config: fetched.config,
        json: fetched.json,
      };
      this.say(
        `Shared config "${fetched.name}" plays on this page (import it to keep it).`,
      );
      this.resolve();
    } catch (error) {
      this.say(
        `The shared config ${id} could not be loaded: ${(error as Error).message}`,
        true,
      );
    }
  }

  get local(): LocalConfig[] {
    void this.#version;
    return this.settings.settings.hitScoreConfigs!;
  }

  saveLocal() {
    this.settings.sync("hitScoreConfigs");
  }

  get selectedId(): string {
    void this.#version;
    return (this.settings.get("hitScoreConfig") as string) || "master";
  }

  get italics(): boolean {
    void this.#version;
    return this.settings.get("hitScoreItalics") !== false;
  }

  get player(): unknown {
    return this.hitScores.player;
  }

  select(id: string) {
    this.settings.set("hitScoreConfig", id);
    this.resolve();
  }

  #builtin(id: string): HsvJson | null {
    if (!this.#builtinJson.has(id))
      this.#builtinJson.set(id, hsv.builtinJson(id));
    return this.#builtinJson.get(id)!;
  }

  entryOf(id: string): Entry | null {
    void this.#version;
    const found = hsv_entry(id, asJson(this.local), asJson(this.server || []));
    if (found === undefined) return null;
    const {
      local,
      server,
      ...entry
    }: Omit<Entry, "json" | "local" | "server"> & Place = JSON.parse(found);
    if (local !== undefined) {
      const l = this.local[local];
      return { ...entry, json: l.config, local: l };
    }
    if (server !== undefined) {
      const info = this.server![server];
      return {
        ...entry,
        json: this.#serverConfigs.get(String(info.id)) || null,
        server: info,
      };
    }
    return { ...entry, json: this.#builtin(id) };
  }

  get selected(): Entry | null {
    return this.entryOf(this.selectedId);
  }

  get rows(): ListRow[] {
    const rows: (Omit<ListRow, "local" | "server"> & Place)[] = JSON.parse(
      hsv_rows(asJson(this.local), asJson(this.server || [])),
    );
    return rows.map(({ local, server, ...row }) => ({
      ...row,
      ...(local !== undefined && { local: this.local[local] }),
      ...(server !== undefined && { server: this.server![server] }),
    }));
  }

  recordedProfile(profile: { json: unknown } | null = null) {
    const result = profile && hsv.loadConfig(profile.json);
    this.#recordedConfig = result && result.usable ? result.config : null;
    this.resolve();
  }

  resolve() {
    const settings = {
      hitScores: this.settings.get("hitScores"),
      applyPlayerSettings: this.settings.get("applyPlayerSettings"),
      hitScoreConfig: this.settings.get("hitScoreConfig"),
    };
    const answer = hsv_playing(
      asJson(settings),
      this.gameView,
      this.urlConfig ? String(this.urlConfig.name) : undefined,
      this.#playerConfig ? String(this.#playerConfig.name) : undefined,
      !!this.#recordedConfig,
      asJson(this.local),
      asJson(this.server || []),
      asJson([...this.#serverConfigs]),
    );
    const { plays, label, load }: Playing = JSON.parse(answer.answer());
    const config = answer.take_config();
    answer.free();
    if (load !== null) this.loadServerConfig(load);
    let entry: { kind: EntryKind; config: unknown };
    if (plays === "shared")
      entry = { kind: "hsv", config: this.urlConfig!.config };
    else if (plays === "player")
      entry = { kind: "hsv", config: this.#playerConfig!.config };
    else if (plays === "recorded")
      entry = { kind: "hsv", config: this.#recordedConfig };
    else if (plays === "game") entry = { kind: "game", config: null };
    else if (plays === "hsv")
      entry = { kind: "hsv", config: hsv.adoptConfig(config!) };
    else entry = { kind: "master", config: hsv.masterConfig() };
    this.hitScores.setEntry(entry);
    this.active = label;
  }

  addLocal(name: string, json: HsvJson, extra: { from?: string } = {}): string {
    const id = Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
    this.settings.settings.hitScoreConfigs!.push({
      id,
      name: hsv_local_name(String(name)),
      config: clone(json),
      updated: Date.now(),
      ...extra,
    });
    this.saveLocal();
    this.select(hsv_local_id(id));
    return id;
  }

  // Broken / Incompatible / NewerVersion refuse; an old one is migrated; one failing validation is kept to fix.
  async importText(text: string, name: string): Promise<boolean> {
    const r = (await loadHsvEdit()).importText(text, name);
    if ("error" in r) {
      this.say(r.error, true);
      return false;
    }
    this.addLocal(name || "Imported config", r.config);
    this.say(r.message, r.warns);
    return true;
  }

  async importFile(file: File) {
    const name = (await loadHsvEdit()).importName(file.name);
    await this.importText(await file.text(), name);
  }

  async runImport(text: string): Promise<boolean> {
    if (this.importMode === "paste")
      return this.importText(text, "Pasted config");
    const link = text.trim();
    if (!link) return false;
    const edit = await loadHsvEdit();
    const id = edit.configIdOf(link);
    try {
      if (id) {
        const fetched = await this.fetchConfig(id, true);
        if (!fetched.config)
          throw new Error(
            fetched.error || hsv.stateDescription(fetched.state, null),
          );
        this.addLocal(
          fetched.name || `BeatLeader config ${id}`,
          fetched.json || hsv.writeConfig(fetched.config),
          { from: id },
        );
        this.say(`Imported BeatLeader config "${fetched.name}".`);
        return true;
      }
      const res = await fetch(link);
      if (!res.ok) throw new Error(`${res.status} ${res.statusText}`);
      const url = new URL(link, location.href);
      const file = /^https?:$/.test(url.protocol)
        ? decodeURIComponent(url.pathname.split("/").pop() || "")
        : "";
      return await this.importText(
        await res.text(),
        edit.importName(file) || "Imported config",
      );
    } catch (error) {
      this.say(`Not imported: ${(error as Error).message}`, true);
      return false;
    }
  }

  async exportSelected() {
    const entry = this.selected;
    if (!entry || !entry.json) {
      this.say(
        "The game's look is not a HitScoreVisualizer config: nothing to export.",
        true,
      );
      return;
    }
    const name = (await loadHsvEdit()).exportName(entry.name);
    const blob = new Blob([JSON.stringify(entry.json, null, 2)], {
      type: "application/json",
    });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = name;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
  }

  say(text: string, error = false, action: Message["action"] = null) {
    this.message = { text, error, action };
  }

  edit(id: string) {
    if (this.selectedId !== id) this.select(id);
    this.scrollTo = "editor";
  }

  startCreating() {
    this.creating = true;
    this.scrollTo = "start";
  }

  create(name: string, json: HsvJson, from: string) {
    const n = hsv_new_name(name);
    this.creating = false;
    this.addLocal(n, json);
    this.say(hsv_created_message(n, from));
  }

  renameLocal(local: LocalConfig, name: string) {
    local.name = hsv_clip_name(name);
    this.saveLocal();
  }

  removeLocal(id: string) {
    const list = this.settings.settings.hitScoreConfigs!;
    const i = list.findIndex((x) => x.id === id);
    if (i < 0) return;
    const [removed] = list.splice(i, 1);
    const wasSelected = this.selectedId === hsv_local_id(id);
    this.saveLocal();
    if (wasSelected) this.select("master");
    this.say(hsv_deleted_message(String(removed.name)), false, {
      label: "Undo",
      run: () => {
        list.splice(Math.min(i, list.length), 0, removed);
        this.saveLocal();
        if (wasSelected) this.select(hsv_local_id(id));
        this.say(hsv_restored_message(String(removed.name)));
      },
    });
  }

  async fetchConfig(id: string, withLogin: boolean): Promise<Fetched> {
    const url = `${getApiUrl()}/hsvconfig/${id}`;
    const res: Response = withLogin
      ? await fetchWithLogin(url)
      : await fetch(net(url));
    if (!res.ok)
      throw new Error(
        res.status === 404
          ? "no such config, or it is private"
          : `${res.status} ${(await res.text()).slice(0, 200)}`,
      );
    const data = await res.json();
    const loaded = hsv.loadConfig(data.config);
    return { ...loaded, name: data.name, info: data, json: data.config };
  }

  // profileSettings.hsvConfigId is left out when unset or when the player's role shows no profile settings.
  replayPlayer(
    player: {
      profileSettings?: { hsvConfigId?: number | string | null };
    } | null,
  ) {
    const id =
      player &&
      player.profileSettings &&
      player.profileSettings.hsvConfigId != null
        ? String(player.profileSettings.hsvConfigId)
        : null;
    if (id === this.#playerConfigId) return;
    this.#playerConfigId = id;
    this.#playerConfig = null;
    this.resolve();
    if (!id || this.gameView) return;
    this.fetchConfig(id, true)
      .then((fetched) => {
        if (this.#playerConfigId !== id) return;
        if (fetched.usable)
          this.#playerConfig = {
            id,
            name: fetched.name,
            config: fetched.config,
          };
        this.resolve();
      })
      .catch(() => {});
  }

  async loadServer() {
    try {
      const res: Response = await fetchWithLogin(
        `${getApiUrl()}/user/hsvconfigs`,
      );
      if (res.status === 401) this.server = null;
      else if (res.ok) this.server = await res.json();
      else {
        this.server = null;
        this.serverError =
          res.status === 404
            ? "BeatLeader doesn't keep hit score configs yet."
            : `${res.status}`;
      }
    } catch (e) {
      this.server = null;
    }
    this.resolve();
  }

  async loadServerConfig(id: string) {
    if (this.#serverConfigs.has(id) || this.#loadingServer.has(id)) return;
    this.#loadingServer.add(id);
    try {
      const fetched = await this.fetchConfig(id, true);
      this.#serverConfigs.set(id, fetched.json);
      this.#version++;
      this.resolve();
    } catch (e) {
      this.say(`BeatLeader config ${id}: ${(e as Error).message}`, true);
    } finally {
      this.#loadingServer.delete(id);
    }
  }

  async #send(method: string, path: string, body?: unknown) {
    const options: RequestInit = { method };
    if (body !== undefined) {
      options.headers = { "Content-Type": "application/json" };
      options.body = JSON.stringify(body);
    }
    const res: Response = await fetchWithLogin(
      `${getApiUrl()}${path}`,
      options,
    );
    const text = await res.text();
    if (!res.ok) throw new Error(text || `${res.status}`);
    return text ? JSON.parse(text) : null;
  }

  compactSize(json: HsvJson): number {
    return utf8Bytes(JSON.stringify(json));
  }

  async saveToServer(entry: Entry) {
    const json = entry.json!;
    if (this.compactSize(json) > MAX_BYTES)
      return this.say(
        "Too large for BeatLeader: a config may take 64 KB.",
        true,
      );
    try {
      const info = await this.#send("POST", "/hsvconfig", {
        name: hsv_save_name(entry.name),
        config: json,
        isPublic: false,
      });
      this.#serverConfigs.set(String(info.id), json);
      this.say(`Saved "${info.name}" to your BeatLeader configs.`);
      await this.loadServer();
    } catch (e) {
      this.say(`Not saved: ${(e as Error).message}`, true);
    }
  }

  async serverUpdate(
    info: ServerConfig,
    patch: { name?: string; isPublic?: boolean; config?: HsvJson },
    quiet = false,
  ) {
    try {
      const updated = await this.#send("PUT", `/hsvconfig/${info.id}`, patch);
      this.#patchServer(info, {
        ...(updated || {}),
        ...(patch.name !== undefined ? { name: patch.name } : {}),
        ...(patch.isPublic !== undefined ? { isPublic: patch.isPublic } : {}),
      });
      if (!quiet) this.say("Saved to BeatLeader.");
    } catch (e) {
      this.say(`Not saved: ${(e as Error).message}`, true);
    }
  }

  #patchServer(info: ServerConfig, patch: Partial<ServerConfig>) {
    const row = (this.server || []).find(
      (x) => String(x.id) === String(info.id),
    );
    Object.assign(row ?? info, patch);
  }

  async serverDelete(info: ServerConfig) {
    if (!confirm(`Delete "${info.name}" from your BeatLeader configs?`)) return;
    try {
      await this.#send("DELETE", `/hsvconfig/${info.id}`);
      this.#serverConfigs.delete(String(info.id));
      if (this.selectedId === hsv_server_id(String(info.id)))
        this.settings.set("hitScoreConfig", "master");
      this.say(`Deleted "${info.name}".`);
      await this.loadServer();
    } catch (e) {
      this.say(`Not deleted: ${(e as Error).message}`, true);
    }
  }

  async serverSelect(info: ServerConfig) {
    const id = info && !info.selected ? String(info.id) : "";
    try {
      const res: Response = await fetchWithLogin(
        `${getApiUrl()}/user?hsvConfigId=${id}`,
        { method: "PATCH" },
      );
      if (!res.ok) throw new Error((await res.text()) || `${res.status}`);
      for (const x of this.server || []) x.selected = String(x.id) === id;
      this.say(
        id
          ? `"${info.name}" shows on your replays.`
          : "No config shows on your replays now.",
      );
    } catch (e) {
      this.say(`Not changed: ${(e as Error).message}`, true);
    }
  }

  copyLink(info: ServerConfig) {
    const url = `${location.origin}${location.pathname}?hsvConfig=${info.id}`;
    (navigator.clipboard
      ? navigator.clipboard.writeText(url)
      : Promise.reject()
    ).then(
      () =>
        this.say(
          info.isPublic
            ? "Link copied."
            : "Link copied (make the config public so others can open it).",
        ),
      () => this.say(url),
    );
  }

  rename(info: ServerConfig) {
    const name = prompt("Name", info.name);
    if (name === null) return;
    const checked: { name?: string; error?: string } = JSON.parse(
      hsv_server_name(name),
    );
    if (checked.error !== undefined) return this.say(checked.error, true);
    this.serverUpdate(info, { name: checked.name });
  }

  // The stored JSON stays the same object.
  changed(entry: Entry, json: HsvJson) {
    if (entry.local) {
      replaceContents(entry.local.config, json);
      entry.local.updated = Date.now();
      clearTimeout(this.#saveTimers.local);
      this.#saveTimers.local = window.setTimeout(() => this.saveLocal(), 300);
    } else if (entry.server) {
      const sid = String(entry.server.id);
      const stored = this.#serverConfigs.get(sid);
      if (stored) replaceContents(stored, json);
      else this.#serverConfigs.set(sid, clone(json));
      const info = entry.server;
      clearTimeout(this.#saveTimers[sid]);
      this.#saveTimers[sid] = window.setTimeout(() => {
        const saved = this.#serverConfigs.get(sid)!;
        if (this.compactSize(saved) > MAX_BYTES)
          return this.say(
            "Too large for BeatLeader: a config may take 64 KB.",
            true,
          );
        this.serverUpdate(info, { config: saved }, true);
      }, SAVE_DELAY);
    }
    if (this.selectedId === entry.id) this.resolve();
  }
}
