// The live chat's v2.1 tools for moderators and the streamer (PROTOCOL 2.5-2.7, 2.9) in the panel's moderation drawer
// and its About tab: the request queue's settings, the channel's commands (a streamer's command is only listed for the
// `!` dropdown: the streamer's software answers it), the emotes (admins: BeatLeader's global set too) and the about box.

import {canModerate, errorText, lengthText} from './live-chat.js';

const ROLES = [
	['viewer', 'Everyone'],
	['vip', 'VIPs and up'],
	['moderator', 'Moderators and up'],
	['broadcaster', 'The streamer'],
];
const EMOTE_CODE = /^[A-Za-z0-9_]{2,25}$/;
const COMMAND_NAME = /^![a-z0-9_]{1,24}$/;
const EMOTE_TYPES = ['image/png', 'image/gif', 'image/webp'];

function el(tag, cls, text) {
	const e = document.createElement(tag);
	if (cls) e.className = cls;
	if (text !== undefined) e.textContent = text;
	return e;
}

function stop(input) {
	input.addEventListener('keydown', e => e.stopPropagation());
	return input;
}

function addOptions(select, pairs) {
	for (const [v, label] of pairs) {
		const o = el('option', '', label);
		o.value = String(v);
		select.append(o);
	}
}

// A Delete button that asks "Sure?" first.
function deleteButton(onSure) {
	const del = el('button', 'lcLink warn', 'Delete');
	del.type = 'button';
	del.addEventListener('click', () => {
		if (del.dataset.sure) onSure();
		else {
			del.dataset.sure = '1';
			del.textContent = 'Sure?';
		}
	});
	return del;
}

// PROTOCOL 2.7: POST /stream/emotes/{playerId | 'global'}?code= on the socket's host; the mock's ?as= login carried over.
export function emoteUploadUrl(socketUrl, owner, code) {
	const u = new URL(socketUrl);
	const as = u.searchParams.get('as');
	const out = new URL(`/stream/emotes/${encodeURIComponent(owner)}`, u.href.replace(/^ws/, 'http'));
	out.searchParams.set('code', code);
	if (as) out.searchParams.set('as', as);
	return out.href;
}

// PROTOCOL 2.7: 4xx {code, error}; 503 {code: "unavailable"} when the image store is unreachable. `status` 0: the
// request failed.
export function uploadErrorText(status, body) {
	const code = body && body.code;
	if (code === 'unavailable' || status === 503) return "The emote store can't be reached: try again in a minute.";
	if (code === 'login_required' || status === 401) return 'Log in on BeatLeader to upload.';
	if (code === 'not_allowed' || status === 403) return "You can't upload emotes here.";
	if (code === 'too_large' || status === 413) return 'Emotes are up to 256 KB.';
	if (code === 'limit_reached') return 'This channel has 100 emotes: delete one first.';
	if (body && body.error) return /[.!?]$/.test(body.error) ? body.error : body.error + '.';
	return status ? `The upload failed (${status}).` : 'The upload failed: no answer.';
}

// A setCommand's fields (PROTOCOL 2.5): {fields} or {error}.
export function commandFields({name, kind, response, description, usage, minRole, cooldown, aliases}) {
	const n = String(name || '').trim().toLowerCase();
	const full = n.startsWith('!') ? n : '!' + n;
	if (!COMMAND_NAME.test(full)) return {error: 'A name is ! and 1 to 24 of a-z, 0-9 and _.'};
	const al = String(aliases || '')
		.split(/[\s,]+/)
		.filter(Boolean)
		.map(a => (a.startsWith('!') ? a : '!' + a).toLowerCase());
	if (al.some(a => !COMMAND_NAME.test(a))) return {error: 'Aliases are like names: !dc, !disc.'};
	if (al.length > 5) return {error: 'Up to 5 aliases.'};
	const k = kind === 'streamer' ? 'streamer' : 'text';
	const r = String(response || '').trim();
	if (k === 'text' && (!r || [...r].length > 400)) return {error: 'A text command needs a reply of up to 400 characters.'};
	const cd = Math.floor(+cooldown || 0);
	if (!(cd >= 0 && cd <= 3600)) return {error: 'The cooldown is 0 to 3600 s.'};
	const fields = {name: full, kind: k, description: String(description || '').trim() || null, usage: String(usage || '').trim() || null, minRole: minRole || 'viewer', cooldown: cd, aliases: al};
	if (k === 'text') fields.response = r;
	return {fields};
}

export class ChatTools {
	constructor(panel) {
		this.panel = panel;
		this.editingAbout = false;
		// the command being edited (null: none; {}: a new one)
		this.editing = null;
		this.emoteBusy = false;
		this.note = null;
	}

