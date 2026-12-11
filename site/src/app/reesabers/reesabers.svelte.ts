// The ReeSabers sub-tabs of the Sabers and Notes tabs, one state behind both.
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { currentUser, fetchWithLogin, getApiUrl, net } from "../net/net.ts";
import { ReeSabersAnswer, reesabers_answer } from "../pkg/bsr_web.js";
import {
  forgetPresets,
  storePreset,
  storedBytes,
  storedPresets,
} from "./local-presets.ts";
import { ReeSabersAdapter } from "./reesabers-adapter.ts";
import type {
  BrowseQuery,
  Category,
  EffectSetting,
  Link,
  PlayerSetup,
  PortalCard,
  PresetFile,
  PresetRecord,
  ProfileBody,
  ProfileReply,
  ProfileState,
  ScopeSpec,
  Setup,
  SetupModule,
  ShowControl,
  Shown,
  Source,
} from "./types.ts";

const APPLY_DELAY = 120;
const SEARCH_DELAY = 350;
const URL_TIMEOUT = 60000;

interface Adapter {
  viewer(presetId: number, presets: null): Promise<unknown>;
  apply(
    setup: Setup | null | undefined,
    presets: Map<number, PresetRecord>,
  ): Promise<Applied | null>;
  keepFile(id: number, bytes: Promise<ArrayBuffer>): void;
}
const Adapter = ReeSabersAdapter as unknown as new (
  player: unknown,
  options: {
    onFailure: (error: unknown) => void;
    localBytes: (file: PresetFile) => Promise<ArrayBuffer>;
  },
) => Adapter;

export interface Slot {
  list: string;
  index: number;
  preset: string;
  author?: string;
  file: string;
  drawn: boolean;
}
export interface Applied {
  module: string | null;
  preset?: string;
  slots: Slot[];
  errors: string[];
}

export interface Browse extends BrowseQuery {
  pages: number;
  cards: PortalCard[] | null;
  error: string;
  loading: boolean;
}

export interface SetupSettings {
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

export class Scope {
  readonly tab: string;
  readonly one: string;
  readonly many: string;
  readonly categories: Category[];
  readonly lists: string[];
  readonly parts: number;
  view = $state<"setup" | "browse">("setup");
  target = $state<string | null>(null);
  browse: Browse;
  searchSeq = 0;
  searchTimer = 0;

  constructor(spec: ScopeSpec, setupModule: SetupModule) {
    this.tab = spec.tab;
    this.one = spec.one;
    this.many = spec.many;
    this.categories = spec.categories.map((id) => setupModule.categoryOf(id)!);
    this.lists = spec.lists;
    this.parts = spec.parts;
    this.browse = $state({
      search: "",
      sort: "new",
      order: "desc",
      parts: this.parts,
      tags: 0,
      page: 1,
      pages: 1,
      cards: null,
      error: "",
      loading: false,
    });
  }
}

export class ReeSabers {
  readonly player: unknown;
  readonly settings: SetupSettings;
  readonly gameView: boolean;
  readonly params: URLSearchParams;
  readonly adapter: Adapter;
  rs = $state.raw<SetupModule | null>(null);
  shown = $state.raw<Category[]>([]);
  scopes = $state.raw<Scope[]>([]);
  failure = $state("");
  readonly presets = new SvelteMap<number, PresetRecord>();
  readonly missing = new SvelteSet<number>();
  playerSetup = $state.raw<PlayerSetup | null>(null);
  user = $state.raw<{ role?: string } | null | undefined>(undefined);
  profile = $state.raw<ProfileState>(null);
  drawn = $state.raw<Applied | null>(null);
  applyError = $state("");
  linkError = $state("");
  openGroup = $state<string | null>(null);
  message = $state({ text: "", error: false });
  // the local presets' controls: what the last load said, and a load on its way
  localMessage = $state({ text: "", error: false });
  localLoading = $state(false);
  url = $state.raw<Link | null>(null);
  readonly loaded: Promise<void>;
  readonly #onApplied: (result: Applied | null) => void;
  readonly #uploads: () => string[];
  readonly #autoSubTab: (tab: string, sub: string) => void;
  #version = $state(0);
  #loading: Promise<void> | null = null;
  #loadedNow: () => void = () => {};
  #applyTimer = 0;

