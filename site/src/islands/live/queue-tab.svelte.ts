// The chat panel's Queue tab (PROTOCOL 2.6: the channel's `!bsr` request queue): what plays, the requests waiting, the
// last ones played or skipped, the request box, and the moderators' actions.
import {REQUESTED, errorText, noteCommand, notePrompt, requestFields, type CommandError, type Json, type QueueItemView, type QueueView} from '../../app/live-shell.ts';
import type {ChatPanel} from './chat-panel.svelte.ts';

export class QueueTab {
	panel: ChatPanel;
	view = $state.raw<QueueView | null>(null);
	// the request box keeps its text across redraws
	key = $state('');
	difficulty = $state('');
	sending = $state(false);
	// the box's last line
	message: {text: string; bad: boolean; at: number} | null = null;
	historyOpen = false;

	constructor(panel: ChatPanel) {
		this.panel = panel;
	}

	draw() {
		this.view = this.panel.model.queueView(this.historyOpen, this.message, Date.now());
	}

	// a refusal shows under the box
	act(action: string, fields: Record<string, Json> = {}): Promise<Json> {
		return this.panel.socket.command(action, fields).then(
			r => r,
			(e: CommandError) => {
				this.say(errorText(e, this.panel.live.name), true);
				throw e;
			},
		);
	}

	say(text: string, bad = false) {
		this.message = text ? {text, bad, at: Date.now()} : null;
		this.draw();
	}

	request() {
		const r = requestFields(this.key, this.difficulty);
		if (r.error !== undefined) return this.say(r.error, true);
		this.sending = true;
		this.act('request', r.fields).then(
			() => {
				this.sending = false;
				this.key = '';
				this.say(REQUESTED);
			},
			() => (this.sending = false),
		);
	}

	keydown(e: KeyboardEvent) {
		e.stopPropagation();
		if (e.key === 'Enter') {
			e.preventDefault();
			this.request();
		}
	}

	toggleHistory() {
		this.historyOpen = !this.historyOpen;
		this.draw();
	}

	toggleOpen() {
		const toggle = this.view && this.view.toggle;
		if (toggle) this.act(toggle.command.action, toggle.command.fields).catch(() => {});
	}

	clear() {
		this.act('queueClear').catch(() => {});
	}

	// the viewer's latest request (!oops)
	oops() {
		this.act('chat', {text: '!oops'}).catch(() => {});
	}

	// A request's moderator menu.
	menu(view: QueueItemView, anchor: Element) {
		const q = this.panel.model.queue;
		const item = view.playing ? q && q.current : q && q.items.find(i => i.id === view.id);
		if (!item) return;
		const menu = this.panel.model.queueMenu(item, view.playing);
		const items = menu.items.map(i => ({
			label: i.label,
			warn: i.warn,
			run: () => {
				if (i.action === 'note') this.note(item);
				else if (i.command)
					this.act(i.command.action, i.command.fields).then(
						() => i.done && this.say(i.done),
						() => {},
					);
			},
		}));
		this.panel.openMenu({head: menu.head, items}, anchor);
	}

	note(item: Json) {
		const p = notePrompt(item);
		const text = window.prompt(p.question, p.value);
		if (text === null) return;
		const c = noteCommand(item, text);
		this.act(c.action, c.fields).catch(() => {});
	}
}