	get model() {
		return this.panel.model;
	}

	get you() {
		return this.model.you;
	}

	// PROTOCOL 2.4, 2.9: the broadcaster and admins write the about box and reset the quiz leaderboard
	canEditAbout() {
		const y = this.you;
		return !!y && !!y.id && (y.role === 'broadcaster' || !!y.admin);
	}

	canResetBoard() {
		return this.canEditAbout();
	}

	act(action, fields = {}) {
		return this.panel.mod(action, fields);
	}

	say(text) {
		this.note = text ? {text, at: Date.now()} : null;
		if (this.panel.modOpen) this.panel.drawMod();
	}

	sections() {
		const m = this.model;
		if (!canModerate(this.you)) return [];
		const out = [];
		if (this.note && Date.now() - this.note.at < 8000) out.push(el('div', 'lcOk', this.note.text));
		if (m.has('requests') && m.info) out.push(...this.requestSection(m.info.requests || {}));
		if (m.has('commands') && m.info) out.push(...this.commandSection(m.info.commands || []));
		if (m.has('emotes') && m.info) out.push(...this.emoteSection(m.info));
		return out;
	}

	requestSection(s) {
		const parts = [el('div', 'lcSec', 'Song requests')];
		const set = fields => this.act('requestSettings', fields).catch(() => {});
		const toggle = (label, key) => {
			const row = el('label', 'lcRow', label);
			const box = el('input');
			box.type = 'checkbox';
			box.checked = !!s[key];
			box.addEventListener('change', () => set({[key]: box.checked}));
			row.append(box);
			parts.push(row);
		};
		toggle('Requests on (!bsr)', 'enabled');
		if (!s.enabled) return parts;
		toggle('Queue open', 'open');
		toggle('The bot answers in chat', 'announce');
		const number = (label, key, min, max, unit = '') => {
			const row = el('label', 'lcRow', label);
			const input = stop(el('input', 'lcNum'));
			input.type = 'number';
			input.min = String(min);
			input.max = String(max);
			input.value = String(s[key] || 0);
			input.addEventListener('change', () => {
				const v = Math.floor(+input.value);
				if (v >= min && v <= max) set({[key]: v});
				else input.value = String(s[key] || 0);
			});
			row.append(input);
			if (unit) row.append(el('span', 'lcUnit', unit));
			parts.push(row);
		};
		number('Queue size', 'maxQueue', 1, 100);
		number('Per viewer', 'maxPerUser', 1, 20);
		number('Per VIP', 'maxPerVip', 1, 20);
		number('Cooldown', 'cooldown', 0, 3600, 's');
		const length = el('label', 'lcRow', 'Longest song');
		const len = el('select', 'lcInput lcSmall');
		addOptions(len, [[0, 'Any'], [180, '3:00'], [240, '4:00'], [300, '5:00'], [420, '7:00'], [600, '10:00']]);
		len.value = [0, 180, 240, 300, 420, 600].includes(s.maxDuration) ? String(s.maxDuration) : '0';
		if (s.maxDuration && len.value === '0') {
			const o = el('option', '', lengthText(s.maxDuration));
			o.value = String(s.maxDuration);
			len.append(o);
			len.value = String(s.maxDuration);
		}
		len.addEventListener('change', () => set({maxDuration: +len.value}));
		length.append(len);
		parts.push(length);
		number('No repeats for', 'noRepeatMinutes', 0, 1440, 'min');
		const std = el('label', 'lcRow', 'Standard maps only');
		const box = el('input');
		box.type = 'checkbox';
		box.checked = (s.modes || []).length === 1 && s.modes[0] === 'Standard';
		box.addEventListener('change', () => set({modes: box.checked ? ['Standard'] : []}));
		std.append(box);
		parts.push(std);
		const who = el('label', 'lcRow', 'Who may request');
		const sel = el('select', 'lcInput lcSmall');
		addOptions(sel, ROLES.slice(0, 3));
		sel.value = s.minRole || 'viewer';
		sel.addEventListener('change', () => set({minRole: sel.value}));
		who.append(sel);
		parts.push(who);
		return parts;
	}

