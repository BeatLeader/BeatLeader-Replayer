// The viewer's local presets: the records this device keeps, their bytes, a file's or a URL's preset added.
import { isLocalId } from "./ids.ts";
import {
  forgetPresets,
  storePreset,
  storedBytes,
  storedPresets,
} from "./local-presets.ts";
import type { ReeSabers } from "./reesabers.svelte.ts";
import type { PresetFile, PresetRecord, Setup, SetupModule } from "./types.ts";

const URL_TIMEOUT_MS = 60000;

// their records; a file's bytes stay stored until applied
export async function restoreLocal(
  rs: SetupModule,
  presets: Map<number, PresetRecord>,
) {
  const stored = await storedPresets().catch(() => []);
  for (const { record } of stored) {
    const known = rs.localRecordOf(record);
    if (known) presets.set(known.id, { ...known, cover: null });
  }
}

// a local preset no list holds any more leaves this device
export function forgetUnused(
  rs: SetupModule,
  presets: Map<number, PresetRecord>,
  mine: Setup,
) {
  const used = new Set(rs.localIds(mine));
  const unused = [...presets.keys()].filter(
    (id) => isLocalId(id) && !used.has(id),
  );
  if (!unused.length) return;
  for (const id of unused) presets.delete(id);
  forgetPresets(unused).catch(() => {});
}

// fetch throws on no answer and on a site whose CORS keeps the bytes from the page
async function fetchLocal(rs: SetupModule, url: string): Promise<ArrayBuffer> {
  let response: Response;
  try {
    response = await fetch(url, {
      signal: AbortSignal.timeout(URL_TIMEOUT_MS),
    });
  } catch {
    throw new Error(rs.localUrlError(url, null));
  }
  if (!response.ok) throw new Error(rs.localUrlError(url, response.status));
  if (Number(response.headers.get("content-length")) > rs.MAX_LOCAL_BYTES)
    throw new Error(rs.localUrlError(url, null, true));
  return response.arrayBuffer();
}

export function localBytes(
  ree: ReeSabers,
  file: PresetFile,
): Promise<ArrayBuffer> {
  if (file.link) return fetchLocal(ree.rs!, file.link);
  return storedBytes(file.id)
    .catch(() => undefined)
    .then((bytes) => {
      if (!bytes)
        throw new Error(ree.rs!.localMissing(ree.presets.get(file.id)));
      return bytes;
    });
}

export async function loadLocalFile(ree: ReeSabers, file: File) {
  const rs = ree.rs!;
  if (file.size > rs.MAX_LOCAL_BYTES) {
    ree.localMessage = {
      text: rs.localUrlError(file.name, null, true),
      error: true,
    };
    return;
  }
  ree.localLoading = true;
  try {
    const bytes = await file.arrayBuffer();
    addLocal(ree, rs.readLocal(new Uint8Array(bytes), file.name, null), bytes);
  } catch (e) {
    ree.localMessage = {
      text: String((e as Error).message || e),
      error: true,
    };
  } finally {
    ree.localLoading = false;
  }
}

export async function loadLocalUrl(
  ree: ReeSabers,
  text: string,
): Promise<boolean> {
  const rs = ree.rs!;
  const typed = rs.localUrl(text);
  if (typed.error !== undefined) {
    ree.localMessage = { text: typed.error, error: true };
    return false;
  }
  const url = typed.url;
  ree.localLoading = true;
  try {
    const bytes = await fetchLocal(rs, url);
    return addLocal(
      ree,
      rs.readLocal(new Uint8Array(bytes), rs.urlFileName(url), url),
      bytes,
    );
  } catch (e) {
    ree.localMessage = {
      text: String((e as Error).message || e),
      error: true,
    };
    return false;
  } finally {
    ree.localLoading = false;
  }
}

// into its lists, kept on this device (a URL's as its URL)
function addLocal(
  ree: ReeSabers,
  read: { record?: PresetRecord; error?: string },
  bytes: ArrayBuffer,
): boolean {
  const rs = ree.rs!;
  if (!read.record) {
    ree.localMessage = { text: read.error ?? "", error: true };
    return false;
  }
  const record = read.record;
  const added = rs.addLocal(ree.mine(), record, ree.source(), ree.url);
  if ("error" in added) {
    ree.localMessage = { text: added.error, error: true };
    return false;
  }
  ree.presets.set(record.id, { ...record, cover: null });
  ree.adapter.keepFile(record.id, Promise.resolve(bytes));
  ree.saveMine(added.setup);
  if (added.showMine) ree.setSource("mine");
  ree.localMessage = { text: added.message, error: false };
  const url = record.files[0].link;
  storePreset(url ? { record } : { record, bytes }).catch(() => {
    ree.localMessage = { text: rs.localNotKept(record), error: true };
  });
  return true;
}
