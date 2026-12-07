// The ReeSabers sub-tabs of the Sabers and Notes tabs (the package's SCOPES: each tab's categories), one state behind
// both: which setup shows, the viewer's own setup with its stacked groups and their settings (kept in the settings as
// `reesabersSetup`), the presets portal browser and saving the setup to the BeatLeader profile. The rules come from the
// package (reesabers-setup.ts); ReeSabersAdapter is what reaches the module; ../islands/reesabers shows it once the
// package loads.
import {SvelteMap, SvelteSet} from 'svelte/reactivity';
import {currentUser, fetchWithLogin, getApiUrl, net} from './net.ts';
import {ReeSabersAnswer, reesabers_answer} from './pkg/bsr_web.js';
import {ReeSabersAdapter} from './reesabers-adapter.ts';
import type {BrowseQuery, Category, Link, PlayerSetup, PortalCard, PresetRecord, ProfileBody, ProfileReply, ProfileState, ScopeSpec, Setup, SetupModule, Shown, Source} from './reesabers-shown.ts';

const APPLY_DELAY = 120;
const SEARCH_DELAY = 350;

// reesabers-adapter.ts's ReeSabersAdapter, as the setups use it
interface Adapter {
	viewer(presetId: number, presets: null): Promise<unknown>;
	apply(setup: Setup | null | undefined, presets: Map<number, PresetRecord>): Promise<Applied | null>;
}
const Adapter = ReeSabersAdapter as unknown as new (player: unknown, options: {onFailure: (error: unknown) => void}) => Adapter;

// ext.ts loadSetup's answer: the drawn preset and each slot
export interface Slot {
	list: string;
	index: number;
	preset: string;
	author?: string;
	file: string;
	drawn: boolean;
}
export interface Applied {
	module: string | null;
	preset?: string;
	slots: Slot[];
	errors: string[];
}

// a tab's browser: its query and the portal's page
export interface Browse extends BrowseQuery {
	pages: number;
	cards: PortalCard[] | null;
	error: string;
	loading: boolean;
}

// settings.ts's Settings, as the setups use it
export interface SetupSettings {
	get(key: string): unknown;
	set(key: string, value: unknown): void;
	onChange(listener: (settings: unknown, key: string | null) => void): void;
}

// A tab's ReeSabers: its categories, what it shows (the setup or the browser), the browser's query and cards.
export class Scope {
	readonly tab: string;
	readonly one: string;
	readonly many: string;
	readonly categories: Category[];
	readonly lists: string[];
	readonly parts: number;
	view = $state<'setup' | 'browse'>('setup');
	// the list the browser adds to (null: any)
	target = $state<string | null>(null);
	browse: Browse;
	searchSeq = 0;
	searchTimer = 0;

	// the categories are the package's table objects
	constructor(spec: ScopeSpec, rs: SetupModule) {
		this.tab = spec.tab;
		this.one = spec.one;
		this.many = spec.many;
		this.categories = spec.categories.map(id => rs.categoryOf(id)!);
		this.lists = spec.lists;
		this.parts = spec.parts;
		this.browse = $state({search: '', sort: 'new', order: 'desc', parts: this.parts, tags: 0, page: 1, pages: 1, cards: null, error: '', loading: false});
	}
}

