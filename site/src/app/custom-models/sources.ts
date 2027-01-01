import type { Kind } from "../../islands/panel/custom-model-views.svelte.ts";
import {
  CustomModelError,
  beatmods_kind_error,
  custom_model_md5,
  custom_url_name,
} from "../pkg/bsr_web.js";
import {
  beatModsAsset,
  beatModsFile,
  beatModsList,
  type BeatModsAsset,
} from "./beatmods.ts";
import {
  addFile,
  findEntry,
  loadLibrary,
  readFile,
  type LibraryEntry,
} from "./library.ts";
import { failure, fetchUrl } from "./packs.ts";
import { wasmTables } from "./tables.ts";

export interface Source {
  type: "none" | "library" | "beatmods" | "url" | "sealed";
  value: string | number | null;
  text: string;
}

export type Stage = "reading" | "downloading" | "converting";

export type Progress = (
  stage: Stage,
  name: string,
  author?: string,
  icon?: string,
) => void;

export function sourceOf(entry: LibraryEntry): string {
  return entry.beatmods ? `beatmods:${entry.beatmods.id}` : entry.md5;
}

export async function sourceBytes(
  kind: Kind,
  source: Source,
  progress: Progress,
  urlName?: string,
): Promise<ArrayBuffer> {
  await loadLibrary();
  const entry = findEntry(kind, source.text);
  if (entry) {
    const name = entry.name || entry.beatmods?.name || entry.file;
    const author = entry.author || entry.beatmods?.uploader || "";
    progress("reading", name, author, entry.beatmods?.icon);
    const bytes = await readFile(entry.md5);
    if (!bytes) throw failure(kind, CustomModelError.Missing);
    progress("converting", name, author, entry.beatmods?.icon);
    return bytes;
  }
  if (source.type === "library") throw failure(kind, CustomModelError.Missing);
  if (source.type === "beatmods") {
    const asset = await listedAsset(kind, Number(source.value));
    const otherKind = beatmods_kind_error(kind, asset.type, asset.name);
    if (otherKind) throw new Error(otherKind);
    progress("downloading", asset.name, asset.uploader, asset.icon);
    const bytes = await beatModsFile(kind, asset);
    const md5 = asset.md5 || custom_model_md5(new Uint8Array(bytes));
    await addFile(
      {
        md5,
        kind,
        file: asset.file,
        name: "",
        author: "",
        size: bytes.byteLength,
        added: Date.now(),
        beatmods: {
          id: asset.id,
          name: asset.name,
          icon: asset.icon,
          uploader: asset.uploader,
        },
      },
      bytes.slice(0),
    );
    progress("converting", asset.name, asset.uploader, asset.icon);
    return bytes;
  }
  const name =
    urlName ||
    custom_url_name(source.text) ||
    wasmTables().info[kind].unnamed;
  progress("downloading", name);
  const bytes = await fetchUrl(kind, source.text);
  progress("converting", name);
  return bytes;
}

async function listedAsset(kind: Kind, id: number): Promise<BeatModsAsset> {
  for (const { type } of wasmTables().info[kind].platforms) {
    const listed = await beatModsList(type)
      .then((list) => JSON.parse(list.asset(id)) as BeatModsAsset | null)
      .catch(() => null);
    if (listed) return listed;
  }
  return beatModsAsset(id);
}
