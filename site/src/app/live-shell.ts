// The page's live streaming logic: crates/bsr-shell-live as the lazy wasm package ./pkg-live (crates/bsr-live-web).
// Loaded with the first live view (./live.ts, ./ta-live.ts) or a compositor; no module of the page's startup graph
// imports it statically. The WebSocket, the timers and the DOM stay the page's; values cross as JSON, bytes as
// Uint8Array (a lone surrogate in a text comes back as U+FFFD).
import init, * as wasm from './pkg-live/bsr_live_web.js';

await init();

// ---- the server's shapes (BeatLeader-Replay-Sockets PROTOCOL.md): the fields the page reads; the rest passes through

// the server's JSON where the page passes it through
export type Json = any;

export interface ReplayInfo {
	version: string;
	gameVersion: string;
	timestamp: string;
	playerID: string;
	playerName: string;
	platform: string;
	trackingSystem: string;
	hmd: string;
	controller: string;
	hash: string;
	songName: string;
	mapper: string;
	difficulty: string;
	score: number;
	mode: string;
	environment: string;
	modifiers: string;
	jumpDistance: number;
	leftHanded: boolean;
	height: number;
	startTime: number;
	failTime: number;
	speed: number;
}

export interface RecordingSummary {
	id: Json;
	finished?: boolean;
	endType?: string;
	info?: Partial<ReplayInfo>;
	[key: string]: Json;
}

export interface UpNextAnnouncement {
	hash?: string;
	mode?: string;
	difficulty?: string | null;
	startsAt?: number;
	[key: string]: Json;
}

export interface Channel {
	activity?: 'map' | 'menu' | 'offline';
	status?: string;
	online?: boolean;
	recording?: RecordingSummary | null;
	map?: Json;
	viewers?: Json;
	upNext?: UpNextAnnouncement | null;
	avatar?: string;
	name?: string;
	[key: string]: Json;
}

export interface You {
	id?: string;
	name?: string;
	role?: string;
	admin?: boolean;
	canChat?: boolean;
	[key: string]: Json;
}

export interface ChatUser {
	id: string;
	name: string;
	role?: string;
	[key: string]: Json;
}

export interface ChatMessage {
	id: Json;
	text?: string;
	user?: ChatUser;
	[key: string]: Json;
}

export interface Emote {
	id: string;
	code: string;
	url: string;
}

export interface QueueItem {
	id: Json;
	key?: string;
	[key: string]: Json;
}

export interface Queue {
	current: QueueItem | null;
	items: QueueItem[];
	[key: string]: Json;
}

export interface ChannelInfo {
	about: {description?: string; links?: {title: string; url: string}[]};
	commands: Json[];
	emotes: Emote[];
	globalEmotes: Emote[];
	requests: Json;
}

/** A refusal: `error` messages and the replies a command's promise rejects with. */
export interface CommandError {
	code?: string;
	error?: string;
	retryAfter?: number;
	[key: string]: Json;
}

// ---- the package's views

export interface Section {
	type: number;
	start: number;
	body: number;
	end: number;
	info?: ReplayInfo;
	infoEnd?: number;
	endType?: number;
	failTime?: number;
	shouldUpload?: boolean;
	count?: number;
	records?: number;
	firstTime?: number;
	lastTime?: number;
}

export type PlayerCall =
	| {kind: 'info'; bytes: Uint8Array; info: ReplayInfo}
	| {kind: 'frames'; bytes: Uint8Array; count: number; lastTime: number}
	| {kind: 'events'; type: number; bytes: Uint8Array; count: number}
	| {kind: 'end'; bytes: Uint8Array; info: ReplayInfo; endType: number; failTime: number; shouldUpload: boolean};

export interface Taken {
	generation: number;
	id: Json;
	from: number;
	bytes: Uint8Array;
}

export interface Command {
	action: string;
	fields: Record<string, Json>;
}

export interface MenuItem {
	label: string;
	warn: boolean;
	action: 'mention' | 'reply' | 'profile' | 'command' | 'note';
	url?: string;
	command?: Command;
	/** What the queue's box says once the command went through. */
	done?: string | null;
}

export interface Menu {
	head: string;
	items: MenuItem[];
}

export type Piece = {text: string} | {link: string} | {mention: string; me: boolean} | {emote: Emote} | {command: string};
export type Part = {text: string} | {mention: {userId: string | null; name: string}; me: boolean} | {emote: Emote};
export type LinkPart = {text: string} | {link: string};
export type Badge = {class: 'caster' | 'mod' | 'vip'; label: string} | null;

export interface MessageRow {
	id: Json;
	mine: boolean;
	replyToYou: boolean;
	mention: boolean;
	bot: boolean;
	/** The line of the message it answers ("↩ to you" before it when to the viewer). */
	reply: {toYou: boolean; text: string} | null;
	/** "@ mentions you" above. */
	mentionTag: boolean;
	time: string | null;
	badge: Badge;
	supporter: boolean;
	name: string;
	nameClass: string;
	pieces: Piece[];
	actions: {reply: boolean; pin: boolean; delete: boolean; punish: boolean};
	/** The writer, for the name's menu. */
	user: Json;
}

export interface MessageList {
	rows: MessageRow[];
	empty: string;
	newBar: string | null;
}

export interface PanelHead {
	name: string;
	avatar: string;
	sub: string;
	moderator: boolean;
}

export interface PanelTabs {
	tab: Tab;
	/** The Queue tab's label, null without the tab. */
	queue: string | null;
	about: boolean;
	shown: boolean;
}

export type Tab = 'chat' | 'queue' | 'about';

export interface PinnedView {
	user: string;
	pieces: Piece[];
	unpin: boolean;
}

export interface ComposerView {
	guest: boolean;
	disabled: boolean;
	placeholder: string;
	reply: string | null;
}

export interface PollOptionView {
	id: Json;
	text: string;
	count: string;
	fill: number | null;
	mine: boolean;
	win: boolean;
	right: boolean;
	wrong: boolean;
	enabled: boolean;
}

export interface PollView {
	id: Json;
	quiz: boolean;
	question: string;
	sub: string;
	collapsed: boolean;
	line: string | null;
	options: PollOptionView[];
	foot: string;
	winners: string | null;
	result: {text: string; right: boolean} | null;
	endNow: boolean;
	closeVoting: boolean;
	reveal: boolean;
	cancel: boolean;
	boardLink: string | null;
	board: {rows: {rank: string; name: string; what: string; me: boolean}[] | null; you: string | null; reset: boolean} | null;
}

export interface EmotePickerView {
	channelTitle: string;
	channel: Emote[];
	global: Emote[];
}

export interface AboutView {
	description: LinkPart[];
	empty: boolean;
	links: [string, string][];
	canEdit: boolean;
}

export interface ModDrawerView {
	toggles: {label: string; key: string; on: boolean}[];
	slow: {value: string; label: string};
	pollLabel: string;
	pollEnabled: boolean;
	people: {team: PersonView[]; punished: PersonView[]} | null;
	log: string[];
}

export interface PersonView {
	name: string;
	what: string;
	action: {label: string; command: Command} | null;
}

export type RequestRow =
	| {kind: 'toggle'; label: string; key: string; on: boolean}
	| {kind: 'number'; label: string; key: string; min: number; max: number; unit: string; value: string}
	| {kind: 'length'; options: [string, string][]; value: string}
	| {kind: 'standardOnly'; on: boolean}
	| {kind: 'minRole'; value: string};

