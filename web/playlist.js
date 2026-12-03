// Playlists on BeatLeader's playlist API, every request with the login cookie (the API decides who may do what): the
// panel, previous / next, the autoplay countdown, votes, editing, the context menu's "Add to playlist". A .bplist
// without a BeatLeader sync URL plays each map's top BeatLeader score (or the logged-in player's own).

import {fetchWithLogin, getApiUrl} from './net.js';
import {icon} from './icons.js';
import {parsePlaylistId} from './query.js';

const AUTOPLAY_DELAY = 5;
const MAX_AUTOPLAY_FAILURES = 3;
const MAX_SKIPPED_MAPS = 30;
const ENTRY_BATCH = 3;
const HOVER_PREFETCH_DELAY = 150;
const RENDER_STEP = 200;
const REFRESH_INTERVAL = 30000;
const VOTE_POLL_INTERVAL = 30000;
const MAX_COVER_SIZE = 5 * 1024 * 1024;
const NOTE_SAVE_DELAY = 700;
const NOTE_PLACEHOLDER = 'Note for this replay, e.g. what to watch for (optional)';
const END_TYPES = {1: 'Clear', 2: 'Fail', 3: 'Restart', 4: 'Quit', 5: 'Practice'};
const VOTE_RESULTS_NOTES = {voted: 'Results show once you vote.', ended: 'Results show when the vote ends.'};
// a local .bplist without a BeatLeader sync URL: its id in sources (never in the URL)
const LOCAL_ID = 'local';
// the scores read per leaderboard for a local playlist's "top score without modifiers"
const LOCAL_SCORES = 10;

const $ = id => document.getElementById(id);

function websiteUrl() {
	if (location.host.includes('beatleader.net')) return 'https://beatleader.net';
	if (location.host.includes('beatleader.com')) return 'https://beatleader.com';
	return 'https://beatleader.xyz';
}

const DIFFICULTIES = {
	easy: ['Easy', 'MediumSeaGreen'],
	normal: ['Normal', '#59b0f4'],
	hard: ['Hard', 'tomato'],
	expert: ['Expert', '#bf2a42'],
	expertplus: ['Expert+', '#8f48db'],
};

function diffInfo(name) {
	const d = DIFFICULTIES[(name || '').toLowerCase()];
	return d ? {name: d[0], color: d[1]} : null;
}

function element(tag, className, text) {
	const el = document.createElement(tag);
	if (className) el.className = className;
	if (text !== undefined) el.textContent = text;
	return el;
}

function iconNode(name) {
	const t = document.createElement('template');
	t.innerHTML = icon(name);
	return t.content.firstChild || document.createTextNode('');
}

function iconButton(name, title) {
	const button = element('button', 'playlistIconButton');
	button.type = 'button';
	button.title = title;
	button.append(iconNode(name));
	return button;
}

function image(className, src) {
	const img = element('img', className);
	img.src = src || '';
	img.alt = '';
	img.draggable = false;
	return img;
}

function plural(count, word) {
	return `${count} ${word}${count === 1 ? '' : 's'}`;
}

// A JSON body (or a Blob: the cover); an error carries the status and the answer's text.
async function api(path, {method = 'GET', body} = {}) {
	const isJson = body !== undefined && !(body instanceof Blob);
	const response = await fetchWithLogin(getApiUrl() + path, {
		method,
		headers: isJson ? {'Content-Type': 'application/json'} : undefined,
		body: isJson ? JSON.stringify(body) : body,
	});
	if (!response.ok) {
		const error = new Error(response.statusText);
		error.status = response.status;
		error.body = await response.text().catch(() => '');
		throw error;
	}
	const text = await response.text();
	return text ? JSON.parse(text) : null;
}

function errorText(error, fallback) {
	const reason = (error.status === 400 || error.status === 409) && error.body;
	return reason && !reason.startsWith('{') ? reason : fallback;
}

// The logged-in player's id ('' when logged out), asked once per page.
let loginCheck = null;
function loginId() {
	if (!loginCheck) {
		loginCheck = fetchWithLogin(getApiUrl() + '/user/id')
			.then(response => (response.ok ? response.text() : ''))
			.then(id => id.trim(), () => '');
	}
	return loginCheck;
}

function checkLogin() {
	return loginId().then(id => !!id);
}

function isVoteRunning(vote) {
	return !!vote && vote.active && !vote.endedAt && (!vote.endsAt || vote.endsAt * 1000 > Date.now());
}

function playlistCover(playlist) {
	return playlist.cover || `${websiteUrl()}/assets/defaultplaylisticon.png`;
}

function cover(src, placeholderIcon) {
	const placeholder = element('span', 'playlistItemCover');
	placeholder.append(iconNode(placeholderIcon));
	if (!src) return placeholder;
	const img = image('playlistItemCover', src);
	img.addEventListener('error', () => img.replaceWith(placeholder));
	return img;
}

function difficultyBadge(difficulty, mode) {
	const info = diffInfo(difficulty);
	const badge = element('span', 'playlistItemDifficulty', (mode && mode !== 'Standard' ? mode + ' ' : '') + (info ? info.name : difficulty));
	badge.style.backgroundColor = info ? info.color : '';
	return badge;
}

function entryKey(entry) {
	return entry.difficulty ? `${entry.difficulty}/${entry.mode}` : null;
}

function isPlayable(entry) {
	return !entry.hidden && !!(entry.scoreId || entry.replay);
}

function timeLeft(endsAt) {
	const secs = Math.max(0, Math.round(endsAt - Date.now() / 1000));
	const days = Math.floor(secs / 86400);
	const hours = Math.floor((secs % 86400) / 3600);
	const minutes = Math.floor((secs % 3600) / 60);
	if (days > 0) return hours ? `${days}d ${hours}h` : `${days}d`;
	if (hours > 0) return minutes ? `${hours}h ${minutes}m` : `${hours}h`;
	if (minutes > 0) return `${minutes}m`;
	return `${secs}s`;
}

export {parsePlaylistId};

// A .bplist or .bsorlist file: a BeatLeader playlist by its sync URL ({id}), else a local playlist ({playlist, items}).
export function readBplist(text, fileName) {
	const bplist = JSON.parse(text);
	const sync = bplist.customData && (bplist.customData.syncURL || bplist.customData.syncUrl);
	const id = sync && /beatleader/i.test(sync) ? parsePlaylistId(sync) : null;
	if (id) return {id};
	const imageData = typeof bplist.image === 'string' && bplist.image ? bplist.image : '';
	const coverUrl = !imageData ? '' : imageData.startsWith('data:') ? imageData : 'data:image/png;base64,' + imageData.replace(/^base64,/, '');
	// as the server's ParsePlaylist: a `replays` array makes a replay playlist
	if (Array.isArray(bplist.replays)) {
		const items = [];
		bplist.replays.forEach(r => {
			const item = bsorlistItem(r, items.length + 1);
			if (item) items.push(item);
		});
		return {
			playlist: {
				id: null,
				local: true,
				type: 'replays',
				title: bplist.playlistTitle || (fileName || 'Playlist').replace(/\.(bsorlist|json)$/i, ''),
				author: bplist.playlistAuthor || '',
				description: bplist.playlistDescription || '',
				cover: coverUrl,
				isPublic: false,
				role: 'viewer',
				owner: null,
				itemCount: items.length,
				items,
			},
			items,
		};
	}
	const items = (bplist.songs || [])
		.filter(s => s && s.hash)
		.map((s, i) => ({
			id: i + 1,
			hash: s.hash.toLowerCase(),
			key: s.key || null,
			songName: s.songName || '',
			levelAuthorName: s.levelAuthorName || '',
			difficulties: (s.difficulties || []).map(d => ({name: d.name, characteristic: d.characteristic || 'Standard'})),
			description: null,
		}));
	return {
		playlist: {
			id: null,
			local: true,
			type: 'maps',
			title: bplist.playlistTitle || (fileName || 'Playlist').replace(/\.(bplist|json)$/i, ''),
			author: bplist.playlistAuthor || '',
			description: bplist.playlistDescription || '',
			cover: coverUrl,
			isPublic: false,
			role: 'viewer',
			owner: null,
			itemCount: items.length,
			items,
		},
		items,
	};
}

