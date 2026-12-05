// The ReeSabers sub-tabs of the Sabers and Notes tabs (SCOPES: each tab's categories), one state behind both: which
// setup shows (the replay player's, the viewer's own, none, or the link's), the viewer's own setup with its stacked
// groups and their settings (kept in the settings as `reesabersSetup`), the presets portal browser, and saving the setup
// to the BeatLeader profile. ReeSabersAdapter is what reaches the module.
//   ?reesaber=<id>[.<fileId>][,...]   these presets' files in their lists (as before: the saber file on both sabers)
//   ?reesetup=player|mine|none        the source for this page, or ?reesetup=<encoded setup> a whole setup
import {currentUser, fetchWithLogin, getApiUrl, net} from './net.js';
import {hasProfileRole} from './colors.js';
import {iconNode} from './icons.js';
import {fillRange} from './ui.js';
import {subTabs} from './panel.js';
import * as rs from './reesabers-setup.js';
import {ReeSabersAdapter} from './reesabers-adapter.js';

const SOURCES = [
	['player', "Player's"],
	['mine', 'Mine'],
	['none', 'None'],
];
const SCOPES = [
	{tab: 'sabers', categories: ['sabers', 'platform', 'headset'], one: 'saber', many: 'sabers'},
	{tab: 'notes', categories: ['notes', 'bombs'], one: 'note', many: 'notes'},
];
const SORTS = [
	['new', 'Newest'],
	['trending', 'Trending'],
	['updated', 'Updated'],
	['top', 'Top rated'],
	['downloads', 'Downloads'],
	['comments', 'Comments'],
	['name', 'Name'],
];
const PAGE_SIZE = 24;
const APPLY_DELAY = 120;
const SEARCH_DELAY = 350;
// CameraUtils VisibilityLayer (the layers a visibility override can name)
const LAYERS = ['Default', 'TransparentFX', 'Ignore raycast', 'Third person', 'Water', 'UI', 'First person', 'HMD only', 'Note', 'Note debris', 'Avatar', 'Obstacle', 'Saber', 'Neon light', 'Environment', 'Grab pass texture', 'Cut effect particles', 'Screen displacement', 'Desktop only', 'Non-reflected particles', 'Environment physics', 'Always visible', 'Event', 'Desktop only and reflected', 'HMD only and reflected', 'Fix MR alpha', 'Always visible and reflected', "Don't show in external MR camera", 'Players place', 'Skybox', 'MR foreground clip plane', 'Reserved'];
const SHOWN = rs.CATEGORIES.filter(c => c.shown !== false);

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
const iconButton = (name, title, onclick, extra = {}) => el('button', {type: 'button', class: 'iconButton rsIconButton', title, 'aria-label': title, onclick, ...extra}, iconNode(name));
const fmt = v => (Math.round(v * 100) / 100).toString();
const shownGroups = setup => SHOWN.reduce((n, c) => n + c.lists.reduce((m, k) => m + setup.equipped[k].length, 0), 0);

export class ReeSabersUi {
	// onApplied(result): the drawn preset ({module, preset, author, file, presetId, fileId}) or null; uploads(): the ids
	// of the categories uploaded custom models draw instead (their lists are left out)
	constructor(player, settings, {gameView = false, params = new URLSearchParams(location.search), onApplied = () => {}, uploads = () => []} = {}) {
		this.player = player;
		this.settings = settings;
		this.gameView = gameView;
		this.onApplied = onApplied;
		this.uploads = uploads;
		this.adapter = new ReeSabersAdapter(player, {onFailure: e => this.moduleFailed(e)});
		// the module's trap, until an apply starts it over
		this.failure = '';
		// preset id -> the viewer record ({id, name, author, files}) plus `cover` when a card gave one
		this.presets = new Map();
		// preset ids the portal did not answer for (taken down): not asked again on this page
		this.missing = new Set();
		// the replay player's: {playerId, name, setup, shown} | {playerId, none: true} | null (no replay player)
		this.playerSetup = null;
		this.user = undefined;
		this.profile = null;
		this.drawn = null;
		this.applyError = '';
		this.applyTimer = 0;
		this.quiet = false;
		this.openGroup = null;
		this.message = {text: '', error: false};
		this.url = this.readUrl(params);
		this.mount();
		settings.onChange((st, key) => {
			if (this.quiet) return;
			if (key === null || key === 'reesabersSetup' || key === 'reesabersSource') {
				this.render();
				this.scheduleApply();
			}
		});
		currentUser().then(data => {
			this.user = data && data.player ? data.player : null;
			if (this.user) this.loadProfile();
			this.render();
		});
		this.render();
		this.autoSub();
		this.scheduleApply();
	}

	// ---- the setups

	mine() {
		return rs.normalizeSetup(this.settings.get('reesabersSetup'));
	}

	saveMine(setup, rerender = true) {
		this.quiet = true;
		try {
			this.settings.set('reesabersSetup', rs.normalizeSetup(setup));
		} finally {
			this.quiet = false;
		}
		if (rerender) this.render();
		this.scheduleApply();
	}

	source() {
		const s = (this.url && this.url.source) || this.settings.get('reesabersSource');
		return SOURCES.some(([k]) => k === s) ? s : 'player';
	}

	setSource(s) {
		this.quiet = true;
		try {
			this.settings.set('reesabersSource', s);
		} finally {
			this.quiet = false;
		}
		this.render();
		this.scheduleApply();
	}

