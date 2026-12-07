// The ReeSabers setups' types: what reesabers-setup.ts (crates/bsr-shell-reesabers as the wasm package ./pkg-reesabers)
// takes and answers, as the page and its islands keep them.
//   ?reesaber=<id>[.<fileId>][,...]   these presets' files in their lists (as before: the saber file on both sabers)
//   ?reesetup=player|mine|none        the source for this page, or ?reesetup=<encoded setup> a whole setup

export type Source = 'player' | 'mine' | 'none';
export type Origin = 'link' | 'player' | 'mine';

export interface Group {
	presetId: number;
	fileId: number;
	colorSettings: Record<string, number>;
	tweaks: Record<string, number>;
	ignoreSmoothing: boolean;
	visibility: {mode: number; layerOverride: number | null} & Record<string, boolean | number | null>;
}

export interface Setup {
	version: number;
	equipped: Record<string, Group[]>;
}

export interface PresetFile {
	id: number;
	name?: string;
	rootType: number | null;
	link?: string;
}

// the portal's viewer record of a preset as the page keeps it (normalizeRecord), with a card's cover
export interface PresetRecord {
	id: number;
	name?: string;
	author?: string;
	files: PresetFile[];
	cover?: string | null;
}

export interface PresetEntry {
	presetId: number;
	fileId: number | null;
}

export interface Category {
	id: string;
	name: string;
	roots: number[];
	part: number;
	lists: string[];
	drawn: boolean;
	shown: boolean;
	note?: string;
}

export interface SetupList {
	key: string;
	category: string;
	name: string;
}

export interface BitName {
	bit: number;
	name: string;
}

// a settings tab the setup shows in: its categories' ids and lists, their portal parts
export interface ScopeSpec {
	tab: string;
	categories: string[];
	lists: string[];
	parts: number;
	one: string;
	many: string;
}

// a setting's slider range and typed range (the mod's ColorTransformPicker / TweaksPicker)
export interface Input {
	key: string;
	label: string;
	slider: [number, number];
	field: [number, number];
	percent: boolean;
	types?: number[];
}

// what the page's link sets: a setup, presets on their way (`pending`, then their setup), or a source
export interface Link {
	setup?: Setup;
	pending?: boolean;
	source?: Source;
	text: string;
}

// the replay player's: their setup, none, or on its way
export interface PlayerSetup {
	playerId: string;
	name: string;
	loading?: boolean;
	setup?: Setup;
	shown?: boolean;
	none?: boolean;
}

export type Shown = {setup: Setup; from: Origin; wait?: undefined} | {wait: true; setup?: undefined; from?: undefined} | null;

// the profile's setup as a 200 of GET / PUT /user/reesabers carries it, its presets' records as sent
export interface ProfileBody {
	setup: Setup;
	shown: boolean;
	updated: unknown;
	presets: unknown[];
}

// a profile request's answer: what changes, what the page says; a saved one's profile
export interface ProfileReply {
	change: 'saved' | 'cleared' | 'loggedOut' | 'unchanged';
	text: string;
	error: boolean;
	profile?: ProfileBody;
}

// the page's profile: its setup, none saved, or null when it could not be read
export type ProfileState = {setup: Setup; shown: boolean; updated?: unknown; none?: undefined} | {none: true; setup?: undefined; shown?: undefined; updated?: undefined} | null;

// what a tab's lines are made of: the link, whose setup shows and the viewer's own (as `effective`'s), the categories
// uploaded models draw, the module's slots (null: nothing applied) and the failures
export interface StatusState {
	link: Link | null;
	gameView: boolean;
	source: Source;
	player: PlayerSetup | null;
	mine: unknown;
	uploads: string[];
	slots: readonly unknown[] | null;
	failure: string;
	applyError: string;
	linkError: string;
}

// a portal file added to the viewer's own lists
export interface Added {
	setup: Setup;
	showMine: boolean;
	message: string;
}

// a card of the presets portal's browser page, as the browser shows it
export interface PortalCard {
	id: number | null;
	name: string;
	owner: string;
	parts: number;
	cover: string | null;
	// the card as a viewer record (its files), null when its id isn't one
	record: PresetRecord | null;
}

