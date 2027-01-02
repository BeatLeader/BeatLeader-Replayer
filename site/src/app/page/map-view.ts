// The map view: a preview and the replays opened from its leaderboard.
import {
  collectDirectoryFiles,
  readMapFile,
} from "../library/custom-levels.ts";
import { LocalWatch, watchNames } from "../library/local-watch.ts";
import { officialMap } from "../load/map-files.ts";
import { stepBeat } from "../map-view/map-view.ts";
import { mapScoreQuery, sameMapView } from "../load/query.ts";
import { newLoad } from "./loads.ts";
import {
  openPreview,
  pushHistory,
  REPLAY_URL_PARAMS,
  showStartPage,
} from "./navigation.ts";
import {
  bsr,
  currentTime,
  duration,
  gameSettings,
  page,
  params,
  settings,
  type Load,
  type MapView,
} from "./state.ts";

export function mapViewLoad(load: Load | null, keepSong = false, same = false) {
  const { ui, mapTools, songSpectrum } = page;
  const on = !!(load && load.mapView);
  const kept =
    keepSong || songSpectrum.reset(on && same ? load!.mapView!.hash : null);
  if (kept && songSpectrum.canvas) ui.timeline.setSpectrum(songSpectrum.canvas);
  mapTools.seekSteps.show(on);
  ui.setMapView(on);
  mapTools.effects.show(!!load);
  page.mapLeaderboard.show(on, same);
  showMapEdit(load);
  ui.showBackToPreview(on && !load!.preview);
  mapTools.bookmarks.set([], false);
  page.bpmOrigins = [0];
}

export function inMapView(l: Load | null = page.load): boolean {
  return !!(l && l.mapView);
}

export function officialMapView(load: Load | null): boolean {
  const view = mapViewOf(load);
  return !!view && officialMap(view.hash, view.source.zip);
}

export function showMapEdit(load: Load | null) {
  page.mapEdit.show(inMapView(load) && !officialMapView(load));
}

export function mapViewSession() {
  const regions = page.player.bpm_regions();
  const origins: number[] = [];
  for (let i = 0; i < regions.length; i += 3) origins.push(regions[i]);
  page.bpmOrigins = origins.length ? origins : [0];
  let list = [];
  try {
    list = JSON.parse(page.player.map_bookmarks());
  } catch {}
  bsr.bookmarks = list;
  page.mapTools.bookmarks.set(list, !!settings.get("mapBookmarks"));
}

export function mapViewStep(box: number, dir: number) {
  const load = page.load;
  if (!inMapView(load) || !load!.session) return;
  const beat = page.player.time_to_beat(currentTime());
  const target = stepBeat(
    beat,
    page.mapTools.seekSteps.step(box),
    dir,
    page.bpmOrigins,
  );
  page.ui.seek(
    Math.max(0, Math.min(duration(), page.player.beat_to_time(target))),
  );
}

// With Ctrl the page does not zoom (this listener is not passive).
export function mapViewWheel(event: WheelEvent): boolean {
  if (
    (event.ctrlKey || event.metaKey) &&
    (event.target as Element | null)?.closest?.("#editorRoot")
  )
    return false;
  const load = page.load;
  if (!inMapView(load) || !load!.session) return false;
  if (
    !settings.get("wheelSeek") ||
    document.documentElement.classList.contains("collapsed")
  )
    return false;
  event.preventDefault();
  if (event.ctrlKey || event.metaKey) {
    const delta = event.deltaY || (event.shiftKey ? event.deltaX : 0);
    if (delta) {
      const seekSteps = page.mapTools.seekSteps;
      seekSteps.stepDenom(seekSteps.activeSlot, delta < 0, event.shiftKey);
    }
    return true;
  }
  const steps = page.wheelSteps.take(event, performance.now());
  if (steps) mapViewStep(page.mapTools.seekSteps.activeSlot, steps);
  return true;
}

let lmbDown = false;
if (typeof window !== "undefined") {
  window.addEventListener("mousedown", (e) => {
    if (e.button === 0) lmbDown = true;
  });
  window.addEventListener("mouseup", (e) => {
    if (e.button === 0) lmbDown = false;
  });
  window.addEventListener("blur", () => {
    lmbDown = false;
  });
}

export function mapViewKey(event: KeyboardEvent) {
  const target = event.target as HTMLInputElement | null;
  if (
    event.ctrlKey ||
    event.altKey ||
    event.metaKey ||
    (target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable))
  )
    return;
  const load = page.load;
  if (!inMapView(load) || !load!.session) return;
  if (event.code === "KeyX" && !event.shiftKey && !lmbDown) {
    event.preventDefault();
    page.mapTools.seekSteps.toggleSlot();
    return;
  }
  if (event.code !== "BracketLeft" && event.code !== "BracketRight") return;
  const bookmarks = page.mapTools.bookmarks;
  if (!bookmarks.list.length) return;
  event.preventDefault();
  const dir = event.code === "BracketRight" ? 1 : -1;
  const bookmark = bookmarks.next(currentTime(), dir, !!page.song.playing);
  if (!bookmark) {
    page.ui.notify(
      dir > 0 ? "No later bookmark" : "No earlier bookmark",
      "bookmark",
    );
    return;
  }
  page.ui.seek(bookmark.time);
  page.ui.notify(bookmark.name || "Bookmark", "bookmark");
}

export function stopLocalWatch() {
  if (page.localWatch) page.localWatch.stop();
  page.localWatch = null;
  mapViewWatchStatus();
}

