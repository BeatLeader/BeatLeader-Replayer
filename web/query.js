// What the start page's fields and the page's URL name: pure functions, no DOM or network (node tests run them).

export const DIFFICULTIES = ['Easy', 'Normal', 'Hard', 'Expert', 'ExpertPlus'];
const DIFFICULTY_NAMES = {easy: 'Easy', normal: 'Normal', hard: 'Hard', expert: 'Expert', expertplus: 'ExpertPlus', 'expert+': 'ExpertPlus', 'e+': 'ExpertPlus'};

const BEATLEADER_HOST = /(^|\.)beatleader\.(com|xyz|net|pro)$/i;
const BEATSAVER_HOST = /(^|\.)beatsaver\.com$/i;
// a pasted link keeps its load's and the viewer's parameters; test and comparison switches and the stream view go
const DROPPED_PARAMS = ['overlay', 'overlayMode', 'overlayHost', 'bench', 'benchEnd', 'diag', 'wasm', 'setupSlice', 'gameSettings', 't', 'gpuLimits', 'bundles', 'stream'];

// The object switches: [?hide= name, settings key, Player.set_hidden_objects bit]. `walls`: the walls in the grid;
// `decor`: the decorative ones (fake, Noodle-uninteractable or wholly outside the 4-lane grid).
export const OBJECT_KINDS = [
	['notes', 'showNotes', 1],
	['bombs', 'showBombs', 2],
	['chains', 'showChains', 4],
	['arcs', 'showArcs', 8],
	['walls', 'showWalls', 16],
	['decor', 'showDecorWalls', 128],
	['sabers', 'showSabers', 32],
	['headset', 'showHeadset', 64],
];
// The walls a Zen preview keeps (Player.start_preview_zen's codes): none (the game's Zen), the decorative ones, all
// (Chroma's Force Zen Mode Walls).
export const ZEN_WALLS = {none: 0, decor: 1, all: 2, nonInteractable: 3};

const truthy = v => v !== null && ['1', 'true', 'yes', 'on'].includes(v.trim().toLowerCase());

// What a URL asks of the view beside its load: {zen, zenWalls, hide, hud, stream}
//   ?zen=1                     the map preview's Zen Mode (the game's modifier: no notes, bombs, chains, arcs, walls)
//   ?zenWalls=none|decor|all   the walls Zen Mode keeps: none (the game's), the decorative ones, all (Chroma's Force Zen
//                              Mode Walls)
//   ?hide=notes,walls,...      object kinds not drawn (OBJECT_KINDS' names, comma-separated; `walls` the walls in the
//                              grid, `decor` the decorative ones; `all`: every kind); unknown names are left out
//   ?hud=0 / ?hud=1            the HUD off / on (the HUD setting, for this page)
//   ?stream=1                  a browser source with no input (a stream's): it plays without a click and loops, no bar,
//                              cursor, Home, notices, side views, skip-intro button or picker opening by itself
// `hide` lists the names in OBJECT_KINDS' order; `hud` and `zenWalls` are null unless given (and valid).
export function viewOf(params) {
	const get = k => params.get(k);
	const names = (get('hide') || '')
		.split(',')
		.map(s => s.trim().toLowerCase())
		.filter(Boolean);
	const all = names.includes('all');
	const hide = OBJECT_KINDS.map(k => k[0]).filter(n => all || names.includes(n));
	const hud = get('hud');
	const rawWalls = (get('zenWalls') || '').trim().toLowerCase();
	const zenWalls = rawWalls === 'noninteractable' ? 'nonInteractable' : rawWalls;
	return {zen: truthy(get('zen')), zenWalls: Object.hasOwn(ZEN_WALLS, zenWalls) ? zenWalls : null, hide, hud: hud === null || hud.trim() === '' ? null : truthy(hud), stream: truthy(get('stream'))};
}

// The settings' page layer (values for the page's life, never saved) for a view.
export function viewPage(view) {
	const page = {};
	for (const [name, key] of OBJECT_KINDS) page[key] = !view.hide.includes(name);
	if (view.hud !== null) page.showHud = view.hud;
	if (view.zenWalls) page.zenWalls = view.zenWalls;
	if (view.stream) Object.assign(page, {autoplayOnLoad: true, loopReplays: true, orthographicBackEnabled: false, orthographicRightEnabled: false, orthographicTopEnabled: false});
	return page;
}