  constructor(
    player: unknown,
    settings: SetupSettings,
    {
      gameView = false,
      params = new URLSearchParams(location.search),
      onApplied = () => {},
      uploads = () => [],
      autoSubTab = () => {},
    }: {
      gameView?: boolean;
      params?: URLSearchParams;
      onApplied?: (result: Applied | null) => void;
      uploads?: () => string[];
      autoSubTab?: (tab: string, sub: string) => void;
    } = {},
  ) {
    this.player = player;
    this.settings = settings;
    this.gameView = gameView;
    this.params = params;
    this.#onApplied = onApplied;
    this.#uploads = uploads;
    this.#autoSubTab = autoSubTab;
    this.loaded = new Promise((resolve) => (this.#loadedNow = resolve));
    this.adapter = new Adapter(player, {
      onFailure: (e) => this.moduleFailed(e),
      localBytes: (file) => this.#localBytes(file),
    });
    settings.onChange((_, key) => {
      if (
        key === null ||
        key === "reesabersSetup" ||
        key === "reesabersSource"
      ) {
        this.#version++;
        this.scheduleApply();
      }
    });
    currentUser().then((data: { player?: { role?: string } } | null) => {
      this.user = data && data.player ? data.player : null;
      if (this.user) this.loadProfile();
    });
    if (this.wanted()) this.load();
    this.scheduleApply();
  }

  wanted(): boolean {
    return (
      !!(this.params.get("reesetup") || this.params.get("reesaber")) ||
      this.settings.get("reesabersSetup") != null
    );
  }

  load(): Promise<void> {
    this.#loading ??= import("./reesabers-setup.ts").then(
      async (setupModule) => {
        const rs = setupModule as unknown as SetupModule;
        await this.#restoreLocal(rs);
        this.shown = rs.CATEGORIES.filter((c) => c.shown !== false);
        this.scopes = rs.SCOPES.map((spec) => new Scope(spec, rs));
        this.rs = rs;
        this.#readUrl(rs);
        this.#loadedNow();
        this.autoSub();
        this.scheduleApply();
      },
      (e) => console.warn("reesabers", e),
    );
    return this.#loading;
  }

  // the local presets this device keeps (their records; a file's bytes stay stored until applied)
  async #restoreLocal(rs: SetupModule) {
    const stored = await storedPresets().catch(() => []);
    for (const { record } of stored) {
      const known = rs.localRecordOf(record);
      if (known) this.presets.set(known.id, { ...known, cover: null });
    }
  }

  #readUrl(setupModule: SetupModule) {
    const { link, entries, error } = setupModule.readLink(this.params);
    this.linkError = error;
    this.url = link;
    if (!link || !link.pending) return;
    Promise.all(
      entries.map((e) => this.preset(e.presetId).catch(() => null)),
    ).then(() => {
      const resolved = setupModule.resolveLink(link, entries, this.presets);
      if (resolved.error) this.applyError = resolved.error;
      this.url = resolved.link;
      this.scheduleApply();
    });
  }

  mine(): Setup {
    void this.#version;
    return this.rs!.normalizeSetup(this.settings.get("reesabersSetup"));
  }

  saveMine(setup: Setup) {
    const mine = this.rs!.normalizeSetup(setup);
    this.settings.set("reesabersSetup", mine);
    this.scheduleApply();
    this.#forgetUnused(mine);
  }