// A .bsorlist's item as the API's /replays item, or null where the server's ParsePlaylist skips it. An attempt plays by
// its https replayUrl (attempts have no score page). An item without its details (deleted, or private to the exporting
// viewer) is hidden, as the API marks it.
function bsorlistItem(r, rowId) {
	if (!r || typeof r !== 'object') return null;
	const idText = r.id === undefined || r.id === null ? '' : String(r.id).trim();
	const replayType = String(r.replayType || '').toLowerCase();
	if (!/^[+-]?\d+$/.test(idText) || (replayType !== 'score' && replayType !== 'attempt')) return null;
	const replayId = Number(idText);
	const replay = typeof r.replayUrl === 'string' && /^https:\/\//i.test(r.replayUrl.trim()) ? r.replayUrl.trim() : null;
	const detailed = !!(r.replayUrl || r.playerId || r.leaderboardId || r.hash);
	const description = typeof r.description === 'string' && r.description.trim() ? r.description.slice(0, 500) : null;
	const difficulty = typeof r.difficulty === 'string' && r.difficulty ? r.difficulty.charAt(0).toUpperCase() + r.difficulty.slice(1) : '';
	const hash = typeof r.hash === 'string' && /^[0-9a-f]{40}$/i.test(r.hash) ? r.hash.toLowerCase() : null;
	return {
		id: rowId,
		fromFile: true,
		replayType,
		replayId,
		scoreId: replayType === 'score' ? replayId : null,
		replay,
		hidden: !detailed || (replayType === 'attempt' && !replay),
		description,
		player: r.playerName ? {id: r.playerId ? String(r.playerId) : null, name: String(r.playerName)} : null,
		leaderboard: {
			id: r.leaderboardId ? String(r.leaderboardId) : null,
			songName: r.songName || (hash ? hash : 'Unknown map'),
			author: '',
			mapper: r.levelAuthorName || '',
			coverImage: hash ? `https://cdn.beatsaver.com/${hash}.jpg` : null,
			difficultyName: difficulty,
			modeName: r.characteristic || 'Standard',
			stars: null,
		},
	};
}

// A board's score the page picks itself, as the API's /scores does (fallback=top): 'nomods' falls back to the top one.
function pickScore(scores, pick) {
	return pick === 'top' ? scores[0] : scores.find(s => !s.modifiers) || scores[0];
}

// Which difficulties of each map a map playlist plays: 'top' the map's hardest, 'playlist' the picked ones (else the
// hardest), 'all' every leaderboard's. /scores applies allDifficulties to maps without picks only, so 'top' and 'all'
// read a picked map's leaderboards and score the boards /scores did not return themselves.
export const DIFFICULTY_MODES = ['top', 'playlist', 'all'];

function difficultyMode(settings) {
	const mode = settings.get('playlistDifficulties');
	return DIFFICULTY_MODES.includes(mode) ? mode : 'top';
}

// The server's PlaylistControllerHelper.ResolveScores: the hardest board (Standard first, highest value, lowest mode
// id) and the play order (Standard first, then by mode id, easiest first).
const standardFirst = (a, b) => (a.difficulty.modeName === 'Standard' ? 0 : 1) - (b.difficulty.modeName === 'Standard' ? 0 : 1);

export function hardestBoard(boards) {
	return [...boards].sort((a, b) => standardFirst(a, b) || b.difficulty.value - a.difficulty.value || a.difficulty.mode - b.difficulty.mode)[0] || null;
}

export function playOrder(boards) {
	return [...boards].sort((a, b) => standardFirst(a, b) || a.difficulty.mode - b.difficulty.mode || a.difficulty.value - b.difficulty.value);
}

// `picked`: the item's picked difficulties [{name, characteristic}]
export function modeBoards(boards, picked, mode) {
	if (!boards.length) return [];
	if (mode === 'all') return playOrder(boards);
	if (mode === 'playlist' && picked.length) {
		const wanted = picked.map(d => `${d.name.toLowerCase()}/${(d.characteristic || 'Standard').toLowerCase()}`);
		return playOrder(boards.filter(l => wanted.includes(`${l.difficulty.difficultyName.toLowerCase()}/${l.difficulty.modeName.toLowerCase()}`)));
	}
	return [hardestBoard(boards)];
}

const sameBoard = (entry, board) => entry.difficulty && entry.mode && entry.difficulty.toLowerCase() === board.difficulty.difficultyName.toLowerCase() && entry.mode.toLowerCase() === board.difficulty.modeName.toLowerCase();

// A map's leaderboards per hash for the page's life (null: not on BeatLeader).
const mapBoardsCache = new Map();
function mapBoards(hash) {
	const key = String(hash || '').toLowerCase();
	if (!mapBoardsCache.has(key)) {
		const request = api(`/leaderboards/hash/${key}`).catch(e => (e.status === 404 ? null : Promise.reject(e)));
		// a failed request is asked again next time
		request.catch(() => mapBoardsCache.delete(key));
		mapBoardsCache.set(key, request);
	}
	return mapBoardsCache.get(key);
}

export class Playlist {
	// actions: {openReplay(source, {replaceUrl, auto}), source(), finished(), notify(text, icon), prefetch(scoreId)}
	constructor(settings, actions) {
		this.settings = settings;
		this.actions = actions;
		this.active = false;
		this.playlistId = null;
		this.playlist = null;
		this.items = [];
		this.currentId = null;
		this.currentEntry = null;
		this.currentIndex = -1;
		this.fetchId = 0;
		this.navigationId = 0;
		// edits run in order
		this.mutations = Promise.resolve();
		this.autoplayFailures = 0;
		this.renderLimit = RENDER_STEP;
		this.pickSettings = this.currentPickSettings();

		this.panel = $('playlistPanel');
		this.itemsEl = $('playlistItems');
		this.statusEl = $('playlistStatus');
		this.positionEl = $('playlistPosition');
		this.countdownText = $('playlistCountdownText');

		this.setupPanel();
		this.setupItems();
		this.setupOpen();
		settings.onChange((s, key) => (key === null || /^playlist(Pick|Difficulties)$/.test(key)) && this.onPickSettingsChanged());
		document.addEventListener('visibilitychange', () => !document.hidden && this.refreshIfStale());
		checkLogin().then(loggedIn => {
			this.isLoggedIn = loggedIn;
			if (this.playlist) this.renderHeader();
		});
		this.picker = new PlaylistPicker(this, actions);
	}

	setupPanel() {
		const panel = this.panel;
		const toggle = $('playlistToggle');
		const mark = collapsed => {
			toggle.title = collapsed ? 'Show playlist' : 'Hide playlist';
			toggle.setAttribute('aria-expanded', String(!collapsed));
		};
		mark(panel.classList.toggle('collapsed', !!this.settings.get('playlistCollapsed')));
		toggle.addEventListener('click', () => {
			const collapsed = panel.classList.toggle('collapsed');
			mark(collapsed);
			this.settings.set('playlistCollapsed', collapsed);
		});
		// Keeps focus in text fields, so typing doesn't trigger hotkeys and Space doesn't re-press buttons.
		panel.addEventListener('mousedown', e => {
			if (e.target.closest('button, .playlistToggleLabel')) e.preventDefault();
		});
		panel.addEventListener('keydown', e => {
			if (e.target.closest('textarea, select, input:not([type=checkbox])')) e.stopPropagation();
		});
		$('playlistPrevious').addEventListener('click', () => this.previous());
		$('playlistNext').addEventListener('click', () => this.next());
		$('playlistCountdownCancel').addEventListener('click', () => this.stopCountdown());
		const notify = (text, iconName) => found => found && this.actions.notify(text, iconName);
		document.addEventListener('keydown', e => {
			if (!this.active || !e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) return;
			if (e.target && e.target.closest && e.target.closest('input[type=text], textarea')) return;
			if (e.code === 'KeyN') this.next().then(notify('Next replay', 'forward-step'));
			else if (e.code === 'KeyP') this.previous().then(notify('Previous replay', 'backward-step'));
		});

		const titleInput = $('playlistTitleInput');
		const descriptionInput = $('playlistDescriptionInput');
		$('playlistEditInfo').addEventListener('click', () => {
			titleInput.value = this.playlist.title || '';
			descriptionInput.value = this.playlist.description || '';
			panel.classList.add('editingInfo');
			titleInput.focus();
		});
		$('playlistInfoCancel').addEventListener('click', () => panel.classList.remove('editingInfo'));
		$('playlistInfoForm').addEventListener('submit', e => {
			e.preventDefault();
			const title = titleInput.value.trim();
			const description = descriptionInput.value.trim();
			panel.classList.remove('editingInfo');
			if (!title || (title === this.playlist.title && description === (this.playlist.description || ''))) return;
			this.mutate('', {method: 'PATCH', body: {title, description}}, () => {
				this.playlist.title = title;
				this.playlist.description = description;
			});
		});

		$('playlistCopy').addEventListener('click', () => this.copyPlaylist());

		$('playlistVisibility').addEventListener('click', () => {
			const isPublic = !this.playlist.isPublic;
			this.mutate('', {method: 'PATCH', body: {isPublic}}, () => (this.playlist.isPublic = isPublic));
		});

		const coverInput = $('playlistCoverInput');
		coverInput.addEventListener('change', () => {
			const file = coverInput.files[0];
			coverInput.value = '';
			if (!file) return;
			if (file.size > MAX_COVER_SIZE) {
				this.flash('The cover must be smaller than 5 MB.', true);
				return;
			}
			this.mutate('/cover', {method: 'PUT', body: file}).then(result => {
				if (result) {
					this.playlist.cover = result.cover;
					this.renderHeader();
				}
			});
		});
	}

