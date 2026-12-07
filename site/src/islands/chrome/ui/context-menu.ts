import { flushSync } from "svelte";
import type { Ui } from "./ui.svelte.ts";

const MENU_MARGIN = 4;
// the menu's corner sits this far up and left of the pointer
const POINTER_OFFSET = 10;

// The scene's context menu, kept inside the window.
export function listenContextMenu(ui: Ui): void {
  document.getElementById("view")!.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    ui.addToPlaylistShown = !!ui.playlistMenu?.available();
    ui.menuOpen = true;
    flushSync();
    const menu = ui.els.menu;
    const width = menu.offsetWidth;
    const height = menu.offsetHeight;
    ui.menuX = Math.max(
      MENU_MARGIN,
      Math.min(
        window.innerWidth - width - MENU_MARGIN,
        event.clientX - POINTER_OFFSET,
      ),
    );
    ui.menuY = Math.max(
      MENU_MARGIN,
      Math.min(
        window.innerHeight - height - MENU_MARGIN,
        event.clientY - POINTER_OFFSET,
      ),
    );
    flushSync();
    ui.emitPanels();
  });
  // "Add to playlist" swaps the menu for its dialog: the overlay's regions follow both
  new MutationObserver(() => ui.emitPanels()).observe(
    document.getElementById("playlistPicker")!,
    { attributes: true, attributeFilter: ["class"] },
  );
}