	// {setup, from: 'link' | 'player' | 'mine'}, {wait: true} while the link's presets or the player's setup load, or
	// null; the game's view takes only the link's
	effective() {
		if (this.url && this.url.setup) return {setup: this.url.setup, from: 'link'};
		if (this.url && this.url.pending) return {wait: true};
		if (this.gameView) return null;
		const source = this.source();
		if (source === 'none') return null;
		if (source === 'player' && this.playerSetup && this.playerSetup.loading) return {wait: true};
		if (source === 'player' && this.playerSetup && this.playerSetup.setup) return {setup: this.playerSetup.setup, from: 'player'};
		const mine = this.mine();
		return rs.isEmpty(mine) ? null : {setup: mine, from: 'mine'};
	}

	readUrl(params) {
		const setupParam = rs.parseReesetupParam(params.get('reesetup'));
		this.linkError = setupParam && setupParam.unreadable ? rs.UNREADABLE_LINK : '';
		if (setupParam && setupParam.setup) return {setup: setupParam.setup, text: 'a shared setup'};
		const entries = rs.parseReesaberParam(params.get('reesaber'));
		if (entries.length) {
			const url = {pending: true, text: `?reesaber=${params.get('reesaber')}`};
			Promise.all(entries.map(e => this.preset(e.presetId).catch(() => null))).then(() => {
				url.setup = rs.setupFromPresets(entries, this.presets);
				url.pending = false;
				if (rs.isEmpty(url.setup)) this.applyError = `${url.text}: no preset file to draw`;
				this.render();
				this.scheduleApply();
			});
			return url;
		}
		return setupParam && setupParam.source ? {source: setupParam.source, text: `?reesetup=${setupParam.source}`} : null;
	}

	// The viewer record of a preset, fetched once.
	async preset(id) {
		if (this.presets.has(id)) return this.presets.get(id);
		if (this.missing.has(id)) throw new Error(`preset ${id} is not on the portal`);
		try {
			this.remember(await this.adapter.viewer(id, null));
		} catch (e) {
			this.missing.add(id);
			throw e;
		}
		return this.presets.get(id);
	}

	remember(p, cover = null) {
		const record = rs.normalizeRecord(p);
		if (!record) return;
		const known = this.presets.get(record.id);
		this.presets.set(record.id, {...record, cover: cover || (known && known.cover) || null});
	}

	// The names of a setup's presets, fetched once each, then a render.
	fetchNames(setup) {
		const missing = rs.presetIds(setup).filter(id => !this.presets.has(id) && !this.missing.has(id));
		if (!missing.length) return;
		Promise.all(missing.map(id => this.preset(id).catch(() => null))).then(() => this.render());
	}

	// The replay player's setup (info.js onPlayer): one request per replay load; a 404 is no setup.
	replayPlayer(p) {
		const id = p && p.id ? String(p.id) : null;
		if (!id) {
			this.playerSetup = null;
			this.render();
			this.scheduleApply();
			return;
		}
		if (this.gameView || (this.playerSetup && this.playerSetup.playerId === id)) return;
		const name = p.name || id;
		this.playerSetup = {playerId: id, name, loading: true};
		this.render();
		fetch(net(`${getApiUrl()}/player/${encodeURIComponent(id)}/reesabers`))
			.then(async r => {
				if (!this.playerSetup || this.playerSetup.playerId !== id) return;
				if (r.status === 200) {
					const body = await r.json();
					(body.presets || []).forEach(x => this.remember(x));
					this.playerSetup = {playerId: id, name, setup: rs.normalizeSetup(body.setup), shown: body.shown !== false};
				} else this.playerSetup = {playerId: id, name, none: true};
			})
			.catch(() => {
				if (this.playerSetup && this.playerSetup.playerId === id) this.playerSetup = {playerId: id, name, none: true};
			})
			.then(() => {
				this.render();
				this.scheduleApply();
			});
	}

	changed() {
		this.render();
		this.scheduleApply();
	}

	scheduleApply() {
		clearTimeout(this.applyTimer);
		this.applyTimer = setTimeout(() => this.apply(), APPLY_DELAY);
	}

	async apply() {
		const e = this.effective();
		if (e && e.wait) return this.renderStatus();
		try {
			let setup = e && e.setup;
			const uploads = this.uploads();
			if (setup && uploads.length) {
				setup = rs.normalizeSetup(setup);
				for (const id of uploads) for (const k of rs.categoryOf(id).lists) setup.equipped[k] = [];
			}
			const result = await this.adapter.apply(setup, this.presets);
			this.failure = '';
			this.drawn = result;
			if (!(this.url && this.url.setup && rs.isEmpty(this.url.setup))) this.applyError = result && result.errors.length ? result.errors.join('; ') : '';
			this.onApplied(result);
		} catch (err) {
			this.applyError = String(err && err.message ? err.message : err);
			console.warn('reesabers', err);
		}
		this.autoSub();
		this.renderStatus();
	}

	// The module trapped: the player dropped it and the base sabers show; the next apply starts it over.
	moduleFailed(e) {
		this.failure = String(e && e.message ? e.message : e);
		this.drawn = null;
		this.onApplied(null);
		this.renderStatus();
	}

	// ---- the profile (PUT / GET / DELETE /user/reesabers)