	commandSection(commands) {
		const parts = [el('div', 'lcSec', 'Commands')];
		const custom = commands.filter(c => c.kind !== 'builtin');
		if (!custom.length) parts.push(el('div', 'lcNone', 'No commands of this channel yet.'));
		for (const c of custom) {
			const row = el('div', 'lcPerson');
			row.append(el('span', 'lcCmd', c.name), el('span', 'lcPersonWhat', `${c.kind === 'streamer' ? 'streamer' : 'text'}${(c.aliases || []).length ? ' · ' + c.aliases.join(' ') : ''}`));
			const edit = el('button', 'lcLink', 'Edit');
			edit.type = 'button';
			edit.addEventListener('click', () => ((this.editing = {...c}), this.panel.drawMod()));
			row.append(edit, deleteButton(() => this.act('deleteCommand', {name: c.name}).catch(() => {})));
			parts.push(row);
		}
		if (this.editing) parts.push(this.commandForm(this.editing));
		else {
			const add = el('button', 'lcBtn', 'New command');
			add.type = 'button';
			add.addEventListener('click', () => ((this.editing = {kind: 'text', minRole: 'viewer', cooldown: 10}), this.panel.drawMod()));
			parts.push(add);
		}
		return parts;
	}

	// Kept across the drawer's redraws (a moderation event redraws it while one types).
	commandForm(c) {
		if (this.formEl && this.formFor === c) return this.formEl;
		const form = el('div', 'lcPollForm');
		this.formEl = form;
		this.formFor = c;
		const field = (placeholder, value, max) => {
			const i = stop(el('input', 'lcInput'));
			i.placeholder = placeholder;
			i.value = value || '';
			if (max) i.maxLength = max;
			return i;
		};
		const name = field('!name', c.name, 25);
		if (c.name) name.disabled = true;
		const kind = el('select', 'lcInput');
		addOptions(kind, [['text', 'Text: the bot replies'], ['streamer', "Streamer's: my software answers"]]);
		kind.value = c.kind === 'streamer' ? 'streamer' : 'text';
		const response = stop(el('textarea', 'lcInput lcArea'));
		response.placeholder = 'The reply: {user} the one who asked, {args}, {song}, {link}';
		response.maxLength = 400;
		response.value = c.response || '';
		const description = field('What it does (the dropdown shows it)', c.description, 100);
		const usage = field('Usage, e.g. !beast [on|off]', c.usage, 100);
		const aliases = field('Aliases, e.g. !dc !disc', (c.aliases || []).join(' '), 140);
		const role = el('select', 'lcInput');
		addOptions(role, ROLES);
		role.value = c.minRole || 'viewer';
		const cooldown = field('Cooldown (s)', String(c.cooldown || 0), 4);
		cooldown.type = 'number';
		const err = el('div', 'lcErr');
		err.hidden = true;
		const sync = () => (response.hidden = kind.value !== 'text');
		kind.addEventListener('change', sync);
		const save = el('button', 'lcBtn', 'Save');
		save.type = 'button';
		save.addEventListener('click', () => {
			const r = commandFields({name: name.value, kind: kind.value, response: response.value, description: description.value, usage: usage.value, minRole: role.value, cooldown: cooldown.value, aliases: aliases.value});
			if (r.error) {
				err.hidden = false;
				err.textContent = r.error;
				return;
			}
			this.act('setCommand', r.fields).then(
				() => {
					this.editing = null;
					this.say(`${r.fields.name} saved.`);
				},
				e => {
					err.hidden = false;
					err.textContent = errorText(e);
				}
			);
		});
		const cancel = el('button', 'lcLink', 'Cancel');
		cancel.type = 'button';
		cancel.addEventListener('click', () => ((this.editing = null), this.panel.drawMod()));
		const row = el('div', 'lcRow');
		row.append(save, cancel);
		form.append(name, kind, response, description, usage, aliases, role, cooldown, err, row);
		sync();
		return form;
	}