export interface EmoteCell {
	emote: Emote;
	global: boolean;
	label: string;
}

export interface ToolsView {
	note: string | null;
	requests: RequestRow[] | null;
	commands: {name: string; what: string; command: Json}[] | null;
	emotes: {cells: EmoteCell[]; admin: boolean; channelLabel: string; uploadLabel: string; busy: boolean} | null;
}

export interface QueueItemView {
	id: Json;
	position: number | null;
	playing: boolean;
	past: boolean;
	next: boolean;
	cover: string;
	song: string;
	link: string;
	sub: string | null;
	chips: {text: string; kind: '' | 'diff' | 'next'}[];
	by: string;
	requester: {name: string; avatar: string} | null;
	note: string | null;
	more: boolean;
	oops: boolean;
}

export interface QueueView {
	open: boolean;
	summary: string | null;
	moderator: boolean;
	toggle: {label: string; command: Command} | null;
	canClear: boolean;
	rules: string;
	loading: boolean;
	playing: QueueItemView | null;
	items: QueueItemView[];
	empty: string | null;
	history: {label: string; items: QueueItemView[]} | null;
	note: {text: string; bad: boolean} | null;
	requestBox: {kind: 'login' | 'request'} | {kind: 'closed'; text: string};
}

export interface CommandItemView {
	label: string;
	usage: string;
	description: string;
	kind: string | null;
}

export interface ChatterItemView {
	avatar: string;
	badge: Badge;
	name: string;
	online: boolean;
}

export interface ComposeContext {
	kind: 'command' | 'mention';
	query: string;
	start: number;
	end: number;
}

export type DropAsk = {kind: 'close'} | {kind: 'commands'; matches: Json[]} | {kind: 'chatters'; fields: Record<string, Json>; delayMs: number};

/** A refusal under the composer. */
export interface ShownError {
	text: string;
	at: number;
	until: number | null;
	e: CommandError;
}

export interface PillView {
	text: string;
	title: string;
	state: 'on' | 'wait' | 'behind';
	status: string | null;
	viewers: string | null;
}

export interface CardView {
	title: string;
	text: string;
	avatar: string | null;
	login: string | null;
	profile: string | null;
}

export interface UpNextCardView {
	label: string;
	when: string | null;
	title: string;
	chips: string[];
	by: string;
	requestedBy: {text: string; avatar: string} | null;
	cover: string;
	key: string;
}

/** What the timeline's decisions read of a load that plays (null: none). */
export interface Phase {
	menu: boolean;
	started: boolean;
	finished: boolean;
	session: boolean;
	feedEnded: boolean;
	first: number | null;
	last: number | null;
}

const json = (v: unknown): string => JSON.stringify(v) ?? 'null';
const parse = (text: string): Json => JSON.parse(text);
const optional = (v: unknown): string | undefined => (v === null || v === undefined ? undefined : String(v));

// ---- the protocol

const PROTOCOL = parse(wasm.protocol_tables());
const SECTION: {info: number; frames: number; notes: number; walls: number; heights: number; pauses: number; end: number; menu: number} = PROTOCOL.SECTION;
export const END_TYPES: string[] = PROTOCOL.END_TYPES;
export const LIVE_SOCKET: string = PROTOCOL.LIVE_SOCKET;
export const MENU_DIFFICULTY_FILE: string = PROTOCOL.MENU_DIFFICULTY_FILE;

/** A section that does not end within the bytes yet (more may come). */
export class Incomplete extends Error {}

const viewBytes = (v: DataView) => new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
// a float read from the bytes crosses NaN and the infinities as their text (JSON has none)
const FLOATS = ['jumpDistance', 'height', 'startTime', 'failTime', 'speed', 'firstTime', 'lastTime'];
function floats<T>(o: T): T {
	if (o) for (const k of FLOATS) if (typeof (o as Json)[k] === 'string') (o as Json)[k] = Number((o as Json)[k]);
	return o;
}
const sectionOf = (s: Json): Section => {
	floats(s);
	if (s.info) floats(s.info);
	return s;
};

/** The ReplayInfo struct at `p`: [info, the offset after it]; throws Incomplete. */
export function readInfo(v: DataView, p: number): [ReplayInfo, number] {
	const r = parse(wasm.read_info(viewBytes(v), p));
	if (r.incomplete) throw new Incomplete();
	return [floats(r.info), r.end];
}

/** `used`: the offset of the first incomplete section. Throws for an unknown section type. */
export function walkSections(bytes: Uint8Array, from = 0): {sections: Section[]; used: number} {
	const r = parse(wasm.walk_sections(bytes, from));
	if (r.error !== undefined) throw new Error(r.error);
	r.sections.forEach(sectionOf);
	return r;
}

function callsOf([meta, all]: [string, Uint8Array], infos?: ReplayInfo[]): PlayerCall[] {
	let k = 0;
	return parse(meta).map((m: Json) => {
		const bytes = all.slice(m.at, m.at + m.length);
		floats(m);
		if (m.info) floats(m.info);
		if (m.kind === 'info') return {kind: 'info', bytes, info: infos ? infos[k++] : m.info};
		if (m.kind === 'frames') return {kind: 'frames', bytes, count: m.count, lastTime: m.lastTime};
		if (m.kind === 'events') return {kind: 'events', type: m.type, bytes, count: m.count};
		return {kind: 'end', bytes, info: infos ? infos[k++] : m.info, endType: m.endType, failTime: m.failTime, shouldUpload: m.shouldUpload};
	});
}

/** The player's calls for walkSections' list, in order; runs of frames and of each event kind merged. */
export function playerCalls(bytes: Uint8Array, sections: Section[]): PlayerCall[] {
	const plain = sections.map(({info, ...s}) => s);
	const infos = sections.filter(s => s.type === SECTION.info || s.type === SECTION.end).map(s => s.info as ReplayInfo);
	return callsOf(wasm.player_calls(bytes, json(plain)) as [string, Uint8Array], infos);
}

interface MirrorRec {
	id: Json;
	summary: RecordingSummary | null;
	length: number;
	taken: number;
	finished: boolean;
}

interface MirrorState {
	rec: MirrorRec | null;
	awaiting: number;
	dump: boolean;
	generation: number;
}

function taken(t: [number, string, number, Uint8Array] | undefined): Taken | null {
	return t ? {generation: t[0], id: parse(t[1]), from: t[2], bytes: t[3]} : null;
}

/** The page's copy of the channel's recording (PROTOCOL 1.3's merge rule), as the socket keeps it. */
export class RecordingMirror {
	core = new wasm.LiveMirror();
	started(summary: Json) {
		this.core.started(json(summary));
	}
	ended(summary?: Json) {
		this.core.ended(json(summary));
	}
	joined(summary: Json, fresh = false) {
		this.core.joined(json(summary), !!fresh);
	}
	/** {recordingId, fromOffset} to resume what is held, {} for a whole dump. */
	resumeRequest(): {recordingId?: Json; fromOffset?: number} {
		return parse(this.core.resume_request());
	}
	header(msg: Json) {
		this.core.header(json(msg));
	}
	binary(bytes: Uint8Array): 'dump' | 'dropped' | 'pending' | 'live' {
		return this.core.binary(bytes) as 'dump' | 'dropped' | 'pending' | 'live';
	}
	take(): Taken | null {
		return taken(this.core.take() as [number, string, number, Uint8Array] | undefined);
	}
	get state(): MirrorState {
		return parse(this.core.state());
	}
	get rec(): MirrorRec | null {
		return this.state.rec;
	}
	get generation(): number {
		return this.state.generation;
	}
}