	async loadProfile() {
		try {
			const r = await fetchWithLogin(`${getApiUrl()}/user/reesabers`);
			if (r.status === 200) {
				const body = await r.json();
				(body.presets || []).forEach(x => this.remember(x));
				this.profile = {setup: rs.normalizeSetup(body.setup), shown: body.shown !== false, updated: body.timeupdated};
			} else if (r.status === 401) this.user = null;
			else this.profile = {none: true};
		} catch (e) {
			this.profile = null;
		}
		this.render();
	}

	async saveProfile() {
		const mine = this.mine();
		this.say('Saving...');
		let r;
		try {
			r = await fetchWithLogin(`${getApiUrl()}/user/reesabers`, {method: 'PUT', headers: {'Content-Type': 'application/json'}, body: JSON.stringify(mine)});
		} catch (e) {
			return this.say(`Saving failed: ${e.message || e}`, true);
		}
		if (r.status === 200) {
			const body = await r.json();
			(body.presets || []).forEach(x => this.remember(x));
			const saved = rs.normalizeSetup(body.setup);
			this.profile = {setup: saved, shown: body.shown !== false, updated: body.timeupdated};
			// the server keeps a normalized copy: this is what others see
			this.saveMine(saved, false);
			this.say(this.profile.shown ? 'Saved to your profile: your replays show it.' : 'Saved to your profile. Your role hides it from others for now.');
		} else if (r.status === 204) {
			this.profile = {none: true};
			this.say("Every list is empty, so your profile's setup is cleared.");
		} else if (r.status === 401) {
			this.user = null;
			this.say('Log in on BeatLeader to save your setup.', true);
		} else if (r.status === 400) {
			const text = (await r.text().catch(() => '')).replace(/^"|"$/g, '').trim() || 'the server refused the setup';
			const hint = rs.saveHint(text);
			this.say(`Not saved: ${text}${/[.!?]$/.test(text) ? '' : '.'}${hint ? ` ${hint}` : ''}`, true);
		} else this.say(`Saving failed (${r.status}).`, true);
	}

	async removeProfile() {
		try {
			const r = await fetchWithLogin(`${getApiUrl()}/user/reesabers`, {method: 'DELETE'});
			if (r.ok) {
				this.profile = {none: true};
				this.say("Your profile's setup is removed.");
			} else this.say(r.status === 401 ? 'Log in on BeatLeader first.' : `Removing failed (${r.status}).`, true);
		} catch (e) {
			this.say(`Removing failed: ${e.message || e}`, true);
		}
	}

	say(text, error = false) {
		this.message = {text, error};
		this.render();
	}

	// ---- the page

	// A root in each scope's tab's ReeSabers sub-tab, with the scope's own view and presets browser.
	mount() {
		this.scopes = [];
		for (const s of SCOPES) {
			const pane = document.querySelector(`.settings-tab-pane[data-tab="${s.tab}"]`);
			const host = pane && pane.querySelector('.subTabPane[data-sub="reesabers"]');
			if (!host) continue;
			const categories = SHOWN.filter(c => s.categories.includes(c.id));
			const parts = categories.reduce((m, c) => m | c.part, 0);
			const root = el('div', {class: 'rsRoot'});
			host.append(root);
			this.scopes.push({...s, root, tabs: subTabs(pane), categories, lists: categories.flatMap(c => c.lists), parts, view: 'setup', target: null, browse: {search: '', sort: 'new', order: 'desc', parts, tags: 0, page: 1, total: 0, cards: null, error: '', loading: false}});
		}
	}

	// A link, or the player's setup drawing in a scope, opens that tab's ReeSabers; a link's setup with nothing in any
	// scope opens the first, where its errors show.
	autoSub() {
		const u = this.url;
		const e = this.effective();
		const slots = (e && e.from === 'player' && this.drawn && this.drawn.slots) || [];
		const named = u && u.setup ? this.scopes.filter(s => s.lists.some(k => u.setup.equipped[k].length)) : [];
		for (const scope of this.scopes) {
			const linked = u && (u.source || (u.setup && (named.length ? named.includes(scope) : scope === this.scopes[0])));
			if (scope.tabs && (linked || slots.some(s => s.drawn && scope.lists.includes(s.list)))) scope.tabs.auto('reesabers');
		}
	}

	renderStatus() {
		const e = this.effective();
		const from = e && e.from === 'player' ? "the player's setup" : e && e.from === 'link' ? 'the link' : 'your setup';
		const uploads = this.uploads();
		for (const scope of this.scopes) {
			if (!scope.statusEl) continue;
			const drawn = this.drawn && this.drawn.slots ? this.drawnText(this.drawn.slots.filter(s => scope.lists.includes(s.list))) : '';
			const uploaded = scope.categories.filter(c => uploads.includes(c.id)).map(c => c.name.toLowerCase());
			let text;
			if (uploaded.length) text = `Uploaded ${uploaded.join(' and ')} are enabled in Custom model.${drawn ? ` Drawing ${drawn}, from ${from}.` : ''}`;
			else if (this.url && this.url.pending) text = `Loading ${this.url.text}...`;
			else if (e && e.wait) text = "Looking for the player's setup...";
			else if (this.failure) text = `ReeSabers stopped with an error: the base game ${scope.many} show. A change to the setup starts it again.`;
			else if (drawn) text = `Drawing ${drawn}, from ${from}.`;
			else if (!e) text = `The base game ${scope.many} show.`;
			else if (!scope.lists.some(k => e.setup.equipped[k].length)) text = `No ${scope.one} preset in ${from}: the base game ${scope.many} show.`;
			else text = this.applyError ? `The base game ${scope.many} show.` : `Loading the ${scope.many}...`;
			scope.statusEl.textContent = text;
			scope.errorEl.textContent = [this.linkError, this.applyError, this.failure].filter(Boolean).join(' ');
			const missing = e && e.setup ? scope.categories.filter(c => !c.drawn && c.lists.some(k => e.setup.equipped[k].length)) : [];
			scope.noteEl.textContent = missing.length ? `Not drawn: ${missing.map(c => c.name.toLowerCase()).join(', ')}. ${missing.map(c => c.note).join(' ')}` : '';
		}
	}