	// "Open playlist": an id or link, or a .bplist file.
	setupOpen() {
		const input = $('playlistOpenInput');
		const status = $('playlistOpenStatus');
		const open = () => {
			const id = parsePlaylistId(input.value);
			if (!id) {
				status.textContent = 'Not a playlist id or link.';
				return;
			}
			status.textContent = '';
			this.actions.openPlaylist(id);
		};
		$('playlistOpenButton').addEventListener('click', open);
		input.addEventListener('keydown', e => {
			e.stopPropagation();
			if (e.key === 'Enter') open();
		});
		const picker = $('playlistFilePicker');
		$('playlistFileButton').addEventListener('click', () => picker.click());
		picker.addEventListener('change', () => {
			const file = picker.files[0];
			picker.value = '';
			if (file) this.openFile(file).catch(e => (status.textContent = `Could not read ${file.name}: ${e.message || e}`));
		});
	}

	async openFile(file) {
		const read = readBplist(await file.text(), file.name);
		if (read.id) return this.actions.openPlaylist(read.id);
		this.openLocal(read);
	}

	setupItems() {
		const itemsEl = this.itemsEl;
		const rowItem = row => row && this.items.find(item => item.id === Number(row.dataset.id));
		itemsEl.addEventListener('click', e => {
			const pick = e.target.closest('.playlistVotePick');
			if (pick) {
				this.togglePick(Number(pick.dataset.option));
				return;
			}
			if (e.target.closest('button, form')) return;
			const item = rowItem(e.target.closest('.playlistItem'));
			if (!item) return;
			const chip = e.target.closest('[data-entry]');
			if (chip) {
				const entry = item.entries.find(entry => entryKey(entry) === chip.dataset.entry);
				if (isPlayable(entry) && !(item.id === this.currentId && chip.dataset.entry === this.currentEntry)) this.playItem(item, entry);
			} else if (item.id !== this.currentId && !item.hidden) {
				this.playFirst(item);
			}
		});
		let hovered = null;
		let hoverTimeout = null;
		const prefetchTarget = target => {
			const item = target && rowItem(target.closest('.playlistItem'));
			if (item) this.prefetchEntry(item, target.dataset.entry);
		};
		itemsEl.addEventListener('mouseover', e => {
			const target = e.target.closest('[data-entry], .playlistItem');
			if (target === hovered) return;
			hovered = target;
			clearTimeout(hoverTimeout);
			if (target) hoverTimeout = setTimeout(() => prefetchTarget(target), HOVER_PREFETCH_DELAY);
		});
		itemsEl.addEventListener('mouseleave', () => {
			hovered = null;
			clearTimeout(hoverTimeout);
		});
		itemsEl.addEventListener('pointerdown', e => prefetchTarget(e.target.closest('[data-entry], .playlistItem')));

		// an editor drags a row before or after another
		let dragged = null;
		let dropTarget = null;
		const clearDropMarks = () => itemsEl.querySelectorAll('.dropBefore, .dropAfter').forEach(row => row.classList.remove('dropBefore', 'dropAfter'));
		itemsEl.addEventListener('dragstart', e => {
			dragged = rowItem(e.target.closest('.playlistItem'));
			if (!dragged) return;
			e.dataTransfer.effectAllowed = 'move';
			e.dataTransfer.setData('text/plain', String(dragged.id));
			e.target.closest('.playlistItem').classList.add('dragging');
		});
		itemsEl.addEventListener('dragover', e => {
			const row = dragged && e.target.closest('.playlistItem');
			if (!row) return;
			e.preventDefault();
			const rect = row.getBoundingClientRect();
			const after = e.clientY > rect.top + rect.height / 2;
			clearDropMarks();
			row.classList.add(after ? 'dropAfter' : 'dropBefore');
			dropTarget = {item: rowItem(row), after};
		});
		itemsEl.addEventListener('drop', e => {
			e.preventDefault();
			if (dragged && dropTarget) this.moveItem(dragged, dropTarget.item, dropTarget.after);
		});
		itemsEl.addEventListener('dragend', () => {
			clearDropMarks();
			itemsEl.querySelectorAll('.dragging').forEach(row => row.classList.remove('dragging'));
			dragged = dropTarget = null;
		});
	}

	reset(id) {
		this.closeVote();
		this.playlistId = String(id);
		this.playlist = null;
		this.items = [];
		this.setCurrent(null);
		this.renderLimit = RENDER_STEP;
		this.setActive(true);
		this.render();
	}

	open(playlistId) {
		this.reset(playlistId);
		this.setStatus('Loading the playlist...');
		this.fetchPlaylist().then(
			loaded => loaded && this.onLoaded(),
			error => {
				if (error.status === 401) this.setStatus('This playlist is private. If it was shared with you, log in on BeatLeader.', true);
				else if (error.status === 404) this.setStatus(this.isGuid() ? 'This link was turned off or replaced.' : 'Playlist not found.', true);
				else this.setStatus("Couldn't load the playlist.", true);
			}
		);
	}

	openLocal({playlist, items}) {
		this.reset(LOCAL_ID);
		this.playlist = playlist;
		this.items = items;
		this.loadedAt = Date.now();
		this.onLoaded();
	}

	isLocal() {
		return this.playlistId === LOCAL_ID;
	}

	isGuid() {
		return /^[0-9a-f]{32}$/i.test(this.playlistId) || !/^\d+$/.test(this.playlistId);
	}

	readPath() {
		const id = encodeURIComponent(this.playlistId.toLowerCase());
		return this.isGuid() ? `/v2/playlist/guid/${id}` : `/v2/playlist/${id}`;
	}

	async fetchPlaylist() {
		if (this.isLocal()) return false;
		const fetchId = ++this.fetchId;
		const path = this.readPath();
		const [playlist, replays] = await Promise.all([api(path), api(path + '/replays').catch(error => (error.status === 400 ? null : Promise.reject(error)))]);
		if (fetchId !== this.fetchId) return false;
		if (this.isMapPlaylist()) {
			const entries = new Map(this.items.map(item => [item.id, item.entries]));
			playlist.items.forEach(item => (item.entries = entries.get(item.id)));
		}
		this.playlist = playlist;
		this.items = replays || playlist.items;
		this.loadedAt = Date.now();
		return true;
	}

	onLoaded() {
		this.setStatus('');
		const source = this.actions.source();
		if (source && source.playlistId === this.playlistId) {
			const item = this.findItem(source);
			this.setCurrent(item, item && source.playlistEntry);
			this.render();
			this.updateCurrent(true);
			if (!item && this.hash) this.matchMapItem(this.hash);
			this.prefetch();
		} else {
			this.render();
			this.go(1, {replaceUrl: true}).then(found => {
				if (!found && this.currentId == null && !this.statusEl.textContent) this.setStatus('There are no replays to watch in this playlist.', true);
			});
		}
	}

	async reload() {
		try {
			if (await this.fetchPlaylist()) {
				this.votePolledAt = 0;
				this.render();
			}
		} catch (error) {
			this.flash("Couldn't reload the playlist.", true);
		}
	}

	refreshIfStale() {
		if (!this.active || !this.playlist || this.isLocal() || this.isEditing() || Date.now() - this.loadedAt < REFRESH_INTERVAL) return;
		this.loadedAt = Date.now();
		this.mutations = this.mutations.then(() => this.reload());
	}

	// An edit is shown at once (`apply`) and sent after the edits before it; the playlist reloads when the answer is not
	// the next revision (someone else changed it meanwhile) or the edit failed.
	mutate(path, options, apply) {
		if (apply) {
			apply();
			this.render();
		}
		const playlistId = this.playlistId;
		const result = this.mutations.then(async () => {
			if (playlistId !== this.playlistId) return null;
			const revision = this.playlist.revision;
			try {
				const result = await api(`/v2/playlist/${this.playlist.id}${path}`, options);
				if (playlistId !== this.playlistId) return null;
				if (result && result.revision === revision + 1) {
					this.playlist.revision = result.revision;
					return result;
				}
			} catch (error) {
				if (playlistId !== this.playlistId) return null;
				const fallback = "Couldn't save the change, the playlist was reloaded.";
				this.flash(error.status === 401 ? "You can't edit this playlist anymore." : errorText(error, fallback), true);
			}
			await this.reload();
			return null;
		});
		this.mutations = result;
		return result;
	}

