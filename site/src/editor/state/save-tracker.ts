import type { DiffInfo } from "./model.ts";

export interface SavePoint {
  states: Map<string, number>;
  info: string;
}

// each difficulty keeps its own history, its states 0 at the start; the map's info is outside them
export class SaveTracker {
  #states = new Map<string, number>();
  #saved = new Map<string, number>();
  #info = "";

  note(diffs: DiffInfo[], state: number) {
    const d = diffs.find((d) => d.current);
    if (d) this.#states.set(`${d.characteristic}/${d.difficulty}`, state);
  }

  open(diffs: DiffInfo[], state: number, info: string) {
    this.#states.clear();
    this.save(diffs, state, info);
  }

  save(diffs: DiffInfo[], state: number, info: string) {
    this.reach(this.point(diffs, state, info));
  }

  point(diffs: DiffInfo[], state: number, info: string): SavePoint {
    this.note(diffs, state);
    return { states: new Map(this.#states), info };
  }

  reach(point: SavePoint) {
    this.#saved = point.states;
    this.#info = point.info;
  }

  changed(info: string): boolean {
    if (info !== this.#info) return true;
    for (const [key, state] of this.#states)
      if (state !== (this.#saved.get(key) ?? 0)) return true;
    return false;
  }
}
