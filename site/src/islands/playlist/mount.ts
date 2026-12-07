import { flushSync, hydrate } from "svelte";
import PlaylistPanelView from "./panel/PlaylistPanelView.svelte";
import { PlaylistPanel } from "./panel/playlist-panel.svelte.ts";
import type { PlaylistActions, PlaylistServices } from "./panel/types.ts";

// Hydrates the server's #playlistPanel content in place; `bar`: the
// replay bar's previous / next buttons, which follow the panel's.
export function mountPlaylist(
  target: HTMLElement,
  bar: { previous: HTMLButtonElement; next: HTMLButtonElement },
  actions: PlaylistActions,
  services: PlaylistServices,
): PlaylistPanel {
  const panel = new PlaylistPanel(actions, services);
  hydrate(PlaylistPanelView, {
    target,
    props: { panel, icons: services.icons },
  });
  panel.start(target, bar);
  flushSync();
  return panel;
}
