// What the page opens and the URL and history that follow it (main.ts's own history navigation: no SvelteKit router):
// replays, map previews, playlists, files, the start page; the overlay host's open / close; links to this page and to
// the desktop app.
import {mountAppLinkFrame} from '../../islands/page/page-view.svelte.ts';
import {pageMeta} from '../info.ts';
import {loadOf, parsePlaylistId, previewQuery, sameMapView} from '../query.ts';
import {fail, hideError} from './errors.ts';
import {leaveLive} from './live-view.ts';
import {dropPending, newLoad} from './loads.ts';
import {mapViewLoad, mapViewOf, openMapScore, stopLocalWatch, swapsFrom} from './map-view.ts';
import {bsr, currentTime, gameSettings, page, params, type CurrentSource, type Load, type PreviewSource} from './state.ts';

// A load's own URL parameters (?env= stays: beside a replay it is the page's environment choice).
export const REPLAY_URL_PARAMS = ['scoreId', 'link', 'is', 'hm', 'playerID', 'id', 'hash', 'difficulty', 'mode', 'context', 'time', 'speed', 'jd', 'mapLink', 'songLink', 'playlist', 'map', 'bsor', 't', 'live', 'tarfPath', 'tarfpath', 'taLive', 'taSocket', 'liveSource', 'livesource', 'playerId', 'playerid', 'scoreIdBL', 'replayUrl', 'characteristic'];

const inFrame = () => window.location !== window.parent.location;

// The URL of a new history entry (replaced for `replace` and in an iframe).
export function pushHistory(url: string, replace: boolean, state: object = {}) {
	if (replace || inFrame()) history.replaceState({...history.state, ...state}, '', url);
	else {
		page.historyIndex++;
		page.historyLength = page.historyIndex + 1;
		history.pushState({...state, replayIndex: page.historyIndex}, '', url);
	}
}

function replayUrl(source: CurrentSource): string {
	const p = new URLSearchParams(location.search);
	REPLAY_URL_PARAMS.forEach(name => p.delete(name));
	const replayParam = source.scoreId ? 'scoreId=' + encodeURIComponent(source.scoreId) : source.link ? 'link=' + encodeURI(source.link) : '';
	const playlistParam = source.playlistId && source.playlistId !== 'local' ? 'playlist=' + encodeURIComponent(source.playlistId) : '';
	const query = [playlistParam, replayParam, p.toString()].filter(Boolean).join('&');
	return location.pathname + (query ? '?' + query : '');
}

// Loads in this page; the URL and history follow (replaced for a playlist's first entry and in an iframe).
export function openReplay(source: CurrentSource, {updateUrl = true, replaceUrl = false, auto = false, startTime = 0, countWatch = !auto}: {updateUrl?: boolean; replaceUrl?: boolean; auto?: boolean; startTime?: number; countWatch?: boolean} = {}) {
	if (updateUrl) pushHistory(replayUrl(source), replaceUrl, {playlistItemId: source.playlistItemId, playlistEntry: source.playlistEntry});
	page.currentSource = source;
	page.playlist.onReplayUnload({...source, auto});
	if (source.scoreId) newLoad(loader => loader.loadScore(source.scoreId!, {countWatch: countWatch && !gameSettings}), {startTime});
	else newLoad(loader => loader.loadLink(source.link!), {startTime});
}

// The overlay host's `open` as this page's query.
interface HostOpen {
	live?: string;
	preview?: {id?: string; hash?: string; difficulty?: string; mode?: string} | string;
	playlist?: string;
	scoreId?: string;
	link?: string;
	time?: number;
}

function hostQuery(m: HostOpen): URLSearchParams {
	const p = new URLSearchParams();
	const set = (k: string, v: unknown) => v !== undefined && v !== null && v !== '' && p.set(k, String(v));
	if (m.live) {
		set('live', m.live);
		return p;
	}
	if (m.preview && typeof m.preview === 'object') {
		if (m.preview.id) set('id', m.preview.id);
		else set('hash', m.preview.hash);
		set('difficulty', m.preview.difficulty);
		set('mode', m.preview.mode);
	} else {
		set('playlist', m.playlist);
		if (m.scoreId) set('scoreId', m.scoreId);
		else set('link', m.link);
	}
	if (m.time! > 0) set('time', Math.round(m.time!));
	return p;
}

