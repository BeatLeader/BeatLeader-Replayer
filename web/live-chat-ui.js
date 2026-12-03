// The live view's chat panel: docked right on desktop, a sheet above the bar on phones (closed there at first). The chat
// with its tabs (Chat, Queue, About), the poll / quiz card, the composer with its `!` / `@` dropdowns and emote picker,
// the message actions and the moderation drawer. Watching back, the list shows that recording's messages up to the song
// time and how many came after; the timeline gets a mark per message.

import {ChatModel, canModerate, canSetRoles, outranks, errorText, cantChatText, MAX_TEXT, messageParts, mentionsYou, repliesToYou, commandMatches, composeContext, insertAt, quizPhase, linkParts} from './live-chat.js';
import {QueueView} from './live-queue-ui.js';
import {ChatTools} from './live-chat-tools.js';

// PROTOCOL 2.5: the bot's avatar is the BeatLeader logo
const BOT_AVATAR = 'assets/img/favicon-96x96.png';

const TIMEOUTS = [
	[60, '1 minute'],
	[600, '10 minutes'],
	[3600, '1 hour'],
	[86400, '1 day'],
	[604800, '1 week'],
];
// ms a refusal without a wait stays under the composer
const ERROR_MS = 6000;
const ROLE_BADGE = {broadcaster: ['caster', '★'], moderator: ['mod', 'MOD'], vip: ['vip', 'VIP']};
const SUPPORTER = ['tipper', 'supporter', 'sponsor', 'booster'];

function el(tag, cls, text) {
	const e = document.createElement(tag);
	if (cls) e.className = cls;
	if (text !== undefined) e.textContent = text;
	return e;
}

function addOptions(select, pairs) {
	for (const [v, label] of pairs) {
		const o = el('option', '', label);
		o.value = String(v);
		select.append(o);
	}
}

// A button that asks `sure` first.
function confirmButton(cls, label, sure, onSure) {
	const b = el('button', cls, label);
	b.type = 'button';
	b.addEventListener('click', () => {
		if (b.dataset.sure) onSure();
		else {
			b.dataset.sure = '1';
			b.textContent = sure;
		}
	});
	return b;
}

function urlLink(url) {
	const a = el('a', 'lcUrl', url);
	a.href = url;
	a.target = '_blank';
	a.rel = 'noopener noreferrer nofollow ugc';
	return a;
}

function appendLinked(node, text) {
	for (const p of linkParts(text)) node.append(p.link ? urlLink(p.link) : document.createTextNode(p.text));
}