/** The production server, or ?liveSocket=<ws url> only for a localhost host; ?as= only with it. */
export function liveSocketUrl(params: URLSearchParams): {url: string; dev: boolean; ignored: boolean} {
	return parse(wasm.live_socket_url(params.get('liveSocket') ?? undefined, params.get('as') ?? undefined));
}

/** The protocol's channel ids: letters, digits, _ and -, up to 32. */
export const livePlayerId = (value: unknown): string | null => wasm.live_player_id(String(value || '')) ?? null;

/** The wait before reconnect attempt `n` (0-based), up to 30 % longer. */
export const backoffMs = (n: number, random = Math.random()): number => wasm.backoff_ms(n, random);

/** offset = server ts - (send + rtt / 2) of the lowest-rtt sample among the last `keep` pings. */
export class ClockOffset {
	core: InstanceType<typeof wasm.LiveClockOffset>;
	constructor(keep = 6) {
		this.core = new wasm.LiveClockOffset(keep);
	}
	add(sent: number, received: number, serverTs: number) {
		this.core.add(sent, received, serverTs);
	}
	get best(): {rtt: number; offset: number} | null {
		return parse(this.core.best());
	}
	/** ms to add to Date.now() for the server's clock. */
	get offset(): number {
		return this.core.offset();
	}
}

/** A sliding-window command budget (the server allows 30 commands per 10 s per connection). */
export class CommandBudget {
	core: InstanceType<typeof wasm.LiveCommandBudget>;
	constructor(max = 25, windowMs = 10000) {
		this.core = new wasm.LiveCommandBudget(max, windowMs);
	}
	/** ms until the next command may go. */
	wait(now: number): number {
		return this.core.wait(now);
	}
	use(now: number) {
		this.core.spend(now);
	}
}

const STEPS = [null, 'hold', 'resume', 'seek'] as const;

/** The live clock's step at song time `t`, the newest frame at `edge` (called every frame). */
export function liveStep({t, edge, finished = false, following = true, holding = false, delay = 2, low = 0.25, catchUp = 4}: {t: number; edge: number | null | undefined; finished?: boolean; following?: boolean; holding?: boolean; delay?: number; low?: number; catchUp?: number}): {action: 'hold' | 'resume' | 'seek' | null; to?: number} {
	const [code, to] = wasm.live_step(t, edge ?? undefined, !!finished, !!following, !!holding, delay, low, catchUp);
	return code === 3 ? {action: 'seek', to} : {action: STEPS[code]};
}

const INFO_STRINGS = ['version', 'gameVersion', 'timestamp', 'playerID', 'playerName', 'platform', 'trackingSystem', 'hmd', 'controller', 'hash', 'songName', 'mapper', 'difficulty', 'mode', 'environment', 'modifiers'];

/** The ReplayInfo struct's bytes: strings as i32 byte length + UTF-8. */
export function encodeInfo(info: Json): Uint8Array {
	const strings = INFO_STRINGS.map(k => String(info[k] == null ? '' : info[k]));
	const f = (x: unknown) => +(x as number) || 0;
	const numbers = Float64Array.of(info.score | 0, f(info.jumpDistance), f(info.height), f(info.startTime), f(info.failTime), f(info.speed));
	return wasm.encode_info(json(strings), numbers, !!info.leftHanded);
}

/** An Info.dat naming the environment with one empty Standard Expert+ difficulty, and its replay info. */
export function menuMap(environmentName: string, player: {id?: unknown; name?: unknown} = {}) {
	const [info, difficulty, replayInfo, infoBytes] = wasm.menu_map(environmentName || '', String(player.id || ''), String(player.name || ''));
	return {info: info as Uint8Array, difficulty: difficulty as Uint8Array, replayInfo: parse(replayInfo) as ReplayInfo, infoBytes: infoBytes as Uint8Array};
}

/** A copy with the times on the menu's own clock: less `t0`, plus 1. */
export const rebaseFrames = (records: Uint8Array, t0: number): Uint8Array => wasm.rebase_frames(records, t0);

export const recordingMap = (summary: Json): {hash: string; mode: string; difficulty: string; jumpDistance: number} | null => parse(wasm.recording_map(json(summary)));
export const sameRecordingMap = (a: Json, b: Json): boolean => wasm.same_recording_map(json(a), json(b));
/** The prefetch key of an upNext's map (PROTOCOL 1.7). */
export const upNextKey = (u: Json): string | null => wasm.up_next_key(json(u)) ?? null;
export const upNextMatches = (u: Json, summary: Json): boolean => wasm.up_next_matches(json(u), json(summary));
/** startsAt / now: server ms. */
export const countdownText = (startsAt: unknown, now: number): string => wasm.countdown_text(typeof startsAt === 'number' ? startsAt : undefined, now);

// ---- the socket client: the decisions are the wasm core's; the WebSocket and one timer are here

interface Timers {
	setTimeout(f: () => void, ms: number): unknown;
	clearTimeout(id: unknown): void;
}

interface SocketLike {
	binaryType: string;
	onopen: (() => void) | null;
	onmessage: ((e: {data: string | ArrayBuffer}) => void) | null;
	onclose: ((e: {code?: number; reason?: string}) => void) | null;
	onerror: (() => void) | null;
	send(text: string): void;
	close(code?: number, reason?: string): void;
}

type Handler = (...args: Json[]) => void;

/** The client's state: the debug info and the state's fields. */
export interface SocketInfo {
	open: boolean;
	joined: boolean;
	playerId: string;
	epoch: Json;
	/** The last `state` message. */
	state: Json;
	lastSeq: number;
	lastChatSeq: number;
	/** A refused join (forbidden, bad_request): no reconnect. */
	refusal: CommandError | null;
	mirror: MirrorState;
	offset: number;
	best: {rtt: number; offset: number} | null;
	stats: Record<string, number>;
	queue: number;
	pending: number;
}

/**
 * One connection to a channel's viewer endpoint (protocol v2): `on(type, fn)`, start(), stop(), command(action, fields)
 * (a promise of the direct reply; an `error` rejects with {code, error, retryAfter}), fetchRecording(), ping(),
 * serverNow(), `mirror` (take, rewind, rec, generation), `clock` (offset, best), the state's fields.
 */
export class LiveSocket {
	url: string;
	stream: boolean;
	WS: new (url: string) => SocketLike;
	now: () => number;
	timers: Timers;
	handlers = new Map<string, Set<Handler>>();
	core: InstanceType<typeof wasm.LiveSocketCore>;
	/** By the core's socket number. */
	sockets = new Map<number, SocketLike>();
	replies = new Map<string, {resolve: (v: Json) => void; reject: (e: Json) => void}>();
	timer: unknown = null;
	/** The binary message handed in last (a `menu` event's bytes). */
	lastBytes: Uint8Array | null = null;
	mirror: {take(): Taken | null; rewind(): void; all(): Uint8Array; readonly generation: number; readonly rec: MirrorRec | null};
	clock: {readonly offset: number; readonly best: {rtt: number; offset: number} | null};

