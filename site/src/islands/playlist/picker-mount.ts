import {flushSync, hydrate} from 'svelte';
import PlaylistPickerView from './PlaylistPickerView.svelte';
import {PlaylistPicker, type PickerActions, type PickerServices} from './playlist-picker.svelte.ts';

// Hydrates the server's #playlistPicker content in place (src/app/ui.js reads its dialog).
export function mountPlaylistPicker(target: HTMLElement, actions: PickerActions, services: PickerServices): PlaylistPicker {
	const picker = new PlaylistPicker(actions, services);
	hydrate(PlaylistPickerView, {target, props: {picker, icons: services.icons}});
	picker.start(target);
	flushSync();
	return picker;
}
