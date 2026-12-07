import {flushSync, hydrate} from 'svelte';
import PlaylistPanelView from './PlaylistPanelView.svelte';
import {PlaylistPanel, type PlaylistActions, type PlaylistServices} from './playlist-panel.svelte.ts';

// Hydrates the server's #playlistPanel content in place; `bar`: the
// replay bar's previous / next buttons, which follow the panel's.
export function mountPlaylist(target: HTMLElement, bar: {previous: HTMLButtonElement; next: HTMLButtonElement}, actions: PlaylistActions, services: PlaylistServices): PlaylistPanel {
	const panel = new PlaylistPanel(actions, services);
	hydrate(PlaylistPanelView, {target, props: {panel, icons: services.icons}});
	panel.start(target, bar);
	flushSync();
	return panel;
}