	constructor({url, playerId, stream = true, WebSocketImpl = globalThis.WebSocket as unknown as new (url: string) => SocketLike, now = () => Date.now(), timers = globalThis as unknown as Timers, random = Math.random}: {url: string; playerId: unknown; stream?: boolean; WebSocketImpl?: new (url: string) => SocketLike; now?: () => number; timers?: Timers; random?: () => number}) {
		this.url = url;
		this.stream = stream;
		this.WS = WebSocketImpl;
		this.now = now;
		this.timers = timers;
		this.core = new wasm.LiveSocketCore(url, String(playerId), stream, now(), random);
		const self = this;
		this.mirror = {
			take: () => taken(this.core.mirror_take() as [number, string, number, Uint8Array] | undefined),
			rewind: () => this.core.mirror_rewind(),
			all: () => this.core.mirror_all(),
			get generation() {
				return self.info.mirror.generation;
			},
			get rec() {
				return self.info.mirror.rec;
			},
		};
		this.clock = {
			get offset() {
				return self.core.offset();
			},
			get best() {
				return self.info.best;
			},
		};
	}

	get info(): SocketInfo {
		return parse(this.core.state());
	}
	get playerId(): string {
		return this.info.playerId;
	}
	get open(): boolean {
		return this.info.open;
	}
	get joined(): boolean {
		return this.info.joined;
	}
	get epoch(): Json {
		return this.info.epoch;
	}
	get state(): Json {
		return this.info.state;
	}
	get lastSeq(): number {
		return this.info.lastSeq;
	}
	get lastChatSeq(): number {
		return this.info.lastChatSeq;
	}
	get final(): CommandError | null {
		return this.info.refusal;
	}
	get stats(): Record<string, number> {
		return this.info.stats;
	}

	on(type: string, fn: Handler) {
		if (!this.handlers.has(type)) this.handlers.set(type, new Set());
		this.handlers.get(type)!.add(fn);
		return () => this.handlers.get(type)!.delete(fn);
	}

	emit(type: string, ...args: Json[]) {
		for (const fn of this.handlers.get(type) || []) {
			try {
				fn(...args);
			} catch (e) {
				console.warn(`[live] ${type} handler`, e);
			}
		}
	}

	start() {
		this.core.start(this.now());
		this.drain();
	}

	/** For good: nothing retried, the pending requests rejected. */
	stop() {
		this.core.stop(this.now());
		this.drain();
	}

	fetchRecording() {
		this.core.fetch_recording(this.now());
		this.drain();
	}

	ping() {
		this.core.ping(this.now());
		this.drain();
	}

	serverNow(): number {
		return this.now() + this.core.offset();
	}

	/** A channel command (chat, votes, moderation) once joined: a promise of the direct reply. */
	command(action: string, fields: Record<string, Json> = {}): Promise<Json> {
		const r = parse(this.core.command(action, json(fields), this.now()));
		if (r.error) {
			this.drain();
			return Promise.reject(r.error);
		}
		const reply = new Promise((resolve, reject) => this.replies.set(r.id, {resolve, reject}));
		this.drain();
		return reply;
	}

	connect(socket: number, url: string) {
		let ws: SocketLike;
		try {
			ws = new this.WS(url);
		} catch (e) {
			this.core.closed(socket, 0, String(e), this.now());
			this.drain();
			return;
		}
		this.sockets.set(socket, ws);
		ws.binaryType = 'arraybuffer';
		ws.onopen = () => {
			this.core.opened(socket, this.now());
			this.drain();
		};
		ws.onmessage = e => {
			if (typeof e.data === 'string') this.core.text(socket, e.data, this.now());
			else {
				this.lastBytes = new Uint8Array(e.data);
				this.core.binary(socket, this.lastBytes, this.now());
			}
			this.drain();
		};
		ws.onclose = e => {
			this.sockets.delete(socket);
			this.core.closed(socket, e && e.code, e && e.reason !== undefined ? String(e.reason) : '', this.now());
			this.drain();
		};
		ws.onerror = () => {};
	}

	/** Does what the core says, in order; its timers become one of the page's. */
	drain() {
		for (const o of parse(this.core.take_outputs())) {
			if (o[0] === 'connect') this.connect(o[1], o[2]);
			else if (o[0] === 'send') {
				try {
					this.sockets.get(o[1])!.send(o[2]);
				} catch {}
			} else if (o[0] === 'close') {
				try {
					this.sockets.get(o[1])!.close(o[2], o[3]);
				} catch {}
			} else if (o[0] === 'reply') {
				const w = this.replies.get(o[1]);
				if (!w) continue;
				this.replies.delete(o[1]);
				if (o[2]) w.resolve(o[3]);
				else w.reject(o[3]);
			} else if (o[1] === 'menu') this.emit('menu', this.lastBytes);
			else if (o[1] === 'state') {
				this.emit('state', o[2], o[3]);
				// the join's getReplay goes after the page's state handlers (theirs first)
				this.core.state_handled();
				this.drain();
			} else this.emit(o[1], ...o.slice(2));
		}
		this.schedule();
	}

	schedule() {
		this.timers.clearTimeout(this.timer);
		this.timer = null;
		const due = this.core.next_due();
		if (due === undefined) return;
		this.timer = this.timers.setTimeout(
			() => {
				this.timer = null;
				this.core.advance(this.now());
				this.drain();
			},
			Math.max(0, due - this.now()),
		);
	}
}

// ---- the chat

const CHAT = parse(wasm.chat_tables());
export const MAX_TEXT: number = CHAT.MAX_TEXT;

export const youRank = (you: Json): number => wasm.you_rank(json(you));
export const canModerate = (you: Json): boolean => wasm.can_moderate(json(you));
export const canSetRoles = (you: Json): boolean => wasm.can_set_roles(json(you));
export const outranks = (you: Json, target: Json): boolean => wasm.outranks(json(you), json(target));

/** The commands the viewer may use whose name or an alias starts with `prefix`: each {...command, alias}. */
export function commandMatches(commands: Json[] | null | undefined, you: Json, prefix?: unknown): Json[] {
	const list = commands || [];
	return parse(wasm.command_matches(json(list), json(you), prefix ? String(prefix) : undefined)).map(([k, alias]: [number, string | null]) => ({...list[k], alias}));
}

/** What the composer's caret (a UTF-16 offset) is in: a command word, an @mention being typed, or null. */
export const composeContext = (text: string, caret = text.length): ComposeContext | null => parse(wasm.compose_context(String(text || ''), caret));
/** [start, end) replaced by `insert` and a space (unless one follows). */
export const insertAt = (text: string, start: number, end: number, insert: unknown): {text: string; caret: number} => parse(wasm.insert_at(text, start, end, String(insert)));

const optionalJson = (text: string | undefined) => (text === undefined ? undefined : parse(text));

