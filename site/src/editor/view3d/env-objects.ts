import type {
  EditorView,
  EnvNodeRef,
  EnvObject,
} from "../../app/page/editor-view.ts";
import type { Mat4 } from "./math.ts";

export interface EnvTarget {
  instance: number;
  node: number;
  world: Mat4;
  parent: Mat4;
  local: Mat4;
}

const MAX_BOXES = 200;
const BOXES_KEPT_MS = 100;

export class EnvObjects {
  #objects: EnvObject[] | null = null;
  #index: Map<string, number> | null = null;
  #made: EnvNodeRef[][] | null = null;
  #matches = new Map<string, number[] | null>();
  #boxes: { key: string; at: number; boxes: number[][] } | null = null;

  readonly #api: () => EditorView;

  constructor(api: () => EditorView) {
    this.#api = api;
  }

  clear() {
    this.#objects = null;
    this.#index = null;
    this.#made = null;
    this.#matches.clear();
    this.#boxes = null;
  }

  list(): EnvObject[] {
    if (!this.#objects) this.#objects = this.#api().envObjects() ?? null;
    return this.#objects ?? [];
  }

  indexOf(instance: number, node: number): number | undefined {
    if (!this.#index) {
      const index = new Map<string, number>();
      this.list().forEach((o, i) => {
        const key = `${o[1]}:${o[2]}`;
        if (!index.has(key)) index.set(key, i);
      });
      this.#index = index;
    }
    return this.#index.get(`${instance}:${node}`);
  }

  madeBy(entry: number): EnvNodeRef[] {
    if (!this.#made) this.#made = this.#api().envEntries() ?? null;
    return this.#made?.[entry] ?? [];
  }

  match(id: string, method: string): number[] | null {
    const key = `${method}\u0000${id}`;
    if (!this.#matches.has(key))
      this.#matches.set(key, this.#api().envMatch(id, method) ?? []);
    return this.#matches.get(key)!;
  }

  target(index: number): EnvTarget | null {
    const o = this.list()[index];
    if (!o) return null;
    const n = this.#api().envNode(o[1], o[2]) ?? [];
    if (n.length < 48) return null;
    return {
      instance: o[1],
      node: o[2],
      world: n.slice(0, 16),
      parent: n.slice(16, 32),
      local: n.slice(32, 48),
    };
  }

  boxes(indices: number[], key: string): number[][] {
    const now = performance.now();
    if (
      this.#boxes &&
      this.#boxes.key === key &&
      now - this.#boxes.at < BOXES_KEPT_MS
    )
      return this.#boxes.boxes;
    const objs = this.list();
    const refs: number[] = [];
    for (const i of indices.slice(0, MAX_BOXES)) {
      const o = objs[i];
      if (o) refs.push(o[1], o[2]);
    }
    const boxes = refs.length
      ? (this.#api().envBoxes(Uint32Array.from(refs)) ?? [])
      : [];
    this.#boxes = { key, at: now, boxes };
    return boxes;
  }
}
