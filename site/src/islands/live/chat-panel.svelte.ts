// The live view's chat panel: docked right on desktop, a sheet above the bar on phones (closed there at first). The chat
// with its tabs (Chat, Queue, About), the poll / quiz card, the composer with its `!` / `@` dropdowns and emote picker,
// the message actions and the moderation drawer. Watching back, the list shows that recording's messages up to the song
// time and how many came after; the timeline gets a mark per message. The model and every view are the package's
// (src/app/live-shell.ts); a draw computes the views the markup shows.
import {flushSync} from 'svelte';
import {
	ChatModel,
	canModerate,
	chatterItem,
	commandItem,
	countText,
	countsUnread,
	dropAt,
	dropInsert,
	emoteInsert,
	errorLine,
	insertAt,
	markLefts,
	mentionInsert,
	panelHidden,
	refreshesModList,
	sendFields,
	shownError,
	slowLabel,
	timeoutMenu,
	unreadBadge,
	type AboutView,
	type Channel,
	type ChatMessage,
	type ChatterItemView,
	type CommandError,
	type CommandItemView,
	type ComposeContext,
	type ComposerView,
	type Emote,
	type EmotePickerView,
	type Json,
	type LiveSocket,
	type Menu,
	type MessageList,
	type MessageRow,
	type ModDrawerView,
	type PanelHead,
	type PanelTabs,
	type PinnedView,
	type PollView,
	type ShownError,
	type Tab,
} from '../../app/live-shell.ts';
import {ChatTools} from './chat-tools.svelte.ts';
import {mountChat, mountChatMarks} from './mount.ts';
import {QueueTab} from './queue-tab.svelte.ts';

const MOD_LOG_KEPT = 50;

// What the panel reads of the live view (src/app/live.ts).
export interface ChatHost {
	socket: LiveSocket | null;
	readonly name: string;
	channel: Channel | null;
	profile: {avatar?: string} | null;
	following: boolean;
	url: string;
	playerId: string;
	page: {load(): {live?: {kind: string; recordingId?: Json}} | null; currentTime(): number; duration?(): number};
	goLive(): void;
}

type DropItem = {kind: 'command'; c: Json} | {kind: 'mention'; u: Json};

export type DropItemView = {command: CommandItemView; chatter?: undefined} | {chatter: ChatterItemView; command?: undefined};

export interface MenuEntry {
	label: string;
	warn: boolean;
	run(): void;
}

export interface MenuView {
	head: string;
	items: MenuEntry[];
	left: number;
	top: number;
}

