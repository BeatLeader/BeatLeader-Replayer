import { docs, type Editor } from "../wasm.ts";
import type { InfoDoc } from "./model.ts";

const fileOf = (bytes: Uint8Array, name: string) =>
  new File([bytes as BlobPart], name);

const baseName = (name: string) => name.split("/").pop()!;

export function mapFiles(editor: Editor, every: boolean): File[] {
  const files = every ? docs.mapFiles(editor) : docs.previewFiles(editor);
  return files.map(([name, bytes]) => fileOf(bytes, name));
}

export function allFiles(editor: Editor, every: boolean): File[] {
  const out = mapFiles(editor, every);
  for (const name of editor.fileNames()) {
    if (out.some((f) => f.name.toLowerCase() === name.toLowerCase())) continue;
    const bytes = editor.file(name);
    if (bytes && !/\.dat$/i.test(name)) out.push(fileOf(bytes, baseName(name)));
  }
  return out;
}

export function reloadFiles(editor: Editor, info: InfoDoc | null): File[] {
  const files = mapFiles(editor, false);
  const cover = info?.coverImageFilename;
  const bytes = cover ? editor.file(cover) : null;
  if (bytes) files.push(fileOf(bytes, baseName(cover!)));
  return files;
}

export function saveZip(
  editor: Editor,
  songName: string | undefined,
): { name: string; warnings: string[] } {
  const zip = editor.exportZip();
  const warnings = docs.exportWarnings(editor);
  const blob = new Blob([zip as BlobPart], { type: "application/zip" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  const name = (songName || "map").replace(/[^\w\- ]+/g, "").trim() || "map";
  a.download = `${name}.zip`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
  return { name: a.download, warnings };
}
