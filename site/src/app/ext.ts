// Extension modules (crates/bsr-ext): a separately built wasm module that draws through the player. It exports
// bsr_ext_alloc / bsr_ext_call / bsr_ext_free over its own memory; the player calls it with a message and gets the
// answer (Uint8Arrays). After a trap the module stays dead: every later call throws and the player drops it. The
// module's log lines in its answers go to the page console.
import DATA from '../../../shared/data.json' with {type: 'json'};
import {dataUrl, getApiUrl, net} from './net.ts';
import type {ExtPlan} from './pkg-reesabers/bsr_reesabers_web.js';
import type {Player} from './pkg/bsr_web.js';
import type {PresetFile, PresetRecord} from './reesabers-shown.ts';

// bsr-ext's Command::Log (tag 1; payload: level u8 Error 0 / Warn 1 / Info 2 / Debug 3, text u32-counted UTF-8)
const LOG_TAG = 1;
const LOG_PRINTS = [console.error, console.warn, console.info, console.debug];
const utf8 = new TextDecoder();

interface ExtExports {
	memory: WebAssembly.Memory;
	bsr_ext_alloc(length: number): number;
	bsr_ext_call(ptr: number, length: number): number;
	bsr_ext_free(ptr: number, length: number): void;
}

// The module's call: a message in, its answer out; `errors` the Error log lines of its last answer
export type ExtCall = ((message: Uint8Array) => Uint8Array) & {errors: string[]};

// The Log commands of an answer (u16 tag, u32 length, payload, ...) to the page console; the Error lines' texts.
function printLogs(answer: Uint8Array): string[] {
	const view = new DataView(answer.buffer, answer.byteOffset, answer.byteLength);
	const errors: string[] = [];
	for (let at = 0; at + 6 <= answer.length; ) {
		const tag = view.getUint16(at, true);
		const length = view.getUint32(at + 2, true);
		const payload = at + 6;
		if (tag === LOG_TAG && length >= 5) {
			const text = utf8.decode(answer.subarray(payload + 5, payload + 5 + view.getUint32(payload + 1, true)));
			(LOG_PRINTS[answer[payload]] || console.log).call(console, `extension: ${text}`);
			if (answer[payload] === 0) errors.push(text);
		}
		at = payload + length;
	}
	return errors;
}

// The module's call function (Player.set_extension). `onDead(e)` once when it traps, after the call returns.
export async function loadModule(url: string, onDead: ((error: unknown) => void) | null = null): Promise<ExtCall> {
	const response = await fetch(url);
	if (!response.ok) throw new Error(`${url}: ${response.status}`);
	const {instance} = await WebAssembly.instantiate(await response.arrayBuffer(), {});
	const {memory, bsr_ext_alloc: alloc, bsr_ext_call: call, bsr_ext_free: free} = instance.exports as unknown as ExtExports;
	let dead: unknown = null;
	const send = (message: Uint8Array): Uint8Array => {
		if (dead) throw dead;
		try {
			const ptr = alloc(message.length) >>> 0;
			new Uint8Array(memory.buffer, ptr, message.length).set(message);
			const answer = call(ptr, message.length) >>> 0;
			free(ptr, message.length);
			if (!answer) throw new Error('the module failed');
			const length = new DataView(memory.buffer).getUint32(answer, true);
			const out = new Uint8Array(memory.buffer, answer + 4, length).slice();
			free(answer, 4 + length);
			send.errors = printLogs(out);
			return out;
		} catch (e) {
			dead = e;
			// the player is inside its call: the listener runs after it
			if (onDead) setTimeout(() => onDead(e), 0);
			throw e;
		}
	};
	send.errors = [] as string[];
	return send;
}

// A group of a SetupDocument as loadSetup reads it (reesabers-setup.ts normalizes them)
export interface ExtGroup {
	presetId: number;
	fileId: number;
	colorSettings?: unknown;
	tweaks?: unknown;
	ignoreSmoothing?: boolean;
	visibility?: unknown;
}

export interface ExtSetup {
	version?: number;
	equipped?: Record<string, (ExtGroup | null | undefined)[] | undefined>;
}

