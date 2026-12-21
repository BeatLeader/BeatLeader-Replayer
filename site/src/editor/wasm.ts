import init, { Editor } from "./pkg-editor/bsr_editor_web.js";
import type { Key, KeyRef, TrackValues } from "./lights/keys.ts";
import type {
  Bookmark,
  ClipboardPart,
  DiffInfo,
  History,
  InfoDoc,
  Kind,
  Obj,
  ObjFields,
  Step,
} from "./state/model.ts";
import type { TempoRegion, TimingGuess } from "./state/timing.svelte.ts";

let ready: Promise<unknown> | null = null;
let loaded: typeof Editor | null = null;

export async function editorWasm(): Promise<typeof Editor> {
  ready ??= init();
  await ready;
  loaded = Editor;
  return Editor;
}

export function editorClass(): typeof Editor {
  if (!loaded) throw new Error("the editor package is not loaded");
  return loaded;
}

export type { Editor };

type MapFile = { name: string; bytes: Uint8Array };

export function editorOfFiles(E: typeof Editor, files: MapFile[]): Editor {
  return E.fromFiles(
    files.map((f) => f.name),
    files.map((f) => f.bytes),
  );
}

export function addFiles(editor: Editor, files: MapFile[]): boolean {
  return editor.addFiles(
    files.map((f) => f.name),
    files.map((f) => f.bytes),
  );
}

export const docs = {
  info: (e: Editor): InfoDoc => JSON.parse(e.info()),
  difficulties: (e: Editor): DiffInfo[] => JSON.parse(e.difficulties()),
  list: (e: Editor, kind: Kind): Obj[] => JSON.parse(e.list(kind)),
  bookmarks: (e: Editor): Bookmark[] => JSON.parse(e.bookmarks()),
  tempo: (e: Editor): TempoRegion[] => JSON.parse(e.tempo()),
  history: (e: Editor): History => JSON.parse(e.history()),
  warnings: (e: Editor): string[] => JSON.parse(e.warnings()),
  exportWarnings: (e: Editor): string[] => JSON.parse(e.exportWarnings()),
  step: (json: string): Step => JSON.parse(json),
  guess: (json: string): Omit<TimingGuess, "ms"> => JSON.parse(json),
  trackKeys: (e: Editor, group: number, count: number): Key[] =>
    JSON.parse(e.trackKeys(group, count)),
  trackValues: (
    e: Editor,
    group: number,
    count: number,
    beat: number,
    palette: Float32Array,
  ): TrackValues => JSON.parse(e.trackValues(group, count, beat, palette)),
  moveKeys: (e: Editor, refs: KeyRef[], delta: number): KeyRef[] =>
    JSON.parse(e.moveKeys(JSON.stringify(refs), delta)),
  copyKeys: (e: Editor, refs: KeyRef[]): ClipboardPart[] =>
    JSON.parse(e.copyKeys(JSON.stringify(refs))),
  preset: (kind: Kind, params: object): ObjFields | null => {
    const json = editorClass().preset(kind, JSON.stringify(params));
    return json ? JSON.parse(json) : null;
  },
  mapFiles: (e: Editor): [string, Uint8Array][] => e.mapFiles(),
  exportFiles: (
    e: Editor,
  ): { files: [string, Uint8Array][]; warnings: string[] } => {
    const [files, warnings] = e.exportFiles();
    return { files, warnings: JSON.parse(warnings) };
  },
  previewFiles: (e: Editor): [string, Uint8Array][] => e.previewFiles(),
  mirrorFiles: (
    e: Editor,
    characteristic: string,
    difficulty: string,
  ): [string, string][] => e.mirrorFiles(characteristic, difficulty),
};
