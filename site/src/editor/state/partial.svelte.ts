import { difficultyName } from "../labels.ts";
import type { MapFile, MapRemote, ShownMap } from "../mount.ts";
import { addFiles, docs, type Editor } from "../wasm.ts";
import type { EditorState } from "./state.svelte.ts";
import type { Run } from "./timing.svelte.ts";

export interface Choice {
  characteristic: string;
  difficulty: string;
  loaded: boolean;
}

export class PartialMap {
  partial = $state(false);
  #remote: MapRemote | null = null;
  #pageSong: ShownMap["song"] = null;
  readonly #s: EditorState;
  readonly #run: Run;

  constructor(s: EditorState, run: Run) {
    this.#s = s;
    this.#run = run;
  }

  get pageSong(): ShownMap["song"] {
    return this.#pageSong;
  }

  adopt(shown: ShownMap | undefined) {
    this.#remote = shown?.remote ?? null;
    this.#pageSong = shown?.song ?? null;
    this.partial = !!this.#remote;
  }

  clear() {
    this.partial = false;
    this.#remote = null;
    this.#pageSong = null;
  }

  async complete(editor: Editor): Promise<boolean> {
    const zip = await this.#remote?.zip();
    if (this.#s.editor !== editor || !zip) return false;
    editor.addZip(zip);
    this.whole();
    return true;
  }

  whole() {
    this.partial = false;
    this.#remote = null;
    this.#s.warnings = docs.warnings(this.#s.editor!);
    this.#s.refreshAll();
  }

  add(editor: Editor, files: MapFile[]): boolean {
    const added = addFiles(editor, files);
    this.#s.refreshAll();
    return added;
  }

  async fetchDifficulty(
    editor: Editor,
    characteristic: string,
    difficulty: string,
  ): Promise<void> {
    const remote = this.#remote!;
    const paths = docs.mirrorFiles(editor, characteristic, difficulty);
    const name = difficultyName(characteristic, difficulty);
    await this.#run(`Downloading ${name}`, async () => {
      const files = paths.length ? await remote.files(paths) : null;
      if (this.#s.editor !== editor) return;
      if (!files || !this.add(editor, files)) {
        this.#s.status = `Downloading the map for ${name}…`;
        if (!(await this.complete(editor)))
          throw new Error("the map's files did not download");
      }
      this.#s.status = "";
    });
  }

  async songFile(editor: Editor): Promise<Uint8Array | null> {
    const name = this.#s.info!.songFilename;
    const bytes = await this.#remote?.song();
    if (this.#s.editor !== editor) return null;
    if (bytes) {
      this.add(editor, [{ name, bytes }]);
      return bytes;
    }
    return (await this.complete(editor)) ? (editor.file(name) ?? null) : null;
  }

  laterFiles(): { name: string; file: () => Promise<File> }[] {
    const s = this.#s;
    const editor = s.editor;
    const remote = this.#remote;
    if (!editor || !remote || !s.info) return [];
    const out = new Map<string, () => Promise<File>>();
    const file = (name: string, bytes: Uint8Array | null | undefined) => {
      if (!bytes) throw new Error(`${name} did not download`);
      return new File([bytes as BlobPart], name.split("/").pop()!);
    };
    for (const c of this.choices) {
      if (c.loaded) continue;
      for (const [name, path] of docs.mirrorFiles(
        editor,
        c.characteristic,
        c.difficulty,
      ))
        out.set(name, async () => {
          const got = await remote.files([[name, path]]);
          if (got && s.editor === editor) this.add(editor, got);
          return file(name, got?.[0].bytes);
        });
    }
    const song = s.info.songFilename;
    if (!editor.file(song)) {
      // the page's next difficulty load releases its copy
      const held = (this.#pageSong?.() ?? Promise.resolve(null)).catch(
        () => null,
      );
      out.set(song, async () => {
        const kept = await held;
        if (kept && "bytes" in kept) return file(song, kept.bytes);
        return file(song, await this.songFile(editor));
      });
    }
    return [...out].map(([name, read]) => ({ name, file: read }));
  }

  get choices(): Choice[] {
    const s = this.#s;
    const loaded = (characteristic: string, difficulty: string) =>
      s.diffs.some(
        (d) =>
          d.characteristic === characteristic && d.difficulty === difficulty,
      );
    if (!this.partial || !s.info)
      return s.diffs.map((d) => ({ ...d, loaded: true }));
    return s.info.sets.flatMap((set) =>
      set.difficulties.map((d) => ({
        characteristic: set.characteristic,
        difficulty: d.difficulty,
        loaded: loaded(set.characteristic, d.difficulty),
      })),
    );
  }
}