	async copyPlaylist() {
		const button = $('playlistCopy');
		button.disabled = true;
		try {
			const copy = await api(this.readPath() + '/copy', {method: 'POST'});
			const skipped = copy.skipped ? ` ${plural(copy.skipped, 'replay')} you can't watch were left out.` : '';
			this.flash('Copied to your playlists.' + skipped, false, {text: 'Open the copy', href: `${websiteUrl()}/playlist/${copy.id}`});
		} catch (error) {
			this.flash(error.status === 401 ? 'Log in on BeatLeader to copy playlists.' : errorText(error, "Couldn't copy the playlist."), true);
		}
		button.disabled = false;
	}

	moveItem(item, target, after) {
		if (item === target) return;
		const items = this.items.filter(other => other !== item);
		const index = items.indexOf(target) + (after ? 1 : 0);
		items.splice(index, 0, item);
		if (items.every((other, i) => other === this.items[i])) return;
		const previous = items[index - 1];
		this.mutate(`/items/${item.id}/move?afterItemId=${previous ? previous.id : 0}`, {method: 'POST'}, () => (this.items = items));
	}

	removeItem(item) {
		this.mutate(`/items/${item.id}`, {method: 'DELETE'}, () => {
			this.items = this.items.filter(other => other !== item);
			this.playlist.itemCount = this.items.length;
		});
	}

	saveNote(item, description) {
		if (description === (item.description || '')) {
			this.render();
			return;
		}
		this.mutate(`/items/${item.id}`, {method: 'PATCH', body: {description}}, () => {
			item.description = description;
			(item.entries || []).forEach(entry => (entry.description = description));
		});
	}

	setActive(active) {
		this.active = active;
		document.body.classList.toggle('playlistOpen', active);
		if (!active) this.stopCountdown();
	}

	isEditing() {
		return !!this.noteEditor || this.panel.classList.contains('editingInfo');
	}

	isMapPlaylist() {
		return !!this.playlist && this.playlist.type === 'maps';
	}

	canEdit() {
		return !!this.playlist && (this.playlist.role === 'owner' || this.playlist.role === 'editor');
	}

	canEditItems() {
		const followsSearch = !!this.playlist.source;
		return this.canEdit() && !followsSearch && !isVoteRunning(this.playlist.vote);
	}

	// A map item plays as one entry per difficulty, a replay item is its own entry.
	entriesOf(item) {
		if (this.isMapPlaylist()) return item.entries;
		return item.hidden ? [] : [item];
	}

	currentPickSettings() {
		return `${this.settings.get('playlistPick')}/${difficultyMode(this.settings)}`;
	}

	loadEntries(item) {
		const entries = this.entriesOf(item);
		if (entries) return Promise.resolve(entries);
		if (!item.loading) {
			const index = this.items.indexOf(item);
			const batch = this.items.slice(index, index + ENTRY_BATCH).filter(other => !other.entries && !other.loading);
			const pickSettings = this.pickSettings;
			const request = (this.isLocal() ? this.localEntries(batch) : this.remoteEntries(batch)).then(
				entries => {
					if (pickSettings !== this.pickSettings) return;
					batch.forEach(other => {
						other.entries = entries.filter(entry => entry.itemId === other.id);
						other.loading = null;
						this.renderRow(other);
					});
					this.updateCurrent();
				},
				error => {
					batch.forEach(other => (other.loading = null));
					throw error;
				}
			);
			batch.forEach(other => {
				other.loading = request.then(() => other.entries || []);
				other.loading.catch(() => {});
			});
		}
		return item.loading;
	}

	// /scores; for 'top' / 'all' an item with picked difficulties gets its map's boards: the server's entry where it
	// returned that board, else the page's own.
	async remoteEntries(batch) {
		const mode = difficultyMode(this.settings);
		const params = new URLSearchParams({
			itemIds: batch.map(other => other.id).join(','),
			pick: this.settings.get('playlistPick'),
			allDifficulties: mode === 'all',
		});
		const served = await api(`${this.readPath()}/scores?${params}`);
		if (mode === 'playlist') return served;
		const picked = batch.filter(item => item.hash && (item.difficulties || []).length);
		if (!picked.length) return served;
		const playerId = await this.scorePlayer();
		const out = served.filter(entry => !picked.some(item => item.id === entry.itemId));
		await Promise.all(
			picked.map(async item => {
				const own = served.filter(entry => entry.itemId === item.id);
				const data = await mapBoards(item.hash);
				if (!data || !(data.leaderboards || []).length) {
					out.push(...own);
					return;
				}
				for (const board of modeBoards(data.leaderboards, [], mode)) {
					const entry = own.find(e => sameBoard(e, board));
					out.push(entry || (await this.boardEntry(item, data, board, playerId)));
				}
			})
		);
		// the items in the playlist's order, each item's entries in their play order
		const position = new Map(batch.map((item, i) => [item.id, i]));
		return out.map((entry, i) => [entry, i]).sort((a, b) => position.get(a[0].itemId) - position.get(b[0].itemId) || a[1] - b[1]).map(([entry]) => entry);
	}

	// "My score": the logged-in player (logged out: a 400, as the API answers /scores?pick=player); null for other picks.
	async scorePlayer() {
		if (this.settings.get('playlistPick') !== 'player') return null;
		const playerId = await loginId();
		if (!playerId) throw Object.assign(new Error('Not logged in'), {status: 400});
		return playerId;
	}

	// An entry the page scores itself: board `l` of the item's map (`data`: its leaderboards).
	async boardEntry(item, data, l, playerId) {
		const song = data.song || {};
		const d = l.difficulty;
		let score;
		if (playerId) {
			score = await api(`/score/general/${playerId}/${item.hash}/${d.difficultyName}/${d.modeName}`).then(s => (s && s.playerId ? s : null), () => null);
		} else {
			const board = await api(`/leaderboard/${l.id}?page=1&count=${LOCAL_SCORES}`).catch(() => null);
			score = board && pickScore(board.scores || [], this.settings.get('playlistPick'));
		}
		return {
			itemId: item.id,
			difficulty: d.difficultyName,
			mode: d.modeName,
			scoreId: score ? score.id : null,
			replayType: 'score',
			accuracy: score && score.accuracy,
			pp: score && score.pp,
			player: score && score.player ? {name: score.player.name, avatar: score.player.avatar} : null,
			leaderboard: {songName: song.name, subName: song.subName, author: song.author, mapper: song.mapper, coverImage: song.coverImage, difficultyName: d.difficultyName, modeName: d.modeName, stars: d.stars},
		};
	}

	async localEntries(batch) {
		const mode = difficultyMode(this.settings);
		const playerId = await this.scorePlayer();
		const out = [];
		await Promise.all(
			batch.map(async item => {
				const data = await mapBoards(item.hash);
				if (!data) {
					out.push({itemId: item.id, hidden: true});
					return;
				}
				for (const l of modeBoards(data.leaderboards || [], item.difficulties || [], mode)) out.push(await this.boardEntry(item, data, l, playerId));
			})
		);
		return out;
	}

	prefetch() {
		const next = this.isMapPlaylist() && this.currentIndex >= 0 && this.items[this.currentIndex + 1];
		if (next) this.loadEntries(next).catch(() => {});
	}

	onPickSettingsChanged() {
		const pickSettings = this.currentPickSettings();
		if (pickSettings === this.pickSettings) return;
		this.pickSettings = pickSettings;
		if (!this.isMapPlaylist()) return;
		this.navigationId++;
		this.items.forEach(item => {
			item.entries = undefined;
			item.loading = null;
		});
		this.render();
		const current = this.items[this.currentIndex];
		if (current) this.loadEntries(current).catch(() => {});
	}

	findItem(source) {
		if (source.playlistItemId) {
			const item = this.items.find(item => item.id === source.playlistItemId);
			if (item) return item;
		}
		if (this.isMapPlaylist()) return null;
		if (source.scoreId) return this.items.find(item => !item.hidden && String(item.scoreId) === String(source.scoreId));
		if (source.link) return this.items.find(item => !item.hidden && !item.scoreId && item.replay === source.link);
		return null;
	}

	// A shared map playlist link has only the score id, so its map is found by the replay's hash.
	matchMapItem(hash) {
		this.hash = hash;
		const source = this.actions.source();
		if (!this.active || !this.isMapPlaylist() || this.currentId != null || !hash || !source || source.playlistId !== this.playlistId) return;
		const h = hash.toLowerCase().replace('custom_level_', '');
		const item = this.items.find(item => item.hash && item.hash.toLowerCase() === h);
		if (!item) return;
		this.setCurrent(item);
		this.updateCurrent(true);
		this.loadEntries(item).then(
			entries => {
				const entry = entries.find(entry => String(entry.scoreId) === String(source.scoreId));
				if (entry && this.currentId === item.id) {
					this.currentEntry = entryKey(entry);
					this.renderRow(item);
					this.updateCurrent();
				}
			},
			() => {}
		);
	}