export interface SetupSlot {
	list: string;
	index: number;
	presetId: number;
	fileId: number;
	file: string | undefined;
	preset: string | undefined;
	author: string | undefined;
	drawn: boolean;
}

// loadSetup's answer: the module and its slots, null when it was stopped, `superseded` for a call a newer one replaced
export type SetupResult = {module: string | null; slots: SetupSlot[]; errors: string[]; superseded?: undefined} | {superseded: true} | null;

export interface SetupOptions {
	// the bytes of a viewer record's file (default: fetched)
	fetchFile?: (file: PresetFile) => Promise<ArrayBuffer> | ArrayBuffer;
	onFailure?: ((error: unknown) => void) | null;
}

// a plan's call on the player (ExtPlan's op)
type ExtOp =
	| {op: 'start' | 'stop'}
	| {op: 'asset'; fileId: number; file: PresetFile; name: string}
	| {op: 'unequip'; category: number; hand: number; index: number}
	| {op: 'equip'; category: number; hand: number; index: number; fileId: number; settings: string}
	| {op: 'settings'; category: number; hand: number; index: number; settings: string}
	| {op: 'drop'; fileId: number};

type Outcome = {slots: SetupSlot[]; errors: string[]} | null;

// a player's module and what it was given (`plan`, made with the first setup that has a group)
interface ExtState {
	module: string | null;
	call: ExtCall | null;
	plan: ExtPlan | null;
	queue: Promise<unknown>;
	seq: number;
}

const setups = new WeakMap<Player, ExtState>();

type Setups = typeof import('./reesabers-setup.ts');

// The portal's viewer record of a preset, as reesabers-setup.ts normalizeRecord makes it.
async function viewerRecord(rs: Setups, presetId: number, presets: Map<number, PresetRecord> | null | undefined): Promise<PresetRecord> {
	const known = presets && presets.get(presetId);
	if (known) return known;
	const response = await fetch(net(`${getApiUrl()}/reepreset/${encodeURIComponent(presetId)}/viewer`));
	if (!response.ok) throw new Error(rs.recordError(presetId, response.status));
	const record = rs.normalizeRecord(await response.json());
	if (!record) throw new Error(rs.recordError(presetId));
	return record;
}

function fetchBytes(rs: Setups, file: PresetFile): Promise<ArrayBuffer> {
	return fetch(net(file.link!)).then(r => {
		if (!r.ok) throw new Error(rs.fileError(file.link!, r.status));
		return r.arrayBuffer();
	});
}

// A ReeSabers setup on the player's extension module: `setup` a SetupDocument ({version, equipped: {leftSabers: [...],
// ...}}, groups {presetId, fileId, colorSettings, tweaks, ignoreSmoothing, visibility}, as reesabers-setup.ts
// normalizes it); `presets` a Map presetId -> the portal's viewer record (normalizeRecord), fetched here for an id it
// lacks; `options.fetchFile(file)` the bytes of a viewer record's file (an ArrayBuffer promise; default: fetched).
//
// The calls come from crates/bsr-shell-reesabers' plan (ExtPlan): the first call starts the ReeSabers module
// (DATA.ext.reesabers), again after it failed; each preset file is sent once; slots are equipped, given new settings or
// unequipped against this player's previous call, files no slot holds are dropped; a setup with no group stops the
// module. Calls on one player run one after another; a call a newer one supersedes before it reaches the player sends
// nothing.
//
// A group whose preset, file record, file download or file contents fail is left out with its error; the others are
// equipped. `options.onFailure(error)`: the module trapped (the next call starts it over). `drawn`: the module draws
// the slot's category; `errors`: the groups left out. Rejects when the module can't be loaded (the module's state is
// then as before the call).
export function loadSetup(player: Player, setup: ExtSetup | null | undefined, presets: Map<number, PresetRecord> | null, options: SetupOptions = {}): Promise<SetupResult> {
	let state = setups.get(player);
	if (!state) {
		state = {module: null, call: null, plan: null, queue: Promise.resolve(), seq: 0};
		setups.set(player, state);
	}
	const known = state;
	const seq = ++known.seq;
	const run = known.queue.then(() => applySetup(player, known, setup, presets, options, seq));
	known.queue = run.catch(() => {});
	return run;
}

