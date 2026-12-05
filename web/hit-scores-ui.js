// The Hit scores settings tab: the hit scores' look (hit-scores.js) and the HitScoreVisualizer configs (hsv-config.js;
// HitScoreVisualizer by Eris, MIT, github.com/ErisApps/HitScoreVisualizer): built-ins, the viewer's own (in the
// settings) and the logged-in viewer's BeatLeader configs.
// Which one plays: a shared config of the page's URL (?hsvConfig=<id>), else the replay player's (their profile's
// hsvConfigId, with Apply player's settings, never in the game's view), else the selected one.

import {currentUser, fetchWithLogin, getApiUrl, net} from './net.js';
import {hasProfileRole} from './colors.js';
import * as hsv from './hsv-config.js';
import {startPoints} from './hsv-builder.js';
import {renderVisualEditor} from './hsv-editor.js';
// inline SVG icons: an <i class="fas ..."> made after main.js's inlineIcons stays empty
import {iconNode} from './icons.js';

const $ = id => document.getElementById(id);
const SAVE_DELAY = 1000;
const MAX_BYTES = 64 * 1024;

const BUILTINS = [
	{id: 'game', name: "The game's", kind: 'game', note: "Beat Saber's own flying scores, MISS and X"},
	{id: 'master', name: 'Classic', kind: 'master', note: 'The classic replay viewer: the final score in its judgment color', config: () => hsv.masterConfig()},
	{id: 'hsv-default', name: 'HitScoreVisualizer default', kind: 'hsv', note: "HitScoreVisualizer 3.7.4's default config", config: () => hsv.hsvDefaultConfig()},
	{id: 'hsv-vanilla', name: 'HitScoreVisualizer vanilla', kind: 'hsv', note: "HitScoreVisualizer's imitation of the game", config: () => hsv.hsvVanillaConfig()},
];

const el = (tag, attrs = {}, ...children) => {
	const e = document.createElement(tag);
	for (const [k, v] of Object.entries(attrs)) {
		if (k === 'class') e.className = v;
		else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
		else if (v === true) e.setAttribute(k, '');
		else if (v !== false && v !== null && v !== undefined) e.setAttribute(k, v);
	}
	for (const c of children.flat()) if (c !== null && c !== undefined && c !== false) e.append(c.nodeType ? c : String(c));
	return e;
};

const utf8Bytes = s => new TextEncoder().encode(s).length;
const clamp01 = v => Math.min(1, Math.max(0, v));
const toHex = c => '#' + [0, 1, 2].map(i => Math.round(clamp01(c[i] || 0) * 255).toString(16).padStart(2, '0')).join('');
const fromHex = h => [1, 3, 5].map(i => Math.round((parseInt(h.slice(i, i + 2), 16) / 255) * 1000) / 1000);