	// "X by A (file) on both sabers", or each hand's stack ("X + Y on the left saber, the base game saber on the right")
	handsText(slots) {
		const hand = list =>
			slots
				.filter(s => s.list === list && s.drawn)
				.map(s => `${s.preset}${s.author ? ` by ${s.author}` : ''} (${s.file})`)
				.join(' + ') || 'the base game saber';
		const [left, right] = [hand('leftSabers'), hand('rightSabers')];
		return left === right ? `${left} on both sabers` : `${left} on the left saber, ${right} on the right`;
	}

	// What the module draws: the sabers (handsText) when a saber slot draws, then the notes, bombs, platform and headset
	// ("ReeNote on the notes, Christmas_Tree on the platform"); '' when nothing.
	drawnText(slots) {
		const drawn = slots.filter(s => s.drawn);
		const names = list => [...new Set(drawn.filter(s => s.list === list).map(s => s.preset))].join(' + ');
		const parts = [];
		if (drawn.some(s => s.list === 'leftSabers' || s.list === 'rightSabers')) parts.push(this.handsText(slots));
		const [left, right] = [names('leftNotes'), names('rightNotes')];
		if (left && left === right) parts.push(`${left} on the notes`);
		else {
			if (left) parts.push(`${left} on the left notes`);
			if (right) parts.push(`${right} on the right notes`);
		}
		for (const [list, where] of [['bombs', 'the bombs'], ['platform', 'the platform'], ['headset', 'the headset']]) {
			if (names(list)) parts.push(`${names(list)} on ${where}`);
		}
		return parts.join(', ');
	}

	render(scopes = this.scopes) {
		for (const scope of scopes) this.renderScope(scope);
		this.renderStatus();
	}

	renderScope(scope) {
		const r = scope.root;
		r.textContent = '';
		scope.statusEl = el('p', {class: 'hint rsStatus', role: 'status'});
		scope.errorEl = el('p', {class: 'hint error'});
		scope.noteEl = el('p', {class: 'hint'});
		r.append(scope.statusEl, scope.errorEl, scope.noteEl);
		const source = this.source();
		const locked = !!(this.url && (this.url.setup || this.url.pending || this.url.source));
		r.append(
			el(
				'div',
				{class: 'row', title: "Whose ReeSabers setup shows: the replay player's (else yours), yours, or none."},
				el('span', {class: 'rowLabel'}, 'Show'),
				el('div', {class: 'segmented rsSegmented', role: 'group', 'aria-label': 'ReeSabers source'}, ...SOURCES.map(([k, name]) => el('button', {type: 'button', class: k === source ? 'active' : '', disabled: locked, 'aria-pressed': k === source ? 'true' : 'false', onclick: () => this.setSource(k)}, name)))
			)
		);
		if (locked) {
			r.append(el('p', {class: 'hint'}, `This page's link sets it (${this.url.text}).`, this.url.setup ? el('button', {type: 'button', class: 'linkButton inlineLink', onclick: () => this.keep(this.url.setup)}, 'Keep it as mine') : null));
		}
		r.append(this.renderPlayerLine());
		r.append(
			el('div', {class: 'segmented rsSegmented rsViews', role: 'tablist'}, ...[
				['setup', 'My setup'],
				['browse', 'Browse presets'],
			].map(([k, name]) => el('button', {type: 'button', role: 'tab', class: scope.view === k ? 'active' : '', 'aria-selected': scope.view === k ? 'true' : 'false', onclick: () => this.show(scope, k)}, name)))
		);
		r.append(scope.view === 'browse' ? this.renderBrowser(scope) : this.renderSetup(scope));
		r.append(this.renderProfile());
	}

	show(scope, view, target = null) {
		scope.view = view;
		scope.target = target;
		if (view === 'browse') {
			if (target) {
				const cat = rs.categoryOf(rs.listOf(target).category);
				scope.browse.parts = cat.part;
				scope.browse.page = 1;
				scope.browse.cards = null;
			}
			if (!scope.browse.cards) this.search(scope);
		}
		this.render([scope]);
	}

	keep(setup) {
		this.saveMine(setup);
		this.setSource('mine');
		this.say('Kept as your setup.');
	}

	renderPlayerLine() {
		const p = this.playerSetup;
		if (!p) return el('p', {class: 'hint'}, this.gameView ? '' : "Player's setups show on BeatLeader replays of supporters who saved one.");
		if (p.loading) return el('p', {class: 'hint'}, `Looking for ${p.name}'s setup...`);
		const linked = this.url && (this.url.setup || this.url.pending);
		if (p.none) return el('p', {class: 'hint'}, `${p.name} has no saved setup${this.source() === 'player' && !linked ? ': yours shows instead, if you have one.' : '.'}`);
		const groups = shownGroups(p.setup);
		return el('p', {class: 'hint'}, `${p.name}'s setup: ${groups} group${groups === 1 ? '' : 's'} (${this.summary(p.setup)}). `, el('button', {type: 'button', class: 'linkButton inlineLink', onclick: () => this.keep(p.setup)}, 'Copy to mine'));
	}

