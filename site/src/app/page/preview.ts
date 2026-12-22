// The map preview's Notes choice (Auto-cut, Pass-through, Zen Mode) and the bar's hidden objects pill.
import { hiddenNames, OBJECT_KINDS, ZEN_WALLS } from "../load/query.ts";
import { newLoad } from "./loads.ts";
import { currentTime, page, params, settings, type Load } from "./state.ts";

export function setPreviewPassThrough(on: boolean) {
  page.previewPassThrough = !!on;
  page.previewUi.renderToggle();
  if (page.load && page.load.session) syncPassThrough(page.load);
}

export function syncPassThrough(load: Load) {
  const preview = load.loader.preview;
  if (
    !load.preview ||
    !preview ||
    preview.zen ||
    preview.passThrough === page.previewPassThrough
  )
    return;
  preview.passThrough = page.previewPassThrough;
  page.player.set_preview_pass_through(page.previewPassThrough);
  page.hitSounds.refreshTimes(true);
  page.hitSounds.resync();
}

let zenWallsOverride: number | null = null;

export function previewNotesChoice(): "cut" | "pass" | "zen" {
  return page.previewZen ? "zen" : page.previewPassThrough ? "pass" : "cut";
}

export function editorPreviewNotesChoice(): "cut" | "pass" | "walls" | "zen" {
  if (page.previewZen) return zenWallsOverride === 2 ? "walls" : "zen";
  return page.previewPassThrough ? "pass" : "cut";
}

export function setPreviewNotes(choice: string) {
  const zen = choice === "zen" || choice === "walls";
  const nextWalls = choice === "walls" ? 2 : null;
  if (!zen) page.previewPassThrough = choice === "pass";
  const changed = zen !== page.previewZen || nextWalls !== zenWallsOverride;
  page.previewZen = zen;
  zenWallsOverride = nextWalls;
  updateHiddenPill();
  if (!changed) return setPreviewPassThrough(page.previewPassThrough);
  page.previewUi.renderToggle();
  zenReload();
}

export function zenReload() {
  const load = page.pending && page.pending.preview ? page.pending : page.load;
  if (!load || !load.preview || !load.previewSource) return;
  const source = load.previewSource;
  const { mode, difficulty } = load.loader;
  const swap =
    params.get("swap") !== "0" && !!load.loader.mapReady && !!load.songReady;
  const gesture = load.gesture;
  const n = newLoad(
    (loader) =>
      loader.loadPreview(source, {
        mode,
        difficulty,
        passThrough: page.previewPassThrough,
        zen: page.previewZen,
      }),
    { preview: true, startTime: currentTime(), mapView: load.mapView, swap },
  );
  n.previewSource = source;
  if (gesture) n.gesture = true;
}

export function updateHiddenPill() {
  if (!page.ui) return;
  const names = hiddenNames((k: string) => settings.get(k));
  const load = page.load;
  page.ui.setHiddenObjects(
    names,
    !!(load && load.preview && page.previewZen),
    names.length === OBJECT_KINDS.length,
  );
}

export function zenWallsCode(): number {
  if (zenWallsOverride !== null) return zenWallsOverride;
  return (
    (ZEN_WALLS as Record<string, number>)[settings.get("zenWalls") as string] ||
    0
  );
}