// One of a plan's ops on the player; an asset's answer: the module's Error log lines (a file it can't read).
function runOp(player: Player, state: ExtState, op: ExtOp, call: ExtCall | null, bytes: Map<number, ArrayBuffer>): string[] {
	switch (op.op) {
		case 'start':
			state.module = player.set_extension(call);
			state.call = call;
			return [];
		case 'stop':
			player.set_extension(null);
			state.module = null;
			state.call = null;
			return [];
		case 'asset': {
			const moduleCall = state.call!;
			moduleCall.errors = [];
			player.extension_asset(op.fileId, op.name, new Uint8Array(bytes.get(op.fileId)!));
			return moduleCall.errors;
		}
		case 'unequip':
			player.extension_unequip(op.category, op.hand, op.index);
			return [];
		case 'equip':
			player.extension_equip(op.category, op.hand, op.index, op.fileId, op.settings);
			return [];
		case 'settings':
			player.extension_settings(op.category, op.hand, op.index, op.settings);
			return [];
		case 'drop':
			player.extension_drop_asset(op.fileId);
			return [];
	}
}

function result(state: ExtState, plan: ExtPlan, outcome: Outcome): SetupResult {
	if (!plan.running) {
		state.module = null;
		state.call = null;
	}
	return outcome && {module: state.module, slots: outcome.slots, errors: outcome.errors};
}

async function applySetup(player: Player, state: ExtState, setup: ExtSetup | null | undefined, presets: Map<number, PresetRecord> | null, options: SetupOptions, seq: number): Promise<SetupResult> {
	if (seq !== state.seq) return {superseded: true};
	// no plan yet: nothing was started (the package may not be loaded)
	if (!setup && !state.plan) return null;
	const rs = await import('./reesabers-setup.ts');
	const plan = (state.plan ??= new rs.ExtPlan());
	const ids = rs.presetIds(setup);
	const module = DATA.ext && DATA.ext.reesabers;
	if (ids.length && !module) throw new Error('this deploy has no ReeSabers module');
	// read now: a module that failed starts over even when the records take a while
	const status = plan.running ? player.extension_status() : 'null';
	const records: ({presetId: number; record: PresetRecord} | {presetId: number; error: string})[] = [];
	for (const presetId of ids) {
		try {
			records.push({presetId, record: await viewerRecord(rs, presetId, presets)});
		} catch (e) {
			records.push({presetId, error: String((e as Error).message || e)});
		}
	}
	const planned: {done: {ops: ExtOp[]; outcome: Outcome}; fetch?: undefined} | {fetch: {fresh: boolean; files: PresetFile[]}; done?: undefined} = JSON.parse(plan.plan(status, JSON.stringify(setup ?? null), JSON.stringify(records)));
	if (planned.done) {
		for (const op of planned.done.ops) runOp(player, state, op, null, new Map());
		return result(state, plan, planned.done.outcome);
	}
	const {fresh, files} = planned.fetch;
	const fetchFile = options.fetchFile || ((f: PresetFile) => fetchBytes(rs, f));
	const fetched = files.map(f =>
		Promise.resolve()
			.then(() => fetchFile(f))
			.then(
				(bytes): {bytes: ArrayBuffer; error?: undefined} => ({bytes}),
				(e): {error: string; bytes?: undefined} => ({error: String(e && e.message ? e.message : e)}),
			),
	);
	const [call, got] = await Promise.all([fresh ? loadModule(dataUrl(module!), options.onFailure || null) : null, Promise.all(fetched)]);
	if (seq !== state.seq) return {superseded: true};
	const bytes = new Map(files.flatMap((f, k) => (got[k].bytes ? [[f.id, got[k].bytes] as const] : [])));
	const outcome = plan.finish(JSON.stringify(got.map(g => g.error ?? null)), op => JSON.stringify(runOp(player, state, JSON.parse(op), call, bytes)));
	return result(state, plan, JSON.parse(outcome));
}