	// The playing entry's replay as the playlist API names it, null when none.
	currentReplay() {
		const item = this.active && this.items.find(item => item.id === this.currentId);
		const entry = item && (this.entriesOf(item) || []).find(entry => entryKey(entry) === this.currentEntry);
		return entry && entry.replayId ? {replayType: entry.replayType, id: entry.replayId} : null;
	}

	setCurrent(item, entry) {
		this.currentId = item ? item.id : null;
		this.currentEntry = entry || null;
		this.currentIndex = item ? this.items.indexOf(item) : -1;
	}

	nextIndex(direction) {
		const index = this.items.findIndex(item => item.id === this.currentId);
		if (index >= 0) return index + direction;
		return direction > 0 ? Math.max(this.currentIndex, 0) : this.currentIndex - 1;
	}

	stepWithinItem(direction) {
		const item = this.items.find(item => item.id === this.currentId);
		const entries = item && this.entriesOf(item);
		const position = entries ? entries.findIndex(entry => entryKey(entry) === this.currentEntry) : -1;
		if (position < 0) return null;
		for (let i = position + direction; i >= 0 && i < entries.length; i += direction) {
			if (isPlayable(entries[i])) return {item, entry: entries[i]};
		}
		return null;
	}

	hasNeighbor(direction) {
		if (this.stepWithinItem(direction)) return true;
		for (let i = this.nextIndex(direction); i >= 0 && i < this.items.length; i += direction) {
			const entries = this.entriesOf(this.items[i]);
			if (!entries || entries.some(isPlayable)) return true;
		}
		return false;
	}

	async find(direction, navigate = true) {
		const withinItem = this.stepWithinItem(direction);
		if (withinItem) return withinItem;
		const navigationId = navigate ? ++this.navigationId : this.navigationId;
		let skipped = 0;
		for (let i = this.nextIndex(direction); i >= 0 && i < this.items.length && skipped < MAX_SKIPPED_MAPS; i += direction) {
			const item = this.items[i];
			const entries = (await this.loadEntries(item)).filter(isPlayable);
			if (navigationId !== this.navigationId) return null;
			if (entries.length) return {item, entry: direction > 0 ? entries[0] : entries[entries.length - 1]};
			skipped++;
		}
		return null;
	}

	async go(direction, options) {
		try {
			const target = await this.find(direction);
			if (target) {
				this.playItem(target.item, target.entry, options);
				return true;
			}
		} catch (error) {
			const ownScores = error.status === 400 && this.settings.get('playlistPick') === 'player';
			this.flash(ownScores ? 'Log in on BeatLeader to watch your own scores.' : "Couldn't load the scores for this map.", true);
		}
		return false;
	}

	// the song started: the next entry's score is fetched ahead
	async prefetchNext() {
		const current = `${this.currentId}/${this.currentEntry}`;
		if (!this.active || !this.playlist || this.prefetchedAfter === current) return;
		this.prefetchedAfter = current;
		const target = await this.find(1, false).catch(() => null);
		if (target && target.entry.scoreId && this.prefetchedAfter === current) this.actions.prefetch(target.entry.scoreId);
	}

	async prefetchEntry(item, key) {
		if (item.hidden || (!key && item.id === this.currentId)) return;
		const entries = await this.loadEntries(item).catch(() => []);
		const entry = key ? entries.find(entry => entryKey(entry) === key) : entries.find(isPlayable);
		if (entry && isPlayable(entry) && entry.scoreId) this.actions.prefetch(entry.scoreId);
	}

	next(options) {
		return this.active && this.playlist ? this.go(1, options) : Promise.resolve(false);
	}

	previous() {
		return this.active && this.playlist ? this.go(-1) : Promise.resolve(false);
	}

	playFirst(item) {
		this.loadEntries(item).then(
			entries => {
				const entry = entries.find(isPlayable);
				if (entry) this.playItem(item, entry);
				else this.flash('There is no score to watch on this map.', true);
			},
			() => this.flash("Couldn't load the scores for this map.", true)
		);
	}

	playItem(item, entry, {auto = false, replaceUrl = false} = {}) {
		this.navigationId++;
		const source = entry.scoreId ? {scoreId: String(entry.scoreId)} : {link: entry.replay};
		this.actions.openReplay({...source, playlistId: this.playlistId, playlistItemId: item.id, playlistEntry: entryKey(entry) || undefined}, {replaceUrl, auto});
		this.autoplaying = auto;
	}

	// The playlist follows the opened replay (another playlist's opens it, none closes the panel).
	onReplayUnload(source) {
		this.stopCountdown();
		clearTimeout(this.skipTimeout);
		this.autoplaying = false;
		this.hash = null;
		if (!source.playlistId) {
			this.setActive(false);
		} else if (source.playlistId !== this.playlistId) {
			if (source.playlistId !== LOCAL_ID) this.open(source.playlistId);
		} else {
			this.setActive(true);
			if (this.playlist) {
				const previous = this.items.find(item => item.id === this.currentId);
				const item = this.findItem(source);
				this.setCurrent(item, item && source.playlistEntry);
				if (this.isMapPlaylist()) [previous, item].forEach(changed => changed && this.renderRow(changed));
				this.updateCurrent(true);
				this.prefetch();
			}
		}
	}

	loaded() {
		this.autoplayFailures = 0;
	}

	onLoadFailed() {
		const item = this.active && this.items.find(item => item.id === this.currentId);
		if (!item) return;
		item.failed = true;
		this.updateCurrent();
		if (this.autoplaying && this.settings.get('playlistAutoplay') && this.autoplayFailures < MAX_AUTOPLAY_FAILURES) {
			this.autoplayFailures++;
			this.skipTimeout = setTimeout(() => this.next({auto: true}), 2000);
		}
	}

	// The replay finished: the next entry in AUTOPLAY_DELAY seconds unless the replay leaves its end.
	startCountdown() {
		if (!this.active || this.countdown || !this.settings.get('playlistAutoplay') || !this.hasNeighbor(1)) return;
		let seconds = AUTOPLAY_DELAY;
		const tick = () => {
			if (!this.actions.finished()) {
				this.stopCountdown();
			} else if (seconds === 0) {
				this.stopCountdown();
				this.next({auto: true});
			} else {
				this.countdownText.textContent = `Next in ${seconds--}s`;
			}
		};
		this.countdown = setInterval(tick, 1000);
		this.panel.classList.add('countingDown');
		tick();
	}

	stopCountdown() {
		clearInterval(this.countdown);
		this.countdown = null;
		this.panel.classList.remove('countingDown');
	}

	setStatus(text, isError, link) {
		clearTimeout(this.statusTimeout);
		this.statusEl.textContent = text;
		this.statusEl.classList.toggle('error', !!isError);
		if (link) {
			const anchor = element('a', '', link.text);
			anchor.href = link.href;
			anchor.target = '_blank';
			this.statusEl.append(' ', anchor);
		}
	}

	flash(text, isError, link) {
		this.setStatus(text, isError, link);
		this.statusTimeout = setTimeout(() => this.setStatus(''), link ? 15000 : 6000);
	}

	syncVote() {
		const summary = this.playlist && this.playlist.vote;
		if (!isVoteRunning(summary)) this.closeVote();
		else if (this.vote && this.vote.id === summary.id) this.renderVote();
		else if (this.loadingVoteId !== summary.id) this.loadVote(summary.id);
	}

	votePath(voteId, action = '') {
		const guid = this.isGuid() ? '?guid=' + encodeURIComponent(this.playlistId.toLowerCase()) : '';
		return `/v2/playlist/${this.playlist.id}/votes/${voteId}${action}${guid}`;
	}

	async loadVote(voteId) {
		this.closeVote();
		this.loadingVoteId = voteId;
		try {
			const [vote, loggedIn] = await Promise.all([api(this.votePath(voteId)), checkLogin()]);
			if (this.loadingVoteId !== voteId) return;
			this.isLoggedIn = loggedIn;
			this.applyVote(vote, true);
			this.votePolledAt = Date.now();
			this.voteTimer = setInterval(() => this.voteTick(), 1000);
		} catch (error) {
			if (this.loadingVoteId === voteId) this.flash("Couldn't load the vote.", true);
		}
		if (this.loadingVoteId === voteId) this.loadingVoteId = null;
	}

	applyVote(vote, resetPicks) {
		this.vote = vote;
		this.voteOptions = new Map(vote.options.map(option => [option.itemId, option]));
		if (resetPicks) this.votePicks = new Set(vote.myChoices || []);
		this.renderVote();
	}