	emoteSection(info) {
		const admin = !!(this.you && this.you.admin);
		const parts = [el('div', 'lcSec', 'Emotes')];
		const grid = el('div', 'lcEmoteAdmin');
		const list = [...info.emotes.map(e => ({...e, global: false})), ...(admin ? info.globalEmotes.map(e => ({...e, global: true})) : [])];
		if (!list.length) parts.push(el('div', 'lcNone', 'No emotes yet: upload one below.'));
		for (const e of list) {
			const cell = el('div', 'lcEmoteCell');
			cell.append(this.panel.emoteImg(e, 'lcPickerImg'), el('span', 'lcEmoteCode', e.code + (e.global ? ' · global' : '')));
			const rename = el('button', 'lcLink', 'Rename');
			rename.type = 'button';
			rename.addEventListener('click', () => {
				const code = window.prompt(`A new code for ${e.code} (2 to 25 of A-Z, a-z, 0-9, _)`, e.code);
				if (!code || code === e.code) return;
				if (!EMOTE_CODE.test(code)) return this.say('Codes are 2 to 25 of A-Z, a-z, 0-9 and _.');
				this.act('renameEmote', {code: e.code, newCode: code, ...(e.global ? {global: true} : {})}).catch(() => {});
			});
			cell.append(rename, deleteButton(() => this.act('deleteEmote', {code: e.code, ...(e.global ? {global: true} : {})}).catch(() => {})));
			grid.append(cell);
		}
		if (list.length) parts.push(grid);
		// the upload form is kept across the drawer's redraws (the chosen file and code stay)
		if (!this.upForm || this.upForm.admin !== admin) {
			const form = el('div', 'lcPollForm');
			const code = stop(el('input', 'lcInput'));
			code.placeholder = 'Code, e.g. blHype';
			code.maxLength = 25;
			const file = el('input', 'lcFile');
			file.type = 'file';
			file.accept = EMOTE_TYPES.join(',');
			const where = el('select', 'lcInput');
			if (admin) addOptions(where, [['channel', `${this.panel.live.name}'s emotes`], ['global', 'BeatLeader (global)']]);
			const go = el('button', 'lcBtn', 'Upload');
			go.type = 'button';
			go.addEventListener('click', () => this.upload(code.value.trim(), file.files && file.files[0], admin && where.value === 'global'));
			form.append(code, file, ...(admin ? [where] : []), el('div', 'lcNone', 'PNG, GIF or WebP up to 256 KB; square, 112 × 112 looks best.'), go);
			this.upForm = {form, go, admin};
		}
		this.upForm.go.disabled = this.emoteBusy;
		this.upForm.go.textContent = this.emoteBusy ? 'Uploading…' : 'Upload';
		parts.push(this.upForm.form);
		return parts;
	}

	upload(code, file, global) {
		if (!EMOTE_CODE.test(code)) return this.say('Codes are 2 to 25 of A-Z, a-z, 0-9 and _.');
		if (!file) return this.say('Pick an image first.');
		if (!EMOTE_TYPES.includes(file.type)) return this.say('Use a PNG, GIF or WebP image.');
		if (file.size > 256 * 1024) return this.say('Emotes are up to 256 KB.');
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
				b => ((this.emoteBusy = false), this.say(`${(b.emote && b.emote.code) || code} uploaded.`)),
				e => ((this.emoteBusy = false), this.say(uploadErrorText(e && e.status ? e.status : 0, e && e.body)))
			);
	}

	aboutForm(about) {
		const form = el('div', 'lcPollForm');
		const text = stop(el('textarea', 'lcInput lcArea lcAboutArea'));
		text.maxLength = 2000;
		text.placeholder = 'About this stream: what you play, when, the rules… (links work)';
		text.value = about.description || '';
		const links = (about.links || []).map(l => ({...l}));
		const linksEl = el('div', 'lcAboutEdit');
		const drawLinks = () => {
			linksEl.replaceChildren(
				...links.map((l, k) => {
					const row = el('div', 'lcInputRow');
					const t = stop(el('input', 'lcInput'));
					t.placeholder = 'Title';
					t.maxLength = 50;
					t.value = l.title || '';
					t.addEventListener('input', () => (l.title = t.value));
					const u = stop(el('input', 'lcInput'));
					u.placeholder = 'https://…';
					u.value = l.url || '';
					u.addEventListener('input', () => (l.url = u.value));
					const x = el('button', 'lcLink', '✕');
					x.type = 'button';
					x.title = 'Remove the link';
					x.addEventListener('click', () => (links.splice(k, 1), drawLinks()));
					row.append(t, u, x);
					return row;
				})
			);
		};
		drawLinks();
		const add = el('button', 'lcLink', 'Add a link');
		add.type = 'button';
		add.addEventListener('click', () => {
			if (links.length < 10) links.push({title: '', url: ''});
			drawLinks();
		});
		const err = el('div', 'lcErr');
		err.hidden = true;
		const save = el('button', 'lcBtn', 'Save');
		save.type = 'button';
		save.addEventListener('click', () => {
			const clean = links.filter(l => l.title.trim() || l.url.trim()).map(l => ({title: l.title.trim(), url: l.url.trim()}));
			if (clean.some(l => !l.title || !/^https?:\/\/\S+$/i.test(l.url))) {
				err.hidden = false;
				err.textContent = 'Each link needs a title and an http(s) address.';
				return;
			}
			this.panel.live.socket.command('setAbout', {description: text.value, links: clean}).then(
				() => ((this.editingAbout = false), this.panel.drawAbout()),
				e => ((err.hidden = false), (err.textContent = errorText(e)))
			);
		});
		const cancel = el('button', 'lcLink', 'Cancel');
		cancel.type = 'button';
		cancel.addEventListener('click', () => ((this.editingAbout = false), this.panel.drawAbout()));
		const row = el('div', 'lcRow');
		row.append(save, cancel);
		form.append(text, el('div', 'lcSec', 'Links'), linksEl, add, err, row);
		return form;
	}
}