/** A channel emote wins over a global one of the same code (PROTOCOL 2.7). */
export class EmoteIndex {
	core: InstanceType<typeof wasm.LiveEmoteIndex>;
	byCode: {get(code: string): Emote | undefined};
	byId: {get(id: Json): Emote | undefined};
	constructor(core: InstanceType<typeof wasm.LiveEmoteIndex>) {
		this.core = core;
		this.byCode = {get: code => optionalJson(core.by_code(String(code)))};
		this.byId = {get: id => optionalJson(core.by_id(json(id)))};
	}
}
export const emoteIndex = (info: Json) => new EmoteIndex(new wasm.LiveEmoteIndex(json({emotes: (info && info.emotes) || [], globalEmotes: (info && info.globalEmotes) || []})));

/** A message's text in parts from the server's ranges (a v2 server's message: the @name reading). */
export function messageParts(m: Json, {youId = null, youName = null, emotes = null}: {youId?: Json; youName?: Json; emotes?: EmoteIndex | null} = {}): Part[] {
	const args = [json(m), optional(youId || undefined), optional(youName || undefined)] as const;
	return parse(emotes ? emotes.core.message_parts(...args) : wasm.message_parts(...args));
}
export const mentionsYou = (m: Json, you: Json): boolean => wasm.mentions_you(json(m), json(you));
export const repliesToYou = (m: Json, you: Json): boolean => wasm.replies_to_you(json(m), json(you));
export const linkParts = (text: string): LinkPart[] => parse(wasm.link_parts(String(text)));
/** null: the streamer's pick. */
export const difficultyLabel = (d: unknown): string => wasm.difficulty_label(d ? String(d) : undefined);
/** m:ss (h:mm:ss from an hour). */
export const lengthText = (s: unknown): string => wasm.length_text(json(s));
/** PROTOCOL 2.6: a BeatSaver key or link. */
export const requestKey = (input: unknown): string | null => wasm.request_key(String(input || '')) ?? null;
export const quizPhase = (p: Json): 'poll' | 'voting' | 'closed' | 'revealed' | 'cancelled' => wasm.quiz_phase(json(p)) as 'poll' | 'voting' | 'closed' | 'revealed' | 'cancelled';
/** v2's @name reading. */
export const textParts = (text: string, me?: unknown): ({text: string} | {mention: string; me: boolean})[] => parse(wasm.text_parts(String(text), me ? String(me) : undefined));
export const mentions = (text: string, me?: unknown): boolean => wasm.mentions(String(text), me ? String(me) : undefined);
/** `name`: the streamer's. */
export const errorText = (e: Json, name = 'the streamer'): string => wasm.error_text(json(e), String(name));
/** state.you.cantChatReason; null when they can. */
export const cantChatText = (you: Json, name = 'the streamer', now = Date.now()): string | null => wasm.cant_chat_text(json(you), String(name), now) ?? null;

interface ChatSnapshot {
	messages: ChatMessage[];
	settings: Json;
	pinned: ChatMessage | null;
	poll: Json;
	you: You | null;
	hasMore: boolean;
	lastSeq: number;
	features: string[];
	info: ChannelInfo | null;
	infoVersion: number | null;
	queue: Queue | null;
	quizResults: Map<Json, Json>;
	leaderboard: Json;
}

/** The chat's state and the panel's views on it; its fields are the wasm model's (a snapshot read per revision). */
export class ChatModel {
	core = new wasm.LiveChat();
	cached: ChatSnapshot | null = null;
	cachedVersion = -1;
	index: EmoteIndex | null = null;
	indexVersion = -1;

	get snap(): ChatSnapshot {
		const v = this.core.revision;
		if (v !== this.cachedVersion || !this.cached) {
			const s = parse(this.core.snapshot());
			s.quizResults = new Map(s.quizResults);
			this.cached = s;
			this.cachedVersion = v;
		}
		return this.cached!;
	}
	get messages(): ChatMessage[] {
		return this.snap.messages;
	}
	get settings(): Json {
		return this.snap.settings;
	}
	get pinned(): ChatMessage | null {
		return this.snap.pinned;
	}
	get poll(): Json {
		return this.snap.poll;
	}
	get you(): You | null {
		return this.snap.you;
	}
	get hasMore(): boolean {
		return this.snap.hasMore;
	}
	get lastSeq(): number {
		return this.snap.lastSeq;
	}
	get version(): number {
		return this.core.version;
	}
	get features(): string[] {
		return this.snap.features;
	}
	get info(): ChannelInfo | null {
		return this.snap.info;
	}
	get infoVersion(): number | null {
		return this.snap.infoVersion;
	}
	get queue(): Queue | null {
		return this.snap.queue;
	}
	get quizResults(): Map<Json, Json> {
		return this.snap.quizResults;
	}
	get leaderboard(): Json {
		return this.snap.leaderboard;
	}
	get emotes(): EmoteIndex {
		if (this.indexVersion !== this.core.revision || !this.index) {
			this.index = new EmoteIndex(this.core.emote_index());
			this.indexVersion = this.core.revision;
		}
		return this.index;
	}

	reset() {
		this.core.reset();
	}
	/** The join's state; `fresh`: another server epoch. True when the channel's info must be fetched. */
	state(msg: Json, fresh = false): boolean {
		return this.core.state(json(msg), !!fresh);
	}
	has(name: string): boolean {
		return this.core.has(name);
	}
	setInfo(info: Json) {
		this.core.set_info(json(info));
	}
	setQueue(q: Json) {
		this.core.set_queue(json(q));
	}
	quizResult(r: Json) {
		this.core.quiz_result(json(r));
	}
	setLeaderboard(lb: Json) {
		this.core.set_leaderboard(json(lb));
	}
	myRequests(): QueueItem[] {
		const items = this.queue ? this.queue.items : [];
		return Array.from(this.core.my_requests() as Uint32Array, k => items[k]);
	}
	historyRequest(): {afterSeq?: number; limit: number} {
		return parse(this.core.history_request());
	}
	history(msg: Json) {
		this.core.history(json(msg));
	}
	add(message: Json): boolean {
		return this.core.add(json(message));
	}
	deleted(messageId: Json): number {
		return this.core.deleted(json(messageId));
	}
	userCleared(userId: Json): number {
		return this.core.user_cleared(json(userId));
	}
	cleared(): number {
		return this.core.cleared();
	}
	setPinned(message: Json) {
		this.core.set_pinned(json(message));
	}
	setSettings(s: Json) {
		this.core.set_settings(json(s));
	}
	setYou(you: Json) {
		this.core.set_you(json(you));
	}
	setPoll(p: Json) {
		this.core.set_poll(json(p));
	}
	voted(pollId: Json, option: Json) {
		this.core.voted(json(pollId), json(option));
	}
	/** Live: every message. Watching back `recordingId` at song time `t`: its messages up to t, and how many came later. */
	visible({live = true, recordingId = null, t = 0}: {live?: boolean; recordingId?: Json; t?: number} = {}): {list: ChatMessage[]; later: number} {
		const r = parse(this.core.visible(live ? 'null' : json({recordingId, t})));
		const all = this.messages;
		return {list: live ? all : r.list.map((k: number) => all[k]), later: r.later};
	}
	/** The timeline's chat marks. */
	marks(recordingId: Json): number[] {
		return Array.from(this.core.marks(json(recordingId)) as Float64Array);
	}

	// ---- the panel's views

