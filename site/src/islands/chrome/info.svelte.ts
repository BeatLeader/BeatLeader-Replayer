// The bar's map and player chips and the cards they expand, from whatever is known: a BeatLeader score, else the
// replay's header (+ BeatLeader /player and BeatSaver /maps/hash), and the map's own info.dat and cover. Also the
// document title and media session metadata. Their texts are crates/bsr-shell-library's cards (the engine package's
// info_cards, passed in: the server renders the empty chips without it).
import {pageMeta} from '../../app/info.ts';
import type {ChromeRules} from './types.ts';

export interface Song {
	name?: string;
	subName?: string;
	author?: string;
	mapper?: string;
	cover?: string;
	hash?: string;
}

export interface Player {
	id: string | number;
	name: string;
	alias?: string;
	avatar?: string;
	country?: string;
	rank?: number;
	countryRank?: number;
	pp?: number;
	// its colors, its hit score config (app/colors.ts, app/hit-score-configs.svelte.ts)
	profileSettings?: {hsvConfigId?: number | string | null} & Record<string, unknown>;
}

// BeatLeader's score as the loader passes it
export interface ScoreData {
	leaderboardId: string;
	song: Song;
	modifiers?: string;
	player: Player;
	difficulty?: Record<string, unknown>;
	accuracy: number;
	pp: number;
	rank?: number;
	modifiedScore?: number;
	baseScore?: number;
	fcAccuracy?: number;
	maxCombo?: number;
	missedNotes?: number;
	badCuts?: number;
	bombCuts?: number;
	wallsHit?: number;
	pauses?: number;
	fullCombo?: boolean;
	timeset?: string;
	// the leaderboard contexts the score counts in (a bit mask)
	validContexts?: number | null;
}

// the BSOR header
export interface ReplayInfo {
	hash?: string;
	modifiers?: string;
	playerId?: string;
	playerName?: string;
	leftHanded?: boolean;
	score?: number;
	hmd?: string;
	gameVersion?: string;
	platform?: string;
}

// the map's info.dat as the session reads it
export interface SessionInfo {
	songName?: string;
	songSubName?: string;
	songAuthor?: string;
	mapper?: string;
	difficulty?: string;
	difficultyLabel?: string;
	songDuration?: number;
	notes?: number;
	bpm?: number;
	njs?: number;
	njsOffset?: number;
}

export type StatIcon = {fa: string} | {file: string};

export interface StatPart {
	label: string;
	value: string;
	title?: string;
	// the value before its label
	after?: boolean;
}

export interface StatLine {
	icon: StatIcon;
	parts: StatPart[];
}

export interface Badge {
	text: string;
	title?: string;
	class?: string;
	background?: string;
	star?: boolean;
}

export interface CardLine {
	text: string;
	bold?: string;
}

export interface PlayerStat {
	label: string;
	value: string;
	class: string;
}

export interface MapType {
	bit: number;
	name: string;
	title: string;
	fg: string;
	bg: string;
	file: string;
}

export type ChipId = 'songChip' | 'playerChip';

// src/app/'s requests (net.ts, leaderboard.ts); none on the server
export interface InfoServices {
	net(url: string): string;
	apiUrl(): string;
	leaderboardId(hash: string, difficulty: string, mode: string): Promise<string | null>;
}

export interface Summary {
	song: (Required<Omit<Song, 'cover' | 'hash'>> & {cover: string; hash: string}) | null;
	player: {id: string | number; name: string; avatar: string; country: string} | null;
	difficulty: string | null;
	mode: string | null;
	leaderboardId: string | null;
	accuracy: number | null;
	pp: number | null;
}

// info_cards' answer
interface CardsView {
	replayPlayer: Player | null;
	difficultyBadge: string;
	difficultyColor: string | null;
	playerSub: string;
	songBadges: Badge[];
	mapTypes: MapType[];
	mapStats: StatLine[];
	playerBadges: Badge[];
	playerRanks: string[];
	playerStats: PlayerStat[];
	playerLines: (CardLine & {date?: number})[];
	songLink: {href: string; site: boolean} | null;
	leaderboardUrl: string | null;
	beatsaverUrl: string | null;
	playerLink: string | null;
	title: {title: string; description: string; album: string; artist: string} | null;
}