// Entering or leaving a live view in the overlay loads the page again in the same iframe (its mode kept): a live view
// holds its socket and UI for the page's life.
function reloadInOverlay(target: URLSearchParams) {
	const overlay = page.overlay;
	const url = new URL(location.pathname, location.href);
	params.forEach((v, k) => !REPLAY_URL_PARAMS.includes(k) && !['overlayMode', 'overlayHost', 'autoplay'].includes(k) && url.searchParams.set(k, v));
	target.forEach((v, k) => url.searchParams.set(k, v));
	if (overlay.mode === 'collapsed' || overlay.mode === 'expanded') url.searchParams.set('overlayMode', overlay.mode);
	if (overlay.hostOrigin) url.searchParams.set('overlayHost', overlay.hostOrigin);
	url.searchParams.set('autoplay', 'true');
	location.replace(url.href);
}

// The overlay host's `open`: the host only sends it on a user's click, so it counts as the gesture.
export function openFromHost(m: HostOpen) {
	const query = hostQuery(m);
	const target = loadOf(query);
	if (!target) return;
	const startTime = m.time! > 0 ? m.time! / 1000 : 0;
	const liveView = page.liveView;
	if (target.kind === 'live' || liveView) {
		if (target.kind !== 'live' || !liveView || !liveView.shows(target.playerId)) return reloadInOverlay(query);
		liveView.goLive();
	} else if (target.kind === 'preview') {
		openPreview(target.source, {difficulty: target.difficulty, mode: target.mode, gesture: true, startTime});
		return;
	} else if (target.kind === 'score' || target.kind === 'link') {
		const playlistId = target.playlist ? parsePlaylistId(target.playlist) : null;
		openReplay({scoreId: target.kind === 'score' ? target.scoreId : undefined, link: target.kind === 'link' ? target.link : undefined, playlistId: playlistId || undefined}, {startTime});
	} else if (target.kind === 'playlist') {
		openPlaylist(parsePlaylistId(target.playlist));
	} else {
		return;
	}
	page.hadGesture = true;
	if (page.load) page.load.gesture = true;
}

// The overlay host's `close` (the host may open it again). A live view is left: opening it again joins anew.
export function closeFromHost() {
	if (page.load && page.load.started && page.song.playing) page.song.pause();
	leaveLive();
}

// The watch counts when the viewer clicked it, not when a countdown ran out.
export function openScore(id: string | number, countWatch = false) {
	openReplay({scoreId: String(id)}, {countWatch});
	page.load!.gesture = true;
}

export function openPlaylist(id: string | null) {
	if (!id) return;
	const url = new URL(location.href);
	REPLAY_URL_PARAMS.forEach(p => url.searchParams.delete(p));
	url.searchParams.set('playlist', id);
	history.pushState(null, '', url);
	page.currentSource = null;
	page.playlist.open(id);
}

// The start page's Replays entry; a link to a replay player loads as that page's URL here.
export function openQuery(q: {kind: string; scoreId?: string; link?: string; id?: string; query?: string}) {
	if (q.kind === 'score') return openScore(q.scoreId!, true);
	if (q.kind === 'link') {
		openReplay({link: q.link});
		page.load!.gesture = page.hadGesture = true;
		return;
	}
	if (q.kind === 'playlist') return openPlaylist(q.id!);
	if (q.kind === 'page') location.assign(location.pathname + '?' + q.query);
}

// Back to the empty page: the load stopped, the player and the UI emptied, the start page shown (no reload).
export function showStartPage() {
	leaveLive();
	dropPending();
	if (page.load) page.load.loader.abort();
	stopLocalWatch();
	page.load = null;
	bsr.load = null;
	page.loadBg.show(false);
	try {
		page.song.pause();
	} catch {}
	page.song.release();
	page.player.reset('', '');
	page.ui.reset();
	page.info.reset();
	page.colors.recordedColors();
	page.hitScoresUi.recordedProfile();
	page.introSkip.reset();
	page.random.reset();
	page.hitSounds.reset();
	page.cinema.reset();
	page.switches.reset();
	page.mapSettings.newLoad();
	page.previewUi.load(false);
	page.gameView.setPreview(false);
	page.cameras.setPreview(false);
	mapViewLoad(null);
	page.currentSource = null;
	page.playlist.onReplayUnload({});
	bsr.error = undefined;
	hideError();
	pageMeta();
	page.startPage.show();
}

