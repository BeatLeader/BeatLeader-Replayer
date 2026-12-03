// The live view's Up next (PROTOCOL 1.7): the map the streamer announced to play next. Its files, song and environment
// pack are prefetched as the announcement arrives, so the menu between maps shows in the next map's environment and the
// map starts without a load; the card shows in the menu and over a switch that has to load.

import {prefetchMap} from './loader.js';
import {dropPack} from './pack.js';
import {upNextKey, countdownText} from './live-protocol.js';
import {difficultyLabel} from './live-chat.js';

function el(tag, cls, text) {
	const e = document.createElement(tag);
	if (cls) e.className = cls;
	if (text !== undefined) e.textContent = text;
	return e;
}

export class UpNext {
	// `live`: the LiveView
	constructor(live) {
		this.live = live;
		// the announcement as the server sent it
		this.value = null;
		// the prefetch: {key, hash, mode, difficulty, folder (undefined: looking it up), scene, pack (null: not known yet)}
		this.next = null;
		this.stats = {announced: 0, cleared: 0, prefetches: 0, envKnownMs: []};
		this.el = el('div', 'liveUpNext glass');
		this.el.id = 'liveUpNext';
		this.el.hidden = true;
		this.el.setAttribute('aria-live', 'polite');
		document.body.appendChild(this.el);
		this.drawnKey = null;
	}

	// An `upNext` event or the state's (null: cleared).
	set(u) {
		// the card keeps the last announcement while its map starts, after the server cleared it
		if (this.value) this.lastValue = this.value;
		this.value = u || null;
		if (u) this.stats.announced++;
		else this.stats.cleared++;
		const key = upNextKey(u);
		if (key && (!this.next || this.next.key !== key)) {
			this.drop('changed');
			this.prefetch(u, key);
		} else if (!u && this.next) {
			// cleared: the server clears it when its recording starts (the prefetch is that load's: kept until another
			// announcement), or the streamer cleared / skipped it (dropped)
			const c = this.live.channel;
			const starting = c && c.recording && !c.recording.finished && this.live.isCurrentAnnounced(this.next, c.recording);
			if (!starting) this.drop('cleared');
		}
		this.draw(true);
		this.live.plan();
	}

	// The prefetched environment pack is released unless it is the one loaded or loading for the view.
	drop(why) {
		const n = this.next;
		if (!n) return;
		this.next = null;
		this.stats.dropped = (this.stats.dropped || 0) + 1;
		this.stats.lastDrop = why;
		if (n.pack && n.pack !== this.live.page.loadedEnv() && !this.live.envInUse(n.pack)) dropPack(n.pack);
	}

	// the live view left
	destroy() {
		this.drop('left');
		this.el.remove();
	}

	prefetch(u, key) {
		const next = (this.next = {key, hash: String(u.hash).slice(0, 40).toLowerCase(), mode: u.mode || 'Standard', difficulty: u.difficulty || null, folder: undefined, scene: null, pack: null, at: performance.now()});
		this.stats.prefetches++;
		prefetchMap({
			hash: next.hash,
			mode: next.mode,
			difficulty: next.difficulty,
			song: true,
			onInfo: (bytes, mode, difficulty) => {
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
		}).then(
			folder => {
				if (this.next === next) next.folder = folder;
			},
			() => {
				if (this.next === next) next.folder = '';
			}
		);
	}

	forRecording(matches) {
		return this.next && matches(this.next) ? this.next : null;
	}

	// The card shows while `on` (the menu, a switch loading) with an announcement.
	draw(force = false, on = this.on) {
		this.on = on;
		const u = this.value || (on === 'loading' || on === 'starting' ? this.lastValue || null : null);
		const show = !!u && !!on;
		this.el.hidden = !show;
		if (!show) return;
		const now = this.live.socket ? this.live.socket.serverNow() : Date.now();
		const when = countdownText(u.startsAt, now);
		const key = `${upNextKey(u)}|${u.setAt}|${when}|${on}`;
		if (!force && key === this.drawnKey) return;
		this.drawnKey = key;
		const cover = el('img', 'liveUpCover');
		cover.alt = '';
		cover.src = u.coverUrl || (u.map && u.map.song && u.map.song.coverImage) || '';
		const body = el('div', 'liveUpBody');
		const head = el('div', 'liveUpHead');
		const label = on === 'loading' || on === 'starting' ? 'Starting' : 'Up next';
		head.append(el('span', 'liveUpLabel', label), this.value && when && label === 'Up next' ? el('span', 'liveUpWhen', when) : '');
		const title = el('div', 'liveUpTitle', u.songName || (u.key ? `BeatSaver ${u.key}` : 'A map'));
		const meta = el('div', 'liveUpMeta');
		if (u.difficulty) meta.append(el('span', 'liveUpDiff', difficultyLabel(u.difficulty)));
		if (u.mode && u.mode !== 'Standard') meta.append(el('span', 'liveUpDiff', u.mode));
		meta.append(el('span', 'liveUpBy', [u.songAuthor, u.mapper].filter(Boolean).join(' · ')));
		body.append(head, title, meta);
		if (u.requestedBy) {
			const by = el('div', 'liveUpReq');
			const av = el('img', 'liveUpAvatar');
			av.src = u.requestedBy.avatar || '';
			av.alt = '';
			by.append(av, document.createTextNode(`Requested by ${u.requestedBy.name}`));
			body.append(by);
		}
		this.el.replaceChildren(cover, body);
	}

	info() {
		const n = this.next;
		return {value: this.value && {hash: this.value.hash, difficulty: this.value.difficulty, startsAt: this.value.startsAt, requestedBy: this.value.requestedBy && this.value.requestedBy.name}, next: n && {key: n.key, folder: n.folder === undefined ? null : !!n.folder, scene: n.scene, pack: n.pack}, shown: !this.el.hidden, stats: this.stats};
	}
}