export class ReeSabers {
	readonly player: unknown;
	readonly settings: SetupSettings;
	readonly gameView: boolean;
	readonly params: URLSearchParams;
	readonly adapter: Adapter;
	// reesabers-setup.ts, once loaded
	rs = $state.raw<SetupModule | null>(null);
	// the categories the page lists
	shown = $state.raw<Category[]>([]);
	scopes = $state.raw<Scope[]>([]);
	// the module's trap, until an apply starts it over
	failure = $state('');
	// preset id -> the viewer record ({id, name, author, files}) plus `cover` when a card gave one
	readonly presets = new SvelteMap<number, PresetRecord>();
	// preset ids the portal did not answer for (taken down): not asked again on this page
	readonly missing = new SvelteSet<number>();
	// the replay player's (null: no replay player)
	playerSetup = $state.raw<PlayerSetup | null>(null);
	user = $state.raw<{role?: string} | null | undefined>(undefined);
	profile = $state.raw<ProfileState>(null);
	drawn = $state.raw<Applied | null>(null);
	applyError = $state('');
	linkError = $state('');
	// the group whose settings show ("list:index")
	openGroup = $state<string | null>(null);
	message = $state({text: '', error: false});
	// the page's link, once the package is in
	url = $state.raw<Link | null>(null);
	// resolves once the package is in and the scopes are made
	readonly loaded: Promise<void>;
	readonly #onApplied: (result: Applied | null) => void;
	readonly #uploads: () => string[];
	readonly #autoSubTab: (tab: string, sub: string) => void;
	// bumped by the settings the setups keep
	#version = $state(0);
	#loading: Promise<void> | null = null;
	#loadedNow: () => void = () => {};
	#applyTimer = 0;

	// onApplied(result): the drawn preset ({module, preset, author, file, presetId, fileId}) or null; uploads(): the ids
	// of the categories uploaded custom models draw instead (their lists are left out); autoSubTab(tab, sub): opens a
	// settings tab's inner tab
	constructor(
		player: unknown,
		settings: SetupSettings,
		{
			gameView = false,
			params = new URLSearchParams(location.search),
			onApplied = () => {},
			uploads = () => [],
			autoSubTab = () => {},
		}: {gameView?: boolean; params?: URLSearchParams; onApplied?: (result: Applied | null) => void; uploads?: () => string[]; autoSubTab?: (tab: string, sub: string) => void} = {},
	) {
		this.player = player;
		this.settings = settings;
		this.gameView = gameView;
		this.params = params;
		this.#onApplied = onApplied;
		this.#uploads = uploads;
		this.#autoSubTab = autoSubTab;
		this.loaded = new Promise(resolve => (this.#loadedNow = resolve));
		this.adapter = new Adapter(player, {onFailure: e => this.moduleFailed(e)});
		settings.onChange((_, key) => {
			if (key === null || key === 'reesabersSetup' || key === 'reesabersSource') {
				this.#version++;
				this.scheduleApply();
			}
		});
		currentUser().then((data: {player?: {role?: string}} | null) => {
			this.user = data && data.player ? data.player : null;
			if (this.user) this.loadProfile();
		});
		if (this.wanted()) this.load();
		this.scheduleApply();
	}

	// ---- the package (reesabers-setup.ts)

	// A link naming ReeSabers or a stored setup loads it at once; else the replay player's or the profile's setup, or a
	// ReeSabers sub-tab shown, loads it.
	wanted(): boolean {
		return !!(this.params.get('reesetup') || this.params.get('reesaber')) || this.settings.get('reesabersSetup') != null;
	}

	// Once: then the link is read and the sub-tabs show.
	load(): Promise<void> {
		this.#loading ??= import('./reesabers-setup.ts').then(
			m => {
				const rs = m as unknown as SetupModule;
				this.shown = rs.CATEGORIES.filter(c => c.shown !== false);
				this.scopes = rs.SCOPES.map(spec => new Scope(spec, rs));
				this.rs = rs;
				this.#readUrl(rs);
				this.#loadedNow();
				this.autoSub();
				this.scheduleApply();
			},
			e => console.warn('reesabers', e),
		);
		return this.#loading;
	}

	#readUrl(rs: SetupModule) {
		const {link, entries, error} = rs.readLink(this.params);
		this.linkError = error;
		this.url = link;
		if (!link || !link.pending) return;
		Promise.all(entries.map(e => this.preset(e.presetId).catch(() => null))).then(() => {
			const resolved = rs.resolveLink(link, entries, this.presets);
			if (resolved.error) this.applyError = resolved.error;
			this.url = resolved.link;
			this.scheduleApply();
		});
	}

	// ---- the setups

	mine(): Setup {
		void this.#version;
		return this.rs!.normalizeSetup(this.settings.get('reesabersSetup'));
	}

	saveMine(setup: Setup) {
		this.settings.set('reesabersSetup', this.rs!.normalizeSetup(setup));
		this.scheduleApply();
	}

