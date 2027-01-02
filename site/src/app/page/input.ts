// The page's own input outside the chrome: the scene's click, dropped files, bookmark keys, history.
import { userGesture } from "./loads.ts";
import { mapViewKey } from "./map-view.ts";
import { editModePopState } from "./edit-mode.ts";
import { onPopState, openFiles } from "./navigation.ts";
import { page } from "./state.ts";

const CONTROLS =
  "#controls, #corner, #ctxMenu, #randomReplay, #playlistPanel, #playlistPicker, #settingsContainer, #miniChrome, #startPage, #previewPicker, .inspectPanel, .inspectLayer, a, button, input, select, label, .hotkey-help-overlay";

export function listenToInput() {
  document.addEventListener("keydown", mapViewKey);
  document.addEventListener("click", (event) => {
    if ((event.target as Element).closest(CONTROLS) || page.editing) return;
    if (page.load || page.liveView) userGesture();
  });
  window.addEventListener("popstate", (event) => {
    if (!editModePopState(event)) onPopState(event);
  });
  const drop = document.getElementById("drop")!;
  document.addEventListener("dragover", (event) => {
    event.preventDefault();
    if (!page.editing) drop.style.display = "flex";
  });
  document.addEventListener("dragleave", (e) => {
    if (!e.relatedTarget) drop.style.display = "none";
  });
  document.addEventListener("drop", (event) => {
    event.preventDefault();
    drop.style.display = "none";
    const files = [...(event.dataTransfer?.files || [])];
    if (files.length && !page.editing) openFiles(files);
  });
}
