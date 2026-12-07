// The playlist panel (#playlistPanel) on BeatLeader's playlist API, every request with the login cookie: the head,
// previous / next, the autoplay countdown, votes, editing, the items. A .bplist without a BeatLeader sync URL plays
// each map's top BeatLeader score (or the logged-in player's own). Its state is the old module's; each of its renders
// computes the views the markup shows.
import {tick} from 'svelte';
import type {IconPaths} from '#lib/icons.ts';
import {bodyOf, createApi, statusOf, type Api, type Network} from './api.ts';
import {MapEntries} from './entries.ts';
import type {Edit, Entry, HeaderView, Item, Library, LocalRead, PlaylistData, Settings, Vote, VoteBoxView, VoteOptionView} from './library.ts';

const AUTOPLAY_DELAY = 5;
const MAX_AUTOPLAY_FAILURES = 3;
const MAX_SKIPPED_MAPS = 30;
const ENTRY_BATCH = 3;
const HOVER_PREFETCH_DELAY = 150;
const RENDER_STEP = 200;
const REFRESH_INTERVAL = 30000;
const VOTE_POLL_INTERVAL = 30000;
// a local .bplist without a BeatLeader sync URL: its id in sources (never in the URL)
export const LOCAL_ID = 'local';
const END_TYPES: Record<number, string> = {1: 'Clear', 2: 'Fail', 3: 'Restart', 4: 'Quit', 5: 'Practice'};

// {scoreId | link, playlistId, playlistItemId, playlistEntry}, the page's currentSource
export interface ReplaySource {
	scoreId?: string;
	link?: string;
	playlistId?: string;
	playlistItemId?: number;
	playlistEntry?: string;
	auto?: boolean;
}

// What the panel asks of the page (src/app/main.ts).
export interface PlaylistActions {
	openReplay(source: ReplaySource, options: {replaceUrl?: boolean; auto?: boolean}): void;
	openPlaylist(id: string): void;
	source(): ReplaySource | null;
	finished(): boolean;
	notify(text: string, icon: string): void;
	prefetch(scoreId: number | string): void;
}

// The page's modules the panel uses (src/app/net.ts, settings.ts, playlist-library.ts, shared/icons.json), from
// ./lazy.ts.
export interface PlaylistServices extends Network {
	icons: IconPaths;
	library: Library;
	settings: Settings;
	// the logged-in player's id, '' when logged out (one request per page)
	loginId(): Promise<string>;
}

interface Client {
	actions: PlaylistActions;
	services: PlaylistServices;
	api: Api;
	entries: MapEntries;
	website: string;
}

export interface StatusView {
	text: string;
	error: boolean;
	link: {text: string; href: string} | null;
}

export interface BadgeView {
	text: string;
	color: string | undefined;
	// a map entry's key (difficulty/mode): a chip that plays it
	entry?: string;
	empty?: boolean;
	current?: boolean;
	title?: string;
}

export interface ScoreView {
	player: {name: string; avatar: string | null} | null;
	endType: string | null;
	accuracy: string | null;
	pp: string | null;
}

export interface RowView {
	id: number;
	number: number;
	editable: boolean;
	unavailable: boolean;
	title: string | undefined;
	cover: string | null | undefined;
	coverIcon: string;
	song: string;
	map: {badges: BadgeView[]; stars: string | null; mapper: string} | null;
	score: ScoreView | null;
	reason: string | null;
	note: string | null;
}

export interface NavView {
	position: string;
	previous: boolean;
	next: boolean;
}

type Timer = ReturnType<typeof setTimeout>;

function plural(count: number, word: string): string {
	return `${count} ${word}${count === 1 ? '' : 's'}`;
}

function entryKey(entry: Entry): string | null {
	return entry.difficulty ? `${entry.difficulty}/${entry.mode}` : null;
}

function isPlayable(entry: Entry | undefined): boolean {
	return !!entry && !entry.hidden && !!(entry.scoreId || entry.replay);
}

function scoreView(entry: Entry): ScoreView {
	return {
		// a .bsorlist's own items have no avatar
		player: entry.player ? {name: entry.player.name as string, avatar: entry.fromFile ? null : entry.player.avatar || ''} : null,
		endType: entry.replayType === 'attempt' ? END_TYPES[entry.endType as number] || 'Attempt' : null,
		accuracy: entry.accuracy ? (entry.accuracy * 100).toFixed(2) + '%' : null,
		pp: entry.pp ? entry.pp.toFixed(2) + 'pp' : null,
	};
}

