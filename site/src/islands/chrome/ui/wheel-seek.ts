import * as engine from "../../../app/pkg/bsr_web.js";
import type { Ui } from "./ui.svelte.ts";

// The wheel over the scene seeks as over the timeline; Ctrl / Cmd + wheel stays the browser's zoom, and the overlay's
// collapsed mini view leaves the wheel to the host page. `sceneWheel` (the map view's steps) takes it first.
export function listenWheelSeek(ui: Ui): void {
  document.getElementById("view")!.addEventListener(
    "wheel",
    (event) => {
      if (ui.sceneWheel && ui.sceneWheel(event)) return;
      if (
        !ui.settings.get("wheelSeek") ||
        event.ctrlKey ||
        event.metaKey ||
        !ui.actions.loaded()
      )
        return;
      if (document.documentElement.classList.contains("collapsed")) return;
      if (!event.deltaY && !(event.shiftKey && event.deltaX)) return;
      event.preventDefault();
      const duration = ui.actions.duration();
      ui.seek(
        Math.max(
          0,
          Math.min(
            duration > 0 ? duration : Infinity,
            engine.wheel_seek_time(
              ui.actions.currentTime(),
              event.deltaY,
              event.deltaX,
              event.shiftKey,
              ui.speed.base,
            ),
          ),
        ),
      );
    },
    { passive: false },
  );
}