// the browser's page, or the line saying why it did not load
export type BrowsePage = {cards: PortalCard[]; pages: number; error?: undefined} | {error: string; cards?: undefined; pages?: undefined};

// the browser's query, as a tab's browser keeps it
export interface BrowseQuery {
	search: string;
	sort: string;
	order: 'asc' | 'desc';
	parts: number;
	tags: number;
	page: number;
}

// reesabers-setup.ts: crates/bsr-shell-reesabers as the wasm package ./pkg-reesabers
export interface SetupModule {
	MAX_GROUPS: number;
	UNREADABLE_LINK: string;
	CATEGORIES: Category[];
	LISTS: SetupList[];
	PARTS: BitName[];
	TAGS: BitName[];
	ROOT_NAMES: string[];
	COLOR_TYPES: string[];
	COLOR_SOURCES: string[];
	COLOR_INPUTS: Input[];
	NOTES_COLOR: number;
	TWEAK_INPUTS: Input[];
	VISIBILITY_FLAGS: [string, string][];
	SOURCES: [Source, string][];
	SCOPES: ScopeSpec[];
	SAVING: string;
	KEPT: string;
	LINK_COPIED: string;
	// the portal browser's sorts: [id, label]
	SORTS: [string, string][];
	FILE_CACHE: number;
	listOf(key: string): SetupList | null;
	categoryOf(id: string): Category | null;
	categoryOfRoot(rootType: unknown): Category | null;
	normalizeRecord(record: unknown): PresetRecord | null;
	normalizeSetup(document: unknown): Setup;
	isEmpty(setup: unknown): boolean;
	presetIds(setup: unknown): number[];
	newGroup(presetId: unknown, fileId: unknown): Group;
	encodeSetup(setup: Setup): string;
	parseReesetupParam(text: string | null): {source?: Source; setup?: Setup; unreadable?: boolean} | null;
	parseReesaberParam(text: string | null): PresetEntry[];
	setupFromPresets(entries: PresetEntry[], presets: Map<number, PresetRecord>): Setup;
	filesFor(preset: PresetRecord | null | undefined, listKey: string): PresetFile[];
	saveHint(message: string): string;
	sourceOf(link: Link | null, setting: unknown): Source;
	effective(link: Link | null, gameView: boolean, source: Source, player: PlayerSetup | null, mine: unknown): Origin | 'wait' | null;
	readLink(params: URLSearchParams): {link: Link | null; entries: PresetEntry[]; error: string};
	resolveLink(link: Link, entries: PresetEntry[], presets: Map<number, PresetRecord>): {link: Link; error: string};
	autoOpens(link: Link | null, fromPlayer: boolean, slots: readonly {list: string; drawn: boolean}[]): string[];
	mirrorGroup(setup: Setup, key: string, index: number): {setup?: Setup; error?: string};
	addFile(setup: Setup, record: PresetRecord, fileId: number, lists: string[], source: Source, link: Link | null): Added;
	saveReply(status: number | null, text: string): ProfileReply;
	removeReply(status: number | null, text: string): ProfileReply;
	loadProfile(status: number | null, text: string): {profile: (ProfileBody | {none: true}) | null; loggedOut?: undefined} | {loggedOut: true; profile?: undefined};
	playerSetup(status: number | null, text: string): ProfileBody | null;
	profileLine(profile: ProfileState, supporter: boolean): string;
	statusLines(tab: string, state: StatusState): {status: string; errors: string; note: string};
	playerLine(player: PlayerSetup | null, gameView: boolean, source: Source, link: Link | null, presets: Map<number, PresetRecord>): {text: string; copy: boolean};
	mineNote(link: Link | null, gameView: boolean, source: Source, player: PlayerSetup | null, mine: unknown): {text: string; showMine: boolean} | null;
	recordError(presetId: number, status?: number | null, error?: string | null): string;
	fileError(link: string, status?: number | null, error?: string | null): string;
	browseError(status?: number | null, error?: string | null): string;
	browseUrl(api: string, tab: string, query: BrowseQuery): string;
	browsePage(text: string): BrowsePage;
	leaveOut(setup: unknown, missing: Map<number, string>, known: Iterable<number>): {setup: Setup; errors: string[]};
	firstSaber(slots: readonly unknown[]): number | null;
}
