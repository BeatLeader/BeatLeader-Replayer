// The live view's Up next (PROTOCOL 1.7): the map the streamer announced to play next. Its files, song and environment
// pack are prefetched as the announcement arrives, so the menu between maps shows in the next map's environment and the
// map starts without a load; the card shows in the menu and over a switch that has to load.
import type {LiveUi} from '../islands/live/live-ui.svelte.ts';
import {prefetchMap} from './loader.ts';
import {dropPack} from './pack.ts';
import {prefetchMatches, upNextCard, upNextChange, type Prefetch, type RecordingSummary, type UpNextAnnouncement} from './live-shell.ts';
import type {LiveView} from './live.ts';

/** The prefetch: `folder` undefined while it is looked up; `scene` and `pack` null until the map's info names them. */
export interface Next extends Prefetch {
	folder: string | undefined;
	scene: string | null;
	pack: string | null;
	at: number;
}

export class UpNext {
	live: LiveView;
	ui: LiveUi;
	/** The announcement as the server sent it. */
	value: UpNextAnnouncement | null = null;
	/** The card keeps the last announcement while its map starts, after the server cleared it. */
	lastValue: UpNextAnnouncement | null = null;
	next: Next | null = null;
	/** When the card shows: "menu", "loading", "starting" (UpNext's moments), null hidden. */
	on: string | null = null;
	stats: {announced: number; cleared: number; prefetches: number; envKnownMs: number[]; dropped?: number; lastDrop?: string} = {announced: 0, cleared: 0, prefetches: 0, envKnownMs: []};
	// removes the card
	unmount: () => void;

	constructor(live: LiveView, ui: LiveUi, unmount: () => void) {
		this.live = live;
		this.ui = ui;
		this.unmount = unmount;
	}

	/** An `upNext` event or the state's (null: cleared). */
	set(u: UpNextAnnouncement | null | undefined) {
		if (this.value) this.lastValue = this.value;
		this.value = u || null;
		if (u) this.stats.announced++;
		else this.stats.cleared++;
		const c = this.live.channel;
		const change = upNextChange(u || null, this.next && {key: this.next.key, hash: this.next.hash, mode: this.next.mode, difficulty: this.next.difficulty}, c ? c.recording : null);
		if (change.kind === 'prefetch') {
			this.drop('changed');
			this.prefetch(change.next);
		} else if (change.kind === 'drop') this.drop('cleared');
		this.draw();
		this.live.plan();
	}

	/** The prefetched environment pack is released unless it is the one loaded or loading for the view. */
	drop(why: string) {
		const n = this.next;
		if (!n) return;
		this.next = null;
		this.stats.dropped = (this.stats.dropped || 0) + 1;
		this.stats.lastDrop = why;
		if (n.pack && n.pack !== this.live.page.loadedEnv() && !this.live.envInUse(n.pack)) dropPack(n.pack);
	}

	/** The live view left. */
	destroy() {
		this.drop('left');
		this.unmount();
	}

	prefetch(p: Prefetch) {
		const next: Next = (this.next = {...p, folder: undefined, scene: null, pack: null, at: performance.now()});
		this.stats.prefetches++;
		const options = {
			hash: next.hash,
			mode: next.mode,
			difficulty: next.difficulty,
			song: true,
			onInfo: (bytes: Uint8Array, mode: string, difficulty: string) => {
				if (this.next !== next) return;
				try {
					const e = this.live.page.envOfInfo(bytes, mode, difficulty);
					if (e) {
						next.scene = e.scene;
						next.pack = e.pack;
						this.stats.envKnownMs.push(Math.round(performance.now() - next.at));
					}
				} catch (x) {
					console.warn('[live] the next map names no environment', x);
				}
				this.live.plan();
			},
		};
		// loader.ts's default reads as null
		prefetchMap(options as never).then(
			(folder: string) => {
				if (this.next === next) next.folder = folder;
			},
			() => {
				if (this.next === next) next.folder = '';
			},
		);
	}

	/** The prefetch when it was made for the recording's map. */
	forRecording(summary: RecordingSummary): Next | null {
		return this.next && prefetchMatches(this.next, summary) ? this.next : null;
	}

	/** The card shows while `on` (the menu, a switch loading) with an announcement. */
	draw(on = this.on) {
		this.on = on;
		const socket = this.live.socket;
		this.ui.upNext = upNextCard(this.value, this.lastValue, on, socket ? socket.serverNow() : Date.now());
	}

	info() {
		const n = this.next;
		const v = this.value;
		return {
			value: v && {hash: v.hash, difficulty: v.difficulty, startsAt: v.startsAt, requestedBy: v.requestedBy && v.requestedBy.name},
			next: n && {key: n.key, folder: n.folder === undefined ? null : !!n.folder, scene: n.scene, pack: n.pack},
			shown: !!this.ui.upNext,
			stats: this.stats,
		};
	}
}