	/** `back`: the song time watching back. */
	panelHead(name: string, channel: Json, profile: Json, back?: number): PanelHead {
		return parse(this.core.panel_head(String(name), json(channel), json(profile), back));
	}
	panelTabs(queueRefused: boolean, tab: Tab): PanelTabs {
		return parse(this.core.panel_tabs(!!queueRefused, tab));
	}
	chatModes(): string[] {
		return parse(this.core.chat_modes());
	}
	pinnedView(): PinnedView | null {
		return parse(this.core.pinned_view());
	}
	/** `back`: {recordingId, t} watching back, else null. */
	messageList(back: {recordingId: Json; t: number} | null, unread: number): MessageList {
		return parse(this.core.message_list(json(back), unread));
	}
	pollView(state: {pollCollapsed: boolean; showBoard: boolean; boardRefused: boolean}, serverNow: number): PollView | null {
		return parse(this.core.poll_view(json(state), serverNow));
	}
	/** The quiz's reveal menu: [option id, text]. */
	revealOptions(): [Json, string][] {
		return parse(this.core.reveal_options());
	}
	/** `replyTo`: the message replied to, or null; `now`: the page's clock. */
	composer(name: string, sending: boolean, replyTo: ChatMessage | null, now = Date.now()): ComposerView {
		return parse(this.core.composer(String(name), !!sending, json(replyTo), now));
	}
	userMenu(user: Json): Menu {
		return parse(this.core.user_menu(json(user)));
	}
	/** The composer's dropdown at the caret: close, the `!` commands' matches ({...command, alias}), or the chatters to ask for. */
	dropAsk(value: string, caret: number): {context: ComposeContext | null; ask: DropAsk} {
		const r = parse(this.core.drop_ask(value, caret));
		if (r.ask.kind === 'commands') {
			const list = (this.info && this.info.commands) || [];
			r.ask.matches = r.ask.matches.map(([k, alias]: [number, string | null]) => ({...list[k], alias}));
		}
		return r;
	}
	/** The chatters answer's people but the viewer. */
	chatters(reply: Json): Json[] {
		return parse(this.core.chatters(json(reply)));
	}
	emotePicker(name: string): EmotePickerView | null {
		return parse(this.core.emote_picker(String(name)));
	}
	aboutView(): AboutView {
		return parse(this.core.about_view());
	}
	/** `modList`: modList's answer or null; `modLog`: the entries, newest first. */
	modDrawer(modList: Json, modLog: Json[], serverNow: number): ModDrawerView {
		return parse(this.core.mod_drawer(json(modList), json(modLog), serverNow));
	}
	/** The panel redraws every second for a countdown. */
	ticks(errorShown: boolean): boolean {
		return this.core.ticks(!!errorShown);
	}
	/** The vote for `option`, null when the viewer can't. */
	voteCommand(option: Json): Command | null {
		return parse(this.core.vote_command(json(option)));
	}
	/** `note`: the request box's last line. */
	queueView(historyOpen: boolean, note: {text: string; bad: boolean; at: number} | null, now = Date.now()): QueueView {
		return parse(this.core.queue_view(!!historyOpen, json(note), now));
	}
	queueMenu(item: Json, playing: boolean): Menu {
		return parse(this.core.queue_menu(json(item), !!playing));
	}
	/** null for a viewer who does not moderate; `note`: what the tools said last. */
	toolsView(note: {text: string; at: number} | null, now: number, name: string, busy: boolean): ToolsView | null {
		return parse(this.core.tools_view(json(note), now, String(name), !!busy));
	}
}

// ---- the panel's helpers

const PANEL = parse(wasm.panel_tables());
export const BOT_AVATAR: string = PANEL.BOT_AVATAR;
export const POLL_DURATIONS: [number, string][] = PANEL.POLL_DURATIONS;
export const POLL_REVEALS: [number, string][] = PANEL.POLL_REVEALS;
export const DIFFICULTIES: string[] = PANEL.DIFFICULTIES;
export const REQUESTED: string = PANEL.REQUESTED;

/** Hidden: ?stream=1, the viewer's saved choice ("1" hidden), else closed on phones. */
export const panelHidden = (stream: boolean, saved: string | null, phone: boolean): boolean => wasm.panel_hidden(!!stream, saved ?? undefined, !!phone);
export const countsUnread = (hidden: boolean, atBottom: boolean, tab: Tab): boolean => wasm.counts_unread(!!hidden, !!atBottom, tab);
/** The chat button's badge, null hidden. */
export const unreadBadge = (hidden: boolean, unread: number): string | null => wasm.unread_badge(!!hidden, unread) ?? null;
/** % along a map of `duration` s. */
export const markLefts = (marks: number[], duration: number): number[] => Array.from(wasm.mark_lefts(Float64Array.from(marks), duration) as Float64Array);
export const refreshesModList = (action: string): boolean => wasm.refreshes_mod_list(action);
/** A refusal under the composer. */
export const shownError = (e: CommandError, name: string, now = Date.now()): ShownError => parse(wasm.shown_error(json(e), String(name), now));
/** Its line now (a wait counting down), null once over. */
export const errorLine = (shown: ShownError, name: string, now = Date.now()): string | null => wasm.error_line(json(shown), String(name), now) ?? null;
/** The name's menu "Mention": the input's value with `@name `. */
export const mentionInsert = (value: string, user: Json): string => wasm.mention_insert(value, json(user));
export const timeoutMenu = (user: Json): Menu => parse(wasm.timeout_menu(json(user)));
/** A `!` dropdown entry. */
export const commandItem = (match: Json): CommandItemView => parse(wasm.command_item(json(match), match && match.alias ? String(match.alias) : undefined));
/** A `@` dropdown entry. */
export const chatterItem = (u: Json): ChatterItemView => parse(wasm.chatter_item(json(u)));
export const dropInsert = (item: Json, command: boolean): string => wasm.drop_insert(json(item), !!command);
export const dropAt = (at: number, count: number): number => wasm.drop_at(at, count);
/** An emote picked at the caret. */
export const emoteInsert = (value: string, caret: number, code: unknown): {text: string; caret: number} => parse(wasm.emote_insert(value, caret, String(code)));
export const slowLabel = (value: string): string => wasm.slow_label(String(value));
/** createPoll's fields: `options` [[text, the right one]]. */
export const pollFields = (form: {quiz: boolean; question: string; options: [string, boolean][]; duration: string; hideVotes: boolean; reveal: string}, serverNow: number): Record<string, Json> => parse(wasm.poll_fields(json(form), serverNow));
export const countText = (value: string): string => wasm.count_text(value);
/** The `chat` command's fields (null: nothing to send); `picked`: the `@` dropdown's picks. */
export const sendFields = (input: string, replyTo: Json, picked: {id: Json; name: Json}[]): Record<string, Json> | null => parse(wasm.send_fields(input, json(replyTo), json(picked)));

// ---- the Queue tab

export const requestFields = (input: string, difficulty: string): {fields: Record<string, Json>; error?: undefined} | {error: string; fields?: undefined} => parse(wasm.request_fields(String(input), String(difficulty || '')));
export const difficultyOption = (difficulty: string): string => wasm.difficulty_option(difficulty);
export const notePrompt = (item: Json): {question: string; value: string} => parse(wasm.note_prompt(json(item)));
export const noteCommand = (item: Json, note: string): Command => parse(wasm.note_command(json(item), String(note)));

// ---- the moderators' tools

