// The map view: a map preview and the replays opened from its leaderboard, its precision steps, bookmarks, spectrogram
// and a local map reloaded on each save in the editor.
import {collectDirectoryFiles, readMapFile} from '../customlevels.ts';
import {LocalWatch, watchNames} from '../local-watch.ts';
import {stepBeat} from '../map-view.ts';
import {mapScoreQuery, sameMapView} from '../query.ts';
import {newLoad} from './loads.ts';
import {openPreview, pushHistory, REPLAY_URL_PARAMS, showStartPage} from './navigation.ts';
import {bsr, currentTime, duration, gameSettings, page, params, settings, type Load, type MapView} from './state.ts';

// A load starts (`l` null: the start page). The spectrogram stays for a reload in place and for a switch between the
// map view's preview and its replays (`same`: the same map and difficulty), where an open leaderboard stays on its page.
export function mapViewLoad(l: Load | null, keepSong = false, same = false) {
	const {ui, mapTools, songSpectrum} = page;
	const on = !!(l && l.mapView);
	const kept = keepSong || songSpectrum.reset(on && same ? l!.mapView!.hash : null);
	if (kept && songSpectrum.canvas) ui.timeline.setSpectrum(songSpectrum.canvas);
	mapTools.seekSteps.show(on);
	ui.setMapView(on);
	mapTools.effects.show(!!l);
	page.mapLeaderboard.show(on, same);
	ui.showBackToPreview(on && !l!.preview);
	mapTools.bookmarks.set([], false);
	page.bpmOrigins = [0];
}

export function inMapView(l: Load | null = page.load): boolean {
	return !!(l && l.mapView);
}

// The session's BPM regions (the steps' grids) and its editor bookmarks.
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
	page.mapTools.bookmarks.set(list, !!settings.get('mapBookmarks'));
}

// Steps a precision box's beats on its grid (box 0: the wheel, 1: Ctrl + wheel; dir +1 later).
export function mapViewStep(box: number, dir: number) {
	const l = page.load;
	if (!inMapView(l) || !l!.session) return;
	const beat = page.player.time_to_beat(currentTime());
	const target = stepBeat(beat, page.mapTools.seekSteps.step(box), dir, page.bpmOrigins);
	page.ui.seek(Math.max(0, Math.min(duration(), page.player.beat_to_time(target))));
}

// The wheel over the scene in the map view; with Ctrl the page does not zoom (this listener is not passive). False: not
// the map view.
export function mapViewWheel(e: WheelEvent): boolean {
	const l = page.load;
	if (!inMapView(l) || !l!.session) return false;
	if (!settings.get('wheelSeek') || document.documentElement.classList.contains('collapsed')) return false;
	e.preventDefault();
	const steps = page.wheelSteps.take(e, performance.now());
	if (steps) mapViewStep(e.ctrlKey || e.metaKey ? 1 : 0, steps);
	return true;
}

// [ / ]: the previous / next bookmark.
export function mapViewKey(e: KeyboardEvent) {
	if (e.code !== 'BracketLeft' && e.code !== 'BracketRight') return;
	const target = e.target as HTMLInputElement | null;
	if (e.ctrlKey || e.altKey || e.metaKey || (target && target.tagName === 'INPUT' && target.type === 'text')) return;
	const l = page.load;
	const bookmarks = page.mapTools.bookmarks;
	if (!inMapView(l) || !l!.session || !bookmarks.list.length) return;
	e.preventDefault();
	const dir = e.code === 'BracketRight' ? 1 : -1;
	const m = bookmarks.next(currentTime(), dir, !!page.song.playing);
	if (!m) {
		page.ui.notify(dir > 0 ? 'No later bookmark' : 'No earlier bookmark', 'bookmark');
		return;
	}
	page.ui.seek(m.time);
	page.ui.notify(m.name || 'Bookmark', 'bookmark');
}

export function stopLocalWatch() {
	if (page.localWatch) page.localWatch.stop();
	page.localWatch = null;
	mapViewWatchStatus();
}

// Folder handles only: a one-time pick's files do not change.
export function startLocalWatch(l: Load) {
	stopLocalWatch();
	const w = l.loader.localWatch;
	const source = l.previewSource;
	if (!w || !source || !source.local || !source.local.watch || !settings.get('mapHotReload')) return mapViewWatchStatus();
	const watch = new LocalWatch(w.dir, watchNames(w.infoName, w.files), () => reloadLocal(l), {poll: params.get('watch') === 'poll'});
	watch.folder = w.folder;
	page.localWatch = watch;
	mapViewWatchStatus();
}

function mapViewWatchStatus() {
	if (!page.ui) return;
	const l = page.load;
	let text = 'Open one of your own maps to reload it here on each save.';
	if (page.localWatch) text = `Watching ${page.localWatch.folder}: a save in your editor reloads the map here.`;
	else if (l && l.previewSource && l.previewSource.local) text = l.previewSource.local.watch ? 'Reload on save is off.' : "This map won't reload on save: this browser has no folder access.";
	page.ui.settingsPanel.setHint('mapViewWatch', {text});
}