	// once the package is in
	source(): Source {
		void this.#version;
		return this.rs!.sourceOf(this.url, this.settings.get('reesabersSource'));
	}

	setSource(s: Source) {
		this.settings.set('reesabersSource', s);
		this.scheduleApply();
	}

	// The setup that shows: {wait} while the link's presets or the player's setup load. Before the package nothing can
	// show (no link read, no setup of the player's or the viewer's), and nothing waits.
	effective(): Shown {
		const rs = this.rs;
		if (!rs) return null;
		void this.#version;
		const from = rs.effective(this.url, this.gameView, this.source(), this.playerSetup, this.settings.get('reesabersSetup'));
		if (from === 'wait') return {wait: true};
		if (from === 'link') return {setup: this.url!.setup!, from};
		if (from === 'player') return {setup: this.playerSetup!.setup!, from};
		return from === 'mine' ? {setup: this.mine(), from} : null;
	}

	// the page's link sets the source
	get locked(): boolean {
		return !!(this.url && (this.url.setup || this.url.pending || this.url.source));
	}

	uploads(): string[] {
		return this.#uploads();
	}

	// The viewer record of a preset, fetched once.
	async preset(id: number): Promise<PresetRecord | undefined> {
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

	remember(p: unknown, cover: string | null = null) {
		const record = this.rs!.normalizeRecord(p);
		if (!record) return;
		const known = this.presets.get(record.id);
		this.presets.set(record.id, {...record, cover: cover || (known && known.cover) || null});
	}

	// The names of a setup's presets, fetched once each.
	fetchNames(setup: Setup) {
		const ids = this.rs!.presetIds(setup).filter(id => !this.presets.has(id) && !this.missing.has(id));
		for (const id of ids) this.preset(id).catch(() => null);
	}

	presetName(id: number): string {
		const p = this.presets.get(id);
		return p ? p.name! : `#${id}`;
	}

	// The replay player's setup (info.js onPlayer): one request per replay load; a 404 is no setup.
	replayPlayer(p: {id?: number | string; name?: string} | null) {
		const id = p && p.id ? String(p.id) : null;
		if (!id) {
			this.playerSetup = null;
			this.scheduleApply();
			return;
		}
		if (this.gameView || (this.playerSetup && this.playerSetup.playerId === id)) return;
		const name = p!.name || id;
		const pending: PlayerSetup = {playerId: id, name, loading: true};
		this.playerSetup = pending;
		// another replay's player may have come during the awaits
		const current = () => this.playerSetup === pending;
		fetch(net(`${getApiUrl()}/player/${encodeURIComponent(id)}/reesabers`))
			.then(async r => {
				if (!current()) return;
				let body: ProfileBody | null = null;
				// the package loads for a body only
				if (reesabers_answer(r.status) === ReeSabersAnswer.Body) {
					const text = await r.text();
					if (!this.rs) await this.load();
					if (!current()) return;
					body = this.rs!.playerSetup(r.status, text);
				}
				if (body) {
					for (const x of body.presets) this.remember(x);
					this.playerSetup = {playerId: id, name, setup: body.setup, shown: body.shown};
				} else this.playerSetup = {playerId: id, name, none: true};
			})
			.catch(() => {
				if (current()) this.playerSetup = {playerId: id, name, none: true};
			})
			.then(() => this.scheduleApply());
	}

	// ---- what the sub-tabs say, once the package is in

	// A tab's lines: what draws and from where, the errors, the categories kept but not drawn.
	lines(scope: Scope): {status: string; errors: string; note: string} {
		void this.#version;
		const drawn = this.drawn;
		return this.rs!.statusLines(scope.tab, {
			link: this.url,
			gameView: this.gameView,
			source: this.source(),
			player: this.playerSetup,
			mine: this.settings.get('reesabersSetup'),
			uploads: this.uploads(),
			slots: drawn ? drawn.slots : null,
			failure: this.failure,
			applyError: this.applyError,
			linkError: this.linkError,
		});
	}

	// The replay player's line; `copy`: their setup can be copied to the viewer's own.
	playerLine(): {text: string; copy: boolean} {
		return this.rs!.playerLine(this.playerSetup, this.gameView, this.source(), this.url, this.presets);
	}

	// When the viewer's own setup shows while another one does; `showMine`: no link sets the source.
	mineNote(): {text: string; showMine: boolean} | null {
		void this.#version;
		return this.rs!.mineNote(this.url, this.gameView, this.source(), this.playerSetup, this.settings.get('reesabersSetup'));
	}

	profileLine(supporter: boolean): string {
		return this.rs!.profileLine(this.profile, supporter);
	}

	// a custom model's upload changed what the module draws
	changed() {
		this.scheduleApply();
	}

	scheduleApply() {
		clearTimeout(this.#applyTimer);
		this.#applyTimer = window.setTimeout(() => this.apply(), APPLY_DELAY);
	}

	async apply() {
		if (!this.rs && this.wanted()) return this.load();
		const e = this.effective();
		if (e && e.wait) return;
		try {
			let setup = e && e.setup;
			const uploads = this.uploads();
			if (setup && uploads.length) {
				setup = this.rs!.normalizeSetup(setup);
				for (const id of uploads) for (const k of this.rs!.categoryOf(id)!.lists) setup.equipped[k] = [];
			}
			const result: Applied | null = await this.adapter.apply(setup, this.presets);
			this.failure = '';
			this.drawn = result;
			if (!(this.url && this.url.setup && this.rs!.isEmpty(this.url.setup))) this.applyError = result && result.errors.length ? result.errors.join('; ') : '';
			this.#onApplied(result);
		} catch (err) {
			this.applyError = String(err && (err as Error).message ? (err as Error).message : err);
			console.warn('reesabers', err);
		}
		this.autoSub();
	}

	// The module trapped: the player dropped it and the base sabers show; the next apply starts it over.
	moduleFailed(e: unknown) {
		this.failure = String(e && (e as Error).message ? (e as Error).message : e);
		this.drawn = null;
		this.#onApplied(null);
	}

	// A link, or the player's setup drawing in a scope, opens that tab's ReeSabers.
	autoSub() {
		const rs = this.rs;
		if (!rs) return;
		const e = this.effective();
		const tabs = rs.autoOpens(this.url, !!(e && e.from === 'player'), (this.drawn && this.drawn.slots) || []);
		for (const scope of this.scopes) if (tabs.includes(scope.tab)) this.#autoSubTab(scope.tab, 'reesabers');
	}

	// ---- the profile (PUT / GET / DELETE /user/reesabers)

	// The package loads for a 200 only (the profile has a setup).
	async loadProfile() {
		try {
			const r: Response = await fetchWithLogin(`${getApiUrl()}/user/reesabers`);
			const answer = reesabers_answer(r.status);
			if (answer === ReeSabersAnswer.Body) {
				const text = await r.text();
				if (!this.rs) await this.load();
				const {profile} = this.rs!.loadProfile(r.status, text);
				if (profile && !('none' in profile)) {
					for (const x of profile.presets) this.remember(x);
					this.profile = {setup: profile.setup, shown: profile.shown, updated: profile.updated};
				} else this.profile = profile ?? null;
			} else if (answer === ReeSabersAnswer.LoggedOut) this.user = null;
			else this.profile = {none: true};
		} catch (e) {
			this.profile = null;
		}
	}

	async saveProfile() {
		const rs = this.rs!;
		const mine = this.mine();
		this.say(rs.SAVING);
		let r: Response;
		try {
			r = await fetchWithLogin(`${getApiUrl()}/user/reesabers`, {method: 'PUT', headers: {'Content-Type': 'application/json'}, body: JSON.stringify(mine)});
		} catch (e) {
			return this.said(rs.saveReply(null, String((e as Error).message || e)));
		}
		const reply = rs.saveReply(r.status, await r.text().catch(() => ''));
		if (reply.change === 'saved') {
			const saved = reply.profile!;
			for (const x of saved.presets) this.remember(x);
			this.profile = {setup: saved.setup, shown: saved.shown, updated: saved.updated};
			// the server keeps a normalized copy: this is what others see
			this.saveMine(saved.setup);
		} else if (reply.change === 'cleared') this.profile = {none: true};
		else if (reply.change === 'loggedOut') this.user = null;
		this.said(reply);
	}

	async removeProfile() {
		const rs = this.rs!;
		let r: Response;
		try {
			r = await fetchWithLogin(`${getApiUrl()}/user/reesabers`, {method: 'DELETE'});
		} catch (e) {
			return this.said(rs.removeReply(null, String((e as Error).message || e)));
		}
		const reply = rs.removeReply(r.status, '');
		if (reply.change === 'cleared') this.profile = {none: true};
		this.said(reply);
	}

	say(text: string, error = false) {
		this.message = {text, error};
	}

	said(reply: ProfileReply) {
		this.say(reply.text, reply.error);
	}

	// ---- the page's actions

	show(scope: Scope, view: 'setup' | 'browse', target: string | null = null) {
		scope.view = view;
		scope.target = target;
		if (view === 'browse') {
			if (target) {
				scope.browse.parts = this.rs!.categoryOf(this.rs!.listOf(target)!.category)!.part;
				scope.browse.page = 1;
				scope.browse.cards = null;
			}
			if (!scope.browse.cards) this.search(scope);
		}
	}

	keep(setup: Setup) {
		this.saveMine(setup);
		this.setSource('mine');
		this.say(this.rs!.KEPT);
	}

	// the stored setup's list `key`, edited by `edit`
	editList(key: string, edit: (groups: Setup['equipped'][string], setup: Setup) => void) {
		const next = this.mine();
		edit(next.equipped[key], next);
		this.saveMine(next);
	}

	// Puts the group on the other hand too.
	mirrorGroup(key: string, i: number) {
		const mirrored = this.rs!.mirrorGroup(this.mine(), key, i);
		if (mirrored.error) this.say(mirrored.error, true);
		else if (mirrored.setup) this.saveMine(mirrored.setup);
	}

	copyLink() {
		const u = new URL(location.href);
		u.searchParams.delete('reesaber');
		u.searchParams.set('reesetup', this.rs!.encodeSetup(this.mine()));
		const text = u.toString();
		(navigator.clipboard ? navigator.clipboard.writeText(text) : Promise.reject(new Error('no clipboard'))).then(
			() => this.say(this.rs!.LINK_COPIED),
			() => this.say(text),
		);
	}

	// A file of a portal card added to the lists (`record`: the card's, kept with its cover).
	add(scope: Scope, card: PortalCard, record: PresetRecord, fileId: number, lists: string[]) {
		this.remember(record, card.cover);
		const added = this.rs!.addFile(this.mine(), record, fileId, lists, this.source(), this.url);
		this.saveMine(added.setup);
		if (added.showMine) this.setSource('mine');
		this.say(added.message);
		if (scope.target) this.show(scope, 'setup');
	}

	// ---- the portal browser (GET /reepresets), a scope's parts only

	search(scope: Scope) {
		const b = scope.browse;
		const rs = this.rs!;
		b.loading = true;
		b.error = '';
		const seq = ++scope.searchSeq;
		fetch(net(rs.browseUrl(getApiUrl(), scope.tab, b)))
			.then(async r => (r.ok ? rs.browsePage(await r.text()) : {error: rs.browseError(r.status)}))
			.then(page => {
				if (seq !== scope.searchSeq) return;
				b.cards = page.cards ?? [];
				if (page.error === undefined) b.pages = page.pages;
				else b.error = page.error;
			})
			.catch(e => {
				if (seq !== scope.searchSeq) return;
				b.cards = [];
				b.error = rs.browseError(null, String(e.message || e));
			})
			.then(() => {
				if (seq === scope.searchSeq) b.loading = false;
			});
	}

	// the search field's text, searched after a pause
	typed(scope: Scope, text: string) {
		scope.browse.search = text;
		clearTimeout(scope.searchTimer);
		scope.searchTimer = window.setTimeout(() => {
			scope.browse.page = 1;
			this.search(scope);
		}, SEARCH_DELAY);
	}
}