export const ROLES: [string, string][] = CHAT.ROLES;
export const EMOTE_TYPES: string[] = CHAT.EMOTE_TYPES;
export const MAX_ABOUT_LINKS: number = CHAT.MAX_ABOUT_LINKS;
/** PROTOCOL 2.7: POST /stream/emotes/{owner}?code= on the socket's host. Throws for a URL that does not parse. */
export function emoteUploadUrl(socketUrl: string, owner: string, code: string): string {
	const url = wasm.emote_upload_url(String(socketUrl), String(owner), String(code));
	if (url !== undefined) return url;
	new URL(socketUrl);
	throw new TypeError('Invalid URL');
}
export const uploadErrorText = (status: number, body: Json): string => wasm.upload_error_text(status, json(body));
/** A setCommand's fields (PROTOCOL 2.5) or what is wrong. */
export function commandFields({name, kind, response, description, usage, minRole, cooldown, aliases}: Json): {fields: Record<string, Json>; error?: undefined} | {error: string; fields?: undefined} {
	const s = (v: unknown) => String(v || '');
	return parse(wasm.command_fields(json({name: s(name), kind: s(kind), response: s(response), description: s(description), usage: s(usage), minRole: s(minRole), cooldown: cooldown === undefined || cooldown === null ? '' : String(cooldown), aliases: s(aliases)})));
}
/** A number typed into a setting: the value to set, null outside its range. */
export const requestNumber = (input: string, min: number, max: number): number | null => wasm.request_number(String(input), min, max) ?? null;
export const newCommand = (): Json => parse(wasm.new_command());
/** The editor's texts for a command; `locked`: its name is fixed. */
export const commandFormOf = (c: Json): {form: {name: string; kind: string; response: string; description: string; usage: string; minRole: string; cooldown: string; aliases: string}; locked: boolean} => parse(wasm.command_form_of(json(c)));
export const deleteEmoteFields = (emote: Json, global: boolean): Record<string, Json> => parse(wasm.delete_emote_fields(json(emote), !!global));
export const renamePrompt = (emote: Json): {question: string; value: string} => parse(wasm.rename_prompt(json(emote)));
/** null: nothing to do; else the rule broken or renameEmote's fields. `code`: the prompt's answer (null: cancelled). */
export const renameFields = (emote: Json, global: boolean, code: string | null): {fields: Record<string, Json>; error?: undefined} | {error: string; fields?: undefined} | null => parse(wasm.rename_fields(json(emote), !!global, code ?? undefined));
/** What stops an upload of `file`, null when it can go. */
export const uploadProblem = (code: string, file: {type: string; size: number} | null): string | null => wasm.upload_problem(String(code), file ? String(file.type) : undefined, file ? file.size : undefined) ?? null;
export const uploadedText = (body: Json, code: string): string => wasm.uploaded_text(json(body), String(code));
export const aboutForm = (about: Json): {description: string; links: [string, string][]} => parse(wasm.about_form(json(about)));
/** setAbout's fields or what is wrong; `rows`: [title, url]. */
export const aboutFields = (description: string, rows: [string, string][]): {fields: Record<string, Json>; error?: undefined} | {error: string; fields?: undefined} => parse(wasm.about_fields(String(description), json(rows)));

// ---- Up next

export interface Prefetch {
	key: string;
	hash: string;
	mode: string;
	difficulty: string | null;
}

/** An `upNext` event (null: cleared) against the prefetch made and the channel's recording. */
export const upNextChange = (u: Json, next: Prefetch | null, recording: Json): {kind: 'prefetch'; next: Prefetch} | {kind: 'drop'} | {kind: 'keep'} => parse(wasm.up_next_change(json(u), json(next), json(recording)));
/** The prefetch was made for the recording's map. */
export const prefetchMatches = (next: Prefetch | null, summary: Json): boolean => wasm.prefetch_matches(json(next), json(summary));
/** The card while `moment` ("menu", "loading", "starting"); `now`: server ms. */
export const upNextCard = (value: Json, lastValue: Json, moment: string | null, now: number): UpNextCardView | null => parse(wasm.up_next_card(json(value), json(lastValue), moment ?? undefined, now));

// ---- the live view

const VIEW = parse(wasm.view_tables());
export const APPLY_LEAD: number = VIEW.APPLY_LEAD;
export const JOIN_ENV_WAIT_MS: number = VIEW.JOIN_ENV_WAIT_MS;

