// Models uploaded from the mods (sabers, notes, walls), kept in IndexedDB and converted again on each load.
import {
  pageModels,
  type CustomModelView,
} from "../../islands/panel/custom-model-views.svelte.ts";
import {
  CustomModelError,
  CustomModelStatus,
  custom_model_error,
  custom_model_fetches,
  custom_model_max_bytes,
  custom_model_unnamed,
  custom_uploads,
} from "../pkg/bsr_web.js";

export type ModelState =
  "default" | "loading" | "converting" | "active" | "error";

export type ModelKind = "saber" | "note" | "wall";

interface Selection {
  name: string;
  pack: ArrayBuffer;
}

// The model a replay names for its player, such as a TournamentAssistant player's shared saber.
export interface RecordedModel {
  url: string;
  fileName?: string;
}

interface ModelPlayer {
  custom_begin(kind: string, pack: Uint8Array): void;
  custom_step(kind: string, budget: number): number;
  custom_report(kind: string): string;
  custom_cancel(kind: string): void;
  custom_clear(kind: string): void;
}

interface ModelSettings {
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

const selections: Partial<Record<ModelKind, Promise<Selection | null> | null>> =
  {};
const remote = new Map<string, Promise<Selection>>();
const pause = () => new Promise((resolve) => setTimeout(resolve, 0));
const failure = (kind: ModelKind, error: CustomModelError, status?: number) =>
  new Error(custom_model_error(kind, error, status));
const messageOf = (error: unknown) =>
  String((error as Error)?.message || error);

function database(
  kind: ModelKind,
  write?: { name: string; bytes: ArrayBuffer },
): Promise<{ name: string; bytes: ArrayBuffer } | undefined> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open("replayx-custom-models", 1);
    open.onupgradeneeded = () => open.result.createObjectStore("selection");
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const database = open.result;
      const tx = database.transaction(
        "selection",
        write ? "readwrite" : "readonly",
      );
      const store = tx.objectStore("selection");
      const request = write ? store.put(write, kind) : store.get(kind);
      tx.oncomplete = () => {
        database.close();
        resolve(
          request.result as { name: string; bytes: ArrayBuffer } | undefined,
        );
      };
      tx.onerror = () => {
        database.close();
        reject(tx.error);
      };
      tx.onabort = tx.onerror;
    };
  });
}

function convert(
  kind: ModelKind,
  bytes: ArrayBuffer,
  signal?: AbortSignal,
): Promise<ArrayBuffer> {
  if (signal?.aborted)
    return Promise.reject(failure(kind, CustomModelError.Cancelled));
  if (!bytes.byteLength || bytes.byteLength > custom_model_max_bytes())
    return Promise.reject(failure(kind, CustomModelError.Unconvertible));
  return new Promise((resolve, reject) => {
    const worker = new Worker(
      new URL("./custom-model-worker.ts", import.meta.url),
      { type: "module" },
    );
    const finish = (error: string | null, pack?: ArrayBuffer) => {
      clearTimeout(timer);
      worker.terminate();
      signal?.removeEventListener("abort", abort);
      if (error) reject(new Error(error));
      else resolve(pack!);
    };
    const abort = () =>
      finish(custom_model_error(kind, CustomModelError.Cancelled));
    signal?.addEventListener("abort", abort, { once: true });
    const timer = setTimeout(
      () =>
        finish(custom_model_error(kind, CustomModelError.ConversionTimeout)),
      90000,
    );
    worker.onerror = (event) =>
      finish(
        event.message ||
          custom_model_error(kind, CustomModelError.ConverterFailed),
      );
    worker.onmessage = ({ data }) => finish(data.error, data.pack);
    worker.postMessage({ kind, bytes }, [bytes]);
  });
}

function saved(kind: ModelKind): Promise<Selection | null> {
  if (!selections[kind]) {
    const pending = database(kind)
      .catch(() => null)
      .then(async (stored) =>
        stored
          ? {
              name: stored.name,
              pack: await convert(kind, stored.bytes.slice(0)),
            }
          : null,
      );
    pending.catch(
      () => selections[kind] === pending && (selections[kind] = null),
    );
    selections[kind] = pending;
  }
  return selections[kind]!;
}

function fromUrl(
  kind: ModelKind,
  source: string,
  name?: string,
): Promise<Selection> {
  const url = new URL(source, location.href);
  if (!custom_model_fetches(url.protocol))
    return Promise.reject(failure(kind, CustomModelError.Scheme));
  const key = `${kind} ${url.href}`;
  if (!remote.has(key))
    remote.set(
      key,
      (async () => {
        const response = await fetch(url, {
          signal: AbortSignal.timeout(60000),
        });
        if (!response.ok)
          throw failure(kind, CustomModelError.Download, response.status);
        if (
          Number(response.headers.get("content-length")) >
          custom_model_max_bytes()
        )
          throw failure(kind, CustomModelError.TooBig);
        const bytes = await response.arrayBuffer();
        return {
          name:
            name ||
            decodeURIComponent(url.pathname.split("/").pop() || "") ||
            custom_model_unnamed(kind),
          pack: await convert(kind, bytes),
        };
      })().catch((error) => {
        remote.delete(key);
        throw error;
      }),
    );
  return remote.get(key)!;
}

