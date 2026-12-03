// The live chat panel's Queue tab (PROTOCOL 2.6: the channel's `!bsr` request queue): what plays, the requests waiting,
// the last ones played or skipped, the request box, and the moderators' actions.

import {canModerate, difficultyLabel, lengthText, requestKey, errorText, youRank} from './live-chat.js';

const DIFFICULTIES = ['', 'Easy', 'Normal', 'Hard', 'Expert', 'ExpertPlus'];

function el(tag, cls, text) {
	const e = document.createElement(tag);
	if (cls) e.className = cls;
	if (text !== undefined) e.textContent = text;
	return e;
}

export class QueueView {
	constructor(panel) {
		this.panel = panel;
		this.el = el('div', 'lcQueueView');
		this.el.hidden = true;
		this.message = null;
		this.historyOpen = false;
		// the request box keeps its text across redraws
		this.keyInput = el('input', 'lcInput');
		this.keyInput.placeholder = 'BeatSaver key or link';
		this.keyInput.maxLength = 200;
		this.keyInput.setAttribute('aria-label', 'BeatSaver key or link');
		this.diff = el('select', 'lcInput lcDiff');
		this.diff.setAttribute('aria-label', 'Difficulty');
		for (const d of DIFFICULTIES) {
			const o = el('option', '', d ? difficultyLabel(d) : 'Any');
			o.value = d;
			this.diff.append(o);
		}
		this.sendBtn = el('button', 'lcSend', 'Request');
		this.sendBtn.type = 'button';
		this.sendBtn.addEventListener('click', () => this.request());
		for (const k of [this.keyInput, this.diff]) {
			k.addEventListener('keydown', e => {
				e.stopPropagation();
				if (e.key === 'Enter') {
					e.preventDefault();
					this.request();
				}
			});
		}
	}

	get model() {
		return this.panel.model;
	}

	// a refusal shows under the box
	act(action, fields = {}) {
		return this.panel.live.socket.command(action, fields).then(
			r => r,
			e => {
				this.say(errorText(e, this.panel.live.name), true);
				throw e;
			}
		);
	}

	say(text, bad = false) {
		this.message = text ? {text, bad, at: Date.now()} : null;
		this.draw(true);
	}

	request() {
		const key = requestKey(this.keyInput.value);
		if (!key) return this.say('Paste a BeatSaver key (like 25f) or a beatsaver.com link.', true);
		const fields = {key};
		if (this.diff.value) fields.difficulty = this.diff.value;
		this.sendBtn.disabled = true;
		this.act('request', fields).then(
			() => {
				this.sendBtn.disabled = false;
				this.keyInput.value = '';
				this.say('Requested: it joins the queue.');
			},
			() => (this.sendBtn.disabled = false)
		);
	}

