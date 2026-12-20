import type { DiffInfo } from "./model.ts";

// each difficulty keeps its own history, its revisions counted from 0; the map's info is outside them
export class SaveTracker {
  #revisions = new Map<string, number>();
  #saved = new Map<string, number>();
  #info = "";

  note(diffs: DiffInfo[], revision: number) {
    const d = diffs.find((d) => d.current);
    if (d) this.#revisions.set(`${d.characteristic}/${d.difficulty}`, revision);
  }

  open(diffs: DiffInfo[], revision: number, info: string) {
    this.#revisions.clear();
    this.save(diffs, revision, info);
  }

  save(diffs: DiffInfo[], revision: number, info: string) {
    this.note(diffs, revision);
    this.#saved = new Map(this.#revisions);
    this.#info = info;
  }

  changed(info: string): boolean {
    if (info !== this.#info) return true;
    for (const [key, revision] of this.#revisions)
      if (revision !== (this.#saved.get(key) ?? 0)) return true;
    return false;
  }
}