// Folder handles only: a one-time pick's files do not change.
export function startLocalWatch(load: Load) {
  stopLocalWatch();
  const w = load.loader.localWatch;
  const source = load.previewSource;
  if (
    !w ||
    !source ||
    !source.local ||
    !source.local.watch ||
    !settings.get("mapHotReload") ||
    page.editing
  )
    return mapViewWatchStatus();
  const watch = new LocalWatch(
    w.dir,
    watchNames(w.infoName, w.files),
    () => reloadLocal(load),
    { poll: params.get("watch") === "poll" },
  );
  watch.folder = w.folder;
  page.localWatch = watch;
  mapViewWatchStatus();
}

function mapViewWatchStatus() {
  if (!page.ui) return;
  const load = page.load;
  let text = "Open one of your own maps to reload it here on each save.";
  if (page.localWatch)
    text = `Watching ${page.localWatch.folder}: a save in your editor reloads the map here.`;
  else if (load && load.previewSource && load.previewSource.local)
    text = load.previewSource.local.watch
      ? "Reload on save is off."
      : "This map won't reload on save: this browser has no folder access.";
  page.ui.settingsPanel.setHint("mapViewWatch", { text });
}

// Files that do not parse yet (half written) wait for the next save.
async function reloadLocal(load: Load) {
  if (load !== page.load || !load.session) return;
  const w = load.loader.localWatch!;
  try {
    const files = await collectDirectoryFiles(w.dir);
    for (const name of [w.infoName, ...w.files.map((f) => f[0])]) {
      const bytes = await readMapFile(files, name);
      if (bytes && /\.(dat|json)$/i.test(name))
        JSON.parse(new TextDecoder().decode(bytes).replace(/^﻿/, ""));
    }
  } catch {
    page.ui.notify(
      "The saved map does not read yet: waiting for the next save",
      "rotate-right",
    );
    return;
  }
  if (load !== page.load) return;
  const time = currentTime();
  const at = performance.now();
  const source = load.previewSource!;
  const { mode, difficulty } = load.loader;
  bsr.reloads = ((bsr.reloads as number) || 0) + 1;
  const next = newLoad(
    (loader) =>
      loader.loadPreview(source, {
        mode,
        difficulty,
        passThrough: page.previewPassThrough,
        zen: page.previewZen,
      }),
    { preview: true, startTime: time, keepSong: true, mapView: load.mapView },
  );
  next.previewSource = source;
  next.reloadAt = at;
  page.ui.notify("Map reloaded", "rotate-right");
}

export function mapViewOf(load: Load | null = page.load): MapView | null {
  if (!load || !inMapView(load)) return null;
  const mapView = { ...load.mapView! };
  if (load.preview && load.loader) {
    const preview = load.loader.preview;
    mapView.hash = (preview && preview.hash) || mapView.hash || null;
    mapView.difficulty = load.loader.difficulty || mapView.difficulty;
    mapView.mode = load.loader.mode || mapView.mode;
  }
  return mapView;
}

export function previewTarget(): {
  hash: string;
  difficulty: string;
  mode: string;
} | null {
  const mapView = mapViewOf();
  return mapView
    ? {
        hash: mapView.hash || "",
        difficulty: mapView.difficulty as string,
        mode: mapView.mode || "Standard",
      }
    : null;
}

export function mapViewScore(): string | null {
  const load = page.pending || page.load;
  const source = page.currentSource;
  return inMapView(load) && !load!.preview && source && source.scoreId
    ? String(source.scoreId)
    : null;
}

export function mapScoreUrl(mapView: MapView, scoreId: string): string {
  const source =
    mapView.source && mapView.source.key
      ? { key: mapView.source.key }
      : { hash: mapView.hash || (mapView.source && mapView.source.hash) };
  return (
    location.pathname +
    "?" +
    mapScoreQuery(source, mapView.difficulty, mapView.mode, scoreId)
  );
}

export function openMapScore(
  scoreId: string,
  mapView: MapView,
  { updateUrl = true, startTime = 0 } = {},
): Load {
  if (updateUrl) {
    const params = new URLSearchParams(location.search);
    REPLAY_URL_PARAMS.forEach((name) => params.delete(name));
    const rest = params.toString();
    pushHistory(
      mapScoreUrl(mapView, scoreId) + (rest ? "&" + rest : ""),
      false,
    );
  }
  const swap = swapsFrom(mapView);
  page.currentSource = { scoreId: String(scoreId) };
  page.playlist.onReplayUnload({ ...page.currentSource });
  return newLoad(
    (loader) =>
      loader.loadScore(String(scoreId), { countWatch: !gameSettings }),
    { startTime, mapView: mapView, swap },
  );
}

export function swapsFrom(mapView: MapView): boolean {
  const load = page.load;
  if (!load || !inMapView(load) || params.get("swap") === "0") return false;
  if (
    !load.loader.mapReady ||
    !load.songReady ||
    !(load.loader.mapHash || "").length
  )
    return false;
  return sameMapView(mapViewOf(load), mapView);
}

export function openFromLeaderboard(scoreId: string) {
  const mapView = mapViewOf();
  if (!mapView) return;
  openMapScore(scoreId, mapView, { startTime: currentTime() }).gesture =
    page.hadGesture = true;
}

export function backToMapPreview(): Load | null {
  const load = page.load;
  const mapView = mapViewOf(load);
  if (!mapView || (load!.preview && !page.pending)) return null;
  const source =
    mapView.source.leaderboard && mapView.hash
      ? { hash: mapView.hash }
      : mapView.source;
  return openPreview(source, {
    difficulty: mapView.difficulty,
    mode: mapView.mode,
    startTime: currentTime(),
    gesture: true,
    hash: mapView.hash,
    swap: true,
  });
}

export function showLocalMaps() {
  history.pushState({}, "", location.pathname);
  showStartPage();
  page.startPage.showLocal();
}