	// Rebuilt only when the model or the message changed: the panel redraws every second while a poll runs, and a rebuild
	// would take the focus from the request box.
	draw(force = false) {
		const m = this.model;
		const key = `${m.version}|${this.message ? this.message.at : 0}|${this.historyOpen}`;
		if (!force && key === this.drawnKey) return;
		this.drawnKey = key;
		const q = m.queue;
		const s = (m.info && m.info.requests) || {};
		const you = m.you;
		const mod = canModerate(you);
		const parts = [];
		const head = el('div', 'lcQueueHead');
		const open = q ? q.open : s.open;
		head.append(el('span', 'lcQueueState ' + (open ? 'open' : 'closed'), open ? 'Open' : 'Closed'));
		if (q) head.append(el('span', 'lcQueueSum', `${q.items.length} waiting${q.totalDuration ? ' · ' + lengthText(q.totalDuration) : ''}`));
		head.append(el('span', 'lcSpacer'));
		if (mod) {
			const toggle = el('button', 'lcLink', open ? 'Close' : 'Open');
			toggle.type = 'button';
			toggle.addEventListener('click', () => this.act('requestSettings', {open: !open}).catch(() => {}));
			const clear = el('button', 'lcLink warn', 'Clear');
			clear.type = 'button';
			clear.disabled = !q || !q.items.some(i => i.status !== 'next');
			clear.addEventListener('click', () => {
				if (clear.dataset.sure) this.act('queueClear').catch(() => {});
				else {
					clear.dataset.sure = '1';
					clear.textContent = 'Clear the queue?';
				}
			});
			head.append(toggle, clear);
		}
		parts.push(head);
		const rules = this.rules(s);
		if (rules) parts.push(el('div', 'lcQueueRules', rules));
		if (!q) parts.push(el('div', 'lcNone', 'Loading the queue…'));
		else {
			if (q.current) {
				parts.push(el('div', 'lcSec', 'Playing now'));
				parts.push(this.item(q.current, {mod, playing: true}));
			}
			parts.push(el('div', 'lcSec', 'Waiting'));
			if (!q.items.length) parts.push(el('div', 'lcNone', open ? 'Nothing waiting. Request a map below.' : 'Nothing waiting.'));
			const mine = m.myRequests();
			const last = mine[mine.length - 1];
			q.items.forEach((it, k) => parts.push(this.item(it, {mod, position: k + 1, oops: last && it.id === last.id})));
			if (q.history.length) {
				const h = el('button', 'lcSecBtn', `${this.historyOpen ? '▾' : '▸'} Played and skipped (${q.history.length})`);
				h.type = 'button';
				h.addEventListener('click', () => {
					this.historyOpen = !this.historyOpen;
					this.draw(true);
				});
				parts.push(h);
				if (this.historyOpen) for (const it of q.history) parts.push(this.item(it, {mod: false, past: true}));
			}
		}
		parts.push(this.box(s, open, mod));
		const list = el('div', 'lcQueueList');
		list.append(...parts.slice(0, -1));
		const keep = this.listEl ? this.listEl.scrollTop : 0;
		this.listEl = list;
		this.el.replaceChildren(list, parts[parts.length - 1]);
		list.scrollTop = keep;
	}

	rules(s) {
		const r = [];
		if (s.modes && s.modes.length) r.push(`${s.modes.join(' / ')} maps`);
		if (s.maxDuration) r.push(`up to ${lengthText(s.maxDuration)}`);
		if (s.minDuration) r.push(`at least ${lengthText(s.minDuration)}`);
		if (s.maxPerUser) r.push(`${s.maxPerUser} per person`);
		if (s.cooldown) r.push(`${s.cooldown} s between requests`);
		if (s.minRole && s.minRole !== 'viewer') r.push(`${s.minRole === 'vip' ? 'VIPs' : s.minRole + 's'} and up`);
		return r.length ? r.join(' · ') : '';
	}

	item(it, {mod = false, position = null, playing = false, past = false, oops = false} = {}) {
		const row = el('div', 'lcReq' + (playing ? ' playing' : '') + (past ? ' past' : '') + (it.status === 'next' ? ' next' : ''));
		const cover = el('img', 'lcReqCover');
		cover.src = it.coverUrl || '';
		cover.alt = '';
		cover.loading = 'lazy';
		const body = el('div', 'lcReqBody');
		const title = el('div', 'lcReqTitle');
		if (position) title.append(el('span', 'lcReqPos', `${position}`));
		const link = el('a', 'lcReqSong', it.songName || it.key);
		link.href = `https://beatsaver.com/maps/${encodeURIComponent(it.key)}`;
		link.target = '_blank';
		link.rel = 'noopener noreferrer';
		title.append(link);
		if (it.songSubName) title.append(el('span', 'lcReqSub', ' ' + it.songSubName));
		const meta = el('div', 'lcReqMeta');
		meta.append(el('span', 'lcChip diff', difficultyLabel(it.difficulty)), el('span', 'lcChip', lengthText(it.duration)));
		if (it.mode && it.mode !== 'Standard') meta.append(el('span', 'lcChip', it.mode));
		if (it.status === 'next') meta.append(el('span', 'lcChip next', 'Up next'));
		if (past) meta.append(el('span', 'lcChip', it.status === 'skipped' ? 'Skipped' : 'Played'));
		meta.append(el('span', 'lcReqBy', `${it.songAuthor ? it.songAuthor + ' · ' : ''}${it.mapper || ''}`));
		body.append(title, meta);
		const by = el('div', 'lcReqBy');
		if (it.requestedBy) {
			const av = el('img', 'lcReqAvatar');
			av.src = it.requestedBy.avatar || '';
			av.alt = '';
			by.append(av, document.createTextNode(`${it.requestedBy.name}`));
		} else by.append(document.createTextNode('Added by a moderator'));
		body.append(by);
		if (it.message) body.append(el('div', 'lcReqNote', it.message));
		row.append(cover, body);
		if (mod && !past) {
			const more = el('button', 'lcIcon lcReqMore', '⋯');
			more.type = 'button';
			more.title = 'Request actions';
			more.addEventListener('click', e => (e.stopPropagation(), this.menu(it, e.currentTarget, playing)));
			row.append(more);
		} else if (oops) {
			const undo = el('button', 'lcLink', 'Remove');
			undo.type = 'button';
			undo.title = 'Remove your latest request (!oops)';
			undo.addEventListener('click', () => this.act('chat', {text: '!oops'}).catch(() => {}));
			row.append(undo);
		}
		return row;
	}