export function openFiles(files: File[]) {
	const bsor = files.find(f => /\.(bsor(temp)?|tarf)$/i.test(f.name));
	const zip = files.find(f => /\.zip$/i.test(f.name));
	const bplist = files.find(f => /\.(bplist|bsorlist)$/i.test(f.name));
	if (!bsor && bplist) {
		page.playlist.openFile(bplist).catch(e => fail(`Could not read ${bplist.name}: ${e.message || e}`));
		return;
	}
	if (!bsor && zip) {
		// a map zip alone: its preview
		openPreview({file: zip}, {gesture: true});
		return;
	}
	if (!bsor) {
		fail('Drop a .bsor or .tarf replay, a map .zip or a .bplist / .bsorlist playlist');
		return;
	}
	page.currentSource = null;
	page.playlist.onReplayUnload({});
	newLoad(loader => loader.loadFiles(bsor, zip));
	page.load!.gesture = true;
}

export interface PreviewOptions {
	difficulty?: string | null;
	mode?: string | null;
	updateUrl?: boolean;
	replaceUrl?: boolean;
	gesture?: boolean;
	startTime?: number;
	// the map's hash when known beyond the source (the spectrogram stays for the same song)
	hash?: string | null;
	swap?: boolean;
}

// The URL follows unless `updateUrl` is false.
export function openPreview(source: PreviewSource, {difficulty = null, mode = null, updateUrl = true, replaceUrl = false, gesture = false, startTime = 0, hash = null, swap = false}: PreviewOptions = {}): Load {
	// a leaderboard gets its ?hash= URL once the loader resolved it; a local map folder an entry without a map query
	const query = source.file ? null : source.leaderboard || source.local ? '' : previewQuery(source, difficulty, mode);
	if (updateUrl && query !== null) {
		const p = new URLSearchParams(location.search);
		REPLAY_URL_PARAMS.forEach(name => p.delete(name));
		const all = [query, p.toString()].filter(Boolean).join('&');
		pushHistory(location.pathname + (all ? '?' + all : ''), replaceUrl);
	}
	page.currentSource = null;
	page.playlist.onReplayUnload({});
	const mapView = {source, hash: source.hash || hash || null, difficulty, mode};
	const l = newLoad(loader => loader.loadPreview(source, {mode, difficulty, passThrough: page.previewPassThrough, zen: page.previewZen}), {preview: true, startTime, mapView, swap: swap && swapsFrom(mapView)});
	l.previewSource = source;
	// opened by a click, a key or a drop: the song starts without another click
	if (gesture) {
		page.hadGesture = true;
		l.gesture = true;
	}
	return l;
}

// The picker's choice: the same map again with it, the URL replaced.
export function previewDifficulty(mode: string, difficulty: string) {
	const l = page.load;
	if (!l || !l.preview) return;
	const p = l.loader.preview;
	const source = l.previewSource;
	if (!source) return;
	// a file: the same File read again, no URL; a leaderboard: by the hash it named
	const s = source.leaderboard && p && p.hash ? {hash: p.hash} : source;
	openPreview(s, {mode, difficulty, replaceUrl: true, updateUrl: !s.file, gesture: true});
}

// The start page in place with a history entry; a modified or middle click keeps the link's own behaviour.
export function goHome(e?: MouseEvent) {
	if (e && (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey)) return;
	if (e) e.preventDefault();
	page.historyIndex++;
	page.historyLength = page.historyIndex + 1;
	history.pushState({replayIndex: page.historyIndex}, '', location.pathname);
	showStartPage();
}