	summary(setup) {
		const parts = [];
		for (const c of SHOWN) {
			const names = c.lists.flatMap(k => setup.equipped[k].map(g => this.presetName(g.presetId)));
			if (names.length) parts.push(`${c.name}: ${[...new Set(names)].join(', ')}`);
		}
		this.fetchNames(setup);
		return parts.join('; ') || 'empty';
	}

	presetName(id) {
		const p = this.presets.get(id);
		return p ? p.name : `#${id}`;
	}

	// ---- the setup editor

	renderSetup(scope) {
		const mine = this.mine();
		this.fetchNames(mine);
		const box = el('div', {class: 'rsSetup'});
		const e = this.effective();
		if (e && e.from && e.from !== 'mine' && !rs.isEmpty(mine)) {
			box.append(el('p', {class: 'hint'}, `Your setup shows when ${e.from === 'link' ? "the page's link sets none" : "Show is Mine, or the player has none"}.`, this.url ? null : el('button', {type: 'button', class: 'linkButton inlineLink', onclick: () => this.setSource('mine')}, 'Show mine')));
		}
		for (const cat of scope.categories) {
			const badge = cat.drawn ? null : el('span', {class: 'rsBadge', title: `Kept in the setup and saved with it. ${cat.note}`}, 'not drawn');
			const head = el('div', {class: 'rsCatHead'}, el('span', {class: 'rsCatName', title: cat.drawn && cat.note ? cat.note : ''}, cat.name), badge);
			const lists = cat.lists.map(key => this.renderList(scope, mine, key));
			box.append(el('div', {class: 'rsCategory' + (cat.drawn ? '' : ' rsUndrawn')}, head, ...lists));
		}
		box.append(
			el(
				'div',
				{class: 'buttonRow'},
				el('button', {type: 'button', class: 'settingButton', title: 'Copy a link that shows your setup to anyone opening it.', onclick: () => this.copyLink()}, iconNode('link'), 'Copy link'),
				el('button', {type: 'button', class: 'settingButton', title: 'Empty the lists above.', disabled: !scope.lists.some(k => mine.equipped[k].length), onclick: () => {
					const next = this.mine();
					for (const k of scope.lists) next.equipped[k] = [];
					this.saveMine(next);
				}}, iconNode('trash-can'), 'Clear')
			)
		);
		return box;
	}

	renderList(scope, setup, key) {
		const list = rs.listOf(key);
		const groups = setup.equipped[key];
		const full = groups.length >= rs.MAX_GROUPS;
		const head = el('div', {class: 'rsListHead'}, el('span', {class: 'rsListName'}, list.name), el('button', {type: 'button', class: 'linkButton', disabled: full, title: full ? `At most ${rs.MAX_GROUPS} groups` : 'Add a preset from the portal', onclick: () => this.show(scope, 'browse', key)}, iconNode('plus'), 'Add'));
		const items = groups.map((g, i) => this.renderGroup(setup, key, i));
		if (!groups.length) items.push(el('p', {class: 'hint rsEmpty'}, 'Empty'));
		return el('div', {class: 'rsList'}, head, ...items);
	}

	renderGroup(setup, key, i) {
		const g = setup.equipped[key][i];
		const p = this.presets.get(g.presetId);
		const file = p && p.files.find(f => f.id === g.fileId);
		const id = `${key}:${i}`;
		const open = this.openGroup === id;
		const edit = fn => {
			const next = this.mine();
			fn(next.equipped[key], next);
			this.saveMine(next);
		};
		const row = el(
			'div',
			{class: 'rsGroup' + (open ? ' open' : '')},
			p && p.cover ? el('img', {class: 'rsCover', src: p.cover, alt: '', loading: 'lazy'}) : el('span', {class: 'rsCover rsNoCover'}, iconNode('wand-sparkles')),
			el('div', {class: 'rsGroupText'}, el('div', {class: 'rsGroupName'}, p ? p.name : `Preset ${g.presetId}`), el('div', {class: 'rsGroupSub'}, this.missing.has(g.presetId) ? 'Not on the portal any more' : [file ? file.name : `file ${g.fileId}`, p && p.author ? `by ${p.author}` : null].filter(Boolean).join(' · '))),
			iconButton('arrow-up', 'Move up (groups draw in this order)', () => {
				this.openGroup = null;
				edit(l => l.splice(i - 1, 0, l.splice(i, 1)[0]));
			}, {disabled: i === 0}),
			iconButton('gear', open ? 'Hide settings' : 'Settings', () => {
				this.openGroup = open ? null : id;
				this.render();
			}),
			iconButton('xmark', 'Remove', () => {
				this.openGroup = null;
				edit(l => l.splice(i, 1));
			})
		);
		return open ? el('div', {}, row, this.renderSettings(key, i, p)) : row;
	}

