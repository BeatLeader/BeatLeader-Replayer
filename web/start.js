// The start page shown on an empty URL: Replays / Maps tabs, each with a query field, a file open and a trending list
// (or the viewer's own maps), a Random replay button, an environment screenshot behind it.
import {getApiUrl, net} from './net.js';
import {icon} from './icons.js';
import {parseMapQuery, parseReplayQuery} from './query.js';
import {difficultyName} from './preview-ui.js';
import {randomShot, showShot} from './env-shots.js';

const TAB_KEY = 'bsr.startTab';
const SOURCE_KEY = 'bsr.startMapSource';
// the lists' sessionStorage cache
const CACHE_PREFIX = 'bsr.start.';
const CACHE_MS = 5 * 60 * 1000;
const COUNT = 12;
const DAY = 86400;

const HINTS = {
	replays: 'A score id, a BeatLeader score link, a replay link (this player or replay.beatleader), a .bsor or .tarf link or a playlist',
	maps: 'A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash or a zip link',
};
const PLACEHOLDERS = {replays: 'Score id or link', maps: 'bsr code, map page or zip link'};
const ACCEPT = {replays: '.bsor,.bsortemp,.tarf,.zip,.bplist,.bsorlist', maps: '.zip'};

function storageGet(store, key) {
	try {
		return store.getItem(key);
	} catch (e) {
		return null;
	}
}
function storageSet(store, key, value) {
	try {
		store.setItem(key, value);
	} catch (e) {}
}

function esc(s) {
	return String(s === undefined || s === null ? '' : s).replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]);
}

function compact(n) {
	n = +n || 0;
	if (n >= 1e6) return (n / 1e6).toFixed(n >= 1e7 ? 0 : 1) + 'M';
	if (n >= 1e3) return (n / 1e3).toFixed(n >= 1e4 ? 0 : 1) + 'k';
	return String(n);
}

// Most viewed replays among scores set in the past 14 days; most played maps of the past 7 days.
export function trendingUrls(nowSeconds = Math.floor(Date.now() / 1000)) {
	return {
		replays: `${getApiUrl()}/scores/all?sortBy=replaysWatched&order=desc&date_from=${nowSeconds - 14 * DAY}&leaderboardContext=general&count=${COUNT}`,
		maps: `${getApiUrl()}/maps?leaderboardContext=general&page=1&type=all&date_from=${nowSeconds - 7 * DAY}&date_range=score&sortBy=playcount&order=desc&count=${COUNT}&allTypes=0&allRequirements=0&duration_from=40`,
	};
}