// A replay or map preview in the history loads in place, the empty URL shows the start page; anything else reloads.
export function onPopState(e: PopStateEvent) {
	const p = new URLSearchParams(location.search);
	const scoreId = p.get('scoreId');
	const link = p.get('link');
	page.historyIndex = (e.state && e.state.replayIndex) || 0;
	const target = loadOf(p);
	// the song time carries over between states of the same map and difficulty
	const view = target && (target.kind === 'mapScore' || target.kind === 'preview') ? {source: target.source, hash: target.source.hash || null, difficulty: target.difficulty, mode: target.mode} : null;
	const carried = view && sameMapView(mapViewOf(), view) ? currentTime() : 0;
	if (target && target.kind === 'mapScore') {
		const l = openMapScore(target.scoreId, view!, {updateUrl: false, startTime: carried});
		if (carried) l.gesture = true;
	} else if ((scoreId || link) && !p.get('map')) {
		const state = e.state || {};
		openReplay({scoreId: scoreId || undefined, link: link || undefined, playlistId: p.get('playlist') || undefined, playlistItemId: state.playlistItemId, playlistEntry: state.playlistEntry}, {updateUrl: false});
	} else if (target && target.kind === 'preview') {
		openPreview(target.source, {difficulty: target.difficulty, mode: target.mode, updateUrl: false, startTime: carried, gesture: !!carried, swap: !!view && sameMapView(mapViewOf(), view)});
	} else if (!target && !p.get('env') && !page.overlay.enabled) {
		showStartPage();
	} else {
		location.reload();
	}
}

export function copyUrl(withTime: boolean, withCamera: boolean): string {
	const now = new URLSearchParams(location.search);
	// the live view's link: the channel (no time: it plays live)
	if (page.liveView && now.get('live')) return `${location.origin}${location.pathname}?live=${encodeURIComponent(now.get('live')!)}`;
	const p = new URLSearchParams();
	['scoreId', 'link', 'map', 'bsor', 'id', 'hash', 'mapLink', 'playerID', 'difficulty', 'mode', 'context', 'env', 'forceFpv', 'whole', 'mirror', 'playlist'].forEach(k => now.get(k) !== null && p.set(k, now.get(k)!));
	// the JD slider's value once moved, else the URL's
	const jd = page.gameView.urlParam();
	if (jd && jd !== '-') p.set('jd', jd);
	let s = `${location.origin}${location.pathname}?${p.toString()}`;
	if (withCamera) s += '&' + page.cameras.positionQuery();
	if (withTime) s += `&time=${Math.round(currentTime() * 1000)}&speed=${Math.round(page.ui.baseSpeed * 100)}`;
	return s;
}

// "Open in the app": the desktop player takes the replay where the page is, by beatleader-replays://open?<copyUrl's
// query>. Nothing took the link within 3 s (the window kept its focus): a notice with the app's page. Not offered on iOS
// (no app there yet) nor in the overlay.
const APP_LINK = 'beatleader-replays://open';
const APP_PAGE = 'https://beatleader.com/app';
function appleMobile(): boolean {
	const ua = navigator.userAgent || '';
	return /\b(iPad|iPhone|iPod)\b/.test(ua) || (/\bMacintosh\b/.test(ua) && navigator.maxTouchPoints > 1);
}
export function appLinksOffered(): boolean {
	return !appleMobile() && !page.overlay.enabled;
}
export function openInApp() {
	const url = new URL(copyUrl(true, true));
	// a local file or nothing loaded: a link has nothing to name
	if (!loadOf(url.searchParams)) {
		page.ui.notify(page.load ? 'A local file: open it in the app itself' : 'Nothing to open yet', 'folder-open');
		return;
	}
	if (page.song.playing) page.song.pause();
	const frame = page.view.appFrame || mountAppLinkFrame(page.view);
	const onBlur = () => {
		clearTimeout(timer);
		window.removeEventListener('blur', onBlur);
	};
	const timer = setTimeout(() => {
		window.removeEventListener('blur', onBlur);
		page.ui.notify('Nothing opened?', 'up-right', {text: 'Get the app', href: APP_PAGE});
	}, 3000);
	window.addEventListener('blur', onBlur);
	bsr.appLink = `${APP_LINK}?${url.search.slice(1)}`;
	try {
		frame.contentWindow!.location.href = bsr.appLink as string;
	} catch {
		// a browser that throws for a scheme nothing handles: the notice follows
	}
}