/** The LIVE pill. `sinceEnd`: ms since the map ended, null when none did. */
export const pill = (input: {reconnecting: boolean; load: {menu: boolean; started: boolean; keepCanvas: boolean; finished: boolean; edge: number | null} | null; sinceEnd: number | null; endType: string | null; following: boolean; delay: number; t: number; newer: boolean; inMenu: boolean; status: string | null; viewers: number | null}): PillView => parse(wasm.pill(json(input)));
/** The channel's card (texts raw: the markup escapes them). */
export const card = (kind: string, detail: string, name: string, playerId: string, you: Json, channel: Json, profile: Json): CardView => parse(wasm.card(kind, String(detail ?? ''), String(name), String(playerId), json(you), json(channel), json(profile)));
/** A refused join's card kind, by the server's words. */
export const refusalCard = (error: unknown): string => wasm.refusal_card(String(error || ''));
export const holdText = (input: {holding: boolean; userPaused: boolean; reconnecting: boolean; pausedByStreamer: boolean; nextMapComing: boolean; name: string}): string | null => wasm.hold_text(json(input)) ?? null;
export const loadingText = (menu: boolean, replayReady: boolean, mapReady: boolean, reconnecting: boolean): string => wasm.loading_text(!!menu, !!replayReady, !!mapReady, !!reconnecting);
/** ?liveDelay=: s behind the newest frame, 0.5 to 30. */
export const liveDelay = (param: string | null): number => wasm.live_delay(param ?? undefined);
export const channelName = (channel: Json, profile: Json, playerId: string): string => wasm.channel_name(json(channel), json(profile), String(playerId));
export const showsChannel = (id: unknown, playerId: unknown, opened: unknown): boolean => wasm.shows_channel(String(id), String(playerId), String(opened));
/** The page's query after ?live= resolved to the main id. */
export const resolvedSearch = (search: string, playerId: string): string => wasm.resolved_search(search, String(playerId));
/** When the Up next card shows: "menu", "loading", "starting" or null; `load`: the pill's. */
export const upNextMoment = (card: boolean, load: Json, session: boolean, over: boolean): string | null => wasm.up_next_moment(!!card, json(load), !!session, !!over) ?? null;
/** A load ({recordingId, generation}) plays recording `summary` (ids start over after a server restart). */
export const isCurrent = (load: {recordingId?: Json; generation?: number} | null | undefined, summary: Json, mirrorGeneration: number): boolean => !!load && wasm.is_current(json(load.recordingId), load.generation ?? 0, json(summary), mirrorGeneration);
/** The channel's recording is newer than the load's (`current`), not finished. */
export const isNewer = (recording: Json, current: boolean): boolean => wasm.newer(json(recording), !!current);
/** The menu's scene: the announced next map's, else the last map's. */
export const menuScene = (nextScene: string | null | undefined, lastScene: string | null | undefined): string => wasm.menu_scene(nextScene || undefined, lastScene || undefined);
/** The menu movement after map `recordingId` came; `inter`: {rec, messages (a count), over} or null. */
export const menuAfter = (inter: {rec: Json; messages: number; over: boolean} | null, recordingId: Json): boolean => recordingId !== undefined && wasm.menu_after(json(inter), json(recordingId));
/** The pack a recording's map plays in when known before its load (`announced`: the matching prefetch's pack). */
export const packOfRecording = (announced: string | null | undefined, sameMap: boolean, loaded: string | null | undefined): string | null => wasm.pack_of_recording(announced || undefined, !!sameMap, loaded ?? undefined) ?? null;
export const mapReady = (staged: boolean, fromFirst: boolean, delay: number): number => wasm.map_ready(!!staged, !!fromFirst, delay);
const feedReady = (info: boolean, first: number | null, last: number | null, ready: number, ended: boolean): boolean => wasm.feed_ready(!!info, first ?? undefined, last ?? undefined, ready, !!ended);
const menuReady = (first: number | null, last: number | null): boolean => wasm.menu_ready(first ?? undefined, last ?? undefined);
export const startAt = (first: number | null, last: number | null, fromFirst: boolean, feedEnded: boolean, delay: number): number => wasm.start_at(first ?? undefined, last ?? undefined, !!fromFirst, !!feedEnded, delay);
export const clampSeek = (t: number, first: number | null, last: number | null, feedEnded: boolean, delay: number): number => wasm.clamp_seek(t, first ?? undefined, last ?? undefined, !!feedEnded, delay);
/** {following, unfinish} after a seek, null without frames. */
export const seeked = (t: number, first: number | null, last: number | null, delay: number, finished: boolean): {following: boolean; unfinish: boolean} | null => parse(wasm.seeked(t, first ?? undefined, last ?? undefined, delay, !!finished));
export const endReached = (t: number, last: number | null, feedEnded: boolean, finished: boolean): boolean => wasm.end_reached(t, last ?? undefined, !!feedEnded, !!finished);
export const gaveUp = (now: number, dueSince: number): boolean => wasm.gave_up(now, dueSince);
export const phaseEnded = (playing: Phase | null, following: boolean, over: boolean, t: number): boolean => wasm.phase_ended(json(playing), !!following, !!over, t);
/** "wait", "menu", "map" or "card:offline". */
export const nextPhase = (playingMenu: boolean, menuAfter: boolean, newer: boolean, offline: boolean, sinceEnd: number): string => wasm.next_phase(!!playingMenu, !!menuAfter, !!newer, !!offline, sinceEnd);
/** "nothing", "stageMap", "stageMenu" or "dropStaged". */
export const plan = (input: {following: boolean; channel: boolean; noSwap: boolean; playing: Phase | null; staged: {kind: 'menu'; pack: string | null} | {kind: 'map'; newer: boolean} | null; newer: boolean; newerUnstaged: boolean; newerPack: string | null; menuAfter: boolean; menuPack: string | null; loadedPack: string | null}): string => wasm.plan(json(input));
/** {hideCard, action}: "nothing", "plan", "render", "loadMap", "finishThenPlan", "waitForScene", "loadMenu", "card:<kind>". */
export const showActivity = (input: {activity: string | null; recordingOpen: boolean; recordingPlays: boolean; recordingEnded: boolean; loaded: boolean; playing: Phase | null; joined: boolean; following: boolean; sceneComing: boolean; missing: boolean}): {hideCard: boolean; action: string} => parse(wasm.show_activity(json(input)));
/** "loadMap", "loadMenu", "seek" or "nothing". */
export const goLive = (activity: string | null, newer: boolean, playing: Phase | null): string => wasm.go_live(activity ?? undefined, !!newer, json(playing));
/** "notLive", "goLive", "flipIntent", "pause" or "resume". */
export const togglePlay = (playing: Phase | null, holding: boolean, songPlaying: boolean): string => wasm.toggle_play(json(playing), !!holding, !!songPlaying);

// ---- the feeds: the walk is the wasm buffer's, the player's calls here

/** What a feed reaches of the page's load: its loader (the player and the load's hooks) and its replay info. */
export interface FeedLoad {
	loader: {player: Json; liveInfo?(): void; liveReady(): void; liveEnd?(): void};
	replayInfo?: {failTime: number} | null;
}

/** The recording's sections into one load's player, in order. */
export class LiveFeed {
	load: FeedLoad;
	recordingId: Json;
	ready: number;
	buffer = new wasm.LiveFeedBuffer();
	firstTime: number | null = null;
	lastTime: number | null = null;
	info: ReplayInfo | null = null;
	end: {endType: string; failTime: number; shouldUpload: boolean; info: ReplayInfo} | null = null;
	ended = false;
	calls = 0;
	events = 0;
	frames = 0;
	constructor(load: FeedLoad, recordingId: Json, ready: number) {
		this.load = load;
		this.recordingId = recordingId;
		this.ready = ready;
	}
	get player(): Json {
		return this.load.loader.player;
	}
	get received(): number {
		return this.buffer.received;
	}
	/** `from`: the bytes' offset in the recording. Throws for an unknown section. */
	push(bytes: Uint8Array, from: number) {
		const pushed = this.buffer.push(bytes, from);
		if (!pushed) return;
		const loader = this.load.loader;
		for (const c of callsOf(pushed as [string, Uint8Array])) {
			this.calls++;
			if (c.kind === 'info') {
				this.info = c.info;
				this.player.live_info(c.bytes);
				loader.liveInfo!();
			} else if (c.kind === 'frames') {
				const last = this.player.replay_frames(c.bytes);
				this.frames += c.count;
				if (this.firstTime === null) this.firstTime = c.bytes.byteLength >= 4 ? new DataView(c.bytes.buffer, c.bytes.byteOffset).getFloat32(0, true) : last;
				if (last >= 0) this.lastTime = last;
			} else if (c.kind === 'events') {
				this.events += this.player.live_events(c.bytes);
			} else {
				this.end = {endType: END_TYPES[c.endType] || 'Unknown', failTime: c.failTime, shouldUpload: c.shouldUpload, info: c.info};
				this.player.live_end_info(c.bytes, c.endType, c.failTime);
				if (this.load.replayInfo && c.failTime > 0) this.load.replayInfo.failTime = c.failTime;
			}
		}
		if (feedReady(this.info !== null, this.firstTime, this.lastTime, this.ready, this.ended)) loader.liveReady();
	}
	finish() {
		if (this.ended) return;
		this.ended = true;
		this.load.loader.liveEnd!();
	}
}

/** The menu movement into a menu load's player, times on the menu's own clock. */
export class MenuFeed {
	load: FeedLoad;
	buffer = new wasm.LiveMenuBuffer();
	lastTime: number | null = null;
	messages = 0;
	constructor(load: FeedLoad) {
		this.load = load;
	}
	get firstTime(): number | null {
		return this.buffer.firstTime ?? null;
	}
	/** false: the streamer's clock went back (the game restarted): a new menu load. */
	push(bytes: Uint8Array): boolean {
		const [restart, frames] = this.buffer.push(bytes);
		for (const f of frames) {
			const last = this.load.loader.player.replay_frames(f);
			this.messages++;
			if (last >= 0) this.lastTime = last;
		}
		if (restart) return false;
		if (menuReady(this.firstTime, this.lastTime)) this.load.loader.liveReady();
		return true;
	}
}
