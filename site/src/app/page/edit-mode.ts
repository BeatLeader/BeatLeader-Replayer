import {
  editorQuery,
  openingOf,
  type MapSource,
  type Opening,
} from "../../editor/source.ts";
import { readMapFile } from "../library/custom-levels.ts";
import type { LocalMap } from "../library/maps-folder.svelte.ts";
import {
  loadOf,
  previewQuery,
  sameMapView,
  youtubeVideoId,
} from "../load/query.ts";
import { MIRROR_SONG } from "../audio/aac-song.ts";
import { officialMap } from "../load/map-files.ts";
import { fetchOk } from "../net/net.ts";
import {
  backToMapPreview,
  mapViewOf,
  officialMapView,
  stopLocalWatch,
} from "./map-view.ts";
import {
  openPreview,
  pushHistory,
  REPLAY_URL_PARAMS,
  showStartPage,
} from "./navigation.ts";
import {
  currentTime,
  page,
  type Load,
  type MapView,
  type PreviewSource,
} from "./state.ts";

import type {
  EditorHost,
  MapFile,
  MapRemote,
  ShownMap,
} from "../../editor/mount.ts";
import type { ShownCover } from "./editor-view.ts";
import type { NewMapRequest } from "#lib/new-map.ts";
import { readPickedFiles } from "#lib/read-files.ts";

type EditorModule = typeof import("../../editor/mount.ts");

let importing: Promise<EditorModule> | null = null;
let loaded: EditorModule | null = null;
const editorModule = () =>
  (importing ??= import("../../editor/mount.ts").then((m) => (loaded = m)));

export function prefetchEditor() {
  void editorModule().then((m) => m.prefetch());
}

export const atEditorPath = () => /\/editor$/.test(location.pathname);
const rootPath = () => location.pathname.replace(/editor$/, "");

function url(editor: boolean, query: string): string {
  const rest = new URLSearchParams(location.search);
  for (const name of [...REPLAY_URL_PARAMS, "leaderboard"]) rest.delete(name);
  const all = [query, rest.toString()].filter(Boolean).join("&");
  return rootPath() + (editor ? "editor" : "") + (all ? "?" + all : "");
}

function sourceOf(
  view: MapView,
): { key: string } | { hash: string } | { zip: string } | null {
  const s = view.source;
  if (s.key) return { key: s.key };
  if (view.hash || s.hash) return { hash: (view.hash || s.hash)! };
  if (s.zip) return { zip: s.zip };
  return null;
}

export function mapKeyOf(load: Load | null): unknown {
  const view = load?.mapView;
  if (!load || !view) return null;
  const s = view.source;
  const editor = loaded?.editorState();
  if (editor && s.local?.dir === editor.preview.api.folder)
    return editor.mapKey;
  return (
    load.loader.mapHash || view.hash || s.zip || s.file || s.local?.dir || null
  );
}

function sameMap(view: MapView | null, opening: Opening): boolean {
  const s = opening.source;
  const hash = "hash" in s ? s.hash : null;
  return (
    !!view &&
    sameMapView(view, {
      source: "key" in s ? { key: s.key } : hash ? { hash } : null,
      hash,
      difficulty: opening.difficulty ?? view.difficulty,
      mode: opening.mode ?? view.mode,
    })
  );
}

function editorUrlOf(load: Load | null, withTime: boolean): string {
  const view = mapViewOf(load);
  const source = view && sourceOf(view);
  return url(
    true,
    source
      ? editorQuery({
          source,
          difficulty: (view.difficulty as string | null | undefined) ?? null,
          mode: view.mode ?? null,
          time: withTime ? currentTime() * 1000 : null,
        })
      : "",
  );
}

function previewUrlOf(load: Load | null): string {
  const view = mapViewOf(load);
  const source = view && sourceOf(view);
  return url(
    false,
    source ? previewQuery(source, view.difficulty, view.mode) : "",
  );
}

export function mapEditHref(): string | null {
  const view = mapViewOf();
  return view && sourceOf(view) ? editorUrlOf(page.load, true) : null;
}

const host: EditorHost = {
  leave: () => leaveEditMode(),
  home() {
    leaveEditMode(false);
    pushHistory(url(false, ""), false);
    showStartPage();
  },
  openSource: (opening: Opening) => editSource(opening, "replace"),
  ownMap: () => pushHistory(url(true, ""), true),
  videoId: youtubeVideoId,
  get maps() {
    return page.mapsFolder ?? null;
  },
};

let heldBefore: boolean | undefined;

function begin() {
  if (page.editing) return;
  page.editing = true;
  // the editor's own saves would reload the map
  stopLocalWatch();
  document.documentElement.classList.add("editMode");
  heldBefore = page.embeddedTransport.playing;
  page.embeddedTransport.playing = false;
  if (page.song.playing) page.song.pause();
  page.switches.songView?.reapply();
}

