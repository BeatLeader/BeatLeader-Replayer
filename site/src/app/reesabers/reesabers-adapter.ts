// The one place a ReeSabers setup reaches the extension module.
import {
  loadSetup,
  type ExtSetup,
  type SetupResult,
  type SetupSlot,
} from "./ext.ts";
import { getApiUrl, net } from "../net/net.ts";
import type { Player } from "../pkg/bsr_web.js";
import { isLocalId, isPortalId } from "./ids.ts";
import type { PresetFile, PresetRecord } from "./types.ts";

let setups: typeof import("./reesabers-setup.ts") | null = null;
const loadSetups = async () =>
  (setups ??= await import("./reesabers-setup.ts"));

export interface Applied {
  module: string | null;
  slots: SetupSlot[];
  errors: string[];
  preset?: string;
  author?: string;
  file?: string;
  presetId?: number;
  fileId?: number;
}

export class ReeSabersAdapter {
  player: Player;
  onFailure: ((error: unknown) => void) | null;
  localBytes: ((file: PresetFile) => Promise<ArrayBuffer>) | null;
  seq = 0;
  last: Promise<Applied | null> | null = null;
  pending: { key: string; p: Promise<Applied | null> } | null = null;
  files = new Map<number, Promise<ArrayBuffer>>();
  viewers = new Map<number, Promise<PresetRecord>>();
  missing = new Map<number, string>();

  constructor(
    player: Player,
    {
      onFailure = null,
      localBytes = null,
    }: {
      onFailure?: ((error: unknown) => void) | null;
      // a local preset's file (negative ids): this device's copy, or its URL's
      localBytes?: ((file: PresetFile) => Promise<ArrayBuffer>) | null;
    } = {},
  ) {
    this.player = player;
    this.onFailure = onFailure;
    this.localBytes = localBytes;
  }

  async viewer(
    presetId: number,
    presets: Map<number, PresetRecord> | null,
  ): Promise<PresetRecord> {
    const known = presets && presets.get(presetId);
    if (known) return known;
    if (isLocalId(presetId))
      throw new Error((await loadSetups()).localMissing(null));
    if (this.missing.has(presetId)) throw new Error(this.missing.get(presetId));
    let viewer = this.viewers.get(presetId);
    if (!viewer) {
      const p = fetch(
        net(`${getApiUrl()}/reepreset/${encodeURIComponent(presetId)}/viewer`),
      ).then(async (response) => {
        const setupModule = await loadSetups();
        if (!response.ok) {
          const error = setupModule.recordError(presetId, response.status);
          if (response.status === 404) this.missing.set(presetId, error);
          throw new Error(error);
        }
        const record = setupModule.normalizeRecord(await response.json());
        if (!record) throw new Error(setupModule.recordError(presetId));
        return record;
      });
      p.catch(() => this.viewers.delete(presetId));
      this.viewers.set(presetId, (viewer = p));
    }
    return viewer;
  }

  fileBytes(file: PresetFile): Promise<ArrayBuffer> {
    let bytes = this.files.get(file.id);
    if (!bytes) {
      const p =
        isLocalId(file.id) && this.localBytes
          ? this.localBytes(file)
          : fetch(net(file.link!)).then(async (response) => {
              if (!response.ok)
                throw new Error(
                  (await loadSetups()).fileError(file.link!, response.status),
                );
              return response.arrayBuffer();
            });
      this.keepFile(file.id, (bytes = p));
    }
    return bytes;
  }

  keepFile(id: number, bytes: Promise<ArrayBuffer>) {
    bytes.catch(() => this.files.get(id) === bytes && this.files.delete(id));
    this.files.delete(id);
    this.files.set(id, bytes);
    while (setups && this.files.size > setups.FILE_CACHE)
      this.files.delete(this.files.keys().next().value!);
  }

  // The setup on its way is not applied again: a second apply would supersede the first after it loaded the module.
  apply(
    setup: ExtSetup | null | undefined,
    presets: Map<number, PresetRecord> | null,
  ): Promise<Applied | null> {
    const key = JSON.stringify(setup || null);
    if (this.pending && this.pending.key === key) return this.pending.p;
    const p = this.applyNow(setup, presets, ++this.seq);
    this.last = p;
    const pending = { key, p };
    this.pending = pending;
    const done = () => {
      if (this.pending === pending) this.pending = null;
    };
    p.then(done, done);
    return p;
  }

  async applyNow(
    setup: ExtSetup | null | undefined,
    presets: Map<number, PresetRecord> | null,
    seq: number,
  ): Promise<Applied | null> {
    const setupModule = setup ? await loadSetups() : null;
    const equipped = (setup && setup.equipped) || {};
    const ids = new Set(
      Object.values(equipped).flatMap((list) =>
        Array.isArray(list)
          ? list.flatMap((g) => (g ? [Number(g.presetId)] : []))
          : [],
      ),
    );
    const records = new Map(presets || []);
    for (const id of ids)
      if (isPortalId(id) && !records.has(id))
        await this.viewer(id, null).then(
          (r) => records.set(id, r),
          () => {},
        );
    const left = setupModule
      ? setupModule.leaveOut(setup, this.missing, records.keys())
      : { setup, errors: [] };
    // a newer call may have reached loadSetup while this one fetched
    if (seq !== this.seq) return this.last!;
    const result: SetupResult = await loadSetup(
      this.player,
      left.setup,
      records,
      {
        fetchFile: (f) => this.fileBytes(f),
        onFailure: (e) => this.onFailure && this.onFailure(e),
      },
    );
    if (result && result.superseded) return this.last!;
    const errors = [...left.errors, ...((result && result.errors) || [])];
    if (!result)
      return errors.length ? { module: null, slots: [], errors } : null;
    const index = setupModule!.firstSaber(result.slots);
    const first: Partial<SetupSlot> = index === null ? {} : result.slots[index];
    return {
      ...result,
      errors,
      preset: first.preset,
      author: first.author,
      file: first.file,
      presetId: first.presetId,
      fileId: first.fileId,
    };
  }

  status(): { failed?: boolean; [key: string]: unknown } | null {
    try {
      return JSON.parse(this.player.extension_status());
    } catch {
      return null;
    }
  }
}