	closeVote() {
		clearInterval(this.voteTimer);
		this.voteTimer = null;
		this.loadingVoteId = null;
		if (this.vote) {
			this.vote = null;
			this.renderVote();
		}
	}

	voteTick() {
		if (!isVoteRunning(this.vote)) {
			this.closeVote();
			this.reload();
			return;
		}
		const time = $('playlistVoteTime');
		if (time && this.vote.endsAt) time.textContent = 'Ends in ' + timeLeft(this.vote.endsAt);
		// the tally and the viewer's choices again while the panel shows
		if (this.active && !document.hidden && Date.now() - this.votePolledAt > VOTE_POLL_INTERVAL) {
			this.votePolledAt = Date.now();
			const voteId = this.vote.id;
			api(this.votePath(voteId)).then(
				vote => this.vote && this.vote.id === voteId && this.applyVote(vote, false),
				() => {}
			);
		}
	}

	hasVoted() {
		return !!this.vote.myChoices && this.vote.myChoices.length > 0;
	}

	canPick() {
		return !!this.vote && this.isLoggedIn && isVoteRunning(this.vote) && (!this.hasVoted() || this.vote.allowChange);
	}

	togglePick(optionId) {
		if (!this.canPick() || this.voteBusy) return;
		const picks = this.votePicks;
		if (picks.has(optionId)) {
			picks.delete(optionId);
		} else if (this.vote.maxChoices === 1) {
			picks.clear();
			picks.add(optionId);
		} else if (picks.size < this.vote.maxChoices) {
			picks.add(optionId);
		}
		this.renderVote();
	}

	// The ballot: the picks (none takes the vote back).
	async submitBallot(optionIds) {
		const voted = this.hasVoted();
		const voteId = this.vote.id;
		this.voteBusy = true;
		this.renderVote();
		try {
			const vote = await api(this.votePath(voteId, '/ballot'), {method: 'PUT', body: {optionIds}});
			if (this.vote && this.vote.id === voteId) {
				this.applyVote(vote, true);
				this.flash(optionIds.length ? (voted ? 'Vote changed.' : 'Vote counted.') : 'Vote taken back.');
			}
		} catch (error) {
			this.flash(error.status === 401 ? 'Log in on BeatLeader to vote.' : errorText(error, "Couldn't send the vote."), true);
		}
		this.voteBusy = false;
		this.renderVote();
	}

	async endVote() {
		try {
			await api(this.votePath(this.vote.id, '/end'), {method: 'POST'});
			this.flash('Vote ended. Its results are on the playlist page.');
			this.closeVote();
			this.reload();
		} catch (error) {
			this.flash(errorText(error, "Couldn't end the vote."), true);
		}
	}

	renderVote() {
		const box = $('playlistVote');
		const vote = this.vote;
		box.replaceChildren();
		const itemsById = new Map(this.items.map(item => [item.id, item]));
		this.itemsEl.querySelectorAll('.playlistItem').forEach(row => this.renderVoteParts(row, itemsById.get(Number(row.dataset.id))));
		if (!vote) return;
		const noun = this.isMapPlaylist() ? 'maps' : 'replays';
		const head = element('div', 'playlistVoteHead');
		head.append(iconNode('square-poll-vertical'), element('b', '', vote.question || `Vote for your favorite ${noun}`));
		box.append(head);
		const meta = element('div', 'playlistVoteMeta');
		const time = element('span', '', vote.endsAt ? 'Ends in ' + timeLeft(vote.endsAt) : 'No time limit');
		time.id = 'playlistVoteTime';
		if (vote.endsAt) time.title = 'Ends ' + new Date(vote.endsAt * 1000).toLocaleString();
		meta.append(time, element('span', '', vote.maxChoices === 1 ? 'One pick' : `Up to ${vote.maxChoices} picks`), element('span', '', plural(vote.voterCount, 'voter')));
		if (!vote.allowChange) meta.append(element('span', '', 'Votes are final'));
		box.append(meta);
		const actions = element('div', 'playlistVoteActions');
		const voted = this.hasVoted();
		if (!this.isLoggedIn) {
			actions.append(element('span', '', 'Log in on BeatLeader to vote.'));
		} else if (this.canPick()) {
			const picks = [...this.votePicks];
			const myChoices = vote.myChoices || [];
			const changed = picks.length !== myChoices.length || picks.some(id => !myChoices.includes(id));
			const count = vote.maxChoices > 1 ? ` (${picks.length}/${vote.maxChoices})` : '';
			const submit = element('button', 'playlistButton', voted ? 'Change vote' : 'Submit vote' + count);
			submit.disabled = this.voteBusy || !changed || !picks.length;
			submit.addEventListener('click', () => this.submitBallot(picks));
			actions.append(submit);
			if (voted) {
				const takeBack = element('button', 'playlistVoteLink', 'Take back my vote');
				takeBack.disabled = this.voteBusy;
				takeBack.addEventListener('click', () => this.submitBallot([]));
				actions.append(takeBack);
			} else {
				actions.append(element('span', '', `Pick ${vote.maxChoices === 1 ? 'one' : `up to ${vote.maxChoices}`} below.`));
			}
		} else if (voted) {
			actions.append(element('span', '', 'Your vote is in.'));
		}
		if (this.playlist.role === 'owner') {
			const confirm = element('button', 'playlistVoteLink danger', 'End vote');
			confirm.addEventListener('click', () => this.endVote());
			const keep = element('button', 'playlistVoteLink', 'Keep it');
			keep.addEventListener('click', () => this.renderVote());
			const end = element('button', 'playlistVoteLink danger', 'End vote');
			end.title = 'End the vote now, its results stay';
			end.addEventListener('click', () => end.replaceWith(element('span', '', 'End it now?'), confirm, keep));
			actions.append(end);
		}
		if (actions.children.length) box.append(actions);
		const notes = [];
		if (!vote.resultsVisible && VOTE_RESULTS_NOTES[vote.results]) notes.push(VOTE_RESULTS_NOTES[vote.results]);
		if (this.canEdit()) notes.push(`The ${noun} can't change while the vote runs.`);
		if (notes.length) box.append(element('div', 'playlistVoteNote', notes.join(' ')));
	}

	renderVoteParts(row, item) {
		row.querySelectorAll('.playlistVotePick, .playlistVoteTally').forEach(part => part.remove());
		const vote = this.vote;
		const option = vote && item && this.voteOptions.get(item.id);
		if (!option) return;
		if (this.isLoggedIn && isVoteRunning(vote)) {
			const picked = this.votePicks.has(option.id);
			const single = vote.maxChoices === 1;
			const full = !single && this.votePicks.size >= vote.maxChoices;
			const canPick = this.canPick();
			const pick = element('button', 'playlistVotePick');
			pick.type = 'button';
			pick.dataset.option = option.id;
			pick.classList.toggle('single', single);
			pick.classList.toggle('on', picked);
			pick.classList.toggle('ghost', !canPick && !picked);
			pick.disabled = !canPick || (full && !picked);
			if (picked) pick.append(iconNode('check'));
			pick.title = !canPick ? (picked ? 'Your pick' : '') : picked ? 'Unpick' : full ? `You picked ${vote.maxChoices} already` : 'Pick';
			row.insertBefore(pick, row.querySelector('.playlistItemCover'));
		}
		if (vote.resultsVisible && option.votes != null) {
			const percent = vote.voterCount > 0 ? Math.round((option.votes / vote.voterCount) * 100) : 0;
			const tally = element('span', 'playlistVoteTally');
			tally.title = `${plural(option.votes, 'vote')}, ${percent}% of voters`;
			const bar = element('span', 'playlistVoteBar');
			const fill = element('span');
			fill.style.width = percent + '%';
			bar.append(fill);
			tally.append(bar, element('b', '', String(option.votes)), element('span', '', percent + '%'));
			row.querySelector('.playlistItemInfo').append(tally);
		}
	}

	render() {
		this.noteEditor = null;
		this.panel.classList.toggle('loaded', !!this.playlist);
		this.panel.classList.toggle('mapPlaylist', this.isMapPlaylist());
		this.panel.classList.toggle('editable', this.canEdit());
		if (!this.playlist) {
			this.itemsEl.replaceChildren();
			return;
		}
		this.renderHeader();
		const limit = Math.max(this.renderLimit, this.currentIndex + 50);
		const rows = this.items.slice(0, limit).map((item, index) => this.renderItem(item, index));
		if (this.items.length > limit) {
			const more = element('button', 'playlistMore', `Show more (${this.items.length - limit} left)`);
			more.addEventListener('click', () => {
				this.renderLimit = limit + RENDER_STEP;
				this.render();
			});
			rows.push(more);
		}
		this.itemsEl.replaceChildren(...rows);
		this.updateCurrent();
		this.syncVote();
	}