function clock(ms) {
	const s = Math.max(0, Math.round(ms / 1000));
	return s >= 3600 ? `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}` : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export class ChatPanel {
	// `stream`: ?stream=1 (no chat drawn); `phone`: a narrow page (the chat starts closed, the poll card collapsed)
	constructor(live, {stream = false, phone = false} = {}) {
		this.live = live;
		this.model = new ChatModel();
		this.replyTo = null;
		this.error = null;
		this.modOpen = false;
		this.modList = null;
		this.modLog = [];
		// the viewer's own choice once made, else open on desktop, closed on phones
		const saved = this.restore('liveChatHidden');
		this.hidden = stream || (saved !== null ? saved === '1' : phone);
		this.phone = phone;
		this.pollCollapsed = phone;
		this.stream = stream;
		this.unread = 0;
		this.drawnVersion = -1;
		// picked: the `@` dropdown's picks (ids for chat.mentions)
		this.tab = 'chat';
		this.picked = [];
		this.drop = null;
		this.pickerOpen = false;
		this.showBoard = false;
		this.queueView = new QueueView(this);
		this.tools = new ChatTools(this);
		// the document listeners, removed with the panel
		this.abort = new AbortController();
		this.build();
		const s = live.socket;
		s.on('state', (m, how) => this.onState(m, how));
		s.on('chat', m => this.onChat(m.message));
		s.on('messageDeleted', m => this.model.deleted(m.messageId) && this.draw());
		s.on('userCleared', m => this.model.userCleared(m.userId) && this.draw());
		s.on('chatCleared', () => (this.model.cleared(), this.draw()));
		s.on('pinned', m => (this.model.setPinned(m.message), this.draw()));
		s.on('poll', m => (this.model.setPoll(m.poll), this.draw()));
		s.on('pollVote', m => (this.model.voted(m.pollId, m.option), this.draw()));
		s.on('settings', m => (this.model.setSettings(m.settings), this.draw()));
		s.on('you', m => (this.model.setYou(m.you), this.draw()));
		s.on('channelInfo', m => {
			// a reply comes through its command's promise
			if (m.requestId) return;
			this.model.setInfo(m);
			this.draw(true);
			if (this.modOpen) this.drawMod();
		});
		s.on('queue', m => {
			if (m.requestId) return;
			this.model.setQueue(m);
			this.draw(true);
		});
		s.on('quizResult', m => (this.model.quizResult(m), this.draw(true)));
		s.on('modLog', m => {
			this.modLog.unshift(m.entry);
			this.modLog.length = Math.min(this.modLog.length, 50);
			if (this.modOpen) this.drawMod();
		});
		this.timer = setInterval(() => this.tick(), 1000);
	}

	restore(k) {
		try {
			return localStorage.getItem(k);
		} catch (e) {
			return null;
		}
	}

	save(k, v) {
		try {
			localStorage.setItem(k, v);
		} catch (e) {}
	}

	onState(msg, how = {}) {
		const fetchInfo = this.model.state(msg, !!how.fresh);
		this.live.socket.command('chatHistory', this.model.historyRequest()).then(
			h => (this.model.history(h), this.draw()),
			() => {}
		);
		if (fetchInfo) this.loadInfo();
		if (this.model.has('requests')) this.loadQueue();
		if (canModerate(this.model.you)) this.loadModList();
		this.draw();
	}

	loadInfo() {
		this.live.socket.command('channelInfo').then(
			r => {
				this.model.setInfo(r);
				this.draw(true);
				if (this.modOpen) this.drawMod();
			},
			() => {}
		);
	}

	// a server that refuses it (e.g. to a guest): no Queue tab, no error
	loadQueue() {
		this.live.socket.command('getQueue').then(
			r => ((this.queueRefused = false), this.model.setQueue(r), this.draw(true)),
			e => {
				if (e && e.code === 'closed') return;
				this.queueRefused = true;
				this.draw(true);
			}
		);
	}

	onChat(message) {
		if (!this.model.add(message)) return;
		if (this.hidden || !this.atBottom || this.tab !== 'chat') this.unread++;
		this.draw();
	}

	send() {
		const input = this.inputEl;
		const text = input.value.trim().replace(/[\u0000-\u001f\u007f]+/g, ' ');
		if (!text) return;
		const fields = {text};
		if (this.replyTo) fields.replyTo = this.replyTo.id;
		// the `@` picks whose names are still in the text (PROTOCOL 2.8: the server matches them first)
		const picked = this.picked.filter(p => text.toLowerCase().includes('@' + p.name.toLowerCase())).map(p => p.id);
		if (picked.length) fields.mentions = [...new Set(picked)].slice(0, 10);
		this.sending = true;
		this.closeDrop();
		this.live.socket.command('chat', fields).then(
			() => {
				this.sending = false;
				input.value = '';
				this.replyTo = null;
				this.picked = [];
				this.setError(null);
				this.draw();
			},
			e => {
				this.sending = false;
				this.setError(e);
			}
		);
	}

	vote(option) {
		const p = this.model.poll;
		if (!p || p.status !== 'active' || p.myVote !== null) return;
		this.live.socket.command('vote', {pollId: p.id, option}).catch(e => this.setError(e));
	}

	mod(action, fields = {}) {
		return this.live.socket.command(action, fields).then(
			r => {
				if (/^(ban|unban|timeout|untimeout|setRole)$/.test(action)) this.loadModList();
				if (this.error) this.setError(null);
				return r;
			},
			e => {
				this.setError(e);
				throw e;
			}
		);
	}

	loadModList() {
		this.live.socket.command('modList').then(
			r => {
				this.modList = r;
				if (this.modOpen) this.drawMod();
			},
			() => {}
		);
	}

	setError(e) {
		this.error = e ? {text: errorText(e, this.live.name), at: Date.now(), until: e.retryAfter ? Date.now() + e.retryAfter * 1000 : null, e} : null;
		this.drawComposer();
	}

	build() {
		const root = (this.root = el('aside', 'liveChat glass'));
		root.id = 'liveChat';
		root.setAttribute('aria-label', 'Live chat');
		root.hidden = this.hidden;
		const head = el('div', 'lcHead');
		this.headAvatar = el('img', 'lcAvatar');
		this.headAvatar.alt = '';
		const who = el('div', 'lcWho');
		this.headName = el('div', 'lcName');
		this.headSub = el('div', 'lcSub');
		who.append(this.headName, this.headSub);
		this.gear = el('button', 'lcIcon', '⚙');
		this.gear.type = 'button';
		this.gear.title = 'Moderation';
		this.gear.addEventListener('click', () => this.toggleMod());
		const close = el('button', 'lcIcon', '✕');
		close.type = 'button';
		close.title = 'Hide the chat';
		close.addEventListener('click', () => this.setHidden(true));
		head.append(this.headAvatar, who, el('span', 'lcSpacer'), this.gear, close);
		this.tabsEl = el('div', 'lcTabs');
		this.tabsEl.setAttribute('role', 'tablist');
		this.tabButtons = {};
		for (const [k, label] of [
			['chat', 'Chat'],
			['queue', 'Queue'],
			['about', 'About'],
		]) {
			const b = el('button', 'lcTab', label);
			b.type = 'button';
			b.setAttribute('role', 'tab');
			b.addEventListener('click', () => this.showTab(k));
			this.tabButtons[k] = b;
			this.tabsEl.append(b);
		}
		this.aboutEl = el('div', 'lcAbout');
		this.chatEl = el('div', 'lcView');
		this.modesEl = el('div', 'lcModes');
		this.pinnedEl = el('div', 'lcPinned');
		this.pollEl = el('div', 'lcPoll');
		this.listEl = el('div', 'lcList');
		this.listEl.setAttribute('role', 'log');
		this.listEl.addEventListener('scroll', () => {
			const l = this.listEl;
			this.atBottom = l.scrollHeight - l.scrollTop - l.clientHeight < 24;
			if (this.atBottom && this.unread) {
				this.unread = 0;
				this.drawButton();
			}
		});
		this.atBottom = true;
		this.newBar = el('button', 'lcNew');
		this.newBar.type = 'button';
		this.newBar.hidden = true;
		this.newBar.addEventListener('click', () => (this.live.following ? this.scrollDown() : this.live.goLive()));
		const composer = (this.composerEl = el('div', 'lcComposer'));
		this.replyEl = el('div', 'lcReplyTo');
		this.errEl = el('div', 'lcErr');
		const row = el('div', 'lcInputRow');
		const input = (this.inputEl = el('input', 'lcInput'));
		input.type = 'text';
		input.maxLength = MAX_TEXT;
		input.placeholder = 'Send a message';
		input.setAttribute('aria-label', 'Chat message');
		input.addEventListener('keydown', e => {
			// the page's hotkeys stay off while typing
			e.stopPropagation();
			if (this.drop && this.drop.items.length) {
				if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
					e.preventDefault();
					const n = this.drop.items.length;
					this.drop.at = (this.drop.at + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
					this.drawDrop();
					return;
				}
				if (e.key === 'Enter' || e.key === 'Tab') {
					e.preventDefault();
					this.pickDrop(this.drop.at);
					return;
				}
				if (e.key === 'Escape') {
					e.preventDefault();
					this.closeDrop();
					return;
				}
			}
			if (e.key === 'Enter') {
				e.preventDefault();
				this.send();
			} else if (e.key === 'Escape') {
				this.replyTo = null;
				this.pickerOpen = false;
				this.drawComposer();
			}
		});
		input.addEventListener('input', () => (this.drawCount(), this.updateDrop()));
		input.addEventListener('click', () => this.updateDrop());
		input.addEventListener('blur', () => setTimeout(() => document.activeElement !== input && this.closeDrop(), 150));
		this.emoteBtn = el('button', 'lcIcon lcEmoteBtn', '☺');
		this.emoteBtn.type = 'button';
		this.emoteBtn.title = 'Emotes';
		this.emoteBtn.setAttribute('aria-label', 'Emotes');
		this.emoteBtn.addEventListener('click', e => {
			e.stopPropagation();
			this.pickerOpen = !this.pickerOpen;
			this.drawPicker();
		});
		this.sendBtn = el('button', 'lcSend', 'Send');
		this.sendBtn.type = 'button';
		this.sendBtn.addEventListener('click', () => this.send());
		row.append(this.emoteBtn, input, this.sendBtn);
		this.countEl = el('div', 'lcCount');
		this.loginEl = el('div', 'lcLogin');
		// the dropdown and the emote picker sit above the composer
		this.dropEl = el('div', 'lcDrop glass');
		this.dropEl.hidden = true;
		this.dropEl.setAttribute('role', 'listbox');
		this.pickerEl = el('div', 'lcPicker glass');
		this.pickerEl.hidden = true;
		composer.append(this.dropEl, this.pickerEl, this.replyEl, this.errEl, row, this.countEl, this.loginEl);
		this.chatEl.append(this.modesEl, this.pinnedEl, this.pollEl, this.listEl, this.newBar, composer);
		root.append(head, this.tabsEl, this.chatEl, this.queueView.el, this.aboutEl);
		const signal = this.abort.signal;
		document.addEventListener(
			'click',
			e => {
				if (this.pickerOpen && !this.pickerEl.contains(e.target) && e.target !== this.emoteBtn) {
					this.pickerOpen = false;
					this.drawPicker();
				}
			},
			{signal}
		);
		this.modEl = el('div', 'liveMod glass');
		this.modEl.hidden = true;
		this.menuEl = el('div', 'lcMenu glass');
		this.menuEl.hidden = true;
		document.addEventListener(
			'click',
			e => {
				if (!this.menuEl.hidden && !this.menuEl.contains(e.target)) this.menuEl.hidden = true;
			},
			{signal}
		);
		if (!this.stream) document.body.append(root, this.modEl, this.menuEl);
		// the bar's chat button with the unread count
		const b = (this.button = el('button', 'barButton lcButton'));
		b.type = 'button';
		b.title = 'Chat (C)';
		b.innerHTML = '<span aria-hidden="true">\u{1F4AC}</span><span class="lcBadge" hidden></span>';
		b.addEventListener('click', () => this.setHidden(!this.hidden));
		const right = document.getElementById('barRight');
		if (right && !this.stream) right.insertBefore(b, right.firstChild);
		document.addEventListener(
			'keydown',
			e => {
				if (e.code === 'KeyC' && !e.ctrlKey && !e.metaKey && !e.altKey && !(e.target && /INPUT|TEXTAREA/.test(e.target.tagName))) this.setHidden(!this.hidden);
			},
			{signal}
		);
		document.documentElement.classList.toggle('liveChatOpen', !this.hidden && !this.stream);
	}

	// the live view left: the panel, its bar button, listeners and timers gone
	destroy() {
		this.abort.abort();
		clearInterval(this.timer);
		clearTimeout(this.dropTimer);
		for (const e of [this.root, this.modEl, this.menuEl, this.button]) if (e) e.remove();
		document.documentElement.classList.remove('liveChatOpen');
	}

	setHidden(on) {
		this.hidden = !!on;
		this.root.hidden = this.hidden;
		if (this.hidden) this.modEl.hidden = true;
		else {
			this.unread = 0;
			this.scrollDown();
		}
		this.save('liveChatHidden', this.hidden ? '1' : '0');
		document.documentElement.classList.toggle('liveChatOpen', !this.hidden && !this.stream);
		this.drawButton();
	}

	toggleMod() {
		this.modOpen = !this.modOpen;
		this.gear.classList.toggle('on', this.modOpen);
		this.modEl.hidden = !this.modOpen;
		if (this.modOpen) {
			this.loadModList();
			this.drawMod();
		}
	}

	scrollDown() {
		this.listEl.scrollTop = this.listEl.scrollHeight;
		this.atBottom = true;
	}

	tick() {
		// countdowns: the poll's time left, a timeout, an error's retry
		const p = this.model.poll;
		if ((p && p.status === 'active') || this.error || (this.model.you && this.model.you.timeoutUntil)) this.draw(true);
	}

	// live.js calls it every 250 ms; it redraws only when the model or the view's time changed (or `force`).
	draw(force = false) {
		if (this.stream) return;
		const m = this.model;
		const live = this.live;
		const l = live.page.load();
		const back = !!(l && l.live && l.live.kind === 'map' && !live.following);
		const t = back ? live.page.currentTime() : 0;
		const key = `${m.version}|${back ? l.live.recordingId + ':' + Math.floor(t) : 'live'}|${this.hidden}|${this.tab}`;
		if (!force && key === this.drawnVersion) return;
		this.drawnVersion = key;
		const c = live.channel || {};
		this.headName.textContent = live.name;
		const avatar = c.avatar || (live.profile && live.profile.avatar) || '';
		if (avatar && this.headAvatar.src !== avatar) this.headAvatar.src = avatar;
		const viewers = typeof c.viewers === 'number' ? ` · ${c.viewers} watching` : '';
		this.headSub.textContent = back ? `Chat at ${clock(t * 1000)} of this map` : canModerate(m.you) ? `You moderate this chat${viewers}` : `${c.activity === 'map' ? 'Playing' : c.activity === 'menu' ? 'In the menu' : 'Offline'}${viewers}`;
		this.gear.hidden = !canModerate(m.you);
		// the queue while requests are on, about with a description (or for its editor)
		const q = m.queue;
		const queueOn = m.has('requests') && !this.queueRefused && !!((m.info && m.info.requests && m.info.requests.enabled) || (q && q.enabled));
		const about = m.info && m.info.about;
		const aboutOn = m.has('about') && !!((about && (about.description || (about.links || []).length)) || this.tools.canEditAbout());
		if (this.tab === 'queue' && !queueOn) this.tab = 'chat';
		if (this.tab === 'about' && !aboutOn) this.tab = 'chat';
		this.tabsEl.hidden = !queueOn && !aboutOn;
		this.tabButtons.queue.hidden = !queueOn;
		this.tabButtons.about.hidden = !aboutOn;
		this.tabButtons.queue.textContent = q && q.items.length ? `Queue · ${q.items.length}` : 'Queue';
		for (const [k, b] of Object.entries(this.tabButtons)) {
			b.classList.toggle('active', k === this.tab);
			b.setAttribute('aria-selected', String(k === this.tab));
		}
		this.chatEl.hidden = this.tab !== 'chat';
		this.queueView.el.hidden = this.tab !== 'queue';
		this.aboutEl.hidden = this.tab !== 'about';
		if (this.tab === 'queue') this.queueView.draw();
		if (this.tab === 'about') this.drawAbout();
		const s = m.settings;
		const modes = [];
		if (!s.enabled) modes.push('Chat off');
		if (s.slowMode > 0) modes.push(`Slow mode ${s.slowMode} s`);
		if (s.friendsOnly) modes.push('Friends only');
		if (s.supportersOnly) modes.push('Supporters only');
		if (s.emoteOnly) modes.push('Emotes only');
		if (!s.linksAllowed) modes.push('No links');
		this.modesEl.replaceChildren(...modes.map(x => el('span', 'lcMode', x)));
		this.pinnedEl.hidden = !m.pinned;
		if (m.pinned) {
			const by = el('span', 'lcBy', '\u{1F4CC} Pinned');
			const text = el('span', 'lcPinnedText');
			this.fillText(text, m.pinned);
			const parts = [by, el('span', 'lcPinnedUser', m.pinned.user ? m.pinned.user.name + ': ' : ''), text];
			if (canModerate(m.you)) {
				const un = el('button', 'lcLink', 'Unpin');
				un.type = 'button';
				un.addEventListener('click', () => this.mod('unpin'));
				parts.push(un);
			}
			this.pinnedEl.replaceChildren(...parts);
		}
		this.drawPoll();
		this.drawList(back, l, t);
		this.drawComposer();
		this.drawButton();
		this.drawMarks(l);
	}

	// The timeline's chat marks of the recording that plays.
	drawMarks(l) {
		if (!this.marksEl) {
			const track = document.getElementById('timelineTrack');
			if (!track) return;
			this.marksEl = el('div', 'lcMarks');
			this.marksEl.setAttribute('aria-hidden', 'true');
			track.append(this.marksEl);
		}
		const d = this.live.page.duration ? this.live.page.duration() : 0;
		const rid = l && l.live && l.live.kind === 'map' ? l.live.recordingId : null;
		const marks = rid !== null && d > 0 ? this.model.marks(rid) : [];
		const key = `${rid}|${marks.length}|${Math.round(d)}`;
		if (key === this.marksKey) return;
		this.marksKey = key;
		this.marksEl.replaceChildren(
			...marks.map(t => {
				const m = el('span', 'lcMark');
				m.style.left = `${Math.min(100, Math.max(0, (100 * t) / d))}%`;
				return m;
			})
		);
	}

	// Mentions, emotes, a command's word marked and http(s) links as links.
	fillText(node, m) {
		const you = this.model.you || {};
		const parts = messageParts(m, {youId: you.id || null, youName: you.name || null, emotes: this.model.emotes});
		let first = !!(m && m.command);
		for (const p of parts) {
			if (p.mention) node.append(el('span', p.me ? 'lcAt lcAtMe' : 'lcAt', '@' + p.mention.name));
			else if (p.emote) node.append(this.emoteImg(p.emote));
			else if (first) {
				// the command's word, e.g. `!bsr` (PROTOCOL 2.5 message.command)
				const w = /^(\S+)([\s\S]*)$/.exec(p.text);
				if (w) {
					node.append(el('span', 'lcCmd', w[1]));
					appendLinked(node, w[2]);
				} else appendLinked(node, p.text);
			} else appendLinked(node, p.text);
			first = false;
		}
	}

	emoteImg(e, cls = 'lcEmote') {
		const img = el('img', cls);
		img.src = e.url;
		img.alt = e.code;
		img.title = e.code;
		img.loading = 'lazy';
		img.decoding = 'async';
		img.draggable = false;
		return img;
	}

	drawPoll() {
		const p = this.model.poll;
		this.pollEl.hidden = !p;
		if (!p) return;
		if (p.kind === 'quiz') return this.drawQuiz(p);
		this.pollEl.classList.remove('quiz');
		const total = p.totalVotes || 0;
		const active = p.status === 'active';
		const head = el('button', 'lcQ', p.question);
		head.type = 'button';
		head.title = this.pollCollapsed ? 'Show the poll' : 'Collapse the poll';
		head.setAttribute('aria-expanded', String(!this.pollCollapsed));
		head.addEventListener('click', () => {
			this.pollCollapsed = !this.pollCollapsed;
			this.drawPoll();
		});
		const left = active ? `${clock((p.endsAt || 0) - this.live.socket.serverNow())} left` : p.status === 'cancelled' ? 'Cancelled' : 'Ended';
		head.append(el('span', 'lcQSub', left + (this.pollCollapsed ? ' ▾' : ' ▴')));
		this.pollEl.classList.toggle('collapsed', this.pollCollapsed);
		if (this.pollCollapsed) {
			// one line: the viewer's vote, else the leader (or the winner), and how to open it
			const opts = p.options || [];
			const mine = opts.find(o => o.id === p.myVote);
			const lead = opts.reduce((a, o) => (!a || o.votes > a.votes ? o : a), null);
			const line = mine ? `You voted ${mine.text}` : !active && p.winner !== null && p.winner !== undefined ? `Winner: ${(opts.find(o => o.id === p.winner) || {}).text}` : lead && total ? `Leading: ${lead.text} · ${total} votes` : active ? 'Tap to vote' : `${total} votes`;
			this.pollEl.replaceChildren(head, el('div', 'lcPollFoot', line));
			return;
		}
		const opts = (p.options || []).map(o => {
			const b = el('button', 'lcOpt');
			b.type = 'button';
			const pct = total ? Math.round((100 * o.votes) / total) : 0;
			const fill = el('span', 'lcFill');
			fill.style.width = pct + '%';
			const mine = p.myVote === o.id;
			const win = !active && p.winner === o.id;
			b.append(fill, el('span', 'lcOptText', o.text + (mine ? ' ✓' : '') + (win ? ' \u{1F3C6}' : '')), el('span', 'lcPct', `${o.votes} · ${pct}%`));
			b.classList.toggle('mine', mine);
			b.classList.toggle('win', win);
			const you = this.model.you;
			b.disabled = !active || p.myVote !== null || !you || !you.id || you.banned;
			b.addEventListener('click', () => this.vote(o.id));
			return b;
		});
		const you = this.model.you;
		const foot = el('div', 'lcPollFoot', `${total} vote${total === 1 ? '' : 's'}${active ? (p.myVote !== null ? ' · your vote is final' : you && you.id ? '' : ' · log in to vote') : ''}`);
		const parts = [head, ...opts, foot];
		if (active && canModerate(you)) {
			const end = el('button', 'lcLink', 'End now');
			end.type = 'button';
			end.addEventListener('click', () => this.mod('endPoll', {pollId: p.id}));
			const cancel = el('button', 'lcLink', 'Cancel');
			cancel.type = 'button';
			cancel.addEventListener('click', () => this.mod('endPoll', {pollId: p.id, cancel: true}));
			foot.append(' ', end, ' ', cancel);
		}
		this.pollEl.replaceChildren(...parts);
	}

	// PROTOCOL 2.4: hideVotes hides the counts while voting; once revealed: the right option, how many got it, the first
	// right guessers and the viewer's result. Moderators reveal it.
	drawQuiz(p) {
		this.pollEl.classList.add('quiz');
		const phase = quizPhase(p);
		const you = this.model.you;
		const opts = p.options || [];
		const total = p.totalVotes || 0;
		const voting = phase === 'voting';
		const head = el('button', 'lcQ');
		head.type = 'button';
		head.append(el('span', 'lcQuizTag', 'QUIZ'), document.createTextNode(' ' + p.question));
		head.setAttribute('aria-expanded', String(!this.pollCollapsed));
		head.addEventListener('click', () => {
			this.pollCollapsed = !this.pollCollapsed;
			this.drawPoll();
		});
		const left = voting ? `${clock((p.endsAt || 0) - this.live.socket.serverNow())} left` : phase === 'closed' ? 'Voting closed' : phase === 'revealed' ? 'Answer' : 'Cancelled';
		head.append(el('span', 'lcQSub', left + (this.pollCollapsed ? ' ▾' : ' ▴')));
		this.pollEl.classList.toggle('collapsed', this.pollCollapsed);
		const result = this.model.quizResults.get(p.id) || null;
		const right = phase === 'revealed' ? opts.find(o => o.id === p.correct) : null;
		const resultLine = () => {
			if (phase !== 'revealed') return null;
			if (result) return result.correct ? `You got it! ${result.points} point${result.points === 1 ? '' : 's'} · #${result.rank}` : `Not this time · ${result.points} point${result.points === 1 ? '' : 's'} · #${result.rank}`;
			if (p.myVote !== null && p.myVote !== undefined) return p.myVote === p.correct ? 'You got it!' : 'Not this time.';
			return null;
		};
		if (this.pollCollapsed) {
			const mine = opts.find(o => o.id === p.myVote);
			const line = phase === 'revealed' ? `Answer: ${right ? right.text : '?'}${resultLine() ? ' · ' + resultLine() : ''}` : mine ? `Your guess: ${mine.text}` : voting ? 'Tap to guess' : `${total} guesses`;
			this.pollEl.replaceChildren(head, el('div', 'lcPollFoot', line));
			return;
		}
		const parts = [head];
		const counts = !(voting && p.hideVotes) && phase !== 'cancelled';
		for (const o of opts) {
			const b = el('button', 'lcOpt');
			b.type = 'button';
			const votes = typeof o.votes === 'number' ? o.votes : null;
			const pct = counts && votes !== null && total ? Math.round((100 * votes) / total) : 0;
			const fill = el('span', 'lcFill');
			fill.style.width = (counts ? pct : 0) + '%';
			const mine = p.myVote === o.id;
			const isRight = phase === 'revealed' && p.correct === o.id;
			const label = o.text + (mine ? ' · your guess' : '');
			b.append(fill, el('span', 'lcOptText', (isRight ? '✓ ' : '') + label), el('span', 'lcPct', counts && votes !== null ? `${votes} · ${pct}%` : ''));
			b.classList.toggle('mine', mine);
			b.classList.toggle('right', isRight);
			b.classList.toggle('wrong', phase === 'revealed' && mine && !isRight);
			b.disabled = !voting || p.myVote !== null || !you || !you.id || you.banned;
			b.addEventListener('click', () => this.vote(o.id));
			parts.push(b);
		}
		const foot = el('div', 'lcPollFoot');
		if (voting) foot.textContent = `${total} guess${total === 1 ? '' : 'es'}${p.hideVotes ? ' · the votes show when voting closes' : ''}${p.myVote !== null && p.myVote !== undefined ? ' · your guess is final' : you && you.id ? '' : ' · log in to guess'}`;
		else if (phase === 'closed') foot.textContent = `${total} guess${total === 1 ? '' : 'es'} · waiting for the answer`;
		else if (phase === 'revealed') {
			foot.textContent = `${p.correctVotes || 0} of ${total} got it`;
			const winners = p.winners || [];
			if (winners.length) {
				const w = el('div', 'lcWinners');
				w.append(el('span', 'lcWinLabel', 'First right: '), document.createTextNode(winners.slice(0, 5).map(u => u.name).join(', ') + (winners.length > 5 ? ` +${winners.length - 5}` : '')));
				parts.push(w);
			}
			const r = resultLine();
			if (r) parts.push(el('div', 'lcQuizResult ' + ((result ? result.correct : p.myVote === p.correct) ? 'right' : 'wrong'), r));
		} else foot.textContent = 'This quiz was cancelled.';
		parts.push(foot);
		const acts = el('div', 'lcPollActs');
		const board = el('button', 'lcLink', this.showBoard ? 'Hide the leaderboard' : 'Leaderboard');
		board.type = 'button';
		board.addEventListener('click', () => {
			this.showBoard = !this.showBoard;
			if (this.showBoard) this.loadLeaderboard();
			this.drawPoll();
		});
		if (!this.boardRefused) acts.append(board);
		if (canModerate(you) && (voting || phase === 'closed')) {
			if (voting) {
				const end = el('button', 'lcLink', 'Close voting');
				end.type = 'button';
				end.addEventListener('click', () => this.mod('endPoll', {pollId: p.id}));
				acts.append(end);
			}
			const reveal = el('button', 'lcLink', 'Reveal…');
			reveal.type = 'button';
			reveal.addEventListener('click', e => this.revealMenu(p, e.currentTarget));
			const cancel = el('button', 'lcLink', 'Cancel');
			cancel.type = 'button';
			cancel.addEventListener('click', () => this.mod('endPoll', {pollId: p.id, cancel: true}));
			acts.append(reveal, cancel);
		}
		parts.push(acts);
		if (this.showBoard) parts.push(this.boardNode());
		this.pollEl.replaceChildren(...parts);
	}

	// revealQuiz's `correct` is needed when the quiz was made without one (the server keeps the one it has otherwise).
	revealMenu(p, anchor) {
		const items = [el('div', 'lcMenuHead', 'Reveal the answer')];
		for (const o of p.options || []) {
			const b = el('button', 'lcMenuItem', o.text);
			b.type = 'button';
			b.addEventListener('click', () => ((this.menuEl.hidden = true), this.mod('revealQuiz', {pollId: p.id, correct: o.id})));
			items.push(b);
		}
		this.openMenu(items, anchor);
	}

	// refused (e.g. to a guest): the leaderboard's link goes, no error
	loadLeaderboard() {
		this.live.socket.command('quizLeaderboard', {limit: 10}).then(
			r => (this.model.setLeaderboard(r), this.drawPoll()),
			e => {
				if (e && e.code === 'closed') return;
				this.boardRefused = true;
				this.showBoard = false;
				this.drawPoll();
			}
		);
	}

	boardNode() {
		const lb = this.model.leaderboard;
		const box = el('div', 'lcBoard');
		box.append(el('div', 'lcSec', 'Quiz leaderboard'));
		if (!lb) {
			box.append(el('div', 'lcNone', 'Loading…'));
			return box;
		}
		if (!lb.entries.length) box.append(el('div', 'lcNone', 'No points yet: the first right guess scores.'));
		lb.entries.forEach((e, k) => {
			const row = el('div', 'lcBoardRow' + (this.model.you && e.user && e.user.id === this.model.you.id ? ' me' : ''));
			row.append(el('span', 'lcRank', `${k + 1}`), el('span', 'lcPersonName', e.user ? e.user.name : '?'), el('span', 'lcPersonWhat', `${e.points} pt · ${e.correct}/${e.answered}`));
			box.append(row);
		});
		if (lb.you && !lb.entries.some(e => this.model.you && e.user && e.user.id === this.model.you.id)) box.append(el('div', 'lcBoardRow me', `You: #${lb.you.rank} · ${lb.you.points} pt`));
		if (this.tools.canResetBoard()) box.append(confirmButton('lcLink warn', 'Reset the leaderboard', 'Reset everyone’s points?', () => this.mod('resetQuizLeaderboard').then(() => this.loadLeaderboard(), () => {})));
		return box;
	}

	drawList(back, l, t) {
		const {list, later} = this.model.visible(back ? {live: false, recordingId: l.live.recordingId, t} : {live: true});
		const stick = this.atBottom;
		const me = this.model.you;
		const nodes = list.slice(-200).map(m => this.messageNode(m, me));
		if (!nodes.length) nodes.push(el('div', 'lcEmpty', back ? 'No messages at this point of the map.' : 'No messages yet. Say hi!'));
		this.listEl.replaceChildren(...nodes);
		if (stick) this.scrollDown();
		const pending = back ? later : this.unread;
		this.newBar.hidden = !pending;
		this.newBar.textContent = back ? `${later} newer message${later === 1 ? '' : 's'} · Go live` : `${pending} new message${pending === 1 ? '' : 's'}`;
	}

	messageNode(m, me) {
		const row = el('div', 'lcMsg');
		row.dataset.id = m.id;
		const bot = m.kind === 'bot';
		if (me && m.user && m.user.id === me.id) row.classList.add('me');
		// PROTOCOL 2.1's highlights: a reply to the viewer, else a mention of the viewer
		const reply = repliesToYou(m, me);
		const mention = !reply && mentionsYou(m, me);
		if (reply) row.classList.add('replyMe');
		if (mention) row.classList.add('mention');
		if (bot) row.classList.add('bot');
		if (m.replyTo) {
			const r = el('div', 'lcReply');
			r.append(reply ? el('span', 'lcReplyTag', '↩ to you') : '', document.createTextNode(`${m.replyTo.userName}: ${m.replyTo.text}`));
			row.append(r);
		} else if (mention) row.append(el('div', 'lcReply lcMentionTag', '@ mentions you'));
		if (typeof m.songTime === 'number') row.append(el('span', 'lcTime', clock(m.songTime * 1000)));
		const u = m.user || {};
		if (bot) {
			const logo = el('img', 'lcBotAvatar');
			logo.src = BOT_AVATAR;
			logo.alt = '';
			row.append(logo, el('span', 'lcRole bot', 'BOT'));
		}
		const badge = ROLE_BADGE[u.role];
		if (badge) row.append(el('span', 'lcRole ' + badge[0], badge[1]));
		if ((u.badges || []).some(b => SUPPORTER.includes(b))) row.append(el('span', 'lcRole sup', '♥'));
		const name = el('button', 'lcUser ' + (bot ? 'bot' : badge ? badge[0] : 'viewer'), u.name || u.id);
		name.type = 'button';
		if (!bot) name.addEventListener('click', e => this.userMenu(u, e.currentTarget, m));
		row.append(name, document.createTextNode(' '));
		const text = el('span', 'lcText');
		this.fillText(text, m);
		row.append(text);
		const acts = el('div', 'lcActions');
		const act = (label, fn, warn = false) => {
			const b = el('button', warn ? 'lcAct warn' : 'lcAct', label);
			b.type = 'button';
			b.addEventListener('click', e => (e.stopPropagation(), fn(e)));
			acts.append(b);
		};
		if (me && me.id && me.canChat) act('Reply', () => ((this.replyTo = m), this.drawComposer(), this.inputEl.focus()));
		if (canModerate(me)) {
			act('Pin', () => this.mod('pin', {messageId: m.id}));
			if (u.id === me.id || outranks(me, u)) act('Delete', () => this.mod('deleteMessage', {messageId: m.id}), true);
			if (outranks(me, u) && !bot) {
				act('Timeout ▾', e => this.timeoutMenu(u, e.currentTarget), true);
				act('Ban', () => this.mod('ban', {userId: u.id}), true);
			}
		}
		if (acts.childNodes.length) row.append(acts);
		return row;
	}

	timeoutMenu(user, anchor) {
		const items = [el('div', 'lcMenuHead', `Time out ${user.name}`), ...TIMEOUTS.map(([s, label]) => {
			const b = el('button', 'lcMenuItem', label);
			b.type = 'button';
			b.addEventListener('click', () => ((this.menuEl.hidden = true), this.mod('timeout', {userId: user.id, duration: s})));
			return b;
		})];
		this.openMenu(items, anchor);
	}

	userMenu(user, anchor, message) {
		const me = this.model.you;
		const items = [el('div', 'lcMenuHead', `${user.name}${user.role && user.role !== 'viewer' ? ' · ' + user.role : ''}`)];
		const item = (label, fn, warn = false) => {
			const b = el('button', warn ? 'lcMenuItem warn' : 'lcMenuItem', label);
			b.type = 'button';
			b.addEventListener('click', () => ((this.menuEl.hidden = true), fn()));
			items.push(b);
		};
		item('Mention', () => {
			// the name as it is (PROTOCOL 2.8: names may hold spaces), its id picked for the server's match
			const v = this.inputEl.value;
			this.inputEl.value = `${v}${v && !v.endsWith(' ') ? ' ' : ''}@${user.name} `;
			this.picked.push({id: user.id, name: String(user.name)});
			this.inputEl.focus();
		});
		if (me && me.canChat) item('Reply', () => ((this.replyTo = message), this.drawComposer(), this.inputEl.focus()));
		item('Profile', () => window.open(`https://beatleader.com/u/${encodeURIComponent(user.id)}`, '_blank', 'noopener'));
		if (canModerate(me) && outranks(me, user)) {
			for (const [s, label] of TIMEOUTS.slice(0, 3)) item(`Time out ${label}`, () => this.mod('timeout', {userId: user.id, duration: s}), true);
			item('Ban from this chat', () => this.mod('ban', {userId: user.id}), true);
		}
		if (canSetRoles(me) && user.role !== 'broadcaster') {
			for (const role of ['moderator', 'vip', 'viewer']) if (user.role !== role) item(role === 'viewer' ? 'Make a viewer' : `Make ${role === 'vip' ? 'a VIP' : 'a moderator'}`, () => this.mod('setRole', {userId: user.id, role}));
		}
		this.openMenu(items, anchor);
	}

	openMenu(items, anchor) {
		this.menuEl.replaceChildren(...items);
		this.menuEl.hidden = false;
		const r = anchor.getBoundingClientRect();
		const w = 200;
		this.menuEl.style.left = Math.max(8, Math.min(window.innerWidth - w - 8, r.left)) + 'px';
		this.menuEl.style.top = Math.max(8, Math.min(window.innerHeight - 280, r.bottom + 4)) + 'px';
	}

	drawComposer() {
		const you = this.model.you;
		const blocked = cantChatText(you, this.live.name);
		const anon = !you || !you.id;
		this.loginEl.hidden = !anon;
		if (anon) this.loginEl.innerHTML = '<a href="https://beatleader.com/signin" target="_blank" rel="noopener">Log in on BeatLeader</a> to chat and vote. Guests can watch and read the chat.';
		this.inputEl.disabled = !!blocked || this.sending;
		this.sendBtn.disabled = !!blocked || this.sending;
		this.inputEl.parentNode.hidden = anon;
		this.inputEl.placeholder = blocked && !anon ? blocked : this.replyTo ? `Reply to ${this.replyTo.user.name}` : 'Send a message';
		this.replyEl.hidden = !this.replyTo;
		if (this.replyTo) {
			const x = el('button', 'lcLink', '✕');
			x.type = 'button';
			x.title = 'Not a reply';
			x.addEventListener('click', () => ((this.replyTo = null), this.drawComposer()));
			this.replyEl.replaceChildren(el('span', '', `↳ Replying to ${this.replyTo.user.name}: ${String(this.replyTo.text).slice(0, 80)}`), x);
		}
		const e = this.error;
		// a refusal with a wait goes when the wait is over; one without, after ERROR_MS
		if (e && (e.until ? Date.now() > e.until : Date.now() - e.at > ERROR_MS)) this.error = null;
		const live = this.error;
		this.errEl.hidden = !live;
		if (live) {
			const left = live.until ? Math.max(0, Math.ceil((live.until - Date.now()) / 1000)) : 0;
			this.errEl.textContent = live.until ? errorText({...live.e, retryAfter: left}, this.live.name) : live.text;
		}
		this.drawCount();
		this.drawPicker();
	}

	drawCount() {
		const n = [...this.inputEl.value].length;
		this.countEl.textContent = n > MAX_TEXT - 100 ? `${n} / ${MAX_TEXT}` : '';
	}

	showTab(k) {
		this.tab = k;
		if (k === 'queue' && !this.model.queue && this.model.has('requests')) this.loadQueue();
		if (k === 'chat') {
			this.unread = 0;
			this.drawButton();
		}
		this.draw(true);
		if (k === 'chat') this.scrollDown();
	}

	// PROTOCOL 2.9: plain text, its URLs linked. Rebuilt only when the info or the editing state changed (a rebuild would
	// take the editor's focus).
	drawAbout(force = false) {
		const key = `${this.model.infoVersion}|${this.tools.editingAbout}|${this.tools.canEditAbout()}`;
		if (!force && key === this.aboutKey) return;
		this.aboutKey = key;
		const about = (this.model.info && this.model.info.about) || {description: '', links: []};
		const parts = [];
		if (this.tools.editingAbout) {
			parts.push(this.tools.aboutForm(about));
		} else {
			const d = el('div', 'lcAboutText');
			appendLinked(d, about.description || '');
			if (!about.description) d.append(el('span', 'lcNone', 'No description yet.'));
			parts.push(d);
			if ((about.links || []).length) {
				const links = el('div', 'lcAboutLinks');
				for (const l of about.links) {
					const a = el('a', 'lcAboutLink', l.title);
					a.href = l.url;
					a.target = '_blank';
					a.rel = 'noopener noreferrer nofollow';
					a.title = l.url;
					links.append(a);
				}
				parts.push(links);
			}
			if (this.tools.canEditAbout()) {
				const edit = el('button', 'lcBtn', 'Edit');
				edit.type = 'button';
				edit.addEventListener('click', () => ((this.tools.editingAbout = true), this.drawAbout()));
				parts.push(edit);
			}
		}
		this.aboutEl.replaceChildren(...parts);
	}

	// The `!` command list or the `@` people list for the composer's caret.
	updateDrop() {
		const input = this.inputEl;
		const ctx = composeContext(input.value, input.selectionEnd === null ? input.value.length : input.selectionEnd);
		if (!ctx) return this.closeDrop();
		if (ctx.kind === 'command') {
			if (!this.model.has('commands')) return this.closeDrop();
			const items = commandMatches(this.model.info && this.model.info.commands, this.model.you, ctx.query).slice(0, 12);
			this.drop = {ctx, items: items.map(c => ({kind: 'command', c})), at: 0};
			return this.drawDrop();
		}
		if (!this.model.has('mentions')) return this.closeDrop();
		// the server's chatters (PROTOCOL 2.8); the last answer stays while the next is asked for
		const query = ctx.query;
		const token = (this.dropToken = (this.dropToken || 0) + 1);
		if (!this.drop || this.drop.ctx.kind !== 'mention') this.drop = {ctx, items: [], at: 0};
		this.drop.ctx = ctx;
		clearTimeout(this.dropTimer);
		this.dropTimer = setTimeout(() => {
			this.live.socket.command('chatters', query ? {query: query.trim(), limit: 8} : {limit: 8}).then(
				r => {
					if (token !== this.dropToken || !this.drop || this.drop.ctx.kind !== 'mention') return;
					const you = this.model.you;
					const list = (r.chatters || []).filter(u => !you || u.id !== you.id);
					this.drop.items = list.map(u => ({kind: 'mention', u}));
					this.drop.at = Math.min(this.drop.at, Math.max(0, list.length - 1));
					this.drawDrop();
				},
				() => {}
			);
		}, query ? 120 : 0);
		this.drawDrop();
	}

	drawDrop() {
		const d = this.drop;
		this.dropEl.hidden = !d || !d.items.length;
		if (this.dropEl.hidden) return;
		this.dropEl.replaceChildren(
			...d.items.map((it, k) => {
				const b = el('button', 'lcDropItem' + (k === d.at ? ' at' : ''));
				b.type = 'button';
				b.setAttribute('role', 'option');
				b.setAttribute('aria-selected', String(k === d.at));
				if (it.kind === 'command') {
					const c = it.c;
					b.append(el('span', 'lcCmd', c.alias || c.name),el('span', 'lcDropSub', c.usage && c.usage !== c.name ? c.usage.replace(/^\S+\s*/, '') : ''), el('span', 'lcDropDesc', c.description || (c.kind === 'streamer' ? "The streamer's command" : '')));
					if (c.kind !== 'builtin') b.append(el('span', 'lcDropKind', c.kind === 'streamer' ? 'streamer' : 'custom'));
				} else {
					const u = it.u;
					const badge = ROLE_BADGE[u.role];
					const img = el('img', 'lcDropAvatar');
					img.src = u.avatar || '';
					img.alt = '';
					b.append(img, badge ? el('span', 'lcRole ' + badge[0], badge[1]) : '', el('span', 'lcDropName', u.name), el('span', 'lcDropSub', u.online ? 'here' : 'left'));
					b.classList.toggle('away', !u.online);
				}
				b.addEventListener('mousedown', e => e.preventDefault());
				b.addEventListener('click', () => this.pickDrop(k));
				return b;
			})
		);
	}

	pickDrop(k) {
		const d = this.drop;
		const it = d && d.items[k];
		if (!it) return;
		const input = this.inputEl;
		const insert = it.kind === 'command' ? it.c.name : '@' + it.u.name;
		if (it.kind === 'mention') this.picked.push({id: it.u.id, name: String(it.u.name)});
		const r = insertAt(input.value, d.ctx.start, d.ctx.end, insert);
		input.value = r.text;
		input.focus();
		input.setSelectionRange(r.caret, r.caret);
		this.closeDrop();
		this.drawCount();
	}

	closeDrop() {
		clearTimeout(this.dropTimer);
		this.dropToken = (this.dropToken || 0) + 1;
		this.drop = null;
		if (this.dropEl) this.dropEl.hidden = true;
	}

	// The channel's emotes, then the global ones (a channel emote of the same code hides the global one: PROTOCOL 2.7).
	drawPicker() {
		const info = this.model.info;
		const has = this.model.has('emotes') && !!info && (info.emotes.length || info.globalEmotes.length);
		this.emoteBtn.hidden = !has;
		this.pickerEl.hidden = !has || !this.pickerOpen;
		if (this.pickerEl.hidden) return;
		// rebuilt only when the emotes changed (the panel redraws every second while a poll runs)
		if (this.pickerFor === this.model.infoVersion && this.pickerEl.childNodes.length) return;
		this.pickerFor = this.model.infoVersion;
		const channel = info.emotes;
		const codes = new Set(channel.map(e => e.code));
		const global = info.globalEmotes.filter(e => !codes.has(e.code));
		const group = (title, list) => {
			if (!list.length) return [];
			const grid = el('div', 'lcPickerGrid');
			for (const e of list) {
				const b = el('button', 'lcPickerItem');
				b.type = 'button';
				b.title = e.code;
				b.append(this.emoteImg(e, 'lcPickerImg'));
				b.addEventListener('mousedown', ev => ev.preventDefault());
				b.addEventListener('click', () => {
					const input = this.inputEl;
					const at = input.selectionEnd === null ? input.value.length : input.selectionEnd;
					const before = input.value.slice(0, at);
					const lead = before && !/\s$/.test(before) ? ' ' : '';
					const r = insertAt(input.value, at, at, lead + e.code);
					input.value = r.text;
					input.focus();
					input.setSelectionRange(r.caret, r.caret);
					this.drawCount();
				});
				grid.append(b);
			}
			return [el('div', 'lcSec', title), grid];
		};
		this.pickerEl.replaceChildren(...group(`${this.live.name}'s emotes`, channel), ...group('BeatLeader emotes', global));
	}

	drawButton() {
		const badge = this.button.querySelector('.lcBadge');
		const n = this.hidden ? this.unread : 0;
		badge.hidden = !n;
		badge.textContent = n > 99 ? '99+' : String(n);
		this.button.classList.toggle('active', !this.hidden);
	}

	drawMod() {
		const m = this.model;
		const s = m.settings;
		const parts = [el('div', 'lcSec', 'Chat settings')];
		const toggle = (label, key) => {
			const row = el('label', 'lcRow', label);
			const box = el('input');
			box.type = 'checkbox';
			box.checked = !!s[key];
			box.addEventListener('change', () => this.mod('chatSettings', {[key]: box.checked}).catch(() => (box.checked = !!s[key])));
			row.append(box);
			parts.push(row);
		};
		toggle('Chat on', 'enabled');
		const slow = el('label', 'lcRow', 'Slow mode');
		const range = el('input');
		range.type = 'range';
		range.min = '0';
		range.max = '300';
		range.step = '5';
		range.value = String(s.slowMode || 0);
		const out = el('output', '', s.slowMode ? `${s.slowMode} s` : 'off');
		range.addEventListener('input', () => (out.textContent = range.value === '0' ? 'off' : `${range.value} s`));
		range.addEventListener('change', () => this.mod('chatSettings', {slowMode: +range.value}).catch(() => {}));
		slow.append(range, out);
		parts.push(slow);
		toggle('Friends only', 'friendsOnly');
		toggle('Supporters only', 'supportersOnly');
		toggle('Links allowed', 'linksAllowed');
		if (m.has('emotes')) toggle('Emotes only', 'emoteOnly');
		const row = el('div', 'lcRow');
		const poll = el('button', 'lcBtn', m.has('quiz') ? 'New poll / quiz' : 'New poll');
		poll.type = 'button';
		poll.disabled = !!(m.poll && m.poll.status === 'active');
		poll.addEventListener('click', () => this.pollForm());
		row.append(poll, confirmButton('lcBtn warn', 'Clear chat', 'Clear everyone’s chat?', () => this.mod('clearChat')));
		parts.push(row);
		if (this.pollFormEl) parts.push(this.pollFormEl);
		parts.push(...this.tools.sections());
		const ml = this.modList;
		if (ml) {
			parts.push(el('div', 'lcSec', 'Moderators and VIPs'));
			for (const u of [...(ml.moderators || []), ...(ml.vips || [])]) parts.push(this.person(u, u.role === 'vip' ? 'VIP' : 'Moderator', canSetRoles(m.you) ? ['Remove', () => this.mod('setRole', {userId: u.id, role: 'viewer'})] : null));
			if (!(ml.moderators || []).length && !(ml.vips || []).length) parts.push(el('div', 'lcNone', 'None yet: a name’s menu in the chat makes one.'));
			parts.push(el('div', 'lcSec', 'Timeouts and bans'));
			const now = this.live.socket.serverNow();
			for (const t of ml.timeouts || []) parts.push(this.person(t.user, `Timed out ${clock(t.until - now)}${t.reason ? ' · ' + t.reason : ''}`, ['Lift', () => this.mod('untimeout', {userId: t.user.id})]));
			for (const b of ml.bans || []) parts.push(this.person(b.user, `Banned${b.reason ? ' · ' + b.reason : ''}`, ['Unban', () => this.mod('unban', {userId: b.user.id})]));
			if (!(ml.timeouts || []).length && !(ml.bans || []).length) parts.push(el('div', 'lcNone', 'Nobody.'));
		}
		parts.push(el('div', 'lcSec', 'Moderation log'));
		for (const e of this.modLog.slice(0, 20)) parts.push(el('div', 'lcLog', this.logText(e)));
		if (!this.modLog.length) parts.push(el('div', 'lcNone', 'What moderators do from now on shows here.'));
		this.modEl.replaceChildren(...parts);
	}

	person(user, what, action) {
		const row = el('div', 'lcPerson');
		row.append(el('span', 'lcPersonName', user ? user.name : '?'), el('span', 'lcPersonWhat', what));
		if (action) {
			const b = el('button', 'lcLink', action[0]);
			b.type = 'button';
			b.addEventListener('click', action[1]);
			row.append(b);
		}
		return row;
	}

	logText(e) {
		const by = e.by ? e.by.name : 'Someone';
		const target = e.target ? e.target.name : '';
		const s = Math.max(0, Math.round((this.live.socket.serverNow() - (e.at || 0)) / 1000));
		const ago = s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min` : `${Math.floor(s / 3600)} h`;
		const what = {
			deleteMessage: `deleted a message by ${target}`,
			timeout: `timed out ${target}${e.duration ? ' for ' + clock(e.duration * 1000) : ''}`,
			untimeout: `lifted ${target}'s timeout`,
			ban: `banned ${target}`,
			unban: `unbanned ${target}`,
			clearChat: 'cleared the chat',
			pin: 'pinned a message',
			unpin: 'unpinned the message',
			chatSettings: 'changed the chat settings',
			setRole: `made ${target} ${e.reason === 'vip' ? 'a VIP' : e.reason === 'moderator' ? 'a moderator' : 'a viewer'}`,
			createPoll: `started a poll${e.reason ? ' "' + e.reason + '"' : ''}`,
			endPoll: 'ended the poll',
			cancelPoll: 'cancelled the poll',
			revealQuiz: `revealed the quiz${e.reason ? ' "' + e.reason + '"' : ''}`,
			resetQuizLeaderboard: 'reset the quiz leaderboard',
			setCommand: `saved the command ${e.reason || ''}`,
			deleteCommand: `deleted the command ${e.reason || ''}`,
			queueRemove: 'removed a request',
			queueMove: 'moved a request',
			queueClear: 'cleared the queue',
			queueBlock: 'blocked a map or mapper',
			requestBan: 'changed a request ban',
			songMessage: 'added a note to a request',
			requestSettings: 'changed the request settings',
		}[e.action] || e.action;
		return `${by} ${what}${e.reason && /timeout|ban/.test(e.action) ? ': ' + e.reason : ''} · ${ago} ago`;
	}

	// With the server's quizzes: Poll / Quiz, the right option (none: chosen at the reveal), hidden votes, an automatic
	// reveal.
	pollForm() {
		const quizzes = this.model.has('quiz');
		const form = (this.pollFormEl = el('div', 'lcPollForm'));
		let kind = 'poll';
		const kinds = el('div', 'lcSeg');
		const kindBtn = {};
		for (const [k, label] of [
			['poll', 'Poll'],
			['quiz', 'Quiz'],
		]) {
			const b = el('button', 'lcSegBtn', label);
			b.type = 'button';
			b.addEventListener('click', () => {
				kind = k;
				sync();
			});
			kindBtn[k] = b;
			kinds.append(b);
		}
		const q = el('input', 'lcInput');
		q.placeholder = 'Question';
		q.maxLength = 120;
		const name = `lcCorrect${Date.now()}`;
		const rows = [0, 1, 2, 3, 4].map(k => {
			const row = el('label', 'lcOptRow');
			const radio = el('input');
			radio.type = 'radio';
			radio.name = name;
			radio.value = String(k);
			radio.title = 'The right answer';
			const o = el('input', 'lcInput');
			o.placeholder = `Option ${k + 1}${k > 1 ? ' (optional)' : ''}`;
			o.maxLength = 50;
			row.append(radio, o);
			return {row, radio, o};
		});
		const dur = el('select', 'lcInput');
		addOptions(dur, [[30, '30 s'], [60, '1 min'], [120, '2 min'], [300, '5 min'], [600, '10 min']]);
		dur.value = '60';
		const hide = el('label', 'lcRow', 'Hide the votes while voting');
		const hideBox = el('input');
		hideBox.type = 'checkbox';
		hideBox.checked = true;
		hide.append(hideBox);
		const reveal = el('select', 'lcInput');
		addOptions(reveal, [[-1, 'Reveal by hand'], [0, 'Reveal when voting closes'], [10, 'Reveal 10 s after voting'], [30, 'Reveal 30 s after voting']]);
		reveal.value = '10';
		const go = el('button', 'lcBtn', 'Start the poll');
		go.type = 'button';
		const sync = () => {
			for (const [k, b] of Object.entries(kindBtn)) b.classList.toggle('active', k === kind);
			const quiz = kind === 'quiz';
			for (const r of rows) r.radio.hidden = !quiz;
			hide.hidden = !quiz;
			reveal.hidden = !quiz;
			go.textContent = quiz ? 'Start the quiz' : 'Start the poll';
			q.placeholder = quiz ? 'Question (e.g. Who is the AI playing as?)' : 'Question';
		};
		go.addEventListener('click', () => {
			const filled = rows.filter(r => r.o.value.trim());
			const fields = {question: q.value.trim(), options: filled.map(r => r.o.value.trim()), duration: +dur.value};
			if (kind === 'quiz') {
				const pick = filled.findIndex(r => r.radio.checked);
				fields.kind = 'quiz';
				fields.hideVotes = hideBox.checked;
				if (pick >= 0) fields.correct = pick;
				// PROTOCOL 2.4: an automatic reveal (revealAt, server clock) needs the answer
				const after = +reveal.value;
				if (pick >= 0 && after >= 0) fields.revealAt = Math.round(this.live.socket.serverNow() + (fields.duration + after) * 1000);
			}
			this.mod('createPoll', fields).then(() => ((this.pollFormEl = null), this.drawMod()), () => {});
		});
		for (const k of [q, ...rows.map(r => r.o), dur, reveal]) k.addEventListener('keydown', e => e.stopPropagation());
		form.append(...(quizzes ? [kinds] : []), q, ...rows.map(r => r.row), dur, hide, reveal, go);
		sync();
		this.drawMod();
	}
}