	menu(it, anchor, playing) {
		const panel = this.panel;
		const items = [el('div', 'lcMenuHead', it.songName || it.key)];
		const item = (label, fn, warn = false) => {
			const b = el('button', warn ? 'lcMenuItem warn' : 'lcMenuItem', label);
			b.type = 'button';
			b.addEventListener('click', () => ((panel.menuEl.hidden = true), fn()));
			items.push(b);
		};
		// for a broadcaster playing by hand (PROTOCOL 2.6: queueNext takes the first waiting request as Up next; queueDone
		// moves one to the history)
		const you = this.model.you;
		const streamer = !!you && (you.role === 'broadcaster' || !!you.admin);
		const first = this.model.queue && this.model.queue.items[0];
		if (streamer && first && first.id === it.id && it.status !== 'next') item('Set as Up next', () => this.act('queueNext').catch(() => {}));
		if (streamer && (playing || it.status === 'next')) {
			item('Mark as played', () => this.act('queueDone', {id: it.id}).catch(() => {}));
			item('Skip it', () => this.act('queueDone', {id: it.id, skipped: true}).catch(() => {}), true);
		}
		if (!playing && it.status !== 'next') item('Move to the top', () => this.act('queueMove', {id: it.id, position: 0}).catch(() => {}));
		item('Note…', () => this.note(it));
		if (!playing) item('Remove', () => this.act('queueRemove', {id: it.id}).catch(() => {}), true);
		item('Block this map', () => this.act('queueBlock', {key: it.key}).then(() => this.say(`${it.songName} can't be requested any more.`), () => {}), true);
		if (it.mapper) item(`Block maps by ${it.mapper}`, () => this.act('queueBlock', {mapper: it.mapper}).then(() => this.say(`Maps by ${it.mapper} can't be requested any more.`), () => {}), true);
		if (it.requestedBy && youRank(this.model.you) > 2) item(`Ban ${it.requestedBy.name} from requesting`, () => this.act('requestBan', {userId: it.requestedBy.id}).then(() => this.say(`${it.requestedBy.name} can't request any more.`), () => {}), true);
		panel.openMenu(items, anchor);
	}

	note(it) {
		const text = window.prompt(`A note on ${it.songName || it.key} (empty: none)`, it.message || '');
		if (text === null) return;
		this.act('songMessage', {id: it.id, text: text.slice(0, 200)}).catch(() => {});
	}

	box(s, open, mod) {
		const you = this.model.you;
		const box = el('div', 'lcQueueBox');
		const msg = this.message && Date.now() - this.message.at < 8000 ? this.message : null;
		if (msg) box.append(el('div', msg.bad ? 'lcErr' : 'lcOk', msg.text));
		if (!you || !you.id) {
			box.append(el('div', 'lcLogin', 'Log in on BeatLeader to request maps.'));
			return box;
		}
		const minRank = {viewer: 1, vip: 2, moderator: 3}[s.minRole || 'viewer'] || 1;
		if (youRank(you) < minRank) {
			box.append(el('div', 'lcLogin', `Requests are for ${s.minRole === 'vip' ? 'VIPs' : 'moderators'} here.`));
			return box;
		}
		if (!open && !mod) {
			box.append(el('div', 'lcLogin', 'The queue is closed: requests open again when the streamer opens it.'));
			return box;
		}
		const row = el('div', 'lcInputRow');
		row.append(this.keyInput, this.diff, this.sendBtn);
		box.append(row);
		return box;
	}
}