	renderRow(item) {
		const row = this.itemsEl.querySelector(`.playlistItem[data-id="${item.id}"]`);
		if (row && !(this.noteEditor && row.contains(this.noteEditor))) row.replaceWith(this.renderItem(item, this.items.indexOf(item)));
	}

	renderHeader() {
		const playlist = this.playlist;
		const isOwner = playlist.role === 'owner';
		$('playlistCover').src = playlistCover(playlist);
		$('playlistCoverInput').disabled = !this.canEdit();
		const title = $('playlistTitle');
		title.textContent = playlist.title;
		title.title = playlist.title;
		if (playlist.local) title.removeAttribute('href');
		else title.href = `${websiteUrl()}/playlist/${this.isGuid() ? this.playlistId : playlist.id}`;
		const owner = $('playlistOwner');
		owner.style.display = playlist.owner || playlist.author ? '' : 'none';
		if (playlist.owner) {
			owner.href = `${websiteUrl()}/u/${playlist.owner.alias || playlist.owner.id}`;
			$('playlistOwnerAvatar').style.display = '';
			$('playlistOwnerAvatar').src = playlist.owner.avatar;
			$('playlistOwnerName').textContent = playlist.owner.name;
		} else {
			owner.removeAttribute('href');
			$('playlistOwnerAvatar').style.display = 'none';
			$('playlistOwnerName').textContent = playlist.author || '';
		}
		const visibility = $('playlistVisibility');
		visibility.replaceChildren(iconNode(playlist.local ? 'folder-open' : playlist.isPublic ? 'globe' : 'lock'), ' ' + (playlist.local ? 'Local file' : playlist.isPublic ? 'Public' : 'Private'));
		visibility.classList.toggle('public', !!playlist.isPublic);
		visibility.disabled = !isOwner;
		visibility.title = isOwner ? (playlist.isPublic ? 'Make private' : 'Make public') : '';
		$('playlistRole').style.display = playlist.role === 'editor' ? '' : 'none';
		$('playlistCopy').style.display = this.isLoggedIn && !playlist.local ? '' : 'none';
		$('playlistDescription').textContent = playlist.description || '';
	}

	renderItem(item, index) {
		const editable = this.canEditItems();
		const row = element('div', 'playlistItem');
		row.dataset.id = item.id;
		row.draggable = editable;
		const position = element('span', 'playlistItemPosition');
		position.append(element('span', 'playlistItemNumber', String(index + 1)));
		if (editable) {
			position.classList.add('draggable');
			position.append(iconNode('grip-vertical'));
		}
		row.append(position);
		const info = element('div', 'playlistItemInfo');
		if (this.isMapPlaylist()) {
			this.renderMapItem(item, row, info);
		} else if (item.hidden) {
			row.classList.add('unavailable');
			row.append(cover(null, 'eye-slash'));
			info.append(element('span', 'playlistItemSong', 'This replay is private or was deleted'));
		} else {
			const leaderboard = item.leaderboard;
			row.append(cover(leaderboard.coverImage, 'music'));
			// a .bsorlist's own items have no song author
			row.title = item.fromFile ? `${leaderboard.songName}, mapped by ${leaderboard.mapper}` : `${leaderboard.songName} by ${leaderboard.author}, mapped by ${leaderboard.mapper}`;
			info.append(element('span', 'playlistItemSong', leaderboard.songName));
			const map = element('span', 'playlistItemMap');
			map.append(difficultyBadge(leaderboard.difficultyName, leaderboard.modeName));
			if (leaderboard.stars) map.append(element('span', 'playlistItemStars', `★${leaderboard.stars.toFixed(2)}`));
			map.append(element('span', 'playlistItemMapper', leaderboard.mapper));
			info.append(map, this.renderScore(item));
		}
		if (item.description) info.append(element('span', 'playlistItemNote', item.description));
		row.append(info);
		this.renderVoteParts(row, item);
		if (editable) {
			const actions = element('span', 'playlistItemActions');
			const editNote = iconButton('pen', 'Edit note');
			editNote.addEventListener('click', () => this.editNote(item));
			const remove = iconButton('trash-can', 'Remove from playlist');
			remove.addEventListener('click', () => this.removeItem(item));
			actions.append(editNote, remove);
			row.append(actions);
		}
		return row;
	}

	// An item's note edited in place (Ctrl+Enter saves, Escape cancels).
	editNote(item) {
		if (this.noteEditor) this.render();
		const row = this.itemsEl.querySelector(`.playlistItem[data-id="${item.id}"]`);
		const info = row.querySelector('.playlistItemInfo');
		const form = element('form', 'playlistNoteForm');
		const textarea = element('textarea', 'playlistField');
		textarea.maxLength = 500;
		textarea.rows = 3;
		textarea.placeholder = 'A note shown with this replay';
		textarea.value = item.description || '';
		const cancel = iconButton('xmark', 'Cancel');
		const save = iconButton('check', 'Save (Ctrl+Enter)');
		save.type = 'submit';
		const buttons = element('span', 'playlistFormButtons');
		buttons.append(save, cancel);
		form.append(textarea, buttons);
		form.addEventListener('submit', e => {
			e.preventDefault();
			this.saveNote(item, textarea.value.trim());
		});
		cancel.addEventListener('click', () => this.render());
		textarea.addEventListener('keydown', e => {
			if (e.key === 'Escape') this.render();
			else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) form.requestSubmit();
		});
		const note = info.querySelector('.playlistItemNote');
		if (note) note.remove();
		info.append(form);
		row.draggable = false;
		this.noteEditor = form;
		textarea.focus();
	}

	renderMapItem(item, row, info) {
		const entries = item.entries;
		const isCurrent = item.id === this.currentId;
		const shown = entries && (entries.find(entry => isCurrent && entryKey(entry) === this.currentEntry) || entries.find(isPlayable));
		const leaderboard = (shown || (entries || []).find(entry => entry.leaderboard) || {}).leaderboard;
		const coverUrl = leaderboard ? leaderboard.coverImage : item.hash && `https://cdn.beatsaver.com/${item.hash.toLowerCase()}.jpg`;
		row.append(cover(coverUrl, 'music'));
		info.append(element('span', 'playlistItemSong', item.songName || (leaderboard && leaderboard.songName) || item.hash || item.key));
		const map = element('span', 'playlistItemMap');
		if (entries) {
			entries.forEach(entry => {
				if (!entry.difficulty) return;
				const badge = difficultyBadge(entry.difficulty || '?', entry.mode);
				badge.dataset.entry = entryKey(entry);
				badge.classList.toggle('empty', !isPlayable(entry));
				badge.classList.toggle('current', isCurrent && entryKey(entry) === this.currentEntry);
				badge.title = isPlayable(entry) ? 'Watch this difficulty' : 'No score to watch';
				map.append(badge);
			});
		} else {
			(item.difficulties || []).forEach(difficulty => {
				const name = difficulty.name.charAt(0).toUpperCase() + difficulty.name.slice(1);
				map.append(difficultyBadge(name, difficulty.characteristic));
			});
		}
		map.append(element('span', 'playlistItemMapper', item.levelAuthorName || (leaderboard && leaderboard.mapper) || ''));
		info.append(map);
		if (shown) {
			info.append(this.renderScore(shown));
		} else if (entries) {
			row.classList.add('unavailable');
			const reason = entries.some(entry => !entry.hidden) ? 'No score to watch' : 'This map is not on BeatLeader';
			info.append(element('span', 'playlistItemPlayer', reason));
		}
	}

	renderScore(entry) {
		const player = element('span', 'playlistItemPlayer');
		// a .bsorlist's own items have no avatar
		if (entry.player) player.append(...(entry.fromFile ? [] : [image('playlistItemAvatar', entry.player.avatar)]), element('span', 'playlistItemPlayerName', entry.player.name));
		if (entry.replayType === 'attempt') player.append(element('span', 'playlistItemEndType', END_TYPES[entry.endType] || 'Attempt'));
		const stats = element('span', 'playlistItemStats');
		if (entry.accuracy) stats.append(element('span', '', (entry.accuracy * 100).toFixed(2) + '%'));
		if (entry.pp) stats.append(element('span', 'playlistItemPp', entry.pp.toFixed(2) + 'pp'));
		player.append(stats);
		return player;
	}

	scrollToRow(row) {
		const list = this.itemsEl;
		if (row.offsetTop < list.scrollTop) list.scrollTop = row.offsetTop;
		else if (row.offsetTop + row.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = row.offsetTop + row.offsetHeight - list.clientHeight;
	}

	updateCurrent(scroll) {
		const index = this.items.findIndex(item => item.id === this.currentId);
		if (index >= 0) this.currentIndex = index;
		if (index >= this.itemsEl.querySelectorAll('.playlistItem').length) this.render();
		const itemsById = new Map(this.items.map(item => [item.id, item]));
		for (const row of this.itemsEl.querySelectorAll('.playlistItem')) {
			const item = itemsById.get(Number(row.dataset.id));
			const isCurrent = !!item && item.id === this.currentId;
			row.classList.toggle('current', isCurrent);
			row.classList.toggle('failed', !!item && !!item.failed);
			if (isCurrent && scroll) this.scrollToRow(row);
		}
		const count = this.items.length;
		this.positionEl.textContent = index >= 0 ? `${index + 1} / ${count}` : plural(count, this.isMapPlaylist() ? 'map' : 'replay');
		const previous = !this.hasNeighbor(-1);
		const next = !this.hasNeighbor(1);
		$('playlistPrevious').disabled = $('barPrevious').disabled = previous;
		$('playlistNext').disabled = $('barNext').disabled = next;
	}
}