export class StartPage {
	// actions: {openQuery(replay query), openPreview(source, {difficulty, mode}), openFiles(files), random(), notify(text),
	// mapsFolder (the Maps tab's "My maps")}
	constructor(actions) {
		this.actions = actions;
		this.el = document.getElementById('startPage');
		this.input = document.getElementById('startInput');
		this.hint = document.getElementById('startHint');
		this.items = document.getElementById('startItems');
		this.listTitle = document.getElementById('startListTitle');
		this.file = document.getElementById('startFileInput');
		this.visible = false;
		this.lists = {};
		const stored = storageGet(localStorage, TAB_KEY);
		this.tab = stored === 'maps' ? 'maps' : 'replays';
		this.mapsFolder = actions.mapsFolder || null;
		this.local = document.getElementById('startLocal');
		this.random = document.getElementById('startRandom');
		this.source = storageGet(localStorage, SOURCE_KEY) === 'local' ? 'local' : 'trending';
		this.el.querySelectorAll('.startSource button').forEach(b => b.addEventListener('click', () => this.setSource(b.dataset.source, true)));
		this.tabs = {replays: document.getElementById('startTabReplays'), maps: document.getElementById('startTabMaps')};
		Object.entries(this.tabs).forEach(([name, b]) => b.addEventListener('click', () => this.setTab(name, true)));
		// ← / → move between the tabs
		this.el.querySelector('.startTabs').addEventListener('keydown', e => {
			if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
			e.preventDefault();
			this.setTab(this.tab === 'replays' ? 'maps' : 'replays', true);
			this.tabs[this.tab].focus();
		});
		document.getElementById('startForm').addEventListener('submit', e => {
			e.preventDefault();
			this.submit();
		});
		this.input.addEventListener('input', () => this.preview());
		// a paste that names something opens it at once
		this.input.addEventListener('paste', () =>
			setTimeout(() => {
				const q = this.parse();
				if (q && !q.error) this.open(q);
			}, 0)
		);
		document.getElementById('startFile').addEventListener('click', () => {
			this.file.accept = ACCEPT[this.tab];
			this.file.click();
		});
		this.file.addEventListener('change', () => {
			const files = [...this.file.files];
			this.file.value = '';
			if (files.length) this.actions.openFiles(files);
		});
		this.random.addEventListener('click', () => this.actions.random());
		// a card opens in place unless opened in another tab (middle click, a modifier)
		this.items.addEventListener('click', e => {
			const a = e.target.closest('a[data-kind]');
			if (!a || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
			e.preventDefault();
			if (a.dataset.kind === 'score') this.actions.openQuery({kind: 'score', scoreId: a.dataset.id});
			else this.actions.openPreview({hash: a.dataset.hash}, {});
		});
		this.setTab(this.tab, false);
	}

	show() {
		if (this.visible) return;
		this.visible = true;
		document.body.classList.add('startShown');
		this.background();
		this.showList();
		// not on a phone: the keyboard would cover the lists
		if (matchMedia('(pointer: fine)').matches) this.input.focus({preventScroll: true});
	}

	hide() {
		// index.html's head shows the page from the first paint on the empty URL
		document.documentElement.classList.remove('startEarly');
		if (!this.visible) return;
		this.visible = false;
		document.body.classList.remove('startShown');
	}

	setTab(name, user) {
		this.tab = name;
		if (user) storageSet(localStorage, TAB_KEY, name);
		Object.entries(this.tabs).forEach(([n, b]) => {
			b.setAttribute('aria-selected', String(n === name));
			b.tabIndex = n === name ? 0 : -1;
		});
		this.el.dataset.tab = name;
		this.input.placeholder = PLACEHOLDERS[name];
		this.input.setAttribute('aria-label', name === 'replays' ? 'A replay: score id or link' : 'A map: bsr code, map page or zip link');
		this.preview();
		this.showList();
	}

	// The Maps tab's list: 'trending' or 'local' (My maps).
	setSource(source, user) {
		this.source = source;
		if (user) storageSet(localStorage, SOURCE_KEY, source);
		this.showList();
	}

	showList() {
		const local = this.tab === 'maps' && this.source === 'local' && !!this.mapsFolder;
		this.el.querySelectorAll('.startSource button').forEach(b => b.setAttribute('aria-pressed', String(b.dataset.source === this.source)));
		this.el.querySelector('.startSource').hidden = this.tab !== 'maps' || !this.mapsFolder;
		this.local.hidden = !local;
		this.items.hidden = local;
		this.random.hidden = local;
		this.listTitle.textContent = this.tab === 'replays' ? 'Most viewed replays · past 2 weeks' : local ? 'My maps' : 'Trending maps · past week';
		if (!this.visible) return;
		if (local) this.mapsFolder.show();
		else this.loadList(this.tab);
	}

	showLocal() {
		this.setTab('maps', true);
		this.setSource('local', true);
	}

	parse() {
		const text = this.input.value.trim();
		if (!text) return null;
		return this.tab === 'replays' ? parseReplayQuery(text) : parseMapQuery(text);
	}

	// The hint under the field: the recognised kind, else the tab's hint.
	preview(error = false) {
		const q = this.parse();
		this.hint.classList.toggle('error', !!(q && q.error && error));
		if (!q) this.hint.textContent = HINTS[this.tab];
		else if (q.error) this.hint.textContent = error ? q.error : HINTS[this.tab];
		else this.hint.textContent = describe(q);
	}

	submit() {
		const q = this.parse();
		if (!q) {
			this.input.focus();
			return;
		}
		if (q.error) {
			this.preview(true);
			return;
		}
		this.open(q);
	}

	open(q) {
		if (this.tab === 'replays') {
			this.actions.openQuery(q);
			return;
		}
		if (q.kind === 'page') {
			const l = q.load;
			this.actions.openPreview(l.source, {difficulty: l.difficulty, mode: l.mode});
		} else if (q.kind === 'key') this.actions.openPreview({key: q.key}, {});
		else if (q.kind === 'hash') this.actions.openPreview({hash: q.hash}, {});
		else if (q.kind === 'zip') this.actions.openPreview({zip: q.url}, {});
		else if (q.kind === 'leaderboard') this.actions.openPreview({leaderboard: q.id}, {});
	}

	async loadList(name) {
		if (this.lists[name]) return this.render(name);
		const key = CACHE_PREFIX + name;
		let cached = null;
		try {
			cached = JSON.parse(storageGet(sessionStorage, key) || 'null');
		} catch (e) {}
		if (cached && Date.now() - cached.at < CACHE_MS && Array.isArray(cached.items)) {
			this.lists[name] = cached.items;
			return this.render(name);
		}
		this.lists[name] = 'loading';
		this.render(name);
		let items = null;
		try {
			const r = await fetch(net(trendingUrls()[name]));
			const data = r.ok ? await r.json() : null;
			items = data && Array.isArray(data.data) ? (name === 'replays' ? data.data.map(scoreItem) : data.data.map(mapItem)) : null;
		} catch (e) {}
		this.lists[name] = items || 'failed';
		if (items) storageSet(sessionStorage, key, JSON.stringify({at: Date.now(), items}));
		this.render(name);
	}

	render(name) {
		if (name !== this.tab) return;
		const list = this.lists[name];
		this.items.setAttribute('aria-busy', String(list === 'loading'));
		if (list === 'loading') {
			this.items.innerHTML = '<p class="startEmpty">Loading…</p>';
			return;
		}
		if (!Array.isArray(list) || !list.length) {
			this.items.innerHTML = `<p class="startEmpty">${list === 'failed' ? 'The list did not load.' : 'Nothing here right now.'}</p>`;
			return;
		}
		this.items.innerHTML = list.map(name === 'replays' ? scoreCard : mapCard).join('');
	}

	background() {
		const img = document.getElementById('startBgImage');
		randomShot()
			.then(shot => shot && showShot(img, shot))
			.catch(() => {});
	}
}

function scoreItem(s) {
	const lb = s.leaderboard || {};
	const song = lb.song || {};
	const diff = lb.difficulty || {};
	const p = s.player || {};
	return {id: s.id, song: song.name, mapper: song.mapper, cover: song.coverImage, difficulty: diff.difficultyName, mode: diff.modeName, player: p.name, avatar: p.avatar, accuracy: s.accuracy, views: s.replaysWatched};
}

function mapItem(m) {
	const plays = (m.difficulties || []).reduce((n, d) => n + (d.plays || 0), 0);
	return {hash: m.hash, song: m.name, mapper: m.mapper, cover: m.coverImage, plays, difficulties: (m.difficulties || []).length};
}

function cover(url) {
	return url ? `<img class="startCover" src="${esc(url)}" alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" />` : '<span class="startCover"></span>';
}

function scoreCard(s) {
	const diff = `<span class="diffBadge" data-diff="${esc(s.difficulty)}">${esc(difficultyName(s.difficulty))}</span>${s.mode && s.mode !== 'Standard' ? ` <span class="startMode">${esc(s.mode)}</span>` : ''}`;
	const acc = s.accuracy > 0 ? `${(s.accuracy * 100).toFixed(2)}%` : '';
	return `<a class="startItem" role="listitem" href="?scoreId=${encodeURIComponent(s.id)}" data-kind="score" data-id="${esc(s.id)}">${cover(s.cover)}<span class="startText"><span class="startSong">${esc(s.song)}</span><span class="startSub">${s.mapper ? esc(s.mapper) + ' · ' : ''}${diff}</span><span class="startPlayer">${s.avatar ? `<img class="startAvatar" src="${esc(s.avatar)}" alt="" loading="lazy" decoding="async" />` : ''}<span class="startName">${esc(s.player)}</span><span class="startAcc">${acc}</span></span></span><span class="startStat" title="${esc(s.views)} views">${icon('eye')}${compact(s.views)}</span></a>`;
}

function mapCard(m) {
	return `<a class="startItem" role="listitem" href="?hash=${encodeURIComponent(m.hash)}" data-kind="map" data-hash="${esc(m.hash)}">${cover(m.cover)}<span class="startText"><span class="startSong">${esc(m.song)}</span><span class="startSub">${esc(m.mapper)}</span><span class="startSub">${m.difficulties} difficult${m.difficulties === 1 ? 'y' : 'ies'}</span></span><span class="startStat" title="${esc(m.plays)} plays this week">${icon('play')}${compact(m.plays)}</span></a>`;
}

function describe(q) {
	switch (q.kind) {
		case 'score':
			return `BeatLeader score ${q.scoreId} — Enter to open`;
		case 'link':
			return 'A replay file link — Enter to open';
		case 'playlist':
			return `Playlist ${q.id} — Enter to open`;
		case 'page':
			return q.load.kind === 'preview' ? 'A map preview link — Enter to open' : q.load.kind === 'playerScore' ? `The replay of player ${q.load.playerID} on this map — Enter to open` : 'A replay player link (its time, speed and camera kept) — Enter to open';
		case 'key':
			return `BeatSaver map ${q.key} — Enter to preview`;
		case 'hash':
			return 'A map by its hash — Enter to preview';
		case 'zip':
			return 'A map zip link — Enter to preview';
		case 'leaderboard':
			return `BeatLeader leaderboard ${q.id} — Enter to preview`;
	}
	return '';
}