export class PlaylistPanel {
	// false on the server and until the island starts: the markup is the first paint's
	mounted = $state(false);
	collapsed = $state(false);
	hasPlaylist = $state(false);
	mapPlaylist = $state(false);
	editable = $state(false);
	editingInfo = $state(false);
	countingDown = $state(false);
	copying = $state(false);
	header = $state.raw<HeaderView | null>(null);
	nav = $state.raw<NavView>({position: '', previous: false, next: false});
	countdownText = $state('');
	status = $state.raw<StatusView>({text: '', error: false, link: null});
	rows = $state.raw<RowView[]>([]);
	more = $state.raw<{left: number; limit: number} | null>(null);
	currentRow = $state<number | null>(null);
	failedRows = $state.raw<ReadonlySet<number>>(new Set());
	noteEditing = $state<number | null>(null);
	dragging = $state<number | null>(null);
	dropMark = $state.raw<{id: number; after: boolean} | null>(null);
	voteBox = $state.raw<VoteBoxView | null>(null);
	voteTime = $state('');
	voteTimeTitle = $state<string>();
	voteParts = $state.raw<ReadonlyMap<number, VoteOptionView>>(new Map());
	endConfirming = $state(false);
	// the panel's setting inputs (their ids are the settings' keys): the store's values
	autoplay = $state(true);
	pick = $state('nomods');
	difficulties = $state('top');
	titleInput: HTMLInputElement | undefined;
	descriptionInput: HTMLTextAreaElement | undefined;
	itemsEl: HTMLElement | undefined;

	active = false;
	playlistId: string | null = null;
	playlist: PlaylistData | null = null;
	items: Item[] = [];
	currentId: number | null = null;
	currentEntry: string | null = null;
	currentIndex = -1;
	isLoggedIn = false;
	hash: string | null = null;
	readonly #client: Client | null;
	#fetchId = 0;
	#navigationId = 0;
	// edits run in order
	#mutations: Promise<unknown> = Promise.resolve();
	#autoplayFailures = 0;
	#autoplaying = false;
	#renderLimit = RENDER_STEP;
	#pickSettings = '';
	#loadedAt = 0;
	#prefetchedAfter: string | null = null;
	#countdown: ReturnType<typeof setInterval> | null = null;
	#skipTimeout: Timer | undefined;
	#statusTimeout: Timer | undefined;
	#vote: Vote | null = null;
	#votePicks: number[] = [];
	#voteBusy = false;
	#loadingVoteId: number | null = null;
	#voteTimer: ReturnType<typeof setInterval> | null = null;
	#votePolledAt = 0;

	constructor(actions: PlaylistActions | null = null, services: PlaylistServices | null = null) {
		if (!actions || !services) {
			this.#client = null;
			return;
		}
		const api = createApi(services);
		const entries = new MapEntries({api, library: services.library, settings: services.settings, loginId: () => services.loginId()});
		this.#client = {actions, services, api, entries, website: services.library.websiteUrl(location.host)};
	}

	// The browser's state over the first paint's: the collapsed setting; #playlistPanel's classes and the replay bar's
	// previous / next follow the panel's; the settings, tab and login listeners.
	start(host: HTMLElement, bar: {previous: HTMLButtonElement; next: HTMLButtonElement}) {
		const {services} = this.#use();
		this.collapsed = !!services.settings.get('playlistCollapsed');
		this.#readOptions();
		this.#pickSettings = this.#currentPickSettings();
		this.mounted = true;
		$effect.root(() => {
			$effect(() => {
				const classes = {collapsed: this.collapsed, loaded: this.hasPlaylist, mapPlaylist: this.mapPlaylist, editable: this.editable, editingInfo: this.editingInfo, countingDown: this.countingDown};
				for (const [name, on] of Object.entries(classes)) host.classList.toggle(name, on);
			});
			$effect(() => {
				bar.previous.disabled = this.nav.previous;
				bar.next.disabled = this.nav.next;
			});
		});
		// keeps focus in text fields, so typing doesn't trigger hotkeys and Space doesn't re-press buttons
		host.addEventListener('mousedown', e => {
			if ((e.target as Element).closest('button, .playlistToggleLabel')) e.preventDefault();
		});
		host.addEventListener('keydown', e => {
			if ((e.target as Element).closest('textarea, select, input:not([type=checkbox])')) e.stopPropagation();
		});
		services.settings.onChange((_, key) => {
			if (key === null || /^playlist(Autoplay|Pick|Difficulties)$/.test(key)) this.#readOptions();
			if (key === null || /^playlist(Pick|Difficulties)$/.test(key)) this.onPickSettingsChanged();
		});
		document.addEventListener('visibilitychange', () => !document.hidden && this.refreshIfStale());
		document.addEventListener('keydown', e => this.#hotkey(e));
		services.loginId().then(id => {
			this.isLoggedIn = !!id;
			if (this.playlist) this.renderHeader();
		});
	}

	#use(): Client {
		if (!this.#client) throw new Error('the playlist panel runs in the browser only');
		return this.#client;
	}

	get #library(): Library {
		return this.#use().services.library;
	}

	toggleCollapsed() {
		this.collapsed = !this.collapsed;
		this.#use().services.settings.set('playlistCollapsed', this.collapsed);
	}

	setOption(key: 'playlistAutoplay' | 'playlistPick' | 'playlistDifficulties', value: boolean | string) {
		this.#use().services.settings.set(key, value);
	}