// The context menu's "Add to playlist" (logged in, a BeatLeader replay playing): the replay into or out of the replay
// playlists the viewer owns or edits (none with a running vote), with a note, or into a new playlist.
class PlaylistPicker {
	constructor(panel, actions) {
		this.panel = panel;
		this.actions = actions;
		this.loggedIn = false;
		checkLogin().then(loggedIn => (this.loggedIn = loggedIn));

		this.overlay = $('playlistPicker');
		this.list = $('playlistPickerList');
		this.note = $('playlistPickerNote');
		this.noteHint = $('playlistPickerNoteHint');
		this.status = $('playlistPickerStatus');
		this.createForm = $('playlistPickerCreate');

		// a capture listener: the item shows before the menu is measured and placed
		const menuItem = $('addToPlaylist');
		menuItem.style.display = 'none';
		document.addEventListener('contextmenu', () => (menuItem.style.display = this.loggedIn && this.currentReplay() ? '' : 'none'), true);
		menuItem.addEventListener('click', () => {
			$('ctxMenu').classList.remove('open');
			this.open();
		});

		$('playlistPickerClose').addEventListener('click', () => this.close());
		this.overlay.addEventListener('click', e => {
			if (e.target === this.overlay) this.close();
		});
		// the page's hotkeys stay off while the dialog is open
		document.addEventListener(
			'keydown',
			e => {
				if (!this.overlay.classList.contains('open')) return;
				if (e.key === 'Escape') this.close();
				e.stopPropagation();
			},
			true
		);

		this.note.addEventListener('input', () => {
			this.noteHint.textContent = this.noteHintText(false);
			clearTimeout(this.noteTimer);
			this.noteTimer = setTimeout(() => this.saveNote(), NOTE_SAVE_DELAY);
		});
		this.note.addEventListener('blur', () => this.flushNote());

		$('playlistPickerNew').addEventListener('click', () => {
			this.createForm.classList.add('open');
			$('playlistPickerTitle').focus();
		});
		this.createForm.addEventListener('submit', e => {
			e.preventDefault();
			this.create($('playlistPickerTitle').value.trim());
		});
	}

	// The playlist entry playing, else the score playing (a replay link or local file has none).
	currentReplay() {
		const fromPlaylist = this.panel.currentReplay();
		const source = this.actions.source();
		return fromPlaylist || (source && source.scoreId ? {replayType: 'score', id: Number(source.scoreId)} : null);
	}

	async open() {
		this.replay = this.currentReplay();
		if (!this.replay) return;
		this.playlists = null;
		this.note.value = '';
		this.note.placeholder = NOTE_PLACEHOLDER;
		this.noteHint.textContent = '';
		this.status.textContent = 'Loading your playlists...';
		this.createForm.classList.remove('open');
		this.overlay.classList.add('open');
		this.render();
		try {
			const playlists = await api('/v2/user/playlists');
			this.playlists = playlists.filter(playlist => playlist.type === 'replays' && (playlist.role === 'owner' || playlist.role === 'editor') && !isVoteRunning(playlist.vote));
			this.status.textContent = '';
			this.loadNote();
		} catch (error) {
			this.status.textContent = "Couldn't load your playlists.";
		}
		this.render();
	}

	close() {
		this.flushNote();
		this.overlay.classList.remove('open');
	}

	entryIn(playlist) {
		return playlist.items.find(item => item.replayType === this.replay.replayType && item.replayId === this.replay.id);
	}

	containing() {
		return (this.playlists || []).filter(playlist => this.entryIn(playlist));
	}

	loadNote() {
		const notes = [...new Set(this.containing().map(playlist => this.entryIn(playlist).description || ''))];
		this.note.value = notes.length === 1 ? notes[0] : '';
		if (notes.length > 1) this.note.placeholder = `Its notes differ between the ${notes.length} playlists that have it, type one to use everywhere`;
		this.noteHint.textContent = this.noteHintText(false);
	}

	noteHintText(saved) {
		const count = this.containing().length;
		if (!count) return '';
		const where = count === 1 ? 'the playlist' : `the ${count} playlists`;
		return saved ? `Saved to ${where} that have it.` : `Note changes save to ${where} that have it, and go with new adds.`;
	}

	flushNote() {
		if (this.noteTimer) this.saveNote();
	}

	async saveNote() {
		clearTimeout(this.noteTimer);
		this.noteTimer = null;
		const description = this.note.value.trim();
		const targets = this.containing().filter(playlist => (this.entryIn(playlist).description || '') !== description);
		if (!targets.length) return;
		try {
			await Promise.all(
				targets.map(playlist => {
					const entry = this.entryIn(playlist);
					entry.description = description;
					return api(`/v2/playlist/${playlist.id}/items/${entry.id}`, {method: 'PATCH', body: {description}});
				})
			);
			this.noteHint.textContent = this.noteHintText(true);
		} catch (error) {
			this.status.textContent = errorText(error, "Couldn't save the note.");
		}
		targets.forEach(playlist => this.refreshPanel(playlist));
	}

	async toggle(playlist) {
		this.busyId = playlist.id;
		this.status.textContent = '';
		this.render();
		const entry = this.entryIn(playlist);
		try {
			if (entry) {
				await api(`/v2/playlist/${playlist.id}/items/${entry.id}`, {method: 'DELETE'});
				playlist.items = playlist.items.filter(item => item !== entry);
			} else {
				const item = {...this.replay, description: this.note.value.trim() || undefined};
				const result = await api(`/v2/playlist/${playlist.id}/items`, {method: 'POST', body: [item]});
				playlist.items.push(result.items[0]);
			}
			this.refreshPanel(playlist);
		} catch (error) {
			this.status.textContent = errorText(error, "Couldn't change the playlist.");
		}
		this.busyId = null;
		this.noteHint.textContent = this.noteHintText(false);
		this.render();
	}

	async create(title) {
		if (!title) return;
		this.status.textContent = '';
		try {
			const item = {...this.replay, description: this.note.value.trim() || undefined};
			const playlist = await api('/v2/playlist?type=replays', {method: 'POST', body: {playlistTitle: title, replays: [item]}});
			this.playlists.unshift(playlist);
			this.createForm.classList.remove('open');
		} catch (error) {
			this.status.textContent = errorText(error, "Couldn't create the playlist.");
		}
		this.noteHint.textContent = this.noteHintText(false);
		this.render();
	}

	// the panel shows that playlist: reloaded with the change
	refreshPanel(playlist) {
		const panel = this.panel;
		if (panel.playlist && panel.playlist.id === playlist.id) panel.reload();
	}

	render() {
		if (!this.playlists) {
			this.list.replaceChildren();
			return;
		}
		if (!this.playlists.length) {
			this.list.replaceChildren(element('p', 'playlistPickerEmpty', 'No replay playlists you can edit yet.'));
			return;
		}
		this.list.replaceChildren(
			...this.playlists.map(playlist => {
				const isIn = !!this.entryIn(playlist);
				const row = element('button', 'playlistPickerRow');
				row.type = 'button';
				row.disabled = this.busyId === playlist.id;
				row.classList.toggle('in', isIn);
				row.title = isIn ? 'Remove the replay from this playlist' : 'Add the replay to this playlist';
				const text = element('span', 'playlistPickerText');
				const details = plural(playlist.items.length, 'replay') + (playlist.role === 'editor' ? ' · shared with you' : '');
				text.append(element('b', '', playlist.title), element('small', '', details));
				row.append(image('', playlistCover(playlist)), text, iconNode(isIn ? 'circle-check' : 'circle'));
				row.addEventListener('click', () => this.toggle(playlist));
				return row;
			})
		);
	}
}
