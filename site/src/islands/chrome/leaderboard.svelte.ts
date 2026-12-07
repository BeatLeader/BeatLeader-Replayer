// The map view's BeatLeader leaderboard for the shown difficulty: a score opens its replay inside the map viewer at the
// preview's time; there the list marks the score playing and starts with a "Map preview" row back to the preview.
import {flushSync} from 'svelte';
import {leaderboardId, leaderboardPage, type ScoreRow} from '../../app/leaderboard.ts';
import {difficultyName} from '../../app/preview.ts';
import type {Ui} from './ui.svelte.ts';

// a pointer resting this long on a row prefetches its replay
const HOVER_PREFETCH_MS = 150;

interface LeaderboardActions {
	target(): {hash: string; difficulty: string; mode: string} | null;
	open(scoreId: string): void;
	// the score playing (null: the preview)
	current(): string | null;
	preview(): void;
	prefetch(scoreId: string): void;
	href(scoreId: string): string;
}

export type LeaderboardContent =
	| {kind: 'message'; text: string}
	| {kind: 'list'; id: string; page: number; pages: number; scores: ScoreRow[]; current: string | null};

export class MapLeaderboard {
	shown = $state(false);
	open = $state(false);
	page = $state(1);
	// the popover's title: the difficulty (and characteristic)
	head = $state('');
	content = $state<LeaderboardContent | null>(null);
	// the score (or 'preview') being switched to, marked as loading
	pending = $state<string | null>(null);

	element: HTMLElement | null = null;
	button: HTMLButtonElement | null = null;
	list: HTMLElement | null = null;
	readonly #actions: LeaderboardActions;
	#shownKey: string | null = null;
	#shownBefore: string | null = null;
	#loading: string | null = null;
	#hovered: Element | null = null;
	#hoverTimer: ReturnType<typeof setTimeout> | undefined;

	constructor(ui: Ui, actions: LeaderboardActions) {
		this.#actions = actions;
		ui.leaderboard = this;
		document.addEventListener('pointerdown', e => this.open && !this.element?.contains(e.target as Node) && this.toggle(false), true);
		flushSync();
	}

	// `same`: a switch between the same map's preview and its scores keeps the page, and an open list stays open.
	show(on: boolean, same = false): void {
		this.shown = on;
		if (on && same) {
			if (this.open) this.load(this.page);
			return;
		}
		this.page = 1;
		this.toggle(false);
	}

	// The score (or 'preview') being switched to; null: none.
	setPending(id: string | number | null | undefined): void {
		this.pending = id === null || id === undefined ? null : String(id);
	}

	toggle(on: boolean): void {
		this.open = !!on;
		if (on) this.load(this.page);
	}

	href(scoreId: string | number): string {
		return this.#actions.href(String(scoreId));
	}

	async load(page: number): Promise<void> {
		this.page = page;
		const t = this.#actions.target();
		this.head = t ? `${difficultyName(t.difficulty)}${t.mode && t.mode !== 'Standard' ? ' · ' + t.mode : ''}` : '';
		if (!t || !t.hash) {
			this.content = {kind: 'message', text: 'A map without its BeatSaver hash (a zip or your own folder) has no BeatLeader leaderboard here.'};
			return;
		}
		const key = `${t.hash}|${t.difficulty}|${t.mode}|${page}`;
		// a list shown again keeps its rows until redrawn
		if (this.#shownKey !== key) this.content = {kind: 'message', text: 'Loading…'};
		this.#shownKey = null;
		this.#loading = key;
		let id: string | null = null;
		let data = null;
		let error = false;
		try {
			id = await leaderboardId(t.hash, t.difficulty, t.mode);
			if (id) data = await leaderboardPage(id, page);
		} catch {
			error = true;
		}
		if (this.#loading !== key) return;
		if (error) {
			this.content = {kind: 'message', text: 'The leaderboard did not load.'};
			return;
		}
		if (!id || !data) {
			this.content = {kind: 'message', text: 'This difficulty has no BeatLeader leaderboard.'};
			return;
		}
		// a redraw of the same page keeps its scroll
		const scroll = this.#shownBefore === key && this.list ? this.list.scrollTop : 0;
		this.content = {kind: 'list', id, page, pages: data.pages, scores: data.scores, current: this.#actions.current()};
		flushSync();
		if (scroll && this.list) this.list.scrollTop = scroll;
		this.#shownKey = this.#shownBefore = key;
	}

	// a row's click: the replay in the map view (a modified click opens the link's own new tab)
	openRow(event: MouseEvent, row: ScoreRow, current: boolean): void {
		event.stopPropagation();
		if (event.ctrlKey || event.metaKey || event.shiftKey || event.button) return;
		event.preventDefault();
		if (current) return;
		// a wide screen keeps the list open for the next switch; a phone's covers the scene
		if (window.matchMedia && window.matchMedia('(max-width: 520px)').matches) this.toggle(false);
		this.#actions.open(String(row.id));
	}

	backToPreview(event: MouseEvent): void {
		event.preventDefault();
		event.stopPropagation();
		this.toggle(false);
		this.#actions.preview();
	}

	// a row the pointer rests on (or the keyboard focuses) is prefetched
	#ahead(row: HTMLElement | null) {
		if (row && row.dataset.score && row.getAttribute('aria-current') !== 'true') this.#actions.prefetch(row.dataset.score);
	}

	pointerOver(event: PointerEvent): void {
		const row = (event.target as Element).closest<HTMLElement>('[data-score]');
		if (row === this.#hovered) return;
		this.#hovered = row;
		clearTimeout(this.#hoverTimer);
		if (row) this.#hoverTimer = setTimeout(() => this.#ahead(row), HOVER_PREFETCH_MS);
	}

	pointerLeave(): void {
		this.#hovered = null;
		clearTimeout(this.#hoverTimer);
	}

	focusIn(event: FocusEvent): void {
		this.#ahead((event.target as Element).closest<HTMLElement>('[data-score]'));
	}

	escape(event: KeyboardEvent): void {
		if (event.key !== 'Escape') return;
		event.stopPropagation();
		this.toggle(false);
		this.button?.focus();
	}
}