	// The group's settings; edits land in the stored setup at once (no re-render while a range is dragged).
	renderSettings(key, i, p) {
		const mine = this.mine();
		const g = mine.equipped[key][i];
		const write = fn => {
			const next = this.mine();
			fn(next.equipped[key][i]);
			this.saveMine(next, false);
		};
		const box = el('div', {class: 'rsSettings'});
		const files = rs.filesFor(p, key);
		if (files.length > 1) {
			const sel = el('select', {class: 'settingSelect', 'aria-label': 'Preset file'}, ...files.map(f => el('option', {value: String(f.id), selected: f.id === g.fileId}, `${f.name} (${rs.ROOT_NAMES[f.rootType] || f.rootType})`)));
			sel.addEventListener('change', () => write(x => (x.fileId = Number(sel.value))));
			box.append(this.row('File', 'Which of the preset\'s files this group uses.', sel));
		}
		box.append(el('div', {class: 'rsSubhead'}, 'Color'));
		const colorType = g.colorSettings.type;
		const type = this.select(rs.COLOR_TYPES, colorType, v => {
			write(x => (x.colorSettings.type = v));
			this.render();
		});
		box.append(this.row('Color mode', 'Original keeps the preset\'s colors; Notes color takes the notes\' colors.', type));
		for (const spec of rs.COLOR_INPUTS.filter(s => !s.types || s.types.includes(colorType))) box.append(this.number(spec, g.colorSettings[spec.key], v => write(x => (x.colorSettings[spec.key] = v))));
		if (colorType === rs.NOTES_COLOR) box.append(this.row('Color from', "Which hand's notes color the group takes.", this.select(rs.COLOR_SOURCES, g.colorSettings.colorSource, v => write(x => (x.colorSettings.colorSource = v)))));
		box.append(el('div', {class: 'rsSubhead'}, 'Tweaks'));
		for (const spec of rs.TWEAK_INPUTS) box.append(this.number(spec, g.tweaks[spec.key], v => write(x => (x.tweaks[spec.key] = v))));
		box.append(this.row('Ignore smoothing', 'In the game the group follows the hand without the mod\'s saber smoothing. The viewer has no smoothing, so it changes nothing here.', this.toggle(g.ignoreSmoothing, v => write(x => (x.ignoreSmoothing = v)))));
		box.append(el('div', {class: 'rsSubhead'}, 'Visibility'));
		const mode = this.select(['Simple', 'Advanced'], g.visibility.mode, v => {
			write(x => (x.visibility.mode = v));
			this.render();
		});
		box.append(this.row('Mode', 'Simple: where the group shows; Advanced: the one Unity layer it is drawn on.', mode));
		if (g.visibility.mode === 1) {
			const layer = el('select', {class: 'settingSelect', 'aria-label': 'Layer'}, el('option', {value: '', selected: g.visibility.layerOverride === null}, 'Saber (default)'), ...LAYERS.map((name, n) => el('option', {value: String(n), selected: g.visibility.layerOverride === n}, `${n} ${name}`)));
			layer.addEventListener('change', () => write(x => (x.visibility.layerOverride = layer.value === '' ? null : Number(layer.value))));
			box.append(this.row('Layer', 'The layer the group is drawn on.', layer));
		}
		// VisibilitySettings: hmd / desktop / reflections pick the layer in Simple mode only
		const flags = rs.VISIBILITY_FLAGS.filter(([k]) => g.visibility.mode === 0 || !['hmd', 'desktop', 'reflections'].includes(k));
		for (const [k, label] of flags) box.append(this.row(label, '', this.toggle(g.visibility[k], v => write(x => (x.visibility[k] = v)))));
		box.append(
			el(
				'div',
				{class: 'buttonRow'},
				el('button', {type: 'button', class: 'settingButton', onclick: () => {
					const next = this.mine();
					const x = next.equipped[key][i];
					next.equipped[key][i] = rs.newGroup(x.presetId, x.fileId);
					this.saveMine(next);
				}}, iconNode('rotate-right'), 'Reset settings'),
				rs.categoryOf(rs.listOf(key).category).lists.length === 2
					? el('button', {type: 'button', class: 'settingButton', title: 'Put this group on the other hand too.', onclick: () => this.mirrorGroup(key, i)}, iconNode('copy'), 'Copy to the other hand')
					: null
			)
		);
		return box;
	}

	mirrorGroup(key, i) {
		const next = this.mine();
		const cat = rs.categoryOf(rs.listOf(key).category);
		const other = cat.lists.find(k => k !== key);
		if (!other) return;
		if (next.equipped[other].length >= rs.MAX_GROUPS) return this.say(`${rs.listOf(other).name} already has ${rs.MAX_GROUPS} groups.`, true);
		next.equipped[other].push(JSON.parse(JSON.stringify(next.equipped[key][i])));
		this.saveMine(next);
	}

	row(label, title, control) {
		return el('div', {class: 'row', title: title || null}, el('span', {class: 'rowLabel'}, label), control);
	}

	select(names, value, onchange) {
		const s = el('select', {class: 'settingSelect'}, ...names.map((n, k) => el('option', {value: String(k), selected: k === value}, n)));
		s.addEventListener('change', () => onchange(Number(s.value)));
		return s;
	}

	toggle(value, onchange) {
		const input = el('input', {type: 'checkbox', checked: value});
		input.addEventListener('change', () => onchange(input.checked));
		return el('label', {class: 'switch'}, input, el('span', {class: 'slider'}));
	}