export class CustomModel implements CustomModelView {
  readonly kind: ModelKind;
  active = $state.raw<Selection | null>(null);
  readonly #player: ModelPlayer;
  readonly #settings: ModelSettings;
  readonly #onActiveChange: (kind: ModelKind) => void;
  readonly #status: CustomModelStatus;
  readonly #enabledKey: string;
  readonly #urlKey: string;
  #version = $state(0);
  #enabled = $state(false);
  #serial = 0;
  #gone = false;
  #quiet = false;
  #desired = "";
  #conversion: AbortController | null = null;
  #recorded: RecordedModel | null = null;
  #recordedActive: Selection | null = null;
  #recordedError = "";
  readonly #changed = () => this.restore();

  constructor(
    kind: ModelKind,
    player: ModelPlayer,
    settings: ModelSettings,
    {
      onActiveChange = () => {},
    }: { onActiveChange?: (kind: ModelKind) => void } = {},
  ) {
    this.kind = kind;
    this.#status = new CustomModelStatus(kind);
    this.#enabledKey = this.#status.enabledKey;
    this.#urlKey = this.#status.urlKey;
    this.#player = player;
    this.#settings = settings;
    this.#onActiveChange = onActiveChange;
    this.#enabled = !!settings.get(this.#enabledKey);
    window.addEventListener(`replayx-custom-${kind}`, this.#changed);
    settings.onChange((_, key) => {
      if (key === null || key === this.#enabledKey)
        this.#enabled = !!settings.get(this.#enabledKey);
      if (
        !this.#quiet &&
        (key === null ||
          key === this.#enabledKey ||
          key === this.#urlKey ||
          key === "applyPlayerSettings" ||
          key === "playerSaber") &&
        this.#desired !== this.#intent()
      )
        this.restore();
    });
    this.restore();
  }

  #intent(): string {
    return JSON.stringify([
      !!this.#settings.get(this.#enabledKey),
      this.#settings.get(this.#urlKey),
      this.#recordedModel()?.url,
    ]);
  }

  // The replay's own model, drawn when the viewer chose none of its own and the player's settings and saber apply.
  #recordedModel(): RecordedModel | null {
    return this.#recorded &&
      !this.#settings.get(this.#enabledKey) &&
      this.#settings.get("applyPlayerSettings") &&
      this.#settings.get("playerSaber") !== false
      ? this.#recorded
      : null;
  }