  // a local preset no list holds any more leaves this device
  #forgetUnused(mine: Setup) {
    const used = new Set(this.rs!.localIds(mine));
    const unused = [...this.presets.keys()].filter(
      (id) => id < 0 && !used.has(id),
    );
    if (!unused.length) return;
    for (const id of unused) this.presets.delete(id);
    forgetPresets(unused).catch(() => {});
  }

  source(): Source {
    void this.#version;
    return this.rs!.sourceOf(this.url, this.settings.get("reesabersSource"));
  }

  setSource(s: Source) {
    this.settings.set("reesabersSource", s);
    this.scheduleApply();
  }

  showControl(): ShowControl {
    return this.rs!.showControl(this.source(), this.gameView, this.playerSetup);
  }

  effective(): Shown {
    const setupModule = this.rs;
    if (!setupModule) return null;
    void this.#version;
    const from = setupModule.effective(
      this.url,
      this.gameView,
      this.source(),
      this.playerSetup,
      this.settings.get("reesabersSetup"),
    );
    if (from === "wait") return { wait: true };
    if (from === "link") return { setup: this.url!.setup!, from };
    if (from === "player") return { setup: this.playerSetup!.setup!, from };
    return from === "mine" ? { setup: this.mine(), from } : null;
  }

  get locked(): boolean {
    return !!(
      this.url &&
      (this.url.setup || this.url.pending || this.url.source)
    );
  }

  uploads(): string[] {
    return this.#uploads();
  }

  async preset(id: number): Promise<PresetRecord | undefined> {
    if (this.presets.has(id)) return this.presets.get(id);
    if (id < 0) throw new Error(this.rs!.localMissing(null));
    if (this.missing.has(id))
      throw new Error(`preset ${id} is not on the portal`);
    try {
      this.remember(await this.adapter.viewer(id, null));
    } catch (error) {
      this.missing.add(id);
      throw error;
    }
    return this.presets.get(id);
  }

  remember(p: unknown, cover: string | null = null) {
    const record = this.rs!.normalizeRecord(p);
    if (!record) return;
    const known = this.presets.get(record.id);
    this.presets.set(record.id, {
      ...record,
      cover: cover || (known && known.cover) || null,
    });
  }

  fetchNames(setup: Setup) {
    const ids = this.rs!.presetIds(setup).filter(
      (id) => id > 0 && !this.presets.has(id) && !this.missing.has(id),
    );
    for (const id of ids) this.preset(id).catch(() => null);
  }

  presetName(id: number): string {
    const p = this.presets.get(id);
    return p ? p.name! : `#${id}`;
  }

  // The replay player's setup: one request per replay load; a 404 is no setup.
  replayPlayer(player: { id?: number | string; name?: string } | null) {
    const id = player && player.id ? String(player.id) : null;
    if (!id) {
      this.playerSetup = null;
      this.scheduleApply();
      return;
    }
    if (this.gameView || (this.playerSetup && this.playerSetup.playerId === id))
      return;
    const name = player!.name || id;
    const pending: PlayerSetup = { playerId: id, name, loading: true };
    this.playerSetup = pending;
    // another replay's player may have come during the awaits
    const current = () => this.playerSetup === pending;
    fetch(net(`${getApiUrl()}/player/${encodeURIComponent(id)}/reesabers`))
      .then(async (response) => {
        if (!current()) return;
        let body: ProfileBody | null = null;
        if (reesabers_answer(response.status) === ReeSabersAnswer.Body) {
          const text = await response.text();
          if (!this.rs) await this.load();
          if (!current()) return;
          body = this.rs!.playerSetup(response.status, text);
        }
        if (body) {
          for (const x of body.presets) this.remember(x);
          this.playerSetup = {
            playerId: id,
            name,
            setup: body.setup,
            shown: body.shown,
          };
        } else this.playerSetup = { playerId: id, name, none: true };
      })
      .catch(() => {
        if (current()) this.playerSetup = { playerId: id, name, none: true };
      })
      .then(() => this.scheduleApply());
  }

  lines(scope: Scope): { status: string; errors: string; note: string } {
    void this.#version;
    const drawn = this.drawn;
    return this.rs!.statusLines(scope.tab, {
      link: this.url,
      gameView: this.gameView,
      source: this.source(),
      player: this.playerSetup,
      mine: this.settings.get("reesabersSetup"),
      uploads: this.uploads(),
      slots: drawn ? drawn.slots : null,
      failure: this.failure,
      applyError: this.applyError,
      linkError: this.linkError,
    });
  }

  playerLine(): { text: string; copy: boolean } {
    return this.rs!.playerLine(this.playerSetup, this.gameView, this.presets);
  }

  mineNote(): { text: string; showMine: boolean } | null {
    void this.#version;
    return this.rs!.mineNote(
      this.url,
      this.gameView,
      this.source(),
      this.playerSetup,
      this.settings.get("reesabersSetup"),
    );
  }

  profileLine(supporter: boolean): string {
    return this.rs!.profileLine(this.profile, supporter);
  }

  changed() {
    this.scheduleApply();
  }

  scheduleApply() {
    clearTimeout(this.#applyTimer);
    this.#applyTimer = window.setTimeout(() => this.apply(), APPLY_DELAY);
  }

  async apply() {
    if (!this.rs && this.wanted()) return this.load();
    const effective = this.effective();
    if (effective && effective.wait) return;
    try {
      let setup = effective && effective.setup;
      const uploads = this.uploads();
      if (setup && uploads.length) {
        setup = this.rs!.normalizeSetup(setup);
        for (const id of uploads)
          for (const k of this.rs!.categoryOf(id)!.lists)
            setup.equipped[k] = [];
      }
      const result: Applied | null = await this.adapter.apply(
        setup,
        this.presets,
      );
      this.failure = "";
      this.drawn = result;
      if (!(this.url && this.url.setup && this.rs!.isEmpty(this.url.setup)))
        this.applyError =
          result && result.errors.length ? result.errors.join("; ") : "";
      this.#onApplied(result);
    } catch (err) {
      this.applyError = String(
        err && (err as Error).message ? (err as Error).message : err,
      );
      console.warn("reesabers", err);
    }
    this.autoSub();
  }

  // The module trapped: the player dropped it and the base sabers show; the next apply starts it over.
  moduleFailed(e: unknown) {
    this.failure = String(e && (e as Error).message ? (e as Error).message : e);
    this.drawn = null;
    this.#onApplied(null);
  }

  autoSub() {
    const setupModule = this.rs;
    if (!setupModule) return;
    const e = this.effective();
    const tabs = setupModule.autoOpens(
      this.url,
      !!(e && e.from === "player"),
      (this.drawn && this.drawn.slots) || [],
    );
    for (const scope of this.scopes)
      if (tabs.includes(scope.tab)) this.#autoSubTab(scope.tab, "reesabers");
  }

  async loadProfile() {
    try {
      const response: Response = await fetchWithLogin(
        `${getApiUrl()}/user/reesabers`,
      );
      const answer = reesabers_answer(response.status);
      if (answer === ReeSabersAnswer.Body) {
        const text = await response.text();
        if (!this.rs) await this.load();
        const { profile } = this.rs!.loadProfile(response.status, text);
        if (profile && !("none" in profile)) {
          for (const x of profile.presets) this.remember(x);
          this.profile = {
            setup: profile.setup,
            shown: profile.shown,
            updated: profile.updated,
          };
        } else this.profile = profile ?? null;
      } else if (answer === ReeSabersAnswer.LoggedOut) this.user = null;
      else this.profile = { none: true };
    } catch (e) {
      this.profile = null;
    }
  }

  async saveProfile() {
    const setupModule = this.rs!;
    const mine = this.mine();
    const notice = this.localNotice();
    if (notice) return this.say(notice, true);
    this.say(setupModule.SAVING);
    let response: Response;
    try {
      response = await fetchWithLogin(`${getApiUrl()}/user/reesabers`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(mine),
      });
    } catch (e) {
      return this.said(
        setupModule.saveReply(null, String((e as Error).message || e)),
      );
    }
    const reply = setupModule.saveReply(
      response.status,
      await response.text().catch(() => ""),
    );
    if (reply.change === "saved") {
      const saved = reply.profile!;
      for (const x of saved.presets) this.remember(x);
      this.profile = {
        setup: saved.setup,
        shown: saved.shown,
        updated: saved.updated,
      };
      // the server keeps a normalized copy: this is what others see
      this.saveMine(saved.setup);
    } else if (reply.change === "cleared") this.profile = { none: true };
    else if (reply.change === "loggedOut") this.user = null;
    this.said(reply);
  }

  async removeProfile() {
    const setupModule = this.rs!;
    let response: Response;
    try {
      response = await fetchWithLogin(`${getApiUrl()}/user/reesabers`, {
        method: "DELETE",
      });
    } catch (e) {
      return this.said(
        setupModule.removeReply(null, String((e as Error).message || e)),
      );
    }
    const reply = setupModule.removeReply(response.status, "");
    if (reply.change === "cleared") this.profile = { none: true };
    this.said(reply);
  }

  say(text: string, error = false) {
    this.message = { text, error };
  }

  said(reply: ProfileReply) {
    this.say(reply.text, reply.error);
  }

  show(scope: Scope, view: "setup" | "browse", target: string | null = null) {
    scope.view = view;
    scope.target = target;
    if (view === "browse") {
      if (target) {
        scope.browse.parts = this.rs!.categoryOf(
          this.rs!.listOf(target)!.category,
        )!.part;
        scope.browse.page = 1;
        scope.browse.cards = null;
      }
      if (!scope.browse.cards) this.search(scope);
    }
  }

  keep(setup: Setup) {
    this.saveMine(setup);
    this.setSource("mine");
    this.say(this.rs!.KEPT);
  }

  editList(
    key: string,
    edit: (groups: Setup["equipped"][string], setup: Setup) => void,
  ) {
    const next = this.mine();
    edit(next.equipped[key], next);
    this.saveMine(next);
  }

  mirrorGroup(key: string, i: number) {
    const mirrored = this.rs!.mirrorGroup(this.mine(), key, i);
    if (mirrored.error) this.say(mirrored.error, true);
    else if (mirrored.setup) this.saveMine(mirrored.setup);
  }

  copyOtherHand(key: string) {
    const copied = this.rs!.copyOtherHand(this.mine(), key);
    if (copied.setup) {
      this.openGroup = null;
      this.saveMine(copied.setup);
    }
  }

  // a base game effect's setting in the viewer's own preferences (the defaults until one changes)
  editEffect(key: string, edit: (setting: EffectSetting) => void) {
    let next = this.mine();
    if (!next.preferences)
      next = this.rs!.normalizeSetup({ ...next, preferences: {} });
    edit(next.preferences!.effects[key]);
    this.saveMine(next);
  }

  // why the profile save and the link wait: the setup's local presets by name
  localNotice(): string | null {
    void this.#version;
    return this.rs!.localNotice(this.mine(), this.presets);
  }

  async loadLocalFile(file: File) {
    const rs = this.rs!;
    if (file.size > rs.MAX_LOCAL_BYTES) {
      this.localMessage = {
        text: rs.localUrlError(file.name, null, true),
        error: true,
      };
      return;
    }
    this.localLoading = true;
    try {
      const bytes = await file.arrayBuffer();
      this.#addLocal(
        rs.readLocal(new Uint8Array(bytes), file.name, null),
        bytes,
      );
    } catch (e) {
      this.localMessage = {
        text: String((e as Error).message || e),
        error: true,
      };
    } finally {
      this.localLoading = false;
    }
  }

  async loadLocalUrl(text: string): Promise<boolean> {
    const rs = this.rs!;
    const typed = rs.localUrl(text);
    if (typed.error !== undefined) {
      this.localMessage = { text: typed.error, error: true };
      return false;
    }
    const url = typed.url;
    this.localLoading = true;
    try {
      const bytes = await this.#fetchLocal(url);
      return this.#addLocal(
        rs.readLocal(new Uint8Array(bytes), rs.urlFileName(url), url),
        bytes,
      );
    } catch (e) {
      this.localMessage = {
        text: String((e as Error).message || e),
        error: true,
      };
      return false;
    } finally {
      this.localLoading = false;
    }
  }

  // a URL preset's bytes: fetch throws on no answer and on a site whose CORS keeps them from the page
  async #fetchLocal(url: string): Promise<ArrayBuffer> {
    const rs = this.rs!;
    let response: Response;
    try {
      response = await fetch(url, { signal: AbortSignal.timeout(URL_TIMEOUT) });
    } catch {
      throw new Error(rs.localUrlError(url, null));
    }
    if (!response.ok) throw new Error(rs.localUrlError(url, response.status));
    if (Number(response.headers.get("content-length")) > rs.MAX_LOCAL_BYTES)
      throw new Error(rs.localUrlError(url, null, true));
    return response.arrayBuffer();
  }

  // a read local preset into its lists, kept on this device (a URL's as its URL)
  #addLocal(
    read: { record?: PresetRecord; error?: string },
    bytes: ArrayBuffer,
  ): boolean {
    const rs = this.rs!;
    if (!read.record) {
      this.localMessage = { text: read.error ?? "", error: true };
      return false;
    }
    const record = read.record;
    const added = rs.addLocal(this.mine(), record, this.source(), this.url);
    if ("error" in added) {
      this.localMessage = { text: added.error, error: true };
      return false;
    }
    this.presets.set(record.id, { ...record, cover: null });
    this.adapter.keepFile(record.id, Promise.resolve(bytes));
    this.saveMine(added.setup);
    if (added.showMine) this.setSource("mine");
    this.localMessage = { text: added.message, error: false };
    const url = record.files[0].link;
    storePreset(url ? { record } : { record, bytes }).catch(() => {
      this.localMessage = { text: rs.localNotKept(record), error: true };
    });
    return true;
  }

  #localBytes(file: PresetFile): Promise<ArrayBuffer> {
    if (file.link) return this.#fetchLocal(file.link);
    return storedBytes(file.id)
      .catch(() => undefined)
      .then((bytes) => {
        if (!bytes)
          throw new Error(this.rs!.localMissing(this.presets.get(file.id)));
        return bytes;
      });
  }

  copyLink() {
    const notice = this.localNotice();
    if (notice) return this.say(notice, true);
    const url = new URL(location.href);
    url.searchParams.delete("reesaber");
    url.searchParams.set("reesetup", this.rs!.encodeSetup(this.mine()));
    const text = url.toString();
    (navigator.clipboard
      ? navigator.clipboard.writeText(text)
      : Promise.reject(new Error("no clipboard"))
    ).then(
      () => this.say(this.rs!.LINK_COPIED),
      () => this.say(text),
    );
  }

  add(
    scope: Scope,
    card: PortalCard,
    record: PresetRecord,
    fileId: number,
    lists: string[],
  ) {
    this.remember(record, card.cover);
    const added = this.rs!.addFile(
      this.mine(),
      record,
      fileId,
      lists,
      this.source(),
      this.url,
    );
    this.saveMine(added.setup);
    if (added.showMine) this.setSource("mine");
    this.say(added.message);
    if (scope.target) this.show(scope, "setup");
  }

  search(scope: Scope) {
    const b = scope.browse;
    const setupModule = this.rs!;
    b.loading = true;
    b.error = "";
    const seq = ++scope.searchSeq;
    fetch(net(setupModule.browseUrl(getApiUrl(), scope.tab, b)))
      .then(async (response) =>
        response.ok
          ? setupModule.browsePage(await response.text())
          : { error: setupModule.browseError(response.status) },
      )
      .then((page) => {
        if (seq !== scope.searchSeq) return;
        b.cards = page.cards ?? [];
        if (page.error === undefined) b.pages = page.pages;
        else b.error = page.error;
      })
      .catch((e) => {
        if (seq !== scope.searchSeq) return;
        b.cards = [];
        b.error = setupModule.browseError(null, String(e.message || e));
      })
      .then(() => {
        if (seq === scope.searchSeq) b.loading = false;
      });
  }

  typed(scope: Scope, text: string) {
    scope.browse.search = text;
    clearTimeout(scope.searchTimer);
    scope.searchTimer = window.setTimeout(() => {
      scope.browse.page = 1;
      this.search(scope);
    }, SEARCH_DELAY);
  }
}