// The editor saved: the map is set up anew in place, the song playing on at its time. Files that do not parse yet (half
// written) wait for the next save.
async function reloadLocal(l: Load) {
	if (l !== page.load || !l.session) return;
	const w = l.loader.localWatch!;
	try {
		const files = await collectDirectoryFiles(w.dir);
		for (const name of [w.infoName, ...w.files.map(f => f[0])]) {
			const bytes = await readMapFile(files, name);
			if (bytes && /\.(dat|json)$/i.test(name)) JSON.parse(new TextDecoder().decode(bytes).replace(/^﻿/, ''));
		}
	} catch {
		page.ui.notify('The saved map does not read yet: waiting for the next save', 'rotate-right');
		return;
	}
	if (l !== page.load) return;
	const t = currentTime();
	const at = performance.now();
	const source = l.previewSource!;
	const {mode, difficulty} = l.loader;
	bsr.reloads = ((bsr.reloads as number) || 0) + 1;
	const next = newLoad(loader => loader.loadPreview(source, {mode, difficulty, passThrough: page.previewPassThrough, zen: page.previewZen}), {preview: true, startTime: t, keepSong: true, mapView: l.mapView});
	next.previewSource = source;
	next.reloadAt = at;
	page.ui.notify('Map reloaded', 'rotate-right');
}

// The map view's map as known now: {source, hash, difficulty, mode}.
export function mapViewOf(l: Load | null = page.load): MapView | null {
	if (!l || !inMapView(l)) return null;
	const mv = {...l.mapView!};
	if (l.preview) {
		const p = l.loader.preview;
		mv.hash = (p && p.hash) || mv.hash || null;
		mv.difficulty = l.loader.difficulty || mv.difficulty;
		mv.mode = l.loader.mode || mv.mode;
	}
	return mv;
}

// The leaderboard key: the map's hash (none for a zip or a local folder), difficulty, characteristic.
export function previewTarget(): {hash: string; difficulty: string; mode: string} | null {
	const mv = mapViewOf();
	// the difficulty the loader picked once the leaderboard shows
	return mv ? {hash: mv.hash || '', difficulty: mv.difficulty as string, mode: mv.mode || 'Standard'} : null;
}

// The score playing in the map view (a staged switch's once picked), null in the preview.
export function mapViewScore(): string | null {
	const l = page.pending || page.load;
	const source = page.currentSource;
	return inMapView(l) && !l!.preview && source && source.scoreId ? String(source.scoreId) : null;
}

export function mapScoreUrl(mv: MapView, scoreId: string): string {
	const source = mv.source && mv.source.key ? {key: mv.source.key} : {hash: mv.hash || (mv.source && mv.source.hash)};
	return location.pathname + '?' + mapScoreQuery(source, mv.difficulty, mv.mode, scoreId);
}

// A replay inside the map view: the map view's tools stay, the replay plays as a replay. `mv`: the map view's map.
export function openMapScore(scoreId: string, mv: MapView, {updateUrl = true, startTime = 0} = {}): Load {
	if (updateUrl) {
		const p = new URLSearchParams(location.search);
		REPLAY_URL_PARAMS.forEach(name => p.delete(name));
		const rest = p.toString();
		pushHistory(mapScoreUrl(mv, scoreId) + (rest ? '&' + rest : ''), false);
	}
	const swap = swapsFrom(mv);
	page.currentSource = {scoreId: String(scoreId)};
	page.playlist.onReplayUnload({...page.currentSource});
	return newLoad(loader => loader.loadScore(String(scoreId), {countWatch: !gameSettings}), {startTime, mapView: mv, swap});
}

// A load of the map view `mv` can keep the current load's map session: the same map and difficulty, its map files and
// song in. ?swap=0 turns it off.
export function swapsFrom(mv: MapView): boolean {
	const l = page.load;
	if (!l || !inMapView(l) || params.get('swap') === '0') return false;
	if (!l.loader.mapReady || !l.songReady || !(l.loader.mapHash || '').length) return false;
	return sameMapView(mapViewOf(l), mv);
}

// A score picked in the leaderboard plays from the song's time now.
export function openFromLeaderboard(scoreId: string) {
	const mv = mapViewOf();
	if (!mv) return;
	openMapScore(scoreId, mv, {startTime: currentTime()}).gesture = page.hadGesture = true;
}

// "Back to map preview": the preview at the replay's time.
export function backToMapPreview() {
	const l = page.load;
	const mv = mapViewOf(l);
	// a replay staged from the preview: the preview staged again instead
	if (!mv || (l!.preview && !page.pending)) return;
	// a preview opened from a leaderboard link: by the hash it named
	const source = mv.source.leaderboard && mv.hash ? {hash: mv.hash} : mv.source;
	openPreview(source, {difficulty: mv.difficulty, mode: mv.mode, startTime: currentTime(), gesture: true, hash: mv.hash, swap: true});
}

export function showLocalMaps() {
	history.pushState({}, '', location.pathname);
	showStartPage();
	page.startPage.showLocal();
}