// a switch set to false hides its kind
export function hiddenMask(get) {
	const mask = OBJECT_KINDS.reduce((m, [, key, bit]) => (get(key) === false ? m | bit : m), 0);
	return get('lightshowMode') === 'full-lightshow' ? mask | 1 | 2 | 4 | 8 | 32 | 64 | 256 : mask;
}

export function hiddenNames(get) {
	return OBJECT_KINDS.filter(([, key]) => get(key) === false).map(k => k[0]);
}

// As the maps write it (case and Expert+ forgiven), or null.
export function normalizeDifficulty(name) {
	if (name === undefined || name === null) return null;
	return DIFFICULTY_NAMES[String(name).trim().toLowerCase()] || null;
}

// With or without its scheme (a host-looking start: `beatsaver.com/maps/3f2a1`); null otherwise.
export function parseUrl(text) {
	text = (text || '').trim();
	if (!text) return null;
	if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(text)) {
		if (!/^[a-z0-9-]+(\.[a-z0-9-]+)+(:\d+)?(\/|$|\?)/i.test(text)) return null;
		text = 'https://' + text;
	}
	try {
		const url = new URL(text);
		return url.protocol === 'http:' || url.protocol === 'https:' ? url : null;
	} catch (e) {
		return null;
	}
}

// A number, a guid (32 hex, dashes allowed), a BeatLeader playlist page, an API link (/playlist/guid/<guid>,
// /v2/playlist/<id>) or a link with ?playlist=; null when none.
export function parsePlaylistId(text) {
	text = (text || '').trim();
	if (!text) return null;
	if (/^\d+$/.test(text)) return text;
	if (/^[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}$/i.test(text)) return text.replace(/-/g, '').toLowerCase();
	let url;
	try {
		url = new URL(text);
	} catch (e) {
		return null;
	}
	const param = url.searchParams.get('playlist');
	if (param) return parsePlaylistId(param);
	const m = /\/playlist\/(?:guid\/)?([0-9a-f-]{32,36}|\d+)(?:[/?#]|$)/i.exec(url.pathname + '/');
	return m ? parsePlaylistId(m[1]) : null;
}

// The load a URL query names, or null for the empty page. playerScore: the old player's ?id= / ?hash= with playerID;
// preview: ?id= / ?hash= / ?mapLink= without one; mapScore: a replay inside the map viewer (mapScoreQuery); live: a
// player's live stream (channel ids: letters, digits, _ and -, up to 32).
export function loadOf(params) {
	const get = k => {
		const alias = {mode: 'characteristic', scoreId: 'scoreIdBL', link: 'replayUrl'}[k];
		const v = params.get(k) || (alias && params.get(alias)) || null;
		return v === null || v.trim() === '' ? null : v.trim();
	};
	if (get('tarfPath') || get('tarfpath')) return {kind: 'tarf', path: get('tarfPath') || get('tarfpath'), map: get('map')};
	const liveSource = get('liveSource') || get('livesource');
	const taPlayer = get('taLive') || (['ta', 'cocu'].includes(liveSource) && (get('playerId') || get('playerid') || get('live')));
	if (taPlayer) return {kind: 'taLive', playerId: taPlayer, socket: get('taSocket') || (liveSource === 'cocu' ? 'wss://ws.compcube.net' : null)};
	const live = get('live');
	if (live && /^[A-Za-z0-9_-]{1,32}$/.test(live)) return {kind: 'live', playerId: live};
	const id = get('id');
	const hash = get('hash');
	if (get('scoreId') && (id || hash) && !get('playerID') && !get('playlist')) {
		return {kind: 'mapScore', scoreId: get('scoreId'), source: hash ? {hash: hash.toLowerCase()} : {key: id.toLowerCase()}, difficulty: get('difficulty'), mode: get('mode')};
	}
	if (get('scoreId')) return {kind: 'score', scoreId: get('scoreId'), playlist: get('playlist')};
	if (get('link')) return {kind: 'link', link: get('link'), playlist: get('playlist')};
	if (get('map') && get('bsor')) return {kind: 'files', map: get('map'), bsor: get('bsor')};
	if (get('playerID') && (id || hash)) {
		return {kind: 'playerScore', id, hash, playerID: get('playerID'), difficulty: normalizeDifficulty(get('difficulty')) || 'ExpertPlus', mode: get('mode') || 'Standard', context: get('context') || 'general'};
	}
	if (id || hash || get('mapLink')) {
		const source = hash ? {hash: hash.toLowerCase()} : id ? {key: id.toLowerCase()} : {zip: get('mapLink')};
		return {kind: 'preview', source, difficulty: get('difficulty'), mode: get('mode')};
	}
	if (get('map')) {
		const map = get('map');
		const source = /^[0-9a-f]{40}$/i.test(map) ? {hash: map.toLowerCase()} : /^[0-9a-f]{1,8}$/i.test(map) ? {key: map.toLowerCase()} : {zip: map};
		return {kind: 'preview', source, difficulty: get('difficulty'), mode: get('mode')};
	}
	if (get('playlist')) return {kind: 'playlist', playlist: get('playlist')};
	return null;
}

// A Replays field entry. {kind: 'page', query}: a link to this player or the old one, its parameters as this page's.
export function parseReplayQuery(text) {
	text = (text || '').trim();
	if (!text) return {error: 'Paste a score id or a link.'};
	if (/^\d+$/.test(text)) return {kind: 'score', scoreId: text};
	if (/^[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}$/i.test(text)) return {kind: 'playlist', id: parsePlaylistId(text)};
	const url = parseUrl(text);
	if (!url) return {error: 'Not a score id or a link.'};
	const path = url.pathname;
	if (BEATLEADER_HOST.test(url.hostname)) {
		const score = /^\/score\/(\d+)\/?$/i.exec(path);
		if (score) return {kind: 'score', scoreId: score[1]};
		if (/^\/playlist\//i.test(path) || /\/playlist\/(guid\/)?[0-9a-f-]{32,36}/i.test(path) || /^\/v2\/playlist\/\d+/i.test(path)) {
			const id = parsePlaylistId(url.href);
			if (id) return {kind: 'playlist', id};
		}
	}
	if (/\.(bsor(temp)?|tarf)$/i.test(path) || /^cdn\.replays\.beatleader\./i.test(url.hostname)) return {kind: 'link', link: url.href};
	// a link to a replay player (this one, the old one, a local copy)
	const load = loadOf(url.searchParams);
	if (load && load.kind !== 'preview') {
		const p = new URLSearchParams(url.search);
		DROPPED_PARAMS.forEach(k => p.delete(k));
		return {kind: 'page', query: p.toString(), load};
	}
	if (load && load.kind === 'preview') return {error: 'That is a map link: open it in the Maps tab.'};
	return {error: 'This link names no replay.'};
}

// A Maps field entry. {kind: 'page', query}: a preview link of this player, its parameters.
export function parseMapQuery(text) {
	text = (text || '').trim();
	if (!text) return {error: 'Paste a bsr code, a map page or a zip link.'};
	const bsr = /^!?bsr\s+([0-9a-f]{1,8})$/i.exec(text);
	if (bsr) return {kind: 'key', key: bsr[1].toLowerCase()};
	const hash = /^(?:custom_level_)?([0-9a-f]{40})$/i.exec(text);
	if (hash) return {kind: 'hash', hash: hash[1].toLowerCase()};
	if (/^[0-9a-f]{1,8}$/i.test(text)) return {kind: 'key', key: text.toLowerCase()};
	const url = parseUrl(text);
	if (!url) return {error: 'Not a bsr code, a map hash or a link.'};
	const path = url.pathname;
	if (BEATSAVER_HOST.test(url.hostname) && !/\.zip$/i.test(path)) {
		const m = /^\/(?:maps|beatmap)\/([0-9a-f]{1,8})(?:[/?#]|$)/i.exec(path + '/');
		if (m) return {kind: 'key', key: m[1].toLowerCase()};
		return {error: 'A BeatSaver link to a map page (beatsaver.com/maps/<key>) is needed.'};
	}
	if (BEATLEADER_HOST.test(url.hostname)) {
		const m = /^\/leaderboard\/(?:approval\/)?[a-z]+\/([0-9a-z]+)(?:[/?#]|$)/i.exec(path + '/');
		if (m) return {kind: 'leaderboard', id: m[1]};
	}
	if (/\.zip$/i.test(path)) return {kind: 'zip', url: url.href};
	const load = loadOf(url.searchParams);
	if (load && load.kind === 'preview') {
		const p = new URLSearchParams();
		['id', 'hash', 'mapLink', 'difficulty', 'mode'].forEach(k => url.searchParams.get(k) && p.set(k, url.searchParams.get(k)));
		return {kind: 'page', query: p.toString(), load};
	}
	if (load) return {error: 'That is a replay link: open it in the Replays tab.'};
	return {error: 'This link names no map.'};
}

// Small broadcast settings stay convenient in links. Full settings objects belong in postMessage or a config file.
export function integrationPage(params) {
	const page = {};
	const number = (names, min, max, key) => {
		for (const name of names) {
			const raw = params.get(name);
			const n = Number(raw);
			if (raw !== null && raw.trim() && Number.isFinite(n) && n >= min && n <= max) { page[key] = n; return; }
		}
	};
	number(['fpsLimit', 'maxFps'], 0, 240, 'fpsLimit');
	number(['pixelRatio', 'renderScale'], 0.1, 4, 'pixelRatio');
	if (truthy(params.get('disableGameUI'))) page.showHud = false;
	const lights = params.get('lights');
	if (lights === 'full' || lights === 'full-lightshow') page.environmentEffects = 'all';
	if (lights === 'static') page.environmentEffects = 'none';
	if (lights === 'none') page.environmentEffects = 'off';
	if (params.get('lightshow') === 'full-lightshow' || lights === 'full-lightshow') page.lightshowMode = 'full-lightshow';
	return page;
}

// the old JS player's names
export function previewQuery(source, difficulty, mode) {
	const p = new URLSearchParams();
	if (source.key) p.set('id', source.key);
	else if (source.hash) p.set('hash', source.hash);
	else if (source.zip) p.set('mapLink', source.zip);
	if (difficulty) p.set('difficulty', difficulty);
	if (mode) p.set('mode', mode);
	return p.toString();
}

// A replay inside the map viewer: the preview's query (a key or a hash: a zip or a local map has no leaderboard), then
// the score.
export function mapScoreQuery(source, difficulty, mode, scoreId) {
	const map = source.key ? {key: source.key} : {hash: source.hash};
	return `${previewQuery(map, difficulty, mode)}&scoreId=${encodeURIComponent(scoreId)}`;
}

// The same map and difficulty: the song time carries over between them. `a` / `b`: {source, hash, difficulty, mode}.
export function sameMapView(a, b) {
	if (!a || !b) return false;
	const id = m => m.hash || (m.source && (m.source.hash || (m.source.key ? 'key:' + m.source.key : null))) || null;
	const ka = id(a);
	const kb = id(b);
	const keyA = a.source && a.source.key;
	const keyB = b.source && b.source.key;
	const same = (ka && ka === kb) || (keyA && keyA === keyB) || (a.hash && b.hash && a.hash === b.hash);
	return !!same && normalizeDifficulty(a.difficulty) === normalizeDifficulty(b.difficulty) && (a.mode || 'Standard') === (b.mode || 'Standard');
}

// The requested difficulty when the map has it, else the hardest of Standard, else of the first characteristic.
// `sets`: [{characteristic, difficulties: [{difficulty, rank}]}]; null without a difficulty at all.
export function pickDifficulty(sets, mode, difficulty) {
	const usable = (sets || []).filter(s => s && s.difficulties && s.difficulties.length);
	if (!usable.length) return null;
	const want = normalizeDifficulty(difficulty);
	if (mode && want) {
		const set = usable.find(s => s.characteristic.toLowerCase() === String(mode).toLowerCase());
		const d = set && set.difficulties.find(x => normalizeDifficulty(x.difficulty) === want);
		if (d) return {characteristic: set.characteristic, difficulty: d.difficulty, requested: true};
	}
	const set = usable.find(s => s.characteristic.toLowerCase() === 'standard') || usable[0];
	const order = d => (d.rank > 0 ? d.rank : 0) * 10 + DIFFICULTIES.indexOf(normalizeDifficulty(d.difficulty));
	const hardest = set.difficulties.reduce((a, b) => (order(b) >= order(a) ? b : a));
	return {characteristic: set.characteristic, difficulty: hardest.difficulty, requested: false};
}

// BeatSaver's version diffs as pickDifficulty's sets (ranks from the difficulty order).
export function setsFromBeatSaver(diffs) {
	const sets = [];
	for (const d of diffs || []) {
		let set = sets.find(s => s.characteristic === d.characteristic);
		if (!set) sets.push((set = {characteristic: d.characteristic, difficulties: []}));
		set.difficulties.push({difficulty: d.difficulty, rank: 2 * DIFFICULTIES.indexOf(normalizeDifficulty(d.difficulty)) + 1, label: d.label || null});
	}
	return sets;
}
