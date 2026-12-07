// The map preview's Notes choice (Auto-cut, Pass-through, Zen Mode) and the bar's hidden objects pill.
import {hiddenNames, OBJECT_KINDS, ZEN_WALLS} from '../query.ts';
import {newLoad} from './loads.ts';
import {currentTime, page, params, settings} from './state.ts';

// The session's notes cut again or left to fly past, the hit sounds' outcomes with them.
export function setPreviewPassThrough(on: boolean) {
	page.previewPassThrough = !!on;
	page.previewUi.renderToggle();
	const l = page.load;
	if (!l || !l.preview || !l.session) return;
	page.player.set_preview_pass_through(page.previewPassThrough);
	page.hitSounds.refreshTimes(true);
	page.hitSounds.resync();
}

// The Notes row's choice: 'cut', 'pass' or 'zen'. Auto-cut <-> Pass-through stays in the session; into or out of Zen
// Mode the level is another one (zenReload).
export function previewNotesChoice(): 'cut' | 'pass' | 'zen' {
	return page.previewZen ? 'zen' : page.previewPassThrough ? 'pass' : 'cut';
}

export function setPreviewNotes(choice: string) {
	const zen = choice === 'zen';
	if (!zen) page.previewPassThrough = choice === 'pass';
	const changed = zen !== page.previewZen;
	page.previewZen = zen;
	updateHiddenPill();
	if (!changed) return setPreviewPassThrough(page.previewPassThrough);
	page.previewUi.renderToggle();
	zenReload();
}

// The preview's session again with the Notes choice and Chroma's forced walls as they are now, at the song's time, as a
// swap on the kept map (no hash check: it is this load's map); a map still loading loads anew.
export function zenReload() {
	// a staged preview's own choice changed: staged again from the load that plays
	const l = page.pending && page.pending.preview ? page.pending : page.load;
	if (!l || !l.preview || !l.previewSource) return;
	const source = l.previewSource;
	const {mode, difficulty} = l.loader;
	const swap = params.get('swap') !== '0' && !!l.loader.mapReady && !!l.songReady;
	const gesture = l.gesture;
	const n = newLoad(loader => loader.loadPreview(source, {mode, difficulty, passThrough: page.previewPassThrough, zen: page.previewZen}), {preview: true, startTime: currentTime(), mapView: l.mapView, swap});
	n.previewSource = source;
	if (gesture) n.gesture = true;
}

// The bar's pill: the hidden object kinds, and Zen Mode while a map preview plays in it.
export function updateHiddenPill() {
	if (!page.ui) return;
	const names = hiddenNames((k: string) => settings.get(k));
	const l = page.load;
	page.ui.setHiddenObjects(names, !!(l && l.preview && page.previewZen), names.length === OBJECT_KINDS.length);
}

export function zenWallsCode(): number {
	return (ZEN_WALLS as Record<string, number>)[settings.get('zenWalls') as string] || 0;
}
