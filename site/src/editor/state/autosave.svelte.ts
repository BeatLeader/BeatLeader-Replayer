import type {
  WritableDir,
  WritableFile,
} from "../../app/library/custom-levels.ts";
import type {
  LocalMap,
  MapsFolder,
  Need,
} from "../../app/library/maps-folder.svelte.ts";
import { readStored, writeStored } from "../storage.ts";
import { docs, type Editor } from "../wasm.ts";
import type { InfoDoc } from "./model.ts";

const OFF = "bsrEditor.autoSave";
const WAIT_MS = 1000;
const WIP = "CustomWIPLevels";

export interface Saved {
  readonly editor: Editor | null;
  readonly info: InfoDoc | null;
  readonly unsaved: boolean;
  readonly busy: boolean;
  readonly playing: boolean;
  readonly live: boolean;
  readonly partial: boolean;
  status: string;
  // false: the map's other files did not come
  whole(editor: Editor): Promise<boolean>;
  // marks what is in the map now as saved; later edits stay unsaved
  savePoint(): () => void;
}

export function folderName(song: string | undefined): string {
  const name = (song ?? "")
    .replace(/[<>:"/\\|?*\u0000-\u001f]+/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 60)
    .replace(/[. ]+$/, "");
  return name || "New map";
}

export function freeName(taken: Set<string>, base: string): string {
  let name = base;
  for (let k = 2; taken.has(name.toLowerCase()); k++) name = `${base} (${k})`;
  return name;
}

const isInfo = (name: string) => /(^|\/)info\.dat$/i.test(name);

// Info.dat last: a folder read mid-save names only files that are in
export function writeOrder(files: [string, Uint8Array][]) {
  return [
    ...files.filter(([n]) => !isInfo(n)),
    ...files.filter(([n]) => isInfo(n)),
  ];
}

async function digest(bytes: Uint8Array): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return Array.from(new Uint8Array(hash), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}

async function holds(handle: WritableFile, bytes: Uint8Array, hash: string) {
  const file = await handle.getFile();
  return (
    file.size === bytes.length &&
    (await digest(new Uint8Array(await file.arrayBuffer()))) === hash
  );
}

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

// Maps from CustomWIPLevels save in place; any other map gets its own new WIP folder at its first change.
export class AutoSave {
  readonly available: boolean;
  wanted = $state(readStored(OFF) !== "0");
  need: Need | null = $state.raw(null);
  where = $state("");
  saving = $state(false);
  error = $state("");
  readonly #s: Saved;
  readonly #folders: MapsFolder | null;
  #origin: LocalMap | null = null;
  #target: WritableDir | null = null;
  #written = new Map<string, string>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #warnings = "";
  #asked = false;

  constructor(s: Saved, folders: MapsFolder | null) {
    this.#s = s;
    this.#folders = folders;
    this.available = !!folders?.supported;
    if (!this.available) return;
    void this.check();
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") this.flush();
    });
  }

  get on(): boolean {
    return this.available && this.wanted && this.need?.need !== "pick";
  }

  get title(): string {
    const need = this.need;
    if (!this.on)
      return need?.need === "pick"
        ? `Save into ${WIP} as you edit: choose your Beat Saber folder`
        : `Save into ${WIP} as you edit`;
    if (need?.need === "grant")
      return `Allow saving into ${need.name}: the browser asks once per visit`;
    if (need?.need === "missing")
      return `This folder has no ${need.name}: choose your Beat Saber folder`;
    if (this.error) return `Not saved: ${this.error}. Click to try again`;
    return `Saves into ${this.where || WIP} as you edit. Click to stop`;
  }

  get attention(): boolean {
    return this.on && (!!this.need || !!this.error);
  }

  async check(request = false): Promise<WritableDir | null> {
    if (!this.#folders) return null;
    const found = await this.#folders.wipDir(request);
    this.need = "dir" in found ? null : found;
    return "dir" in found ? found.dir : null;
  }

  async click() {
    const need = this.need?.need;
    if (!this.wanted || need === "pick" || need === "missing") {
      this.wanted = true;
      writeStored(OFF, null);
      if (need === "pick" || need === "missing")
        await this.#folders?.pick(true);
      await this.check(true);
    } else if (need === "grant" || this.error) {
      this.error = "";
      await this.check(true);
    } else {
      this.wanted = false;
      writeStored(OFF, "0");
      clearTimeout(this.#timer);
      this.#timer = undefined;
      return;
    }
    this.touch();
  }

  opened(origin: LocalMap | null) {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#origin = origin?.kind === "wip" ? origin : null;
    this.#target = null;
    this.#written.clear();
    this.#warnings = "";
    this.#asked = false;
    this.error = "";
    this.where = this.#origin ? `${WIP}/${this.#origin.folder}` : "";
    if (this.available) void this.check();
  }

  touch() {
    if (!this.on || !this.#s.editor) return;
    if (this.need?.need === "grant" && !this.#asked && this.#s.unsaved) {
      this.#asked = true;
      this.#s.status = `Auto-save waits: click Auto-save to allow saving into ${this.need.name}.`;
    }
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.#due(false), WAIT_MS);
  }

  flush() {
    if (this.#timer === undefined) return;
    clearTimeout(this.#timer);
    void this.#due(true);
  }

  async #due(now: boolean) {
    this.#timer = undefined;
    const s = this.#s;
    if (!this.on || this.need || this.saving || !s.editor) return;
    if (s.busy || s.live || (s.playing && !now)) return this.touch();
    if (s.unsaved) await this.#save(s.editor);
  }

  async #save(editor: Editor) {
    const s = this.#s;
    this.saving = true;
    try {
      if (s.partial && !(await s.whole(editor)))
        throw new Error("the map's zip did not download");
      if (s.editor !== editor) return;
      const mark = s.savePoint();
      const { files, warnings } = docs.exportFiles(editor);
      const dir = this.#target ?? (await this.#targetOf(editor));
      if (!dir || s.editor !== editor) return;
      await this.#write(dir, files);
      if (s.editor !== editor) return;
      mark();
      this.error = "";
      const text = warnings.join(" ");
      if (text && text !== this.#warnings) s.status = text;
      this.#warnings = text;
    } catch (e) {
      if (s.editor !== editor) return;
      this.error = errorText(e);
      s.status = `Auto-save failed: ${this.error}`;
    } finally {
      this.saving = false;
    }
    if (s.editor === editor && !this.error && s.unsaved) this.touch();
  }

  async #targetOf(editor: Editor): Promise<WritableDir | null> {
    const wip = await this.check();
    if (!wip || this.#s.editor !== editor) return null;
    if (this.#origin) return (this.#target = this.#origin.dir as WritableDir);
    const taken = new Set<string>();
    for await (const [name] of wip.entries()) taken.add(name.toLowerCase());
    const name = freeName(taken, folderName(this.#s.info?.songName));
    const dir = await wip.getDirectoryHandle(name, { create: true });
    if (this.#s.editor !== editor) return null;
    this.where = `${WIP}/${name}`;
    this.#s.status = `Saving into ${this.where} as you edit.`;
    return (this.#target = dir);
  }

  // Info.dat goes with any change: its date orders My maps
  async #write(dir: WritableDir, files: [string, Uint8Array][]) {
    let wrote = false;
    for (const [path, bytes] of writeOrder(files)) {
      const key = path.toLowerCase();
      const hash = await digest(bytes);
      const dated = wrote && isInfo(path);
      if (!dated && this.#written.get(key) === hash) continue;
      const parts = path.split("/").filter(Boolean);
      let at = dir;
      for (const part of parts.slice(0, -1))
        at = await at.getDirectoryHandle(part, { create: true });
      const handle = await at.getFileHandle(parts[parts.length - 1], {
        create: true,
      });
      if (
        dated ||
        this.#written.has(key) ||
        !(await holds(handle, bytes, hash))
      ) {
        const out = await handle.createWritable();
        await out.write(bytes as BlobPart);
        await out.close();
        wrote = true;
      }
      this.#written.set(key, hash);
    }
  }
}
