// The map view's BeatLeader leaderboard for the shown difficulty: a score opens its replay inside the map viewer at the
// preview's time; there the list marks the score playing and starts with a "Map preview" row back to the preview.
// Responses are kept in memory for CACHE_MS.

import {getApiUrl, net} from './net.js';
import {icon} from './icons.js';
import {difficultyName} from './preview-ui.js';

const COUNT = 10;
const CACHE_MS = 5 * 60 * 1000;
// a pointer resting this long on a row prefetches its replay
const HOVER_PREFETCH_MS = 150;
const cache = new Map();

function cached(key, make) {
	const hit = cache.get(key);
	if (hit && Date.now() - hit.at < CACHE_MS) return hit.promise;
	const promise = make();
	cache.set(key, {at: Date.now(), promise});
	promise.catch(() => cache.delete(key));
	return promise;
}

async function getJson(url) {
	const r = await fetch(net(url));
	if (r.status === 404) return null;
	if (!r.ok) throw new Error(`${r.status}`);
	return r.json();
}

// null: none on BeatLeader
export function leaderboardId(hash, difficulty, mode) {
	return cached(`id|${hash}|${difficulty}|${mode}`, () => getJson(`${getApiUrl()}/leaderboard/${encodeURIComponent(hash)}/${encodeURIComponent(difficulty)}/${encodeURIComponent(mode)}`).then(d => (d && d.id) || null));
}

// {scores: [scoreRow], pages}
export function leaderboardPage(id, page) {
	return cached(`page|${id}|${page}`, () =>
		getJson(`${getApiUrl()}/leaderboard/${encodeURIComponent(id)}?page=${page}&count=${COUNT}`).then(d => ({
			scores: ((d && d.scores) || []).map(scoreRow),
			pages: Math.max(1, Math.ceil(((d && d.plays) || 0) / COUNT)),
		}))
	);
}

export function scoreRow(s) {
	const p = s.player || {};
	return {id: s.id, rank: s.rank, name: p.name || '', avatar: p.avatar || '', country: p.country || s.country || '', accuracy: s.accuracy || 0, pp: s.pp || 0, modifiers: s.modifiers || '', fc: !!s.fullCombo, misses: (s.missedNotes || 0) + (s.badCuts || 0)};
}

function esc(s) {
	return String(s === undefined || s === null ? '' : s).replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]);
}

export class MapLeaderboard {
	// actions: {target(): {hash, difficulty, mode} | null, open(scoreId), current(): the score playing (null: the
	// preview), preview(), prefetch(scoreId)}
	constructor(host, actions) {
		this.actions = actions;
		this.page = 1;
		this.pending = null;
		const el = (this.el = document.createElement('div'));
		el.id = 'mapLeaderboard';
		el.className = 'mapLeaderboard popoverHost';
		el.hidden = true;
		el.innerHTML = `<button type="button" class="barButton lbButton" aria-haspopup="dialog" aria-expanded="false" title="BeatLeader leaderboard of this difficulty">${icon('trophy')}</button><div class="popover lbPopover" role="dialog" aria-label="Leaderboard"></div>`;
		host.appendChild(el);
		this.button = el.querySelector('.lbButton');
		this.popover = el.querySelector('.lbPopover');
		this.button.addEventListener('click', e => {
			e.stopPropagation();
			this.toggle(!el.classList.contains('open'));
		});
		document.addEventListener('pointerdown', e => el.classList.contains('open') && !el.contains(e.target) && this.toggle(false), true);
		this.popover.addEventListener('click', e => {
			e.stopPropagation();
			if (e.target.closest('[data-preview]')) {
				e.preventDefault();
				this.toggle(false);
				this.actions.preview();
				return;
			}
			const row = e.target.closest('[data-score]');
			if (row) {
				// a modified click opens the link's own new tab
				if (e.ctrlKey || e.metaKey || e.shiftKey || e.button) return;
				e.preventDefault();
				if (row.getAttribute('aria-current') === 'true') return;
				// a wide screen keeps the list open for the next switch; a phone's covers the scene
				if (window.matchMedia && window.matchMedia('(max-width: 520px)').matches) this.toggle(false);
				this.actions.open(row.dataset.score);
				return;
			}
			const nav = e.target.closest('[data-page]');
			if (nav && !nav.disabled) this.load(+nav.dataset.page);
		});
		// a row the pointer rests on (or the keyboard focuses) is prefetched
		let hovered = null;
		let hoverTimer = null;
		const ahead = row => row && row.dataset.score && this.actions.prefetch && row.getAttribute('aria-current') !== 'true' && this.actions.prefetch(row.dataset.score);
		this.popover.addEventListener('pointerover', e => {
			const row = e.target.closest('[data-score]');
			if (row === hovered) return;
			hovered = row;
			clearTimeout(hoverTimer);
			if (row) hoverTimer = setTimeout(() => ahead(row), HOVER_PREFETCH_MS);
		});
		this.popover.addEventListener('pointerleave', () => {
			hovered = null;
			clearTimeout(hoverTimer);
		});
		this.popover.addEventListener('focusin', e => ahead(e.target.closest('[data-score]')));
		this.popover.addEventListener('keydown', e => {
			if (e.key === 'Escape') {
				e.stopPropagation();
				this.toggle(false);
				this.button.focus();
			}
		});
	}