	// A slider over the mod's slider range and a typed value over its field range (setup.js COLOR_INPUTS / TWEAK_INPUTS);
	// a value outside the slider's range widens the slider to it.
	number(spec, value, onchange) {
		const k = spec.percent ? 100 : 1;
		const [lo, hi] = spec.field;
		const show = v => (spec.percent ? String(Math.round(v * k)) : fmt(v));
		const slider = el('input', {type: 'range', class: 'settingRange', min: String(Math.min(spec.slider[0], value) * k), max: String(Math.max(spec.slider[1], value) * k), step: spec.percent ? '1' : '0.01', value: String(value * k), 'aria-label': spec.label});
		const field = el('input', {type: 'number', class: 'rsNumber', min: String(lo * k), max: String(hi * k), step: spec.percent ? '1' : '0.01', value: show(value), 'aria-label': `${spec.label} value`});
		fillRange(slider);
		const set = (v, from) => {
			if (!Number.isFinite(v)) return;
			v = Math.min(hi, Math.max(lo, v));
			if (from !== slider) {
				if (v * k > parseFloat(slider.max)) slider.max = String(v * k);
				if (v * k < parseFloat(slider.min)) slider.min = String(v * k);
				slider.value = String(v * k);
			}
			field.value = show(v);
			onchange(v);
		};
		slider.addEventListener('input', () => set(parseFloat(slider.value) / k, slider));
		field.addEventListener('change', () => set(parseFloat(field.value) / k, field));
		return el('div', {class: 'row range'}, el('span', {class: 'rowLabel'}, spec.label), slider, el('span', {class: 'rsValue'}, field, spec.percent ? el('span', {class: 'rsUnit'}, '%') : null));
	}

	copyLink() {
		const u = new URL(location.href);
		u.searchParams.delete('reesaber');
		u.searchParams.set('reesetup', rs.encodeSetup(this.mine()));
		const text = u.toString();
		(navigator.clipboard ? navigator.clipboard.writeText(text) : Promise.reject(new Error('no clipboard'))).then(
			() => this.say('Link copied: it shows your setup to anyone opening it.'),
			() => this.say(text)
		);
	}

	// ---- the portal browser (GET /reepresets), a scope's parts only

	search(scope) {
		const b = scope.browse;
		b.loading = true;
		b.error = '';
		const q = new URLSearchParams({page: String(b.page), count: String(PAGE_SIZE), sort: b.sort, order: b.order});
		if (b.search.trim()) q.set('search', b.search.trim());
		q.set('parts', String(b.parts || scope.parts));
		if (b.tags) q.set('tags', String(b.tags));
		const seq = (scope.searchSeq = (scope.searchSeq || 0) + 1);
		fetch(net(`${getApiUrl()}/reepresets?${q}`))
			.then(r => {
				if (!r.ok) throw new Error(`the portal answered ${r.status}`);
				return r.json();
			})
			.then(body => {
				if (seq !== scope.searchSeq) return;
				b.cards = body.data || [];
				b.total = (body.metadata && body.metadata.total) || b.cards.length;
			})
			.catch(e => {
				if (seq !== scope.searchSeq) return;
				b.cards = [];
				b.error = `Presets could not load: ${e.message || e}`;
			})
			.then(() => {
				if (seq !== scope.searchSeq) return;
				b.loading = false;
				if (scope.view === 'browse') this.render([scope]);
			});
	}

	renderBrowser(scope) {
		const b = scope.browse;
		const box = el('div', {class: 'rsBrowse'});
		if (scope.target) box.append(el('p', {class: 'hint'}, `Adding to: ${rs.listOf(scope.target).name}. `, el('button', {type: 'button', class: 'linkButton inlineLink', onclick: () => this.show(scope, 'browse')}, 'Any list')));
		const search = el('input', {type: 'search', class: 'rsSearch', placeholder: 'Search presets or authors', value: b.search, 'aria-label': 'Search presets'});
		search.addEventListener('input', () => {
			b.search = search.value;
			clearTimeout(scope.searchTimer);
			scope.searchTimer = setTimeout(() => {
				b.page = 1;
				this.search(scope);
			}, SEARCH_DELAY);
		});
		const sort = el('select', {class: 'settingSelect', 'aria-label': 'Sort'}, ...SORTS.map(([k, n]) => el('option', {value: k, selected: k === b.sort}, n)));
		sort.addEventListener('change', () => {
			b.sort = sort.value;
			b.page = 1;
			this.search(scope);
		});
		const order = iconButton('arrow-up', b.order === 'desc' ? 'Descending (click for ascending)' : 'Ascending (click for descending)', () => {
			b.order = b.order === 'desc' ? 'asc' : 'desc';
			b.page = 1;
			this.search(scope);
		}, {class: 'iconButton rsIconButton' + (b.order === 'desc' ? ' rsDesc' : '')});
		box.append(el('div', {class: 'rsBar'}, search, sort, order));
		const chips = (items, mask, set) =>
			el('div', {class: 'rsChips'}, ...items.map(({bit, name}) => el('button', {type: 'button', class: 'rsChip' + (mask & bit ? ' active' : ''), 'aria-pressed': mask & bit ? 'true' : 'false', onclick: () => {
				set(mask ^ bit);
				b.page = 1;
				this.search(scope);
			}}, name)));
		box.append(chips(rs.PARTS.filter(p => p.bit & scope.parts), b.parts, v => (b.parts = v)), chips(rs.TAGS, b.tags, v => (b.tags = v)));
		if (b.error) box.append(el('p', {class: 'hint error'}, b.error));
		if (b.loading && !b.cards) box.append(el('p', {class: 'hint'}, 'Loading presets...'));
		const grid = el('div', {class: 'rsGrid' + (b.loading ? ' rsLoading' : '')});
		for (const card of b.cards || []) grid.append(this.renderCard(scope, card));
		if (b.cards && !b.cards.length && !b.error) box.append(el('p', {class: 'hint'}, 'No preset matches.'));
		box.append(grid);
		const pages = Math.max(1, Math.ceil(b.total / PAGE_SIZE));
		box.append(
			el(
				'div',
				{class: 'rsPager'},
				iconButton('arrow-left', 'Previous page', () => ((b.page -= 1), this.search(scope)), {disabled: b.page <= 1}),
				el('span', {class: 'rowValue'}, `Page ${b.page} of ${pages}`),
				iconButton('arrow-right', 'Next page', () => ((b.page += 1), this.search(scope)), {disabled: b.page >= pages})
			)
		);
		return box;
	}