  recorded(model: RecordedModel | null) {
    if (this.#recorded?.url === model?.url) return;
    this.#recorded = model;
    this.#recordedError = "";
    if (!this.#gone && this.#desired !== this.#intent()) this.restore();
  }

  #change(transition: (status: CustomModelStatus) => void) {
    transition(this.#status);
    this.#version++;
  }

  #activate(record: Selection | null) {
    if (this.active === record) return;
    this.active = record;
    this.#onActiveChange(this.kind);
  }

  get state(): ModelState {
    void this.#version;
    return this.#status.state as ModelState;
  }

  get error(): string {
    void this.#version;
    return this.#status.error;
  }

  get status(): string {
    void this.#version;
    return this.#status.text;
  }

  get failed(): boolean {
    void this.#version;
    return this.#status.failed;
  }

  get enabled(): boolean {
    return this.#enabled;
  }

  setEnabled(on: boolean) {
    this.#settings.set(this.#enabledKey, on);
  }

  async #install(record: Selection, token: number): Promise<boolean> {
    if (this.#gone || token !== this.#serial) return false;
    this.#change((s) => s.preparing(record.name));
    this.#player.custom_begin(this.kind, new Uint8Array(record.pack));
    const deadline = performance.now() + 120000;
    for (;;) {
      if (this.#gone || token !== this.#serial) return false;
      if (performance.now() > deadline)
        throw failure(this.kind, CustomModelError.GpuTimeout);
      if (this.#player.custom_step(this.kind, 6) === 2) break;
      await pause();
    }
    const report = this.#player.custom_report(this.kind);
    this.#change((s) => s.ready(record.name, report));
    this.#activate(record);
    return true;
  }

  #failed(error: unknown, token: number) {
    if (this.#gone || token !== this.#serial) return;
    this.#player.custom_cancel(this.kind);
    this.#change((s) => s.fail(messageOf(error)));
  }

  // The chosen model can't be had (a URL that answers 404, a file that doesn't convert): the defaults, not the last one.
  #unavailable(error: unknown, token: number) {
    if (this.#gone || token !== this.#serial) return;
    console.warn(
      `${this.kind} from ${this.#settings.get(this.#urlKey) || "the upload"}:`,
      error,
    );
    this.#player.custom_clear(this.kind);
    this.#activate(null);
    this.#change((s) => {
      s.clear();
      s.fail(messageOf(error));
    });
  }

  async upload(file: File) {
    const token = ++this.#serial;
    this.#conversion?.abort();
    const controller = new AbortController();
    this.#conversion = controller;
    this.#player.custom_cancel(this.kind);
    this.#change((s) => s.converting(file.name));
    try {
      if (file.size > custom_model_max_bytes())
        throw failure(this.kind, CustomModelError.TooBig);
      const bytes = await file.arrayBuffer();
      const record = {
        name: file.name,
        pack: await convert(this.kind, bytes.slice(0), controller.signal),
      };
      if (!(await this.#install(record, token))) return;
      selections[this.kind] = Promise.resolve(record);
      this.#quiet = true;
      try {
        this.#settings.set(this.#urlKey, "");
        this.#settings.set(this.#enabledKey, true);
      } finally {
        this.#quiet = false;
      }
      try {
        await database(this.kind, { name: file.name, bytes });
      } catch {
        this.#change((s) => s.notKept(record.name));
      }
      if (!this.#gone && token === this.#serial)
        window.dispatchEvent(new Event(`replayx-custom-${this.kind}`));
    } catch (error) {
      this.#failed(error, token);
    }
  }

  async restore() {
    if (this.#gone) return;
    this.#desired = this.#intent();
    const token = ++this.#serial;
    this.#conversion?.abort();
    this.#player.custom_cancel(this.kind);
    this.#recordedActive = null;
    const recorded = this.#recordedModel();
    if (recorded && (await this.#restoreRecorded(recorded, token))) return;
    if (this.#gone || token !== this.#serial) return;
    if (!this.#settings.get(this.#enabledKey)) {
      this.#player.custom_clear(this.kind);
      this.#change((s) => s.clear());
      this.#activate(null);
      return;
    }
    this.#change((s) => s.loading());
    try {
      const source = this.#settings.get(this.#urlKey) as string;
      const record = source
        ? await fromUrl(this.kind, source)
        : await saved(this.kind);
      if (!record) throw failure(this.kind, CustomModelError.NoUpload);
      if (this.#gone || token !== this.#serial) return;
      if (this.active === record) {
        this.#change((s) => s.drawn());
        return;
      }
      await this.#install(record, token);
    } catch (error) {
      this.#unavailable(error, token);
    }
  }

  // True when the replay's model is drawn or this load was replaced; false: the defaults.
  async #restoreRecorded(
    recorded: RecordedModel,
    token: number,
  ): Promise<boolean> {
    this.#change((s) => s.loading());
    try {
      const record = await fromUrl(this.kind, recorded.url, recorded.fileName);
      if (this.#gone || token !== this.#serial) return true;
      if (this.active === record) this.#change((s) => s.drawn());
      else if (!(await this.#install(record, token))) return true;
      this.#recordedActive = record;
      return true;
    } catch (error) {
      if (this.#gone || token !== this.#serial) return true;
      this.#recordedError = messageOf(error);
      console.warn(`player's ${this.kind} from ${recorded.url}:`, error);
      this.#player.custom_cancel(this.kind);
      return false;
    }
  }

  snapshot() {
    void this.#version;
    const recorded = this.#recordedModel();
    const url =
      recorded && this.#recordedActive
        ? recorded.url
        : this.#settings.get(this.#urlKey);
    const snapshot = JSON.parse(
      this.#status.snapshot(url ? String(url) : undefined),
    );
    if (recorded)
      snapshot.player = {
        url: recorded.url,
        active: !!this.#recordedActive && this.active === this.#recordedActive,
        error: this.#recordedError || null,
      };
    return snapshot;
  }

  dispose() {
    this.#gone = true;
    this.#serial++;
    this.#conversion?.abort();
    window.removeEventListener(`replayx-custom-${this.kind}`, this.#changed);
    if (pageModels[this.kind] === this) delete pageModels[this.kind];
  }

  static uploads(saber: CustomModel, note: CustomModel): string[] {
    void saber.#version;
    void note.#version;
    return custom_uploads(saber.#status, note.#status);
  }
}

export function customModels(
  player: ModelPlayer,
  settings: ModelSettings,
  {
    headless = false,
    onActiveChange,
  }: { headless?: boolean; onActiveChange?: (kind: ModelKind) => void } = {},
) {
  const models = {
    saber: new CustomModel("saber", player, settings, { onActiveChange }),
    note: new CustomModel("note", player, settings, { onActiveChange }),
    wall: new CustomModel("wall", player, settings, { onActiveChange }),
  };
  if (!headless) Object.assign(pageModels, models);
  return models;
}
