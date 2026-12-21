import { mount, unmount } from "svelte";
import type {
  LocalMap,
  MapsFolder,
} from "../app/library/maps-folder.svelte.ts";
import type { ShownCover } from "../app/page/editor-view.ts";
import App from "./App.svelte";
import { withRecording } from "./recording.ts";
import { installScrub } from "./scrub.ts";
import type { Opening } from "./source.ts";
import { EditorState } from "./state/state.svelte.ts";
import { linkStylesheet } from "./stylesheet.ts";
import { editorWasm } from "./wasm.ts";

export interface MapFile {
  name: string;
  bytes: Uint8Array;
}

export interface ShownMap {
  key: unknown;
  files: Uint8Array | MapFile[];
  remote: MapRemote | null;
  song:
    | (() => Promise<{ bytes: Uint8Array } | { buffer: AudioBuffer } | null>)
    | null;
  // BeatSaver's cover: shown, never written into the map
  cover: ShownCover | null;
  // a map from the viewer's folder
  local: LocalMap | null;
  mode: string | null;
  difficulty: string | null;
  // s
  time: number;
}

export interface MapRemote {
  files(paths: [string, string][]): Promise<MapFile[] | null>;
  song(): Promise<Uint8Array | null>;
  zip(): Promise<Uint8Array | null>;
}

export interface EditorHost {
  leave(): void;
  home(): void;
  openSource(opening: Opening): void;
  ownMap(): void;
  videoId(text: string): string | null;
  // the viewer's Beat Saber folder
  readonly maps: MapsFolder | null;
}

export const ready = linkStylesheet;

export function prefetch() {
  void linkStylesheet();
  void editorWasm();
}

let state: EditorState | null = null;
let root: HTMLElement | null = null;
let app: ReturnType<typeof mount> | null = null;

export const editorState = () => state;

// in edit mode the page's own shortcuts (on the document and the window) hear no key
const stop = (e: Event) => e.stopPropagation();

export function showEditor(host: EditorHost): EditorState {
  if (!state || !root) {
    state = new EditorState(host);
    root = setUp(state);
    (window as unknown as { bsrEditor: EditorState }).bsrEditor =
      withRecording(state);
  }
  if (!app) {
    root.hidden = false;
    app = mount(App, { target: root, props: { state } });
    document.documentElement.addEventListener("keydown", stop);
    document.documentElement.addEventListener("keyup", stop);
    state.resume();
  }
  return state;
}

export function hideEditor() {
  const s = state;
  if (!s || !root || !app) return;
  s.suspend();
  s.preview.detach();
  unmount(app);
  app = null;
  root.hidden = true;
  document.documentElement.removeEventListener("keydown", stop);
  document.documentElement.removeEventListener("keyup", stop);
  if (s.editor && s.preview.api.showsEdits())
    s.preview.api.fill(s.allFiles(true), s.laterFiles());
  s.preview.api.release();
}

function setUp(s: EditorState): HTMLElement {
  const root = document.createElement("div");
  root.id = "editorRoot";
  root.dataset.pickReturnsFocus = "";
  root.hidden = true;
  document.body.append(root);
  installScrub(root);

  root.addEventListener("scrubstart", () => s.liveStart());
  root.addEventListener("scrubend", (e) => {
    const { cancel } = (e as CustomEvent<{ cancel: boolean }>).detail;
    if (s.liveEnd(cancel) && cancel) e.preventDefault();
  });

  const field = (t: EventTarget | null) =>
    t instanceof HTMLInputElement && /^(number|text|search)$/.test(t.type)
      ? t
      : null;
  root.addEventListener("focusin", (e) => {
    const input = field(e.target);
    if (input)
      setTimeout(() => document.activeElement === input && input.select());
  });
  // #lib/controls.ts stops a field's keys on <html>; a form's field submits instead
  root.addEventListener("keydown", (e) => {
    const input = field(e.target);
    if (input && !input.form && e.key === "Enter" && !e.isComposing)
      input.blur();
  });
  // Chrome steps a focused number field under the wheel instead of scrolling the panel
  root.addEventListener(
    "wheel",
    (e) => {
      const input = field(e.target);
      if (input?.type === "number" && document.activeElement === input)
        input.blur();
    },
    { passive: true, capture: true },
  );
  root.addEventListener(
    "change",
    (e) => {
      const input = field(e.target);
      if (!input || input.type !== "number") return;
      const bad = input.value === "" || input.validity.badInput;
      input.classList.toggle("bad", bad);
      if (bad) {
        e.stopPropagation();
        s.status = "Not a number: nothing was changed.";
      }
    },
    true,
  );
  addEventListener("beforeunload", (e) => {
    if (s.unsaved) e.preventDefault();
  });
  return root;
}