	renderCard(scope, card) {
		const owner = card.owner ? card.owner.name : '';
		const parts = SHOWN.filter(c => card.parts & c.part).map(c => c.name);
		const viewer = rs.normalizeRecord({id: card.id, name: card.name, author: owner, files: card.files});
		const files = !viewer ? [] : scope.target ? rs.filesFor(viewer, scope.target) : viewer.files.filter(f => scope.categories.includes(rs.categoryOfRoot(f.rootType)));
		const fileRows = files.map(f => {
			const cat = rs.categoryOfRoot(f.rootType);
			const buttons = [];
			if (scope.target) buttons.push(this.addButton(scope, viewer, card, f, [scope.target], 'Add'));
			else if (cat.lists.length === 2) {
				buttons.push(this.addButton(scope, viewer, card, f, [cat.lists[0]], 'Left'), this.addButton(scope, viewer, card, f, [cat.lists[1]], 'Right'), this.addButton(scope, viewer, card, f, cat.lists, 'Both'));
			} else buttons.push(this.addButton(scope, viewer, card, f, cat.lists, 'Add'));
			return el('div', {class: 'rsFile'}, el('span', {class: 'rsFileName', title: f.name}, f.name), el('span', {class: 'rsBadge'}, rs.ROOT_NAMES[f.rootType]), el('span', {class: 'rsFileButtons'}, ...buttons));
		});
		return el(
			'div',
			{class: 'rsCard'},
			card.coverLink ? el('img', {class: 'rsCardCover', src: card.coverLink, alt: '', loading: 'lazy'}) : el('div', {class: 'rsCardCover rsNoCover'}, iconNode('wand-sparkles')),
			el('div', {class: 'rsCardBody'}, el('div', {class: 'rsCardName', title: card.name}, card.name), el('div', {class: 'rsGroupSub'}, [owner ? `by ${owner}` : null, parts.join(', ')].filter(Boolean).join(' · ')), ...fileRows)
		);
	}

	addButton(scope, viewer, card, file, lists, label) {
		const mine = this.mine();
		const full = lists.some(k => mine.equipped[k].length >= rs.MAX_GROUPS);
		return el('button', {type: 'button', class: 'settingButton rsAdd', disabled: full, title: full ? `At most ${rs.MAX_GROUPS} groups per list` : `Add to ${lists.map(k => rs.listOf(k).name).join(' and ')}`, onclick: () => {
			this.remember(viewer, card.coverLink || null);
			const next = this.mine();
			for (const k of lists) next.equipped[k].push(rs.newGroup(viewer.id, file.id));
			this.saveMine(next, false);
			if (this.source() === 'none' && !(this.url && (this.url.setup || this.url.source))) this.setSource('mine');
			this.say(`${card.name} (${file.name}) added to ${lists.map(k => rs.listOf(k).name).join(' and ')}.`);
			if (scope.target) this.show(scope, 'setup');
		}}, label);
	}

	// ---- the profile panel

	renderProfile() {
		const box = el('div', {class: 'rsProfile'});
		box.append(el('div', {class: 'rsSubhead'}, 'BeatLeader profile'));
		const msg = el('p', {class: 'hint' + (this.message.error ? ' error' : ''), role: 'status'}, this.message.text);
		if (this.user === undefined) {
			box.append(el('p', {class: 'hint'}, 'Checking your login...'), msg);
			return box;
		}
		if (!this.user) {
			box.append(el('p', {class: 'hint'}, 'Log in on BeatLeader to keep your setup in your profile. Supporters\' saved setups show on their replays.'), msg);
			return box;
		}
		const supporter = hasProfileRole(this.user.role);
		const pr = this.profile;
		const state = !pr ? 'Your profile could not be read.' : pr.none ? 'Your profile has no setup yet.' : `Your profile has a setup (${shownGroups(pr.setup)} groups)${pr.shown ? '' : ', hidden from others by your role'}.`;
		box.append(el('p', {class: 'hint'}, supporter ? `${state} It shows on your replays for everyone who watches with "Player's".` : `${state} Saving one is for supporters on Patreon.`));
		box.append(
			el(
				'div',
				{class: 'buttonRow'},
				el('button', {type: 'button', class: 'settingButton primary', disabled: !supporter, title: supporter ? 'Save your setup to your BeatLeader profile.' : 'For supporters.', onclick: () => this.saveProfile()}, iconNode('file-export'), 'Save to my profile'),
				el('button', {type: 'button', class: 'settingButton', disabled: !pr || !!pr.none, title: 'Replace your setup here with your profile\'s.', onclick: () => pr && pr.setup && this.keep(pr.setup)}, iconNode('file-import'), 'Load from my profile'),
				el('button', {type: 'button', class: 'settingButton', disabled: !pr || !!pr.none, title: 'Remove the setup from your profile.', onclick: () => this.removeProfile()}, iconNode('trash-can'), 'Remove')
			),
			msg
		);
		return box;
	}
}
