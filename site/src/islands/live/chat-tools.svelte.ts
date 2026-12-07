// The live chat's v2.1 tools for moderators and the streamer (PROTOCOL 2.5-2.7, 2.9) in the panel's moderation drawer
// and its About tab: the request queue's settings, the channel's commands (a streamer's command is only listed for the
// `!` dropdown: the streamer's software answers it), the emotes (admins: BeatLeader's global set too) and the about box.
import {
	aboutFields,
	commandFields,
	deleteEmoteFields,
	emoteUploadUrl,
	errorText,
	newCommand,
	renameFields,
	renamePrompt,
	requestNumber,
	uploadErrorText,
	uploadProblem,
	uploadedText,
	type EmoteCell,
	type Json,
	type RequestRow,
	type ToolsView,
} from '../../app/live-shell.ts';
import type {ChatPanel} from './chat-panel.svelte.ts';

export class ChatTools {
	panel: ChatPanel;
	editingAbout = $state(false);
	// the command being edited (null: none)
	editing = $state.raw<Json | null>(null);
	view = $state.raw<ToolsView | null>(null);
	emoteBusy = false;
	// what the tools said last
	note: {text: string; at: number} | null = null;

	constructor(panel: ChatPanel) {
		this.panel = panel;
	}

	draw() {
		this.view = this.panel.model.toolsView(this.note, Date.now(), this.panel.live.name, this.emoteBusy);
	}

	act(action: string, fields: Record<string, Json> = {}): Promise<Json> {
		return this.panel.mod(action, fields);
	}

	say(text: string) {
		this.note = text ? {text, at: Date.now()} : null;
		if (this.panel.modOpen) this.panel.drawMod();
	}

	setRequests(fields: Record<string, Json>) {
		this.act('requestSettings', fields).catch(() => {});
	}

	// a number outside the setting's range: the input shows the setting again
	setNumber(row: Extract<RequestRow, {kind: 'number'}>, input: HTMLInputElement) {
		const value = requestNumber(input.value, row.min, row.max);
		if (value === null) input.value = row.value;
		else this.setRequests({[row.key]: value});
	}

	edit(command: Json) {
		this.editing = {...command};
		this.panel.drawMod();
	}

	newCommand() {
		this.edit(newCommand());
	}

	cancelEdit() {
		this.editing = null;
		this.panel.drawMod();
	}

	saveCommand(form: Record<string, string>, refused: (text: string) => void) {
		const r = commandFields(form);
		if (r.error !== undefined) return refused(r.error);
		this.act('setCommand', r.fields).then(
			() => {
				this.editing = null;
				this.say(`${r.fields.name} saved.`);
			},
			e => refused(errorText(e)),
		);
	}

	deleteCommand(command: Json) {
		this.act('deleteCommand', {name: command.name}).catch(() => {});
	}

	rename(cell: EmoteCell) {
		const p = renamePrompt(cell.emote);
		const r = renameFields(cell.emote, cell.global, window.prompt(p.question, p.value));
		if (!r) return;
		if (r.error !== undefined) return this.say(r.error);
		this.act('renameEmote', r.fields).catch(() => {});
	}

	deleteEmote(cell: EmoteCell) {
		this.act('deleteEmote', deleteEmoteFields(cell.emote, cell.global)).catch(() => {});
	}

	upload(code: string, file: File | null, global: boolean) {
		const problem = uploadProblem(code, file && {type: file.type, size: file.size});
		if (problem || !file) return this.say(problem || '');
		const live = this.panel.live;
		const url = emoteUploadUrl(live.url, global ? 'global' : live.playerId, code);
		this.emoteBusy = true;
		this.panel.drawMod();
		// the new emote's image URL comes in its channelInfo event (never built here); the BeatLeader cookie logs in
		fetch(url, {method: 'POST', body: file, headers: {'Content-Type': file.type}, credentials: 'include'})
			.then(async r => {
				const body = await r.json().catch(() => ({}));
				if (!r.ok) throw {status: r.status, body};
				return body;
			})
			.then(
				body => {
					this.emoteBusy = false;
					this.say(uploadedText(body, code));
				},
				e => {
					this.emoteBusy = false;
					this.say(uploadErrorText(e && e.status ? e.status : 0, e && e.body));
				},
			);
	}

	saveAbout(description: string, links: [string, string][], refused: (text: string) => void) {
		const r = aboutFields(description, links);
		if (r.error !== undefined) return refused(r.error);
		this.panel.socket.command('setAbout', r.fields).then(
			() => {
				this.editingAbout = false;
				this.panel.drawAbout();
			},
			e => refused(errorText(e)),
		);
	}

	cancelAbout() {
		this.editingAbout = false;
		this.panel.drawAbout();
	}
}