async function show() {
  begin();
  const m = await editorModule();
  await m.ready();
  return page.editing ? m.showEditor(host) : null;
}

export function leaveEditMode(push = true) {
  if (!page.editing) return;
  loaded?.hideEditor();
  page.editing = false;
  page.embeddedTransport.playing = heldBefore;
  // a map that never played waits for a click again
  const load = page.load;
  if (load && !load.started) {
    load.gesture = false;
    load.waitingGesture = load.ready;
  }
  document.documentElement.classList.remove("editMode");
  page.switches.songView?.reapply();
  if (push) pushHistory(previewUrlOf(page.load), false);
}

const OFFICIAL = "Official maps can't be edited";

const officialSource = (s: MapSource) =>
  officialMap("hash" in s ? s.hash : null, "zip" in s ? s.zip : null);

function viewOnly(load: Load, replace: boolean) {
  leaveEditMode(false);
  pushHistory(previewUrlOf(load), replace);
  page.ui.notify(OFFICIAL, "pen");
}

function mayReplace(key: unknown): boolean {
  const s = loaded?.editorState();
  if (!s || !s.editor || s.holds(key) || !s.unsaved) return true;
  return confirm(
    `Edit another map? The changes to ${s.title || "this map"} since the last save are lost.`,
  );
}

function shownDifficulty(load: Load) {
  const view = mapViewOf(load);
  return {
    mode: load.loader.mode || view?.mode || null,
    difficulty:
      load.loader.difficulty ||
      (view?.difficulty as string | null | undefined) ||
      null,
  };
}

async function shownOf(load: Load): Promise<ShownMap | null> {
  const held = load.loader.held;
  if (!held) return null;
  const base = {
    key: mapKeyOf(load),
    ...shownDifficulty(load),
    time: currentTime(),
    remote: null,
    song: null,
    cover: null,
    local: mapViewOf(load)?.source.local ?? null,
  };
  if ("zip" in held)
    return { ...base, files: new Uint8Array(await held.zip.arrayBuffer()) };
  if ("mirror" in held) {
    const files: MapFile[] = held.mirror.map(([name, bytes]) => ({
      name,
      bytes,
    }));
    const player = load.loader.player;
    const cover = player.map_cover();
    const coverName = player.map_cover_name();
    if (cover && coverName) files.push({ name: coverName, bytes: cover });
    const hash = load.loader.mapHash;
    const song = page.song;
    return {
      ...base,
      files,
      remote: mirrorRemote(held.folder, held.zips),
      song: () => song.kept(),
      cover:
        !cover && coverName && hash ? beatSaverCover(coverName, hash) : null,
    };
  }
  const files = [];
  for (const name of Object.keys(held.folder)) {
    const bytes = await readMapFile(held.folder, name);
    if (bytes) files.push({ name, bytes });
  }
  return { ...base, files };
}

function beatSaverCover(name: string, hash: string): ShownCover {
  let read: Promise<File> | null = null;
  return {
    name,
    file: () =>
      (read ??= fetchOk(`https://cdn.beatsaver.com/${hash}.jpg`)
        .then((r) => r.blob())
        .catch(() => {
          read = null;
          return new Blob();
        })
        .then((blob) => new File([blob], name.split("/").pop()!))),
  };
}

async function zipOf(zips: string[]): Promise<Uint8Array | null> {
  for (const zip of zips) {
    try {
      return new Uint8Array(await (await fetchOk(zip)).arrayBuffer());
    } catch {}
  }
  return null;
}

function mirrorRemote(folder: string, zips: string[]): MapRemote {
  const file = async (path: string) =>
    new Uint8Array(await (await fetchOk(folder + path)).arrayBuffer());
  let zip: Promise<Uint8Array | null> | null = null;
  return {
    files: (paths) =>
      Promise.all(
        paths.map(async ([name, path]) => ({ name, bytes: await file(path) })),
      ).catch(() => null),
    song: () => file(MIRROR_SONG).catch(() => null),
    zip: () =>
      (zip ??= zipOf(zips).then((bytes) => {
        if (!bytes) zip = null;
        return bytes;
      })),
  };
}

// an aborted load's mapComplete never comes
function mapRead(load: Load): Promise<boolean> {
  const { mapComplete, signal } = load.loader;
  return new Promise((resolve) => {
    void mapComplete.then(() => resolve(true));
    if (signal.aborted) resolve(false);
    else signal.addEventListener("abort", () => resolve(false), { once: true });
  });
}