export class Info {
	song = $state<Song>({});
	isPreview = $state(false);
	player = $state<Player | null>(null);
	data = $state<ScoreData | null>(null);
	replay = $state<ReplayInfo | null>(null);
	sessionInfo = $state<SessionInfo | null>(null);
	leaderboardId = $state<string | null>(null);
	lb = $state<{bpm?: number; stats: {crouchWalls?: number; dodgeWalls?: number} | null} | null>(null);
	key = $state<string | null>(null);
	hash = $state('');
	outdated = $state(false);
	difficulty = $state<string | null>(null);
	mode = $state<string | null>(null);
	label = $state<string | null>(null);
	modifierText = $state('');
	avatarFailed = $state(false);
	// a card's content is made only once it is about to show: making it on each load step costs the cold load
	cards = $state<Record<ChipId, boolean>>({songChip: false, playerChip: false});
	// navigate(url, event): a BeatLeader website link was clicked (the overlay mode routes it to the host page)
	navigate: ((url: string, event: MouseEvent) => boolean) | null = null;
	// the replay player's BeatLeader profile, null between replays
	onPlayer: ((player: Player | null) => void) | null = null;

	readonly #view: CardsView | null = $derived.by(() => {
		if (!this.#rules) return null;
		const state = {
			score: this.data,
			player: this.player,
			replay: this.replay,
			session: this.sessionInfo,
			board: this.lb,
			difficulty: this.difficulty,
			mode: this.mode,
			label: this.label,
			modifiers: this.modifierText,
			outdated: this.outdated,
			leaderboardId: this.leaderboardId,
			key: this.key,
			song: this.song,
			isPreview: this.isPreview,
		};
		return JSON.parse(this.#rules.info_cards(JSON.stringify(state), location.host));
	});
	readonly shownPlayer: Player | null = $derived(this.player || (this.#view ? this.#view.replayPlayer : null));
	readonly difficultyBadge = $derived(this.#view ? this.#view.difficultyBadge : '');
	readonly difficultyColor = $derived(this.#view ? this.#view.difficultyColor : null);
	readonly playerSub = $derived(this.#view ? this.#view.playerSub : '');

	readonly #services: InfoServices | null;
	readonly #rules: ChromeRules | null;
	#lbLookup: string | null = null;
	#lbFor: string | null = null;
	#blobUrl: string | null = null;
	#mediaKey = '';
	// the chips' elements (they move between the corner and the bar)
	readonly chips: Record<ChipId, HTMLElement | null> = {songChip: null, playerChip: null};

	constructor(services: InfoServices | null = null, rules: ChromeRules | null = null) {
		this.#services = services;
		this.#rules = rules;
	}

	#use(): InfoServices {
		if (!this.#services) throw new Error('the chips fetch in the browser only');
		return this.#services;
	}

	reset(): void {
		this.song = {};
		this.isPreview = false;
		this.player = null;
		this.data = null;
		this.replay = null;
		this.sessionInfo = null;
		this.leaderboardId = null;
		this.#lbLookup = null;
		this.lb = null;
		this.#lbFor = null;
		this.key = null;
		this.hash = '';
		this.outdated = false;
		this.difficulty = null;
		this.mode = null;
		this.label = null;
		this.modifierText = '';
		this.avatarFailed = false;
		this.cards = {songChip: false, playerChip: false};
		if (this.#blobUrl) URL.revokeObjectURL(this.#blobUrl);
		this.#blobUrl = null;
		if (this.onPlayer) this.onPlayer(null);
	}

	// The chip's card is about to show.
	showCard(id: ChipId): void {
		if (id === 'songChip') this.#fetchLeaderboard();
		this.cards[id] = true;
	}

	// The song BPM and the dodge / crouch wall counts, which the score does not carry, the first time the map card shows.
	#fetchLeaderboard() {
		const id = this.leaderboardId;
		// a preview's card shows the map's own BPM and no score statistics
		if (!id || this.#lbFor === id || this.isPreview) return;
		this.#lbFor = id;
		const {net, apiUrl} = this.#use();
		fetch(net(`${apiUrl()}/leaderboard/${encodeURIComponent(id)}?page=1&count=1`))
			.then(r => (r.ok ? r.json() : null))
			.then(j => {
				if (!j || this.leaderboardId !== id) return;
				const d = j.difficulty || {};
				this.lb = {bpm: j.song && j.song.bpm, stats: d.difficultyStatistics || null};
			})
			.catch(() => {});
	}

	// the song card shows: what it needs from the leaderboard
	#songChanged() {
		const chip = this.chips.songChip;
		if (this.cards.songChip && chip && chip.matches(':hover, .open, :focus-within')) this.#fetchLeaderboard();
	}

	score(data: ScoreData): void {
		this.data = data;
		this.leaderboardId = data.leaderboardId;
		this.setSong({name: data.song.name, subName: data.song.subName, author: data.song.author, mapper: data.song.mapper, cover: data.song.cover, hash: data.song.hash});
		this.modifierText = data.modifiers || '';
		this.setPlayer(data.player);
	}

	// The BSOR header: the player by id unless a score gave it; the BeatSaver key always (a score gives none), its cover
	// and mapper unless a score gave them.
	replayInfo(info: ReplayInfo): void {
		this.replay = info;
		if (!this.data) this.modifierText = info.modifiers || '';
		this.hash = this.#rules!.replay_map_hash(info.hash || '');
		const {net, apiUrl} = this.#use();
		if (!this.player && info.playerId) {
			fetch(net(`${apiUrl()}/player/${info.playerId}`))
				.then(r => (r.ok ? r.json() : null))
				.then(p => p && !this.player && this.setPlayer(p))
				.catch(() => {});
		}
		if (!this.key && this.hash.length === 40) {
			const hash = this.hash;
			fetch(net(`https://api.beatsaver.com/maps/hash/${hash}`))
				.then(r => (r.ok ? r.json() : null))
				.then(d => {
					if (!d || this.hash !== hash) return;
					this.key = d.id;
					const versions: {hash: string; coverURL?: string}[] = d.versions || [];
					const v = versions.find(v => v.hash.toLowerCase() === hash) || versions[0];
					this.setSong({cover: this.song.cover ? undefined : v && v.coverURL, mapper: this.song.mapper || (d.metadata && d.metadata.levelAuthorName)});
				})
				.catch(() => {});
		}
	}

	preview({name, mapper, hash}: {name?: string; mapper?: string; hash?: string}): void {
		this.isPreview = true;
		this.setSong({name: name || undefined, mapper: mapper || undefined});
		if (hash) this.replayInfo({hash, modifiers: ''});
		this.#previewLeaderboard();
	}

	// The map's info.dat: song names unless a score named them.
	session(s: SessionInfo, mode: string | null, difficulty: string | null): void {
		this.sessionInfo = s;
		this.mode = mode;
		this.difficulty = difficulty || s.difficulty || null;
		this.label = s.difficultyLabel || null;
		this.setSong({name: this.song.name || s.songName, subName: this.song.subName || s.songSubName, author: this.song.author || s.songAuthor, mapper: this.song.mapper || s.mapper});
		this.#previewLeaderboard();
	}

	// A map preview's card links the played difficulty's leaderboard once the hash and the difficulty are known.
	#previewLeaderboard() {
		if (!this.isPreview || this.leaderboardId || this.hash.length !== 40 || !this.difficulty || !this.mode) return;
		const key = `${this.hash}|${this.difficulty}|${this.mode}`;
		if (this.#lbLookup === key) return;
		this.#lbLookup = key;
		this.#use()
			.leaderboardId(this.hash, this.difficulty, this.mode)
			.then(id => {
				if (!id || this.#lbLookup !== key) return;
				this.leaderboardId = id;
				this.#songChanged();
			})
			.catch(() => {});
	}

	// Used only when nothing else gave a cover.
	mapCover(bytes: Uint8Array | null | undefined): void {
		if (this.song.cover || !bytes || !bytes.length) return;
		const png = bytes[0] === 0x89 && bytes[1] === 0x50;
		this.#blobUrl = URL.createObjectURL(new Blob([bytes as Uint8Array<ArrayBuffer>], {type: png ? 'image/png' : 'image/jpeg'}));
		this.setSong({cover: this.#blobUrl});
	}

	// A BeatSaver zip whose URL lacks the replay's hash is another map version.
	mapSource(zipUrl: string | null): void {
		this.outdated = this.#rules!.map_outdated(zipUrl ?? undefined, this.hash);
	}

	setSong(song: Song): void {
		const next = {...this.song};
		for (const [k, v] of Object.entries(song) as [keyof Song, string | undefined][]) if (v !== undefined && v !== null && v !== '') next[k] = v;
		this.song = next;
		this.#updateTitle();
		this.#songChanged();
	}

	setPlayer(p: Player): void {
		if (p.avatar !== this.player?.avatar) this.avatarFailed = false;
		this.player = p;
		this.#updateTitle();
		if (this.onPlayer) this.onPlayer(p);
	}

	songLink(): {href: string; site: boolean} | null {
		return this.#view ? this.#view.songLink : null;
	}

	// the card's links: the leaderboard on the website, the map on BeatSaver
	get leaderboardUrl(): string | null {
		return this.#view ? this.#view.leaderboardUrl : null;
	}

	get beatsaverUrl(): string | null {
		return this.#view ? this.#view.beatsaverUrl : null;
	}

	playerLink(): string | null {
		return this.#view ? this.#view.playerLink : null;
	}

	songBadges(): Badge[] {
		return this.#view ? this.#view.songBadges : [];
	}

	mapTypes(): MapType[] {
		return this.#view ? this.#view.mapTypes : [];
	}

	// As the website's leaderboard page lists them (order, formats, shown when set); without a BeatLeader score from the
	// map's info.
	mapStats(): StatLine[] {
		return this.#view ? this.#view.mapStats : [];
	}

	playerBadges(): Badge[] {
		return this.#view ? this.#view.playerBadges : [];
	}

	// the card's rank line after the flag and the country (the shown player's)
	playerRanks(): string[] {
		return this.#view ? this.#view.playerRanks : [];
	}

	playerStats(): PlayerStat[] {
		return this.#view ? this.#view.playerStats : [];
	}

	// the date as this browser writes it
	playerLines(): CardLine[] {
		const lines = this.#view ? this.#view.playerLines : [];
		return lines.map(l => (l.date === undefined ? l : {text: l.text, bold: new Date(l.date).toLocaleDateString(undefined, {year: 'numeric', month: 'short', day: 'numeric'})}));
	}

	// A BeatLeader website link in a card.
	cardClick(e: MouseEvent): void {
		const a = (e.target as Element).closest<HTMLAnchorElement>('a[data-site]');
		if (a && this.navigate && this.navigate(a.href, e)) e.preventDefault();
	}

	// What the overlay tells the host page about the replay playing.
	summary(): Summary {
		const p = this.player;
		const s = this.song;
		return {
			song: s.name ? {name: s.name, subName: s.subName || '', author: s.author || '', mapper: s.mapper || '', cover: s.cover && !s.cover.startsWith('blob:') ? s.cover : '', hash: s.hash || this.hash || ''} : null,
			player: p ? {id: p.id, name: p.name, avatar: p.avatar || '', country: p.country || ''} : null,
			difficulty: this.difficulty || null,
			mode: this.mode || null,
			leaderboardId: this.leaderboardId || null,
			accuracy: this.data ? this.data.accuracy : null,
			pp: this.data ? this.data.pp : null,
		};
	}

	// The page's title and description, and the media session's metadata.
	#updateTitle() {
		const s = this.song;
		const t = this.#view && this.#view.title;
		if (!s.name || !t) return;
		pageMeta(t.title, t.description);
		if (!window.MediaMetadata || !navigator.mediaSession) return;
		const key = [s.name, s.subName, s.author, t.album, s.cover, this.isPreview].join('\n');
		if (key === this.#mediaKey) return;
		this.#mediaKey = key;
		navigator.mediaSession.metadata = new MediaMetadata({title: s.name, artist: t.artist, album: t.album, artwork: s.cover ? [{src: s.cover}] : []});
	}
}