function restore(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function save(key: string, value: string) {
	try {
		localStorage.setItem(key, value);
	} catch {}
}

export class ChatPanel {
	live: ChatHost;
	socket: LiveSocket;
	model = new ChatModel();
	queue: QueueTab;
	tools: ChatTools;
	hidden = $state(false);
	tab = $state<Tab>('chat');
	unread = $state(0);
	modOpen = $state(false);
	// the drawer shows: hiding the panel hides it, the gear keeps its state
	modShown = $state(false);
	text = $state('');
	pickerOpen = $state(false);
	head = $state.raw<PanelHead | null>(null);
	// the head's avatar once known
	avatar = $state('');
	tabs = $state.raw<PanelTabs | null>(null);
	modes = $state.raw<string[]>([]);
	pinned = $state.raw<PinnedView | null>(null);
	poll = $state.raw<PollView | null>(null);
	list = $state.raw<MessageList | null>(null);
	composer = $state.raw<ComposerView | null>(null);
	errorLine = $state<string | null>(null);
	picker = $state.raw<EmotePickerView | null>(null);
	dropView = $state.raw<{items: DropItemView[]; at: number} | null>(null);
	about = $state.raw<AboutView | null>(null);
	menu = $state.raw<MenuView | null>(null);
	drawer = $state.raw<ModDrawerView | null>(null);
	slowText = $state('');
	// the poll form's instance; 0: none
	pollForm = $state(0);
	marks = $state.raw<number[]>([]);
	badge = $derived(unreadBadge(this.hidden, this.unread));
	count = $derived(countText(this.text));
	listEl = $state.raw<HTMLElement | null>(null);
	input = $state.raw<HTMLInputElement | null>(null);
	pickerEl = $state.raw<HTMLElement | null>(null);
	emoteButton = $state.raw<HTMLElement | null>(null);
	menuEl = $state.raw<HTMLElement | null>(null);
	// a narrow page: the poll card starts collapsed
	pollCollapsed: boolean;
	showBoard = false;
	boardRefused = false;
	// a server that refuses getQueue (e.g. to a guest): no Queue tab
	queueRefused = false;
	replyTo: ChatMessage | null = null;
	error: ShownError | null = null;
	sending = false;
	modList: Json = null;
	modLog: Json[] = [];
	// the `@` dropdown's picks (ids for chat.mentions)
	picked: {id: Json; name: string}[] = [];
	drop: {ctx: ComposeContext; items: DropItem[]; at: number} | null = null;
	dropTimer: ReturnType<typeof setTimeout> | undefined;
	dropToken = 0;
	atBottom = true;
	drawnKey = '';
	marksKey: string | null = null;
	// the click that opened the menu (it reaches the document after)
	menuOpener: Event | null = null;
	timer: ReturnType<typeof setInterval>;
	removeUi: (() => void) | null = null;
	removeMarks: (() => void) | null = null;

	// `stream`: ?stream=1 (no panel drawn); `phone`: a narrow page (the chat starts closed, the poll card collapsed)
	constructor(live: ChatHost, {stream = false, phone = false}: {stream?: boolean; phone?: boolean} = {}) {
		this.live = live;
		this.socket = live.socket!;
		this.queue = new QueueTab(this);
		this.tools = new ChatTools(this);
		// the viewer's own choice once made, else open on desktop, closed on phones
		this.hidden = panelHidden(stream, restore('liveChatHidden'), phone);
		this.pollCollapsed = phone;
		const s = this.socket;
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
			this.modLog.length = Math.min(this.modLog.length, MOD_LOG_KEPT);
			if (this.modOpen) this.drawMod();
		});
		this.timer = setInterval(() => this.tick(), 1000);
		if (!stream) {
			this.removeUi = mountChat(this);
			this.draw(true);
		}
	}

	onState(msg: Json, how: {fresh?: boolean} = {}) {
		const fetchInfo = this.model.state(msg, !!how.fresh);
		this.socket.command('chatHistory', this.model.historyRequest()).then(
			h => (this.model.history(h), this.draw()),
			() => {},
		);
		if (fetchInfo) this.loadInfo();
		if (this.model.has('requests')) this.loadQueue();
		if (canModerate(this.model.you)) this.loadModList();
		this.draw();
	}

	loadInfo() {
		this.socket.command('channelInfo').then(
			r => {
				this.model.setInfo(r);
				this.draw(true);
				if (this.modOpen) this.drawMod();
			},
			() => {},
		);
	}

	// a server that refuses it (e.g. to a guest): no Queue tab, no error
	loadQueue() {
		this.socket.command('getQueue').then(
			r => {
				this.queueRefused = false;
				this.model.setQueue(r);
				this.draw(true);
			},
			(e: CommandError) => {
				if (e && e.code === 'closed') return;
				this.queueRefused = true;
				this.draw(true);
			},
		);
	}

	onChat(message: Json) {
		if (!this.model.add(message)) return;
		if (countsUnread(this.hidden, this.atBottom, this.tab)) this.unread++;
		this.draw();
	}

	send() {
		const fields = sendFields(this.input ? this.input.value : this.text, this.replyTo ? this.replyTo.id : null, this.picked);
		if (!fields) return;
		this.sending = true;
		this.closeDrop();
		this.socket.command('chat', fields).then(
			() => {
				this.sending = false;
				this.text = '';
				this.replyTo = null;
				this.picked = [];
				this.setError(null);
				this.draw();
			},
			(e: CommandError) => {
				this.sending = false;
				this.setError(e);
			},
		);
	}

	vote(option: Json) {
		const c = this.model.voteCommand(option);
		if (c) this.socket.command(c.action, c.fields).catch((e: CommandError) => this.setError(e));
	}

	mod(action: string, fields: Record<string, Json> = {}): Promise<Json> {
		return this.socket.command(action, fields).then(
			r => {
				if (refreshesModList(action)) this.loadModList();
				if (this.error) this.setError(null);
				return r;
			},
			(e: CommandError) => {
				this.setError(e);
				throw e;
			},
		);
	}

	loadModList() {
		this.socket.command('modList').then(
			r => {
				this.modList = r;
				if (this.modOpen) this.drawMod();
			},
			() => {},
		);
	}

	setError(e: CommandError | null) {
		this.error = e ? shownError(e, this.live.name) : null;
		this.drawComposer();
	}

	// the live view left: the panel, its bar button, its marks and its timers gone
	destroy() {
		clearInterval(this.timer);
		clearTimeout(this.dropTimer);
		if (this.removeUi) this.removeUi();
		if (this.removeMarks) this.removeMarks();
		this.removeUi = this.removeMarks = null;
	}

	setHidden(on: boolean) {
		this.hidden = !!on;
		if (this.hidden) this.modShown = false;
		else {
			this.unread = 0;
			this.scrollDown();
		}
		save('liveChatHidden', this.hidden ? '1' : '0');
	}

	toggleMod() {
		this.modOpen = !this.modOpen;
		this.modShown = this.modOpen;
		if (this.modOpen) {
			this.loadModList();
			this.drawMod();
		}
	}

	scrollDown() {
		flushSync();
		if (this.listEl) this.listEl.scrollTop = this.listEl.scrollHeight;
		this.atBottom = true;
	}

	listScrolled() {
		const l = this.listEl!;
		this.atBottom = l.scrollHeight - l.scrollTop - l.clientHeight < 24;
		if (this.atBottom && this.unread) this.unread = 0;
	}

	newBarClicked() {
		if (this.live.following) this.scrollDown();
		else this.live.goLive();
	}

	// countdowns: the poll's time left, a timeout, an error's retry
	tick() {
		if (this.model.ticks(!!this.error)) this.draw(true);
	}

	// live.ts calls it every 250 ms; it redraws only when the model or the view's time changed (or `force`). Nothing to
	// draw with ?stream=1 or once the view left.
	draw(force = false) {
		if (!this.removeUi) return;
		const m = this.model;
		const live = this.live;
		const l = live.page.load();
		const back = l && l.live && l.live.kind === 'map' && !live.following ? {recordingId: l.live.recordingId, t: live.page.currentTime()} : null;
		const key = `${m.version}|${back ? back.recordingId + ':' + Math.floor(back.t) : 'live'}|${this.hidden}|${this.tab}`;
		if (!force && key === this.drawnKey) return;
		this.drawnKey = key;
		this.head = m.panelHead(live.name, live.channel, live.profile, back ? back.t : undefined);
		if (this.head.avatar) this.avatar = this.head.avatar;
		this.tabs = m.panelTabs(this.queueRefused, this.tab);
		this.tab = this.tabs.tab;
		if (this.tab === 'queue') this.queue.draw();
		if (this.tab === 'about') this.drawAbout();
		this.modes = m.chatModes();
		this.pinned = m.pinnedView();
		this.drawPoll();
		this.drawList(back);
		this.drawComposer();
		this.drawMarks(l);
	}

	// The timeline's chat marks of the recording that plays.
	drawMarks(l: ReturnType<ChatHost['page']['load']>) {
		const page = this.live.page;
		const d = page.duration ? page.duration() : 0;
		const rid = l && l.live && l.live.kind === 'map' ? l.live.recordingId : null;
		const marks = rid !== null && rid !== undefined && d > 0 ? markLefts(this.model.marks(rid), d) : [];
		const key = `${rid}|${marks.length}|${Math.round(d)}`;
		if (key === this.marksKey) return;
		if (!this.removeMarks) this.removeMarks = mountChatMarks(this);
		if (!this.removeMarks) return;
		this.marksKey = key;
		this.marks = marks;
	}

	drawPoll() {
		this.poll = this.model.pollView({pollCollapsed: this.pollCollapsed, showBoard: this.showBoard, boardRefused: this.boardRefused}, this.socket.serverNow());
	}

	togglePoll() {
		this.pollCollapsed = !this.pollCollapsed;
		this.drawPoll();
	}

	toggleBoard() {
		this.showBoard = !this.showBoard;
		if (this.showBoard) this.loadLeaderboard();
		this.drawPoll();
	}

	// refused (e.g. to a guest): the leaderboard's link goes, no error
	loadLeaderboard() {
		this.socket.command('quizLeaderboard', {limit: 10}).then(
			r => (this.model.setLeaderboard(r), this.drawPoll()),
			(e: CommandError) => {
				if (e && e.code === 'closed') return;
				this.boardRefused = true;
				this.showBoard = false;
				this.drawPoll();
			},
		);
	}

	resetBoard() {
		this.mod('resetQuizLeaderboard').then(
			() => this.loadLeaderboard(),
			() => {},
		);
	}

	// revealQuiz's `correct` is needed when the quiz was made without one (the server keeps the one it has otherwise).
	revealMenu(anchor: Element, opener: Event) {
		const pollId = this.poll && this.poll.id;
		const items = this.model.revealOptions().map(([correct, label]) => ({label, warn: false, run: () => void this.mod('revealQuiz', {pollId, correct})}));
		this.openMenu({head: 'Reveal the answer', items}, anchor, opener);
	}

	drawList(back: {recordingId: Json; t: number} | null) {
		const stick = this.atBottom;
		this.list = this.model.messageList(back, this.unread);
		if (stick) this.scrollDown();
	}

	messageOf(id: Json): ChatMessage | null {
		return this.model.messages.find(m => m.id === id) || null;
	}

	replyToRow(row: MessageRow) {
		this.replyTo = this.messageOf(row.id);
		this.drawComposer();
		if (this.input) this.input.focus();
	}

	timeoutMenu(row: MessageRow, anchor: Element) {
		this.openMenu(this.entries(timeoutMenu(row.user || {}), row), anchor);
	}

	userMenu(row: MessageRow, anchor: Element, opener: Event) {
		this.openMenu(this.entries(this.model.userMenu(row.user || {}), row), anchor, opener);
	}

	// A name's menu and a message's: what each entry does.
	entries(menu: Menu, row: MessageRow): {head: string; items: MenuEntry[]} {
		const user = row.user || {};
		const items = menu.items.map(item => ({
			label: item.label,
			warn: item.warn,
			run: () => {
				if (item.action === 'mention') {
					// the name as it is (PROTOCOL 2.8: names may hold spaces), its id picked for the server's match
					this.text = mentionInsert(this.text, user);
					this.picked.push({id: user.id, name: String(user.name)});
					if (this.input) this.input.focus();
				} else if (item.action === 'reply') this.replyToRow(row);
				else if (item.action === 'profile') window.open(item.url, '_blank', 'noopener');
				else if (item.command) this.mod(item.command.action, item.command.fields);
			},
		}));
		return {head: menu.head, items};
	}

	// `opener`: the click that opens it, which the document's click then ignores.
	openMenu(menu: {head: string; items: MenuEntry[]}, anchor: Element, opener: Event | null = null) {
		const r = anchor.getBoundingClientRect();
		const w = 200;
		this.menuOpener = opener;
		this.menu = {...menu, left: Math.max(8, Math.min(window.innerWidth - w - 8, r.left)), top: Math.max(8, Math.min(window.innerHeight - 280, r.bottom + 4))};
	}

	pick(entry: MenuEntry) {
		this.menu = null;
		entry.run();
	}

	documentClick(e: MouseEvent) {
		const target = e.target as Node | null;
		const inside = (el: HTMLElement | null) => !!el && !!target && el.contains(target);
		if (this.pickerOpen && !inside(this.pickerEl) && target !== this.emoteButton) this.pickerOpen = false;
		if (this.menu && e !== this.menuOpener && !inside(this.menuEl)) this.menu = null;
	}

	hotkey(e: KeyboardEvent) {
		const target = e.target as Element | null;
		if (e.code === 'KeyC' && !e.ctrlKey && !e.metaKey && !e.altKey && !(target && /INPUT|TEXTAREA/.test(target.tagName))) this.setHidden(!this.hidden);
	}

	drawComposer() {
		const name = this.live.name;
		this.composer = this.model.composer(name, this.sending, this.replyTo, Date.now());
		// a refusal with a wait goes when the wait is over; one without, after a few seconds
		const line = this.error && errorLine(this.error, name);
		if (!line) this.error = null;
		this.errorLine = line || null;
		this.drawPicker();
	}

	cancelReply() {
		this.replyTo = null;
		this.drawComposer();
	}

	showTab(tab: Tab) {
		this.tab = tab;
		if (tab === 'queue' && !this.model.queue && this.model.has('requests')) this.loadQueue();
		if (tab === 'chat') this.unread = 0;
		this.draw(true);
		if (tab === 'chat') this.scrollDown();
	}

	// PROTOCOL 2.9: plain text, its URLs linked.
	drawAbout() {
		this.about = this.model.aboutView();
	}

	editAbout() {
		this.tools.editingAbout = true;
		this.drawAbout();
	}

	keydown(e: KeyboardEvent) {
		// the page's hotkeys stay off while typing
		e.stopPropagation();
		const d = this.drop;
		if (d && d.items.length) {
			if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
				e.preventDefault();
				const n = d.items.length;
				d.at = (d.at + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
				this.drawDrop();
				return;
			}
			if (e.key === 'Enter' || e.key === 'Tab') {
				e.preventDefault();
				this.pickDrop(d.at);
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
	}

	blurred() {
		setTimeout(() => document.activeElement !== this.input && this.closeDrop(), 150);
	}

	// The `!` command list or the `@` people list for the composer's caret.
	updateDrop() {
		const input = this.input;
		if (!input) return;
		const value = input.value;
		const {context, ask} = this.model.dropAsk(value, input.selectionEnd === null ? value.length : input.selectionEnd);
		if (ask.kind === 'close' || !context) return this.closeDrop();
		if (ask.kind === 'commands') {
			this.drop = {ctx: context, items: ask.matches.map(c => ({kind: 'command', c})), at: 0};
			return this.drawDrop();
		}
		// the server's chatters (PROTOCOL 2.8); the last answer stays while the next is asked for
		const token = ++this.dropToken;
		if (!this.drop || this.drop.ctx.kind !== 'mention') this.drop = {ctx: context, items: [], at: 0};
		this.drop.ctx = context;
		clearTimeout(this.dropTimer);
		this.dropTimer = setTimeout(() => {
			this.socket.command('chatters', ask.fields).then(
				r => {
					const drop = this.drop;
					if (token !== this.dropToken || !drop || drop.ctx.kind !== 'mention') return;
					const list = this.model.chatters(r);
					drop.items = list.map(u => ({kind: 'mention', u}));
					drop.at = dropAt(drop.at, list.length);
					this.drawDrop();
				},
				() => {},
			);
		}, ask.delayMs);
		this.drawDrop();
	}

	drawDrop() {
		const d = this.drop;
		this.dropView = d && d.items.length ? {at: d.at, items: d.items.map((it): DropItemView => (it.kind === 'command' ? {command: commandItem(it.c)} : {chatter: chatterItem(it.u)}))} : null;
	}

	pickDrop(k: number) {
		const d = this.drop;
		const it = d && d.items[k];
		if (!d || !it || !this.input) return;
		const command = it.kind === 'command';
		if (it.kind === 'mention') this.picked.push({id: it.u.id, name: String(it.u.name)});
		const r = insertAt(this.input.value, d.ctx.start, d.ctx.end, dropInsert(command ? it.c : it.u, command));
		this.setText(r.text, r.caret);
		this.closeDrop();
	}

	closeDrop() {
		clearTimeout(this.dropTimer);
		this.dropToken++;
		this.drop = null;
		this.dropView = null;
	}

	// The composer's text with the caret at `caret`, focused.
	setText(text: string, caret: number) {
		this.text = text;
		flushSync();
		if (!this.input) return;
		this.input.focus();
		this.input.setSelectionRange(caret, caret);
	}

	// The channel's emotes, then the global ones (a channel emote of the same code hides the global one: PROTOCOL 2.7).
	drawPicker() {
		this.picker = this.model.emotePicker(this.live.name);
	}

	toggleEmotes(e: Event) {
		e.stopPropagation();
		this.pickerOpen = !this.pickerOpen;
		this.drawPicker();
	}

	pickEmote(emote: Emote) {
		const input = this.input;
		if (!input) return;
		const r = emoteInsert(input.value, input.selectionEnd === null ? input.value.length : input.selectionEnd, emote.code);
		this.setText(r.text, r.caret);
	}

	drawMod() {
		this.drawer = this.model.modDrawer(this.modList, this.modLog, this.socket.serverNow());
		this.slowText = this.drawer.slow.label;
		this.tools.draw();
	}

	setting(key: string, on: boolean, box: HTMLInputElement) {
		this.mod('chatSettings', {[key]: box.checked}).catch(() => (box.checked = on));
	}

	slowInput(value: string) {
		this.slowText = slowLabel(value);
	}

	slowChange(value: string) {
		this.mod('chatSettings', {slowMode: +value}).catch(() => {});
	}

	openPollForm() {
		this.pollForm++;
		this.drawMod();
	}

	createPoll(fields: Record<string, Json>) {
		this.mod('createPoll', fields).then(
			() => {
				this.pollForm = 0;
				this.drawMod();
			},
			() => {},
		);
	}
}