async function editLoad(load: Load) {
  if (officialMapView(load)) return viewOnly(load, true);
  const s = await show();
  if (!s) return;
  if (s.holds(mapKeyOf(load))) {
    const { mode, difficulty } = shownDifficulty(load);
    const own = mapViewOf(load)?.source.local?.dir === s.preview.api.folder;
    return s.reshow(mode, difficulty, own ? null : () => shownOf(load));
  }
  const current = () =>
    page.editing && (page.load === load || page.pending === load);
  let official = false;
  const opened = await s.openShown(async () => {
    if (!(await mapRead(load)) || !current()) return null;
    if (officialMapView(load)) {
      official = true;
      throw new Error(OFFICIAL);
    }
    return shownOf(load);
  });
  if (official) {
    if (current()) viewOnly(load, true);
    return;
  }
  if (opened || !current()) return;
  const view = mapViewOf(load);
  const source = view && sourceOf(view);
  if (source)
    editSource(
      {
        source,
        difficulty: (view.difficulty as string) ?? null,
        mode: view.mode ?? null,
        time: currentTime() * 1000,
      },
      "none",
    );
}

export function editShown() {
  const current = page.load;
  if (!current || !mapViewOf(current)) return;
  if (officialMapView(current)) {
    page.ui.notify(OFFICIAL, "pen");
    return;
  }
  if (!mayReplace(mapKeyOf(current))) return;
  const load = current.preview ? current : backToMapPreview() || current;
  pushHistory(editorUrlOf(load, true), false);
  void editLoad(load);
}

export function editSource(
  opening: Opening,
  history: "push" | "replace" | "none",
) {
  const load = page.load;
  const shown = !!load && sameMap(mapViewOf(load), opening);
  if (officialSource(opening.source)) {
    leaveEditMode(false);
    const viewed = shown
      ? load!
      : openPreview(opening.source, {
          difficulty: opening.difficulty,
          mode: opening.mode,
          startTime: (opening.time ?? 0) / 1000,
          updateUrl: false,
          gesture: history !== "none",
        });
    viewOnly(viewed, history !== "push");
    return;
  }
  if (!mayReplace(shown ? mapKeyOf(load) : undefined)) return;
  if (history !== "none")
    pushHistory(url(true, editorQuery(opening)), history === "replace");
  if (shown) {
    void editLoad(load!);
    return;
  }
  begin();
  const next = openPreview(opening.source, {
    difficulty: opening.difficulty,
    mode: opening.mode,
    startTime: (opening.time ?? 0) / 1000,
    updateUrl: false,
  });
  next.gesture = false;
  void editLoad(next);
}

export function editMap(
  source: PreviewSource,
  options: { difficulty?: string | null; mode?: string | null },
) {
  const s: MapSource | null = source.key
    ? { key: source.key }
    : source.hash
      ? { hash: source.hash }
      : source.zip
        ? { zip: source.zip }
        : source.leaderboard
          ? { leaderboard: source.leaderboard }
          : null;
  if (s)
    editSource(
      {
        source: s,
        difficulty: options.difficulty ?? null,
        mode: options.mode ?? null,
        time: null,
      },
      "push",
    );
}

export function editLocal(local: LocalMap) {
  if (!mayReplace(local.dir)) return;
  pushHistory(url(true, ""), false);
  begin();
  const next = openPreview({ local }, { updateUrl: false });
  next.gesture = false;
  void editLoad(next);
}

export async function editFiles(files: File[]) {
  if (!mayReplace(undefined)) return;
  pushHistory(url(true, ""), false);
  const s = await show();
  if (s) await s.open(await readPickedFiles(files));
}

export async function editNewMap(request: NewMapRequest) {
  if (!mayReplace(undefined)) return;
  pushHistory(url(true, ""), false);
  const s = await show();
  if (s) await s.newMap(request);
}

export function editFromUrl() {
  const opening = openingOf(new URLSearchParams(location.search), loadOf);
  const load = page.load;
  if (!opening) void show();
  else if (load && sameMap(mapViewOf(load), opening)) void editLoad(load);
  else editSource(opening, "none");
}

export function editModePopState(event: PopStateEvent): boolean {
  if (atEditorPath()) {
    page.historyIndex = (event.state && event.state.replayIndex) || 0;
    editFromUrl();
    return true;
  }
  if (!page.editing) return false;
  leaveEditMode(false);
  const params = new URLSearchParams(location.search);
  const target = loadOf(params);
  const load = page.load;
  const view = mapViewOf(load);
  if (
    target?.kind !== "preview" ||
    !load?.preview ||
    !view ||
    !sameMapView(view, {
      source: target.source,
      hash: target.source.hash || null,
      difficulty: view.difficulty,
      mode: view.mode,
    })
  )
    return false;
  page.historyIndex = (event.state && event.state.replayIndex) || 0;
  history.replaceState(history.state, "", previewUrlOf(load));
  return true;
}