	// Shift+N / Shift+P: the next / previous replay
	#hotkey(e: KeyboardEvent) {
		if (!this.active || !e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) return;
		if ((e.target as Element | null)?.closest?.('input[type=text], textarea')) return;
		const {actions} = this.#use();
		if (e.code === 'KeyN') this.next().then(found => found && actions.notify('Next replay', 'forward-step'));
		else if (e.code === 'KeyP') this.previous().then(found => found && actions.notify('Previous replay', 'backward-step'));
	}

	#readOptions() {
		const {settings} = this.#use().services;
		this.autoplay = !!settings.get('playlistAutoplay');
		this.pick = String(settings.get('playlistPick'));
		this.difficulties = String(settings.get('playlistDifficulties'));
	}

	// ---- opening

	reset(id: string) {
		this.closeVote();
		this.playlistId = String(id);
		this.playlist = null;
		this.items = [];
		this.setCurrent(null);
		this.#renderLimit = RENDER_STEP;
		this.setActive(true);
		this.render();
	}

	open(playlistId: string) {
		this.reset(playlistId);
		this.setStatus('Loading the playlist...');
		this.fetchPlaylist().then(
			loaded => loaded && this.onLoaded(),
			error => this.setStatus(this.#library.openError(statusOf(error), this.isGuid()), true)
		);
	}

	openLocal({playlist, items}: {playlist: PlaylistData; items: Item[]}) {
		this.reset(LOCAL_ID);
		this.playlist = playlist;
		this.items = items;
		this.#loadedAt = Date.now();
		this.onLoaded();
	}

	// A .bplist or .bsorlist: a BeatLeader playlist by its sync URL opens by its id.
	async openFile(file: File) {
		const read: LocalRead = this.#library.readBplist(await file.text(), file.name);
		if ('id' in read) return this.#use().actions.openPlaylist(read.id);
		this.openLocal(read);
	}

	isLocal(): boolean {
		return this.playlistId === LOCAL_ID;
	}

	isGuid(): boolean {
		return this.#library.isGuid(this.playlistId ?? '');
	}

	async fetchPlaylist(): Promise<boolean> {
		if (this.isLocal()) return false;
		const {api} = this.#use();
		const fetchId = ++this.#fetchId;
		const path = this.#library.readPath(this.playlistId as string);
		const [playlist, replays] = await Promise.all([api<PlaylistData>(path), api<Item[]>(path + '/replays').catch(error => (error.status === 400 ? null : Promise.reject(error)))]);
		if (fetchId !== this.#fetchId) return false;
		if (this.isMapPlaylist()) {
			const entries = new Map(this.items.map(item => [item.id, item.entries]));
			playlist.items.forEach(item => (item.entries = entries.get(item.id)));
		}
		this.playlist = playlist;
		this.items = replays || playlist.items;
		this.#loadedAt = Date.now();
		return true;
	}

	onLoaded() {
		this.setStatus('');
		const source = this.#use().actions.source();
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
				if (!found && this.currentId == null && !this.status.text) this.setStatus('There are no replays to watch in this playlist.', true);
			});
		}
	}

	async reload() {
		try {
			if (await this.fetchPlaylist()) {
				this.#votePolledAt = 0;
				this.render();
			}
		} catch {
			this.flash("Couldn't reload the playlist.", true);
		}
	}

	refreshIfStale() {
		if (!this.active || !this.playlist || this.isLocal() || this.isEditing() || Date.now() - this.#loadedAt < REFRESH_INTERVAL) return;
		this.#loadedAt = Date.now();
		this.#mutations = this.#mutations.then(() => this.reload());
	}

	// ---- editing

	// An edit is shown at once (`apply`) and sent after the edits before it; the playlist reloads when the answer is not
	// the next revision (someone else changed it meanwhile) or the edit failed. `file`: the cover's body.
	mutate(edit: Edit, apply?: () => void, file?: File): Promise<{cover?: string} | null> {
		if (apply) {
			apply();
			this.render();
		}
		const library = this.#library;
		const {api} = this.#use();
		const request = library.editRequest(edit);
		const playlistId = this.playlistId;
		const result = this.#mutations.then(async () => {
			if (playlistId !== this.playlistId || !this.playlist) return null;
			const revision = this.playlist.revision;
			try {
				const answer = await api(`/v2/playlist/${this.playlist.id}${request.path}`, {method: request.method, body: file ?? request.body});
				if (playlistId !== this.playlistId) return null;
				if (library.isNextRevision(revision, answer)) {
					this.playlist.revision = answer.revision;
					return answer;
				}
			} catch (error) {
				if (playlistId !== this.playlistId) return null;
				this.flash(library.saveError(statusOf(error), bodyOf(error)), true);
			}
			await this.reload();
			return null;
		});
		this.#mutations = result;
		return result;
	}

	editInfo() {
		if (!this.playlist || !this.titleInput || !this.descriptionInput) return;
		this.titleInput.value = this.playlist.title || '';
		this.descriptionInput.value = this.playlist.description || '';
		this.editingInfo = true;
		this.titleInput.focus();
	}

	submitInfo() {
		const change = this.#library.infoChange(this.titleInput?.value ?? '', this.descriptionInput?.value ?? '', this.playlist?.title ?? '', this.playlist?.description || '');
		this.editingInfo = false;
		if (!change || !this.playlist) return;
		const [title, description] = change;
		this.mutate({kind: 'info', title, description}, () => {
			const playlist = this.playlist as PlaylistData;
			playlist.title = title;
			playlist.description = description;
		});
	}

	toggleVisibility() {
		if (!this.playlist) return;
		const isPublic = !this.playlist.isPublic;
		this.mutate({kind: 'visibility', public: isPublic}, () => ((this.playlist as PlaylistData).isPublic = isPublic));
	}

	uploadCover(file: File | undefined) {
		if (!file) return;
		if (this.#library.coverTooBig(file.size)) {
			this.flash('The cover must be smaller than 5 MB.', true);
			return;
		}
		this.mutate({kind: 'cover'}, undefined, file).then(result => {
			if (result && this.playlist) {
				this.playlist.cover = result.cover;
				this.renderHeader();
			}
		});
	}

	async copyPlaylist() {
		const library = this.#library;
		this.copying = true;
		try {
			const copy = await this.#use().api<{id: number; skipped?: number}>(library.readPath(this.playlistId as string) + '/copy', {method: 'POST'});
			this.flash(library.copyMessage(copy.skipped), false, {text: 'Open the copy', href: `${this.#use().website}/playlist/${copy.id}`});
		} catch (error) {
			this.flash(library.copyError(statusOf(error), bodyOf(error)), true);
		}
		this.copying = false;
	}

	moveItem(item: Item, target: Item, after: boolean) {
		const move = this.#library.moved(this.items.length, this.items.indexOf(item), this.items.indexOf(target), after);
		if (!move) return;
		const items = move.order.map(i => this.items[i]);
		const previous = move.after === null ? null : this.items[move.after].id;
		this.mutate({kind: 'move', item: item.id, after: previous}, () => (this.items = items));
	}

	removeItem(item: Item) {
		this.mutate({kind: 'remove', item: item.id}, () => {
			this.items = this.items.filter(other => other !== item);
			(this.playlist as PlaylistData).itemCount = this.items.length;
		});
	}

	editNote(item: Item) {
		if (this.noteEditing !== null) this.render();
		this.noteEditing = item.id;
	}

	saveNote(item: Item, note: string) {
		const description = this.#library.noteChange(note, item.description || '');
		if (description === undefined) {
			this.render();
			return;
		}
		this.mutate({kind: 'note', item: item.id, description}, () => {
			item.description = description;
			(item.entries || []).forEach(entry => (entry.description = description));
		});
	}

	setActive(active: boolean) {
		this.active = active;
		document.body.classList.toggle('playlistOpen', active);
		if (!active) this.stopCountdown();
	}

	isEditing(): boolean {
		return this.noteEditing !== null || this.editingInfo;
	}

	isMapPlaylist(): boolean {
		return !!this.playlist && this.playlist.type === 'maps';
	}

	canEdit(): boolean {
		return !!this.playlist && (this.playlist.role === 'owner' || this.playlist.role === 'editor');
	}

	// ---- entries

	// A map item plays as one entry per difficulty, a replay item is its own entry.
	entriesOf(item: Item): Entry[] | undefined {
		if (this.isMapPlaylist()) return item.entries;
		return item.hidden ? [] : [item];
	}

	#currentPickSettings(): string {
		const {services} = this.#use();
		return `${services.settings.get('playlistPick')}/${services.library.difficultyMode(services.settings.get('playlistDifficulties'))}`;
	}

	loadEntries(item: Item): Promise<Entry[]> {
		const entries = this.entriesOf(item);
		if (entries) return Promise.resolve(entries);
		if (!item.loading) {
			const {entries: mapEntries} = this.#use();
			const index = this.items.indexOf(item);
			const batch = this.items.slice(index, index + ENTRY_BATCH).filter(other => !other.entries && !other.loading);
			const pickSettings = this.#pickSettings;
			const request = (this.isLocal() ? mapEntries.local(batch) : mapEntries.remote(this.playlistId as string, batch)).then(
				entries => {
					if (pickSettings !== this.#pickSettings) return;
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
		return item.loading as Promise<Entry[]>;
	}

	prefetch() {
		const next = this.isMapPlaylist() && this.currentIndex >= 0 && this.items[this.currentIndex + 1];
		if (next) this.loadEntries(next).catch(() => {});
	}

	onPickSettingsChanged() {
		const pickSettings = this.#currentPickSettings();
		if (pickSettings === this.#pickSettings) return;
		this.#pickSettings = pickSettings;
		if (!this.isMapPlaylist()) return;
		this.#navigationId++;
		this.items.forEach(item => {
			item.entries = undefined;
			item.loading = null;
		});
		this.render();
		const current = this.items[this.currentIndex];
		if (current) this.loadEntries(current).catch(() => {});
	}

	findItem(source: ReplaySource): Item | undefined {
		if (source.playlistItemId) {
			const item = this.items.find(item => item.id === source.playlistItemId);
			if (item) return item;
		}
		if (this.isMapPlaylist()) return undefined;
		if (source.scoreId) return this.items.find(item => !item.hidden && String(item.scoreId) === String(source.scoreId));
		if (source.link) return this.items.find(item => !item.hidden && !item.scoreId && item.replay === source.link);
		return undefined;
	}

	// A shared map playlist link has only the score id, so its map is found by the replay's hash.
	matchMapItem(hash: string | null) {
		this.hash = hash;
		const source = this.#use().actions.source();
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
	currentReplay(): {replayType: string; id: number} | null {
		const item = this.active && this.items.find(item => item.id === this.currentId);
		const entry = item && (this.entriesOf(item) || []).find(entry => entryKey(entry) === this.currentEntry);
		return entry && entry.replayId ? {replayType: entry.replayType as string, id: entry.replayId} : null;
	}

	setCurrent(item: Item | null | undefined, entry?: string | null) {
		this.currentId = item ? item.id : null;
		this.currentEntry = entry || null;
		this.currentIndex = item ? this.items.indexOf(item) : -1;
	}

	// ---- navigation

	nextIndex(direction: number): number {
		const index = this.items.findIndex(item => item.id === this.currentId);
		if (index >= 0) return index + direction;
		return direction > 0 ? Math.max(this.currentIndex, 0) : this.currentIndex - 1;
	}

	stepWithinItem(direction: number): {item: Item; entry: Entry} | null {
		const item = this.items.find(item => item.id === this.currentId);
		const entries = item && this.entriesOf(item);
		const position = entries ? entries.findIndex(entry => entryKey(entry) === this.currentEntry) : -1;
		if (!item || !entries || position < 0) return null;
		for (let i = position + direction; i >= 0 && i < entries.length; i += direction) {
			if (isPlayable(entries[i])) return {item, entry: entries[i]};
		}
		return null;
	}

	hasNeighbor(direction: number): boolean {
		if (this.stepWithinItem(direction)) return true;
		for (let i = this.nextIndex(direction); i >= 0 && i < this.items.length; i += direction) {
			const entries = this.entriesOf(this.items[i]);
			if (!entries || entries.some(isPlayable)) return true;
		}
		return false;
	}

	async find(direction: number, navigate = true): Promise<{item: Item; entry: Entry} | null> {
		const withinItem = this.stepWithinItem(direction);
		if (withinItem) return withinItem;
		const navigationId = navigate ? ++this.#navigationId : this.#navigationId;
		let skipped = 0;
		for (let i = this.nextIndex(direction); i >= 0 && i < this.items.length && skipped < MAX_SKIPPED_MAPS; i += direction) {
			const item = this.items[i];
			const entries = (await this.loadEntries(item)).filter(isPlayable);
			if (navigationId !== this.#navigationId) return null;
			if (entries.length) return {item, entry: direction > 0 ? entries[0] : entries[entries.length - 1]};
			skipped++;
		}
		return null;
	}

	async go(direction: number, options?: {auto?: boolean; replaceUrl?: boolean}): Promise<boolean> {
		try {
			const target = await this.find(direction);
			if (target) {
				this.playItem(target.item, target.entry, options);
				return true;
			}
		} catch (error) {
			const pick = this.#use().services.settings.get('playlistPick');
			this.flash(this.#library.scoresFailedMessage(statusOf(error), pick), true);
		}
		return false;
	}

	// the song started: the next entry's score is fetched ahead
	async prefetchNext() {
		const current = `${this.currentId}/${this.currentEntry}`;
		if (!this.active || !this.playlist || this.#prefetchedAfter === current) return;
		this.#prefetchedAfter = current;
		const target = await this.find(1, false).catch(() => null);
		if (target && target.entry.scoreId && this.#prefetchedAfter === current) this.#use().actions.prefetch(target.entry.scoreId);
	}

	async prefetchEntry(item: Item, key: string | undefined) {
		if (item.hidden || (!key && item.id === this.currentId)) return;
		const entries = await this.loadEntries(item).catch(() => [] as Entry[]);
		const entry = key ? entries.find(entry => entryKey(entry) === key) : entries.find(isPlayable);
		if (entry && isPlayable(entry) && entry.scoreId) this.#use().actions.prefetch(entry.scoreId);
	}

	next(options?: {auto?: boolean}): Promise<boolean> {
		return this.active && this.playlist ? this.go(1, options) : Promise.resolve(false);
	}

	previous(): Promise<boolean> {
		return this.active && this.playlist ? this.go(-1) : Promise.resolve(false);
	}

	playFirst(item: Item) {
		this.loadEntries(item).then(
			entries => {
				const entry = entries.find(isPlayable);
				if (entry) this.playItem(item, entry);
				else this.flash('There is no score to watch on this map.', true);
			},
			() => this.flash("Couldn't load the scores for this map.", true)
		);
	}

	playItem(item: Item, entry: Entry, {auto = false, replaceUrl = false} = {}) {
		this.#navigationId++;
		const source = entry.scoreId ? {scoreId: String(entry.scoreId)} : {link: entry.replay as string};
		this.#use().actions.openReplay({...source, playlistId: this.playlistId as string, playlistItemId: item.id, playlistEntry: entryKey(entry) || undefined}, {replaceUrl, auto});
		this.#autoplaying = auto;
	}

	// The playlist follows the opened replay (another playlist's opens it, none closes the panel).
	onReplayUnload(source: ReplaySource) {
		this.stopCountdown();
		clearTimeout(this.#skipTimeout);
		this.#autoplaying = false;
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
		this.#autoplayFailures = 0;
	}

	onLoadFailed() {
		const item = this.active && this.items.find(item => item.id === this.currentId);
		if (!item) return;
		item.failed = true;
		this.updateCurrent();
		if (this.#autoplaying && this.#use().services.settings.get('playlistAutoplay') && this.#autoplayFailures < MAX_AUTOPLAY_FAILURES) {
			this.#autoplayFailures++;
			this.#skipTimeout = setTimeout(() => this.next({auto: true}), 2000);
		}
	}

	// The replay finished: the next entry in AUTOPLAY_DELAY seconds unless the replay leaves its end.
	startCountdown() {
		if (!this.active || this.#countdown || !this.#use().services.settings.get('playlistAutoplay') || !this.hasNeighbor(1)) return;
		let seconds = AUTOPLAY_DELAY;
		const tick = () => {
			if (!this.#use().actions.finished()) {
				this.stopCountdown();
			} else if (seconds === 0) {
				this.stopCountdown();
				this.next({auto: true});
			} else {
				this.countdownText = `Next in ${seconds--}s`;
			}
		};
		this.#countdown = setInterval(tick, 1000);
		this.countingDown = true;
		tick();
	}

	stopCountdown() {
		if (this.#countdown) clearInterval(this.#countdown);
		this.#countdown = null;
		this.countingDown = false;
	}

	setStatus(text: string, isError = false, link: StatusView['link'] = null) {
		clearTimeout(this.#statusTimeout);
		this.status = {text, error: !!isError, link};
	}

	flash(text: string, isError = false, link: StatusView['link'] = null) {
		this.setStatus(text, isError, link);
		this.#statusTimeout = setTimeout(() => this.setStatus(''), link ? 15000 : 6000);
	}

	// ---- votes

	syncVote() {
		const summary = this.playlist && this.playlist.vote;
		if (!this.#library.voteRunning(summary)) this.closeVote();
		else if (this.#vote && this.#vote.id === summary?.id) this.renderVote();
		else if (summary && this.#loadingVoteId !== summary.id) this.loadVote(summary.id);
	}

	votePath(voteId: number, action = ''): string {
		return this.#library.votePath(this.playlistId as string, (this.playlist as PlaylistData).id as number, voteId, action);
	}

	async loadVote(voteId: number) {
		const {api, services} = this.#use();
		this.closeVote();
		this.#loadingVoteId = voteId;
		try {
			const [vote, id] = await Promise.all([api<Vote>(this.votePath(voteId)), services.loginId()]);
			if (this.#loadingVoteId !== voteId) return;
			this.isLoggedIn = !!id;
			this.applyVote(vote, true);
			this.#votePolledAt = Date.now();
			this.#voteTimer = setInterval(() => this.voteTick(), 1000);
		} catch {
			if (this.#loadingVoteId === voteId) this.flash("Couldn't load the vote.", true);
		}
		if (this.#loadingVoteId === voteId) this.#loadingVoteId = null;
	}

	applyVote(vote: Vote, resetPicks: boolean) {
		this.#vote = vote;
		if (resetPicks) this.#votePicks = [...new Set(vote.myChoices || [])];
		this.renderVote();
	}

	closeVote() {
		if (this.#voteTimer) clearInterval(this.#voteTimer);
		this.#voteTimer = null;
		this.#loadingVoteId = null;
		if (this.#vote) {
			this.#vote = null;
			this.renderVote();
		}
	}

	voteTick() {
		const vote = this.#vote;
		if (!vote || !this.#library.voteRunning(vote)) {
			this.closeVote();
			this.reload();
			return;
		}
		if (vote.endsAt) this.voteTime = this.#library.voteTime(vote);
		// the tally and the viewer's choices again while the panel shows
		if (this.active && !document.hidden && Date.now() - this.#votePolledAt > VOTE_POLL_INTERVAL) {
			this.#votePolledAt = Date.now();
			const voteId = vote.id;
			this.#use()
				.api<Vote>(this.votePath(voteId))
				.then(
					vote => this.#vote && this.#vote.id === voteId && this.applyVote(vote, false),
					() => {}
				);
		}
	}

	togglePick(optionId: number) {
		const vote = this.#vote;
		if (!vote || !this.#library.canPick(vote, this.isLoggedIn) || this.#voteBusy) return;
		this.#votePicks = this.#library.togglePick(vote, this.#votePicks, optionId);
		this.renderVote();
	}

	// The ballot: the picks (none takes the vote back).
	async submitBallot(optionIds: number[]) {
		const vote = this.#vote;
		if (!vote) return;
		const library = this.#library;
		const voted = library.hasVoted(vote);
		const voteId = vote.id;
		this.#voteBusy = true;
		this.renderVote();
		try {
			const answer = await this.#use().api<Vote>(this.votePath(voteId, '/ballot'), {method: 'PUT', body: {optionIds}});
			if (this.#vote && this.#vote.id === voteId) {
				this.applyVote(answer, true);
				this.flash(library.ballotMessage(optionIds.length, voted));
			}
		} catch (error) {
			this.flash(library.ballotError(statusOf(error), bodyOf(error)), true);
		}
		this.#voteBusy = false;
		this.renderVote();
	}

	submitPicks() {
		this.submitBallot([...this.#votePicks]);
	}

	async endVote() {
		const vote = this.#vote;
		if (!vote) return;
		try {
			await this.#use().api(this.votePath(vote.id, '/end'), {method: 'POST'});
			this.flash('Vote ended. Its results are on the playlist page.');
			this.closeVote();
			this.reload();
		} catch (error) {
			this.flash(this.#library.endError(statusOf(error), bodyOf(error)), true);
		}
	}

	renderVote() {
		this.endConfirming = false;
		const vote = this.#vote;
		if (!vote || !this.playlist) {
			this.voteBox = null;
			this.voteParts = new Map();
			return;
		}
		const view = this.#library.voteView(vote, this.#votePicks, {loggedIn: !!this.isLoggedIn, owner: this.playlist.role === 'owner', canEdit: this.canEdit(), maps: this.isMapPlaylist(), busy: this.#voteBusy});
		this.voteBox = view.box;
		this.voteTime = view.box.time;
		this.voteTimeTitle = vote.endsAt ? 'Ends ' + new Date(vote.endsAt * 1000).toLocaleString() : undefined;
		this.voteParts = new Map(view.options.map(option => [option.itemId, option]));
	}

	// ---- the items' events (#playlistItems' listeners)

	#rowItem(row: Element | null): Item | undefined {
		return row ? this.items.find(item => item.id === Number((row as HTMLElement).dataset.id)) : undefined;
	}

	itemsClick(event: MouseEvent) {
		const target = event.target as Element;
		const pick = target.closest<HTMLElement>('.playlistVotePick');
		if (pick) {
			this.togglePick(Number(pick.dataset.option));
			return;
		}
		if (target.closest('button, form')) return;
		const item = this.#rowItem(target.closest('.playlistItem'));
		if (!item) return;
		const chip = target.closest<HTMLElement>('[data-entry]');
		if (chip) {
			const entry = (item.entries || []).find(entry => entryKey(entry) === chip.dataset.entry);
			if (isPlayable(entry) && !(item.id === this.currentId && chip.dataset.entry === this.currentEntry)) this.playItem(item, entry as Entry);
		} else if (item.id !== this.currentId && !item.hidden) {
			this.playFirst(item);
		}
	}

	prefetchTarget(target: HTMLElement | null) {
		const item = target && this.#rowItem(target.closest('.playlistItem'));
		if (item) this.prefetchEntry(item, target.dataset.entry);
	}

	// Hover prefetches after HOVER_PREFETCH_DELAY, a press at once; an editor drags a row before or after another.
	listenItems(list: HTMLElement): () => void {
		let hovered: Element | null = null;
		let hoverTimeout: Timer | undefined;
		let dragged: Item | undefined;
		let dropTarget: {item: Item; after: boolean} | null = null;
		const listeners: [string, (event: never) => void][] = [
			['click', (e: MouseEvent) => this.itemsClick(e)],
			[
				'mouseover',
				(e: MouseEvent) => {
					const target = (e.target as Element).closest<HTMLElement>('[data-entry], .playlistItem');
					if (target === hovered) return;
					hovered = target;
					clearTimeout(hoverTimeout);
					if (target) hoverTimeout = setTimeout(() => this.prefetchTarget(target), HOVER_PREFETCH_DELAY);
				},
			],
			[
				'mouseleave',
				() => {
					hovered = null;
					clearTimeout(hoverTimeout);
				},
			],
			['pointerdown', (e: PointerEvent) => this.prefetchTarget((e.target as Element).closest<HTMLElement>('[data-entry], .playlistItem'))],
			[
				'dragstart',
				(e: DragEvent) => {
					dragged = this.#rowItem((e.target as Element).closest('.playlistItem'));
					if (!dragged || !e.dataTransfer) return;
					e.dataTransfer.effectAllowed = 'move';
					e.dataTransfer.setData('text/plain', String(dragged.id));
					this.dragging = dragged.id;
				},
			],
			[
				'dragover',
				(e: DragEvent) => {
					const row = dragged && (e.target as Element).closest('.playlistItem');
					const item = this.#rowItem(row || null);
					if (!row || !item) return;
					e.preventDefault();
					const rect = row.getBoundingClientRect();
					const after = e.clientY > rect.top + rect.height / 2;
					this.dropMark = {id: item.id, after};
					dropTarget = {item, after};
				},
			],
			[
				'drop',
				(e: DragEvent) => {
					e.preventDefault();
					if (dragged && dropTarget) this.moveItem(dragged, dropTarget.item, dropTarget.after);
				},
			],
			[
				'dragend',
				() => {
					this.dropMark = null;
					this.dragging = null;
					dragged = undefined;
					dropTarget = null;
				},
			],
		];
		for (const [type, listener] of listeners) list.addEventListener(type, listener as EventListener);
		return () => {
			for (const [type, listener] of listeners) list.removeEventListener(type, listener as EventListener);
		};
	}

	showMore() {
		if (!this.more) return;
		this.#renderLimit = this.more.limit + RENDER_STEP;
		this.render();
	}

	// ---- the views

	render() {
		this.noteEditing = null;
		this.hasPlaylist = !!this.playlist;
		this.mapPlaylist = this.isMapPlaylist();
		this.editable = this.canEdit();
		if (!this.playlist) {
			this.rows = [];
			this.more = null;
			return;
		}
		this.renderHeader();
		const limit = Math.max(this.#renderLimit, this.currentIndex + 50);
		this.rows = this.items.slice(0, limit).map((item, index) => this.#rowView(item, index));
		this.more = this.items.length > limit ? {left: this.items.length - limit, limit} : null;
		this.updateCurrent();
		this.syncVote();
	}

	renderRow(item: Item) {
		const at = this.rows.findIndex(row => row.id === item.id);
		if (at < 0 || this.noteEditing === item.id) return;
		const rows = [...this.rows];
		rows[at] = this.#rowView(item, this.items.indexOf(item));
		this.rows = rows;
	}

	renderHeader() {
		if (!this.playlist) return;
		this.header = this.#library.header(this.playlist, this.playlistId as string, this.isLoggedIn, this.#use().website);
	}

	#badge(difficulty: string | undefined, mode: string | null | undefined): BadgeView {
		const [text, color] = this.#library.difficultyBadge(difficulty, mode);
		return {text, color: color ?? undefined};
	}

	#rowView(item: Item, index: number): RowView {
		const editable = !!this.header?.canEditItems;
		const row: RowView = {id: item.id, number: index + 1, editable, unavailable: false, title: undefined, cover: null, coverIcon: 'music', song: '', map: null, score: null, reason: null, note: item.description || null};
		if (this.isMapPlaylist()) {
			const entries = item.entries;
			const isCurrent = item.id === this.currentId;
			const shown = entries && (entries.find(entry => isCurrent && entryKey(entry) === this.currentEntry) || entries.find(isPlayable));
			const leaderboard = (shown || (entries || []).find(entry => entry.leaderboard) || {leaderboard: undefined}).leaderboard;
			row.cover = leaderboard ? leaderboard.coverImage : item.hash && `https://cdn.beatsaver.com/${item.hash.toLowerCase()}.jpg`;
			row.song = item.songName || (leaderboard && leaderboard.songName) || item.hash || item.key || '';
			const badges: BadgeView[] = entries
				? entries
						.filter(entry => entry.difficulty)
						.map(entry => ({
							...this.#badge(entry.difficulty || '?', entry.mode),
							entry: entryKey(entry) as string,
							empty: !isPlayable(entry),
							current: isCurrent && entryKey(entry) === this.currentEntry,
							title: isPlayable(entry) ? 'Watch this difficulty' : 'No score to watch',
						}))
				: (item.difficulties || []).map(difficulty => this.#badge(difficulty.name.charAt(0).toUpperCase() + difficulty.name.slice(1), difficulty.characteristic || undefined));
			row.map = {badges, stars: null, mapper: item.levelAuthorName || (leaderboard && leaderboard.mapper) || ''};
			if (shown) {
				row.score = scoreView(shown);
			} else if (entries) {
				row.unavailable = true;
				row.reason = entries.some(entry => !entry.hidden) ? 'No score to watch' : 'This map is not on BeatLeader';
			}
		} else if (item.hidden) {
			row.unavailable = true;
			row.coverIcon = 'eye-slash';
			row.song = 'This replay is private or was deleted';
		} else {
			const leaderboard = item.leaderboard || {};
			row.cover = leaderboard.coverImage;
			// a .bsorlist's own items have no song author
			row.title = item.fromFile ? `${leaderboard.songName}, mapped by ${leaderboard.mapper}` : `${leaderboard.songName} by ${leaderboard.author}, mapped by ${leaderboard.mapper}`;
			row.song = leaderboard.songName ?? '';
			row.map = {badges: [this.#badge(leaderboard.difficultyName, leaderboard.modeName)], stars: leaderboard.stars ? `★${leaderboard.stars.toFixed(2)}` : null, mapper: leaderboard.mapper ?? ''};
			row.score = scoreView(item);
		}
		return row;
	}

	updateCurrent(scroll = false) {
		const index = this.items.findIndex(item => item.id === this.currentId);
		if (index >= 0) this.currentIndex = index;
		if (index >= this.rows.length) this.render();
		const rendered = new Set(this.rows.map(row => row.id));
		this.currentRow = this.currentId !== null && rendered.has(this.currentId) ? this.currentId : null;
		this.failedRows = new Set(this.items.filter(item => item.failed && rendered.has(item.id)).map(item => item.id));
		const count = this.items.length;
		this.nav = {
			position: index >= 0 ? `${index + 1} / ${count}` : plural(count, this.isMapPlaylist() ? 'map' : 'replay'),
			previous: !this.hasNeighbor(-1),
			next: !this.hasNeighbor(1),
		};
		if (scroll && this.currentRow !== null) {
			const id = this.currentRow;
			tick().then(() => this.#scrollTo(id));
		}
	}

	#scrollTo(id: number) {
		const list = this.itemsEl;
		const row = list?.querySelector<HTMLElement>(`.playlistItem[data-id="${id}"]`);
		if (!list || !row) return;
		if (row.offsetTop < list.scrollTop) list.scrollTop = row.offsetTop;
		else if (row.offsetTop + row.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = row.offsetTop + row.offsetHeight - list.clientHeight;
	}

	// what the rows read
	rowItem(id: number): Item | undefined {
		return this.items.find(item => item.id === id);
	}
}