	// `same`: a switch between the same map's preview and its scores keeps the page, and an open list stays open.
	show(on, same = false) {
		this.el.hidden = !on;
		if (on && same) {
			if (this.el.classList.contains('open')) this.load(this.page);
			return;
		}
		this.page = 1;
		this.toggle(false);
	}

	// The score (or 'preview') being switched to, marked as loading; null: none.
	setPending(id) {
		this.pending = id === null || id === undefined ? null : String(id);
		this.markPending();
	}

	markPending() {
		for (const row of this.popover.querySelectorAll('.lbRow.pending')) {
			row.classList.remove('pending');
			row.removeAttribute('aria-busy');
		}
		if (this.pending === null || this.pending === undefined) return;
		const row = this.pending === 'preview' ? this.popover.querySelector('.lbPreview') : [...this.popover.querySelectorAll('[data-score]')].find(r => r.dataset.score === this.pending);
		if (!row) return;
		row.classList.add('pending');
		row.setAttribute('aria-busy', 'true');
	}

	toggle(on) {
		this.el.classList.toggle('open', !!on);
		this.button.setAttribute('aria-expanded', String(!!on));
		if (on) this.load(this.page);
	}

	async load(page) {
		this.page = page;
		const t = this.actions.target();
		const head = t ? `<div class="popoverTitle">Leaderboard <output>${esc(difficultyName(t.difficulty))}${t.mode && t.mode !== 'Standard' ? ' · ' + esc(t.mode) : ''}</output></div>` : '<div class="popoverTitle">Leaderboard</div>';
		if (!t || !t.hash) {
			this.popover.innerHTML = `${head}<p class="lbEmpty">A map without its BeatSaver hash (a zip or your own folder) has no BeatLeader leaderboard here.</p>`;
			return;
		}
		const key = `${t.hash}|${t.difficulty}|${t.mode}|${page}`;
		// a list shown again keeps its rows until redrawn
		if (this.shown !== key) this.popover.innerHTML = `${head}<p class="lbEmpty">Loading…</p>`;
		this.shown = null;
		this.loading = key;
		let id = null;
		let data = null;
		let error = false;
		try {
			id = await leaderboardId(t.hash, t.difficulty, t.mode);
			if (id) data = await leaderboardPage(id, page);
		} catch (e) {
			error = true;
		}
		if (this.loading !== key) return;
		if (error) {
			this.popover.innerHTML = `${head}<p class="lbEmpty">The leaderboard did not load.</p>`;
			return;
		}
		if (!id) {
			this.popover.innerHTML = `${head}<p class="lbEmpty">This difficulty has no BeatLeader leaderboard.</p>`;
			return;
		}
		const current = this.actions.current ? this.actions.current() : null;
		const href = s => (this.actions.href ? this.actions.href(s.id) : `?scoreId=${encodeURIComponent(s.id)}`);
		const rows = data.scores
			.map(s => {
				const on = current !== null && String(s.id) === String(current);
				return `<a class="lbRow${on ? ' current' : ''}" href="${esc(href(s))}" data-score="${esc(s.id)}"${on ? ' aria-current="true"' : ''} title="${on ? 'Playing now' : `Watch ${esc(s.name)}'s replay from here`}"><span class="lbRank">${s.rank}</span>${s.avatar ? `<img class="lbAvatar" src="${esc(s.avatar)}" alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" />` : '<span class="lbAvatar"></span>'}<span class="lbName">${s.country ? `<img class="flag" src="assets/flags/${esc(s.country.toLowerCase())}.png" alt="${esc(s.country)}" loading="lazy" />` : ''}<span>${esc(s.name)}</span></span><span class="lbAcc">${(s.accuracy * 100).toFixed(2)}%${s.fc ? ' <b class="lbFc">FC</b>' : ''}</span><span class="lbPp">${s.pp > 0 ? s.pp.toFixed(2) + 'pp' : ''}</span><span class="lbMods">${esc(s.modifiers.replace(/,/g, ' '))}</span></a>`;
			})
			.join('');
		const back = current !== null ? `<button type="button" class="lbRow lbPreview" data-preview="1" title="Back to the map preview (auto-cut), at this time">${icon('cube')}<span class="lbName"><span>Map preview</span></span><span class="lbMods">Every note cut on its beat</span></button>` : '';
		const nav = `<div class="lbNav"><button type="button" class="settingButton" data-page="${page - 1}" ${page <= 1 ? 'disabled' : ''} aria-label="Previous page">‹</button><span>Page ${page} / ${data.pages}</span><button type="button" class="settingButton" data-page="${page + 1}" ${page >= data.pages ? 'disabled' : ''} aria-label="Next page">›</button><a class="lbSite" href="https://beatleader.com/leaderboard/global/${encodeURIComponent(id)}/${page}" target="_blank" rel="noopener">BeatLeader ${icon('up-right')}</a></div>`;
		// a redraw of the same page keeps its scroll
		const list = this.popover.querySelector('.lbList');
		const scroll = this.shownBefore === key && list ? list.scrollTop : 0;
		this.popover.innerHTML = `${head}<div class="lbList">${back}${rows || '<p class="lbEmpty">No scores yet.</p>'}</div>${nav}`;
		if (scroll) this.popover.querySelector('.lbList').scrollTop = scroll;
		this.shown = this.shownBefore = key;
		this.markPending();
	}
}
