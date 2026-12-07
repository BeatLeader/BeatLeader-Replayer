// The page's own input outside the chrome: a click on the scene as the gesture that starts playback, files dropped on
// the page, the map view's bookmark keys, the history's back / forward.
import {userGesture} from './loads.ts';
import {mapViewKey} from './map-view.ts';
import {onPopState, openFiles} from './navigation.ts';
import {page} from './state.ts';

// the chrome, the panels and the start page take their own clicks
const CONTROLS = '#controls, #corner, #ctxMenu, #randomReplay, #playlistPanel, #playlistPicker, #settingsContainer, #miniChrome, #startPage, #previewPicker, a, button, input, select, label, .hotkey-help-overlay';

export function listenToInput() {
	document.addEventListener('keydown', mapViewKey);
	// a click anywhere but the controls is the gesture
	document.addEventListener('click', e => {
		if ((e.target as Element).closest(CONTROLS)) return;
		if (page.load || page.liveView) userGesture();
	});
	window.addEventListener('popstate', onPopState);
	const drop = document.getElementById('drop')!;
	document.addEventListener('dragover', e => {
		e.preventDefault();
		drop.style.display = 'flex';
	});
	document.addEventListener('dragleave', e => {
		if (!e.relatedTarget) drop.style.display = 'none';
	});
	document.addEventListener('drop', e => {
		e.preventDefault();
		drop.style.display = 'none';
		const files = [...(e.dataTransfer?.files || [])];
		if (files.length) openFiles(files);
	});
}