// From an id, a ?hsvConfig= link or a /hsvconfig/<id> API URL.
export function configIdOf(text) {
	const t = String(text || '').trim();
	if (/^\d+$/.test(t)) return t;
	const m = /[?&]hsvConfig=(\d+)/i.exec(t) || /\/hsvconfig\/(\d+)(?:[/?#]|$)/i.exec(t);
	return m ? m[1] : null;
}

export class HitScoresUi {
	constructor(hitScores, settings, {gameView = false, notify = () => {}, headless = false} = {}) {
		this.hitScores = hitScores;
		this.settings = settings;
		this.gameView = gameView;
		this.notify = notify;
		this.api = (path, options = {}) => fetchWithLogin(`${getApiUrl()}${path}`, options);
		// the logged-in viewer's BeatLeader configs (null: logged out / unknown)
		this.server = null;
		this.serverConfigs = new Map();
		this.user = null;
		this.playerConfig = null;
		this.playerConfigId = null;
		this.urlConfig = null;
		this.saveTimers = {};
		this.editorFor = null;
		const s = settings.settings;
		if (!Array.isArray(s.hitScoreConfigs)) s.hitScoreConfigs = [];
		this.creating = false;
		if (headless) {
			settings.onChange(() => this.resolve());
			this.resolve();
			return;
		}
		$('hsvNew').addEventListener('click', () => {
			this.creating = true;
			this.renderEditor();
			const d = document.querySelector('#hsvEditor .hsvStart');
			if (d) d.scrollIntoView({block: 'nearest', behavior: 'smooth'});
		});
		$('hsvImportFile').addEventListener('click', () => $('hsvFile').click());
		$('hsvFile').addEventListener('change', async e => {
			const f = e.target.files && e.target.files[0];
			e.target.value = '';
			if (f) this.importText(await f.text(), f.name.replace(/\.(json|hsv|hsvconfig)$/i, ''));
		});
		$('hsvImportPaste').addEventListener('click', () => this.showImport('paste'));
		$('hsvImportUrl').addEventListener('click', () => this.showImport('url'));
		$('hsvImportCancel').addEventListener('click', () => ($('hsvImport').hidden = true));
		$('hsvImportGo').addEventListener('click', () => this.runImport());
		$('hsvExport').addEventListener('click', () => this.exportSelected());
		settings.onChange((st, key) => {
			if (key === null || key === 'applyPlayerSettings' || key === 'hitScores' || key === 'hitScoreItalics') this.resolve();
			if (key === null) this.render();
			else if (key === 'hitScoreItalics') this.renderEditor();
		});
		currentUser().then(data => {
			this.user = data && data.player ? data.player : null;
			if (this.user) this.loadServer();
			else this.renderServer();
		});
		const shared = configIdOf(new URLSearchParams(location.search).get('hsvConfig') || '');
		if (shared && !gameView) {
			this.fetchConfig(shared, false)
				.then(r => {
					if (!r.usable) throw new Error(r.error || hsv.stateDescription(r.state, r.config));
					this.urlConfig = {id: shared, name: r.name, config: r.config, json: r.json};
					this.message(`Shared config "${r.name}" plays on this page (import it to keep it).`);
					this.resolve();
					this.render();
				})
				.catch(e => this.message(`The shared config ${shared} could not be loaded: ${e.message}`, true));
		}
		this.render();
		this.resolve();
	}

	local() {
		return this.settings.settings.hitScoreConfigs;
	}

	saveLocal() {
		this.settings.sync('hitScoreConfigs');
	}

	selectedId() {
		return this.settings.get('hitScoreConfig') || 'master';
	}

	select(id) {
		this.settings.set('hitScoreConfig', id);
		this.resolve();
		this.render();
	}

	// {id, name, kind, json (HSV JSON), editable, local | server}
	entryOf(id) {
		const b = BUILTINS.find(x => x.id === id);
		if (b) return {id, name: b.name, kind: b.kind, json: b.config ? hsv.writeConfig(b.config()) : null, editable: false};
		if (id.startsWith('local:')) {
			const l = this.local().find(x => 'local:' + x.id === id);
			return l ? {id, name: l.name, kind: 'hsv', json: l.config, editable: true, local: l} : null;
		}
		if (id.startsWith('server:')) {
			const sid = id.slice(7);
			const info = (this.server || []).find(x => String(x.id) === sid);
			const json = this.serverConfigs.get(sid);
			return info ? {id, name: info.name, kind: 'hsv', json: json || null, editable: true, server: info} : null;
		}
		return null;
	}

	recordedProfile(profile = null) {
		const result = profile && hsv.loadConfig(profile.json);
		this.recordedConfig = result && result.usable ? result.config : null;
		this.resolve();
	}

	resolve() {
		let entry = null;
		let label = '';
		if (this.urlConfig) {
			entry = {kind: 'hsv', config: this.urlConfig.config};
			label = `Shared config "${this.urlConfig.name}" (this page's link)`;
		} else if (!this.gameView && this.settings.get('applyPlayerSettings') && this.playerConfig) {
			entry = {kind: 'hsv', config: this.playerConfig.config};
			label = `The replay player's config "${this.playerConfig.name}" (Apply player's settings)`;
		} else if (!this.gameView && this.settings.get('applyPlayerSettings') && this.recordedConfig) {
			entry = {kind: 'hsv', config: this.recordedConfig};
			label = "The replay's recorded HitScoreVisualizer profile";
		} else {
			const id = this.selectedId();
			const e = this.entryOf(id) || this.entryOf('master');
			if (e.kind === 'hsv' && e.id.startsWith('server:') && !e.json) this.loadServerConfig(e.id.slice(7));
			const r = e.kind === 'hsv' && e.json ? hsv.loadConfig(e.json) : null;
			if (e.kind !== 'hsv') entry = {kind: e.kind, config: e.kind === 'master' ? hsv.masterConfig() : null};
			else if (r && r.usable) entry = {kind: 'hsv', config: r.config};
			else entry = {kind: 'master', config: hsv.masterConfig()};
			label = `Playing: ${e.name}` + (e.kind === 'hsv' && (!r || !r.usable) ? (e.json ? ' (not usable: the Classic look plays)' : ' (loading)') : '');
		}
		this.hitScores.setEntry(entry);
		const active = $('hsvActive');
		if (active) active.textContent = this.settings.get('hitScores') ? label : 'Hit scores are off.';
	}

	addLocal(name, json, extra = {}) {
		const id = Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
		this.local().push({id, name: String(name).slice(0, 64) || 'Config', config: JSON.parse(JSON.stringify(json)), updated: Date.now(), ...extra});
		this.saveLocal();
		this.select('local:' + id);
		return id;
	}

	// Broken / Incompatible / NewerVersion refuse; an old one is migrated; one failing validation is kept to fix.
	importText(text, name) {
		const r = hsv.loadConfig(text);
		if (!r.config) {
			this.message(`Not imported: ${hsv.stateDescription(r.state, null)} ${r.error || ''}`, true);
			return false;
		}
		if (r.state === hsv.ConfigState.NewerVersion || r.state === hsv.ConfigState.Incompatible) {
			this.message(`Not imported: ${hsv.stateDescription(r.state, r.config)}`, true);
			return false;
		}
		this.addLocal(name || 'Imported config', hsv.writeConfig(r.config));
		const notes = [];
		if (r.migrated) notes.push(`migrated from HSV ${r.from}`);
		if (r.warnings.length) notes.push(`validation failed: ${r.warnings.join('; ')} (fix it in the editor)`);
		this.message(`Imported "${name || 'Imported config'}"${notes.length ? ': ' + notes.join(', ') : ''}.`, r.warnings.length > 0);
		return true;
	}

	showImport(mode) {
		$('hsvImport').hidden = false;
		$('hsvImportText').hidden = mode !== 'paste';
		$('hsvImportLink').hidden = mode !== 'url';
		this.importMode = mode;
		(mode === 'paste' ? $('hsvImportText') : $('hsvImportLink')).focus();
	}

	async runImport() {
		if (this.importMode === 'paste') {
			if (this.importText($('hsvImportText').value, 'Pasted config')) {
				$('hsvImport').hidden = true;
				$('hsvImportText').value = '';
			}
			return;
		}
		const link = $('hsvImportLink').value.trim();
		if (!link) return;
		const id = configIdOf(link);
		try {
			if (id) {
				const r = await this.fetchConfig(id, true);
				if (!r.config) throw new Error(r.error || hsv.stateDescription(r.state, null));
				this.addLocal(r.name || `BeatLeader config ${id}`, r.json || hsv.writeConfig(r.config), {from: id});
				this.message(`Imported BeatLeader config "${r.name}".`);
			} else {
				const res = await fetch(link);
				if (!res.ok) throw new Error(`${res.status} ${res.statusText}`);
				const u = new URL(link, location.href);
				const file = /^https?:$/.test(u.protocol) ? decodeURIComponent(u.pathname.split('/').pop() || '') : '';
				const name = file.replace(/\.(json|hsv|hsvconfig)$/i, '') || 'Imported config';
				if (!this.importText(await res.text(), name)) return;
			}
			$('hsvImport').hidden = true;
			$('hsvImportLink').value = '';
		} catch (e) {
			this.message(`Not imported: ${e.message}`, true);
		}
	}

	exportSelected() {
		const e = this.entryOf(this.selectedId());
		if (!e || !e.json) {
			this.message("The game's look is not a HitScoreVisualizer config: nothing to export.", true);
			return;
		}
		const blob = new Blob([JSON.stringify(e.json, null, 2)], {type: 'application/json'});
		const a = document.createElement('a');
		a.href = URL.createObjectURL(blob);
		a.download = `${e.name.replace(/[\\/:*?"<>|]/g, '_') || 'HitScoreVisualizerConfig'}.json`;
		document.body.appendChild(a);
		a.click();
		a.remove();
		setTimeout(() => URL.revokeObjectURL(a.href), 1000);
	}

	// `action`: [label, fn] for a button after the text (Undo)
	message(text, error = false, action = null) {
		const m = $('hsvMessage');
		m.textContent = text;
		m.classList.toggle('error', !!error);
		if (action) m.append(' ', el('button', {class: 'linkButton inlineLink', onclick: () => ((m.textContent = ''), action[1]())}, action[0]));
	}

	// The editor edits the selected config.
	edit(id) {
		if (this.selectedId() !== id) this.select(id);
		requestAnimationFrame(() => {
			const h = $('hsvEditor');
			if (h) h.scrollIntoView({block: 'start', behavior: 'smooth'});
		});
	}

	// With Undo (until the next message); a selected one gives way to the built-in look.
	removeLocal(id) {
		const list = this.local();
		const i = list.findIndex(x => x.id === id);
		if (i < 0) return;
		const [removed] = list.splice(i, 1);
		const wasSelected = this.selectedId() === 'local:' + id;
		this.saveLocal();
		if (wasSelected) this.select('master');
		else this.render();
		this.message(`Deleted "${removed.name}".`, false, [
			'Undo',
			() => {
				this.local().splice(Math.min(i, this.local().length), 0, removed);
				this.saveLocal();
				if (wasSelected) this.select('local:' + id);
				else this.render();
				this.message(`Restored "${removed.name}".`);
			},
		]);
	}

	// loadConfig's result + {name, info, json}
	async fetchConfig(id, withLogin) {
		const res = withLogin ? await this.api(`/hsvconfig/${id}`) : await fetch(net(`${getApiUrl()}/hsvconfig/${id}`));
		if (!res.ok) throw new Error(res.status === 404 ? 'no such config, or it is private' : `${res.status} ${(await res.text()).slice(0, 200)}`);
		const data = await res.json();
		const r = hsv.loadConfig(data.config);
		return {...r, name: data.name, info: data, json: data.config};
	}

	// profileSettings.hsvConfigId is left out when unset or when the player's role shows no profile settings.
	replayPlayer(p) {
		const id = p && p.profileSettings && p.profileSettings.hsvConfigId != null ? String(p.profileSettings.hsvConfigId) : null;
		if (id === this.playerConfigId) return;
		this.playerConfigId = id;
		this.playerConfig = null;
		this.resolve();
		if (!id || this.gameView) return;
		this.fetchConfig(id, true)
			.then(r => {
				if (this.playerConfigId !== id) return;
				if (r.usable) this.playerConfig = {id, name: r.name, config: r.config};
				this.resolve();
				this.render();
			})
			.catch(() => {});
	}

	async loadServer() {
		try {
			const res = await this.api('/user/hsvconfigs');
			if (res.status === 401) {
				this.server = null;
			} else if (res.ok) {
				this.server = await res.json();
			} else {
				this.server = null;
				this.serverError = res.status === 404 ? "BeatLeader doesn't keep hit score configs yet." : `${res.status}`;
			}
		} catch (e) {
			this.server = null;
		}
		this.resolve();
		this.render();
	}

	async loadServerConfig(id) {
		if (this.serverConfigs.has(id) || (this.loadingServer || (this.loadingServer = new Set())).has(id)) return;
		this.loadingServer.add(id);
		try {
			const r = await this.fetchConfig(id, true);
			this.serverConfigs.set(id, r.json);
			this.resolve();
			this.render();
		} catch (e) {
			this.message(`BeatLeader config ${id}: ${e.message}`, true);
		} finally {
			this.loadingServer.delete(id);
		}
	}

	async send(method, path, body) {
		const options = {method};
		if (body !== undefined) {
			options.headers = {'Content-Type': 'application/json'};
			options.body = JSON.stringify(body);
		}
		const res = await this.api(path, options);
		const text = await res.text();
		if (!res.ok) throw new Error(text || `${res.status}`);
		return text ? JSON.parse(text) : null;
	}

	compactSize(json) {
		return utf8Bytes(JSON.stringify(json));
	}

	async saveToServer(entry) {
		const json = entry.json;
		if (this.compactSize(json) > MAX_BYTES) return this.message('Too large for BeatLeader: a config may take 64 KB.', true);
		try {
			const info = await this.send('POST', '/hsvconfig', {name: entry.name.trim().slice(0, 64) || 'Config', config: json, isPublic: false});
			this.serverConfigs.set(String(info.id), json);
			this.message(`Saved "${info.name}" to your BeatLeader configs.`);
			await this.loadServer();
		} catch (e) {
			this.message(`Not saved: ${e.message}`, true);
		}
	}

	async serverUpdate(info, patch, quiet = false) {
		try {
			const updated = await this.send('PUT', `/hsvconfig/${info.id}`, patch);
			Object.assign(info, updated || {}, patch.name !== undefined ? {name: patch.name} : {}, patch.isPublic !== undefined ? {isPublic: patch.isPublic} : {});
			if (!quiet) this.message('Saved to BeatLeader.');
		} catch (e) {
			this.message(`Not saved: ${e.message}`, true);
		}
		this.render();
	}

	async serverDelete(info) {
		if (!confirm(`Delete "${info.name}" from your BeatLeader configs?`)) return;
		try {
			await this.send('DELETE', `/hsvconfig/${info.id}`);
			this.serverConfigs.delete(String(info.id));
			if (this.selectedId() === 'server:' + info.id) this.settings.set('hitScoreConfig', 'master');
			this.message(`Deleted "${info.name}".`);
			await this.loadServer();
		} catch (e) {
			this.message(`Not deleted: ${e.message}`, true);
		}
	}

	// The config viewers of the logged-in player's replays see ('' clears).
	async serverSelect(info) {
		const id = info && !info.selected ? String(info.id) : '';
		try {
			const res = await this.api(`/user?hsvConfigId=${id}`, {method: 'PATCH'});
			if (!res.ok) throw new Error((await res.text()) || `${res.status}`);
			(this.server || []).forEach(x => (x.selected = String(x.id) === id));
			this.message(id ? `"${info.name}" shows on your replays.` : 'No config shows on your replays now.');
		} catch (e) {
			this.message(`Not changed: ${e.message}`, true);
		}
		this.render();
	}

	// A local config saves to the settings, a BeatLeader one with a debounced PUT.
	changed(entry, json) {
		if (entry.local) {
			entry.local.config = json;
			entry.local.updated = Date.now();
			clearTimeout(this.saveTimers.local);
			this.saveTimers.local = setTimeout(() => this.saveLocal(), 300);
		} else if (entry.server) {
			const sid = String(entry.server.id);
			this.serverConfigs.set(sid, json);
			clearTimeout(this.saveTimers[sid]);
			this.saveTimers[sid] = setTimeout(() => {
				if (this.compactSize(json) > MAX_BYTES) return this.message('Too large for BeatLeader: a config may take 64 KB.', true);
				this.serverUpdate(entry.server, {config: json}, true);
			}, SAVE_DELAY);
		}
		if (this.selectedId() === entry.id) this.resolve();
		this.renderStatus(entry, json);
	}

	render() {
		this.renderList();
		this.renderServer();
		this.renderEditor();
	}

	renderList() {
		const list = $('hsvList');
		if (!list) return;
		list.textContent = '';
		const sel = this.selectedId();
		const row = (id, name, note, tag, actions = []) => {
			const pick = el(
				'button',
				{class: 'hsvItem' + (id === sel ? ' selected' : ''), role: 'option', 'aria-selected': id === sel ? 'true' : 'false', title: note || '', onclick: () => this.select(id)},
				el('span', {class: 'hsvName'}, name),
				tag ? el('span', {class: 'hsvTag'}, tag) : null
			);
			return actions.length ? el('div', {class: 'hsvItemRow'}, pick, ...actions) : pick;
		};
		const action = (icon, title, fn) => el('button', {class: 'iconButton hsvItemAction', title, 'aria-label': title, onclick: fn}, iconNode(icon));
		for (const b of BUILTINS) list.append(row(b.id, b.name, b.note, 'built-in'));
		for (const l of this.local()) {
			const r = hsv.loadConfig(l.config);
			const id = 'local:' + l.id;
			list.append(
				row(id, l.name, hsv.stateDescription(r.state, r.config), r.usable ? 'yours' : r.state === hsv.ConfigState.ValidationFailed ? 'invalid' : r.state, [
					action('pen', `Edit "${l.name}"`, () => this.edit(id)),
					action('trash-can', `Delete "${l.name}" (Undo follows)`, () => this.removeLocal(l.id)),
				])
			);
		}
		for (const s of this.server || [])
			list.append(
				row('server:' + s.id, s.name, `BeatLeader config ${s.id}${s.isPublic ? ', public' : ''}`, s.selected ? 'BeatLeader ★' : 'BeatLeader', [
					action('pen', `Edit "${s.name}"`, () => this.edit('server:' + s.id)),
					action('trash-can', `Delete "${s.name}" from your BeatLeader configs`, () => this.serverDelete(s)),
				])
			);
		if (this.urlConfig) {
			list.append(
				el('div', {class: 'hsvShared'}, `Shared on this page: "${this.urlConfig.name}" `, el('button', {class: 'settingButton', onclick: () => this.addLocal(this.urlConfig.name, this.urlConfig.json, {from: this.urlConfig.id})}, 'Import'))
			);
		}
	}

	renderServer() {
		const box = $('hsvServer');
		if (!box) return;
		box.textContent = '';
		if (!this.user) {
			box.append(el('p', {class: 'hint'}, 'Log in on BeatLeader to keep your configs in your profile.'));
			return;
		}
		if (!this.server) {
			box.append(el('p', {class: 'hint'}, this.serverError || 'Your BeatLeader configs could not be loaded.'));
			return;
		}
		const supporter = hasProfileRole(this.user.role);
		box.append(
			el(
				'p',
				{class: 'hint'},
				`${this.server.length} of 20 configs. `,
				supporter ? 'The one marked ★ shows on your replays for everyone (with Apply player\'s settings).' : 'Viewers see your picked config once your profile has a supporter role.'
			)
		);
		for (const info of this.server) {
			box.append(
				el(
					'div',
					{class: 'hsvServerRow'},
					el('span', {class: 'hsvName'}, info.name),
					el('span', {class: 'hsvTag'}, `${Math.round((info.size || 0) / 102.4) / 10} KB`),
					el('button', {class: 'iconButton', title: info.selected ? 'Shows on your replays (click to stop)' : 'Show on your replays', 'aria-pressed': info.selected ? 'true' : 'false', onclick: () => this.serverSelect(info)}, iconNode('star')),
					el('button', {class: 'iconButton', title: info.isPublic ? 'Public: anyone can open it by its link (click to make it private)' : 'Private (click to make it public)', onclick: () => this.serverUpdate(info, {isPublic: !info.isPublic})}, iconNode(info.isPublic ? 'globe' : 'lock')),
					el('button', {class: 'iconButton', title: 'Copy its link', onclick: () => this.copyLink(info)}, iconNode('link')),
					el('button', {class: 'iconButton', title: 'Rename', onclick: () => this.rename(info)}, iconNode('pen')),
					el('button', {class: 'iconButton', title: 'Delete', onclick: () => this.serverDelete(info)}, iconNode('trash-can'))
				)
			);
		}
		const sel = this.entryOf(this.selectedId());
		if (sel && sel.local) box.append(el('button', {class: 'settingButton', onclick: () => this.saveToServer(sel)}, `Save "${sel.name}" to BeatLeader`));
	}

	copyLink(info) {
		const url = `${location.origin}${location.pathname}?hsvConfig=${info.id}`;
		(navigator.clipboard ? navigator.clipboard.writeText(url) : Promise.reject()).then(
			() => this.message(info.isPublic ? 'Link copied.' : 'Link copied (make the config public so others can open it).'),
			() => this.message(url)
		);
	}

	rename(info) {
		const name = prompt('Name', info.name);
		if (name === null) return;
		const n = name.trim();
		if (n.length < 1 || n.length > 64) return this.message('A name takes 1 to 64 characters.', true);
		this.serverUpdate(info, {name: n});
	}

	renderStatus(entry, json) {
		const box = $('hsvStatus');
		if (!box) return;
		const r = hsv.loadConfig(json);
		box.textContent = '';
		box.classList.toggle('error', !r.usable);
		box.append(el('div', {}, r.config ? hsv.stateDescription(r.state, r.config) : `${hsv.stateDescription(r.state, null)} ${r.error || ''}`));
		for (const w of r.warnings) box.append(el('div', {}, w));
		if (entry.server || this.user) {
			const size = this.compactSize(json);
			box.append(el('div', {class: size > MAX_BYTES ? 'error' : ''}, `${(size / 1024).toFixed(1)} KB of 64 KB`));
		}
		const preview = $('hsvPreview');
		if (preview && r.config) {
			preview.textContent = '';
			const sample = (gameplay, before, center, after, max, label) => {
				const total = before + center + after + (gameplay === 'chainLink' ? 20 : 0);
				const j = hsv.judge(r.config, {gameplay, before, center, after, total, max, cutNormal: [0.6, 0.6, 0.53], notePosition: [0, 1, 0.2], cutPoint: [0.05, 1.02, 0.2]});
				preview.append(el('div', {class: 'hsvSample'}, el('span', {class: 'hsvSwatch', style: `background:${toHex(j.color)}`}), el('span', {class: 'hsvSampleLabel'}, label), el('code', {}, JSON.stringify(j.text))));
			};
			sample('normal', 70, 15, 30, 115, '115');
			sample('normal', 70, 12, 28, 115, '110');
			sample('normal', 64, 10, 30, 115, '104');
			sample('normal', 50, 8, 20, 115, '78');
			sample('chainHead', 70, 15, 0, 85, 'chain head 85');
			sample('chainLink', 0, 0, 0, 20, 'chain link');
		}
	}

	startDialog() {
		const sel = this.entryOf(this.selectedId());
		const points = startPoints(sel);
		let pick = points[0].id;
		const name = el('input', {type: 'text', class: 'hsvText', value: 'My config', maxlength: '64', 'aria-label': 'Name'});
		const cards = el('div', {class: 'hsvModes'});
		const renderCards = () => {
			cards.textContent = '';
			for (const p of points) cards.append(el('button', {class: 'hsvMode' + (p.id === pick ? ' selected' : ''), onclick: () => ((pick = p.id), renderCards())}, el('span', {class: 'hsvModeName'}, p.name), el('span', {class: 'hsvModeDesc'}, p.note)));
		};
		renderCards();
		const create = () => {
			const p = points.find(x => x.id === pick);
			const n = name.value.trim().slice(0, 64) || 'My config';
			this.creating = false;
			this.addLocal(n, p.make());
			this.message(`Created "${n}" from ${p.name}.`);
		};
		name.addEventListener('keydown', e => e.key === 'Enter' && create());
		return el(
			'div',
			{class: 'hsvStart'},
			el('h4', {}, 'A new config'),
			el('div', {class: 'hsvRow'}, el('span', {class: 'hsvCell'}, 'Name'), name),
			el('span', {class: 'hsvCell'}, 'Start from'),
			cards,
			el('div', {class: 'buttonRow'}, el('button', {class: 'settingButton', onclick: create}, 'Create'), el('button', {class: 'settingButton', onclick: () => ((this.creating = false), this.renderEditor())}, 'Cancel'))
		);
	}

	renderEditor() {
		const box = $('hsvEditor');
		if (!box) return;
		const entry = this.entryOf(this.selectedId());
		box.textContent = '';
		if (this.creating) box.append(this.startDialog());
		if (!entry) return;
		if (!entry.json) {
			box.append(el('p', {class: 'hint'}, entry.kind === 'game' ? "The game's own look has no config to edit." : 'Loading...'));
			return;
		}
		if (!entry.editable) {
			box.append(el('p', {class: 'hint'}, `${entry.name} is built in.`), el('button', {class: 'settingButton', onclick: () => this.addLocal(`${entry.name} (copy)`, entry.json)}, iconNode('copy'), ' Copy to edit'));
		}
		const json = entry.editable ? entry.json : JSON.parse(JSON.stringify(entry.json));
		const ro = !entry.editable;
		if (entry.editable && entry.local) {
			box.append(el('div', {class: 'row'}, el('span', {class: 'rowLabel'}, 'Name'), el('input', {type: 'text', class: 'hsvText', value: entry.local.name, maxlength: '64', oninput: e => ((entry.local.name = e.target.value.slice(0, 64)), this.saveLocal(), this.renderList())})));
		}
		const visual = el('div', {class: 'hsvVisual'});
		box.append(visual);
		const ctx = {
			id: entry.id,
			json,
			ro,
			player: this.hitScores.player,
			italics: this.settings.get('hitScoreItalics') !== false,
			commit: () => this.changed(entry, json),
			rerender: () => {
				const scroller = box.closest('.tab-content');
				const top = scroller ? scroller.scrollTop : 0;
				renderVisualEditor(visual, ctx);
				if (scroller) scroller.scrollTop = top;
			},
			advanced: (body, refresh) => this.renderAdvanced(body, entry, json, ro, refresh),
		};
		renderVisualEditor(visual, ctx);
	}

	// Every field by its HSV name and the raw JSON; `refresh`: the visual editor's previews and checks.
	renderAdvanced(box, entry, json, ro, refresh = () => {}) {
		const commit = () => (this.changed(entry, json), refresh());
		const field = (label, input, title) => el('div', {class: 'row', title: title || ''}, el('span', {class: 'rowLabel'}, label), input);
		const num = (obj, key, {int = true, def = 0} = {}) =>
			el('input', {
				type: 'number',
				class: 'hsvNum',
				step: int ? '1' : 'any',
				value: obj[key] ?? def,
				disabled: ro,
				oninput: e => {
					const v = e.target.value.trim() === '' ? def : Number(e.target.value);
					obj[key] = int ? Math.trunc(v) : v;
					commit();
				},
			});
		const check = (obj, key, def) =>
			el('label', {class: 'switch'}, el('input', {type: 'checkbox', checked: obj[key] ?? def, disabled: ro, onchange: e => ((obj[key] = e.target.checked), commit())}), el('span', {class: 'slider'}));
		const text = (obj, key) => el('input', {type: 'text', class: 'hsvText', value: obj[key] ?? '', spellcheck: 'false', disabled: ro, oninput: e => ((obj[key] = e.target.value), commit())});
		const color = obj => {
			if (!Array.isArray(obj.color)) obj.color = [1, 1, 1, 1];
			return el(
				'span',
				{class: 'hsvColor'},
				el('input', {type: 'color', value: toHex(obj.color), disabled: ro, title: 'Red, green, blue', oninput: e => ((obj.color = [...fromHex(e.target.value), obj.color[3] ?? 1]), commit())}),
				el('input', {type: 'number', class: 'hsvNum', step: '0.05', min: '0', value: obj.color[3] ?? 1, disabled: ro, title: "The 4th value (HSV's \"glow\"; the fade replaces it)", oninput: e => ((obj.color[3] = Number(e.target.value) || 0), commit())})
			);
		};
		const vector = key => {
			const on = Array.isArray(json[key]) || (json[key] && typeof json[key] === 'object');
			const v = on ? json[key] : null;
			const get = i => (Array.isArray(v) ? v[i] : v ? v['xyz'[i]] : 0);
			const wrap = el('span', {class: 'hsvVector'});
			const cb = el('input', {
				type: 'checkbox',
				checked: on,
				disabled: ro,
				onchange: e => {
					if (e.target.checked) json[key] = {x: 0, y: 0, z: 0};
					else delete json[key];
					commit();
					this.renderEditor();
				},
			});
			wrap.append(cb);
			if (on) {
				const obj = Array.isArray(v) ? (json[key] = {x: v[0], y: v[1], z: v[2]}) : v;
				['x', 'y', 'z'].forEach(k => wrap.append(el('input', {type: 'number', class: 'hsvNum', step: '0.05', value: obj[k] ?? get('xyz'.indexOf(k)), disabled: ro, title: k, oninput: e => ((obj[k] = Number(e.target.value) || 0), commit())})));
			}
			return wrap;
		};
		const list = (key, label, rowFn, make, nullable = true) => {
			const section = el('div', {class: 'hsvListEdit'});
			const on = Array.isArray(json[key]);
			const head = el('div', {class: 'hsvListHead'}, el('span', {class: 'hsvListLabel'}, label));
			if (nullable)
				head.append(
					el('label', {class: 'hsvEnable', title: 'Leave out of the config'}, el('input', {type: 'checkbox', checked: on, disabled: ro, onchange: e => ((e.target.checked ? (json[key] = []) : delete json[key]), commit(), this.renderEditor())}), ' in the config')
				);
			section.append(head);
			if (on) {
				json[key].forEach((item, i) => {
					const r = el('div', {class: 'hsvRow'}, ...rowFn(item));
					if (!ro)
						r.append(
							el('button', {class: 'iconButton', title: 'Up', disabled: i === 0, onclick: () => (json[key].splice(i - 1, 0, json[key].splice(i, 1)[0]), commit(), this.renderEditor())}, iconNode('arrow-up')),
							el('button', {class: 'iconButton', title: 'Remove', onclick: () => (json[key].splice(i, 1), commit(), this.renderEditor())}, iconNode('trash-can'))
						);
					section.append(r);
				});
				if (!ro) section.append(el('button', {class: 'settingButton hsvAdd', onclick: () => (json[key].push(make()), commit(), this.renderEditor())}, iconNode('plus'), ' Add'));
			}
			return section;
		};
		const judgmentRow = j => [
			el('span', {class: 'hsvCell'}, 'from ', num(j, 'threshold')),
			el('span', {class: 'hsvCell hsvWide'}, text(j, 'text')),
			color(j),
			el('label', {class: 'hsvFade', title: 'Fade toward the next higher judgment\'s color'}, el('input', {type: 'checkbox', checked: !!j.fade, disabled: ro, onchange: e => ((j.fade = e.target.checked), commit())}), ' fade'),
		];
		const segmentRow = (float = false) => j => [el('span', {class: 'hsvCell'}, 'from ', num(j, 'threshold', {int: !float})), el('span', {class: 'hsvCell hsvWide'}, text(j, 'text'))];
		const displayRow = (bad = false) => d => {
			const cells = [el('span', {class: 'hsvCell hsvWide'}, text(d, 'text')), color(d)];
			if (bad) cells.push(el('select', {class: 'settingSelect', disabled: ro, onchange: e => ((d.type = e.target.value), commit())}, ...hsv.BAD_CUT_TYPES.map(t => el('option', {value: t, selected: (d.type || 'All') === t}, t === 'All' ? 'Any bad cut' : t))));
			return cells;
		};
		box.append(
			el('div', {id: 'hsvStatus', class: 'hsvStatus'}),
			field('Version', el('span', {class: 'hsvVersion'}, num(json, 'majorVersion'), '.', num(json, 'minorVersion'), '.', num(json, 'patchVersion')), 'The HSV version the config is made for: older ones are migrated, newer ones refused'),
			field(
				'Display mode',
				el('select', {class: 'settingSelect', disabled: ro, onchange: e => ((json.displayMode = e.target.value), commit())}, ...['None', 'Format', 'TextOnly', 'Numeric', 'ScoreOnTop', 'Directions'].map(m => el('option', {value: m, selected: String(json.displayMode || 'None').toLowerCase() === m.toLowerCase()}, m))),
				'Format: the judgment text with its tokens (%b %c %a %t %B %C %A %T %d %s %p %% %n); TextOnly: the text as is; Numeric: the score; ScoreOnTop / None: the score above / below the text; Directions: the text and the off-center arrow'
			),
			field('Intermediate updates', check(json, 'doIntermediateUpdates', true), 'Update the text while the after-cut swing is rated'),
			field('Assume max post swing', check(json, 'assumeMaxPostSwing', false), 'The first text counts the after-cut part as its maximum'),
			field('Fixed position', vector('fixedPosition'), 'The texts appear and stay here (x, y, z)'),
			field('Target offset', vector('targetPositionOffset'), "Added to where the texts fly (ignored with a fixed position)"),
			field('Time dependence decimals', num(json, 'timeDependenceDecimalPrecision', {def: 1}), '%t: digits after the point (0 to 99)'),
			field('Time dependence ×10^', num(json, 'timeDependenceDecimalOffset', {def: 2}), '%t: the power of 10 it is multiplied by (0 to 38)'),
			list('judgments', 'Judgments (highest threshold first)', judgmentRow, () => ({threshold: 0, text: '%s', color: [1, 1, 1, 1], fade: false}), false),
			list('chainHeadJudgments', 'Chain head judgments', judgmentRow, () => ({threshold: 0, text: '%s', color: [1, 1, 1, 1], fade: false}), false)
		);
		const link = el('div', {class: 'hsvListEdit'});
		const linkOn = !!json.chainLinkDisplay;
		link.append(el('div', {class: 'hsvListHead'}, el('span', {class: 'hsvListLabel'}, 'Chain link display'), el('label', {class: 'hsvEnable'}, el('input', {type: 'checkbox', checked: linkOn, disabled: ro, onchange: e => ((e.target.checked ? (json.chainLinkDisplay = {text: '%s', color: [1, 1, 1, 1]}) : delete json.chainLinkDisplay), commit(), this.renderEditor())}), ' in the config')));
		if (linkOn) link.append(el('div', {class: 'hsvRow'}, el('span', {class: 'hsvCell hsvWide'}, text(json.chainLinkDisplay, 'text')), color(json.chainLinkDisplay)));
		box.append(
			link,
			list('beforeCutAngleJudgments', 'Before cut (%B, 0-70)', segmentRow(), () => ({threshold: 0, text: ''})),
			list('accuracyJudgments', 'Accuracy (%C, 0-15)', segmentRow(), () => ({threshold: 0, text: ''})),
			list('afterCutAngleJudgments', 'After cut (%A, 0-30)', segmentRow(), () => ({threshold: 0, text: ''})),
			list('timeDependenceJudgments', 'Time dependence (%T, 0-1)', segmentRow(true), () => ({threshold: 0, text: ''})),
			field('Random bad cut texts', check(json, 'randomizeBadCutDisplays', true), 'Pick at random (else in turn)'),
			list('badCutDisplays', 'Bad cut displays', displayRow(true), () => ({text: 'Bad cut', color: [1, 1, 1, 1], type: 'All'})),
			field('Random miss texts', check(json, 'randomizeMissDisplays', true), 'Pick at random (else in turn)'),
			list('missDisplays', 'Miss displays', displayRow(false), () => ({text: 'MISS', color: [1, 1, 1, 1]})),
			el('h4', {}, 'Preview'),
			el('div', {id: 'hsvPreview', class: 'hsvPreview'})
		);
		const raw = el('textarea', {class: 'hsvRaw', rows: '10', spellcheck: 'false', disabled: ro}, JSON.stringify(json, null, 2));
		box.append(
			el('details', {class: 'hsvRawBox'}, el('summary', {}, 'JSON'), raw),
			ro
				? null
				: el(
						'button',
						{
							class: 'settingButton',
							onclick: () => {
								const r = hsv.loadConfig(raw.value);
								if (!r.config && r.state === hsv.ConfigState.Broken) return this.message(`Not applied: ${r.error}`, true);
								let parsed;
								try {
									parsed = JSON.parse(raw.value);
								} catch (e) {
									parsed = hsv.writeConfig(r.config);
								}
								Object.keys(json).forEach(k => delete json[k]);
								Object.assign(json, parsed);
								commit();
								this.renderEditor();
							},
						},
						'Apply JSON'
				  )
		);
		this.renderStatus(entry, json);
	}
}
