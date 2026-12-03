// Extension modules (crates/bsr-ext): a separately built wasm module that draws through the player. It exports
// bsr_ext_alloc / bsr_ext_call / bsr_ext_free over its own memory; the player calls it with a message and gets the
// answer (Uint8Arrays). After a trap the module stays dead: every later call throws and the player drops it. The
// module's log lines in its answers go to the page console.
import {DATA} from './data.js';
import {dataUrl, getApiUrl, net} from './net.js';
import {idOf, normalizeRecord} from './reesabers-setup.js';

// bsr-ext's Command::Log (tag 1; payload: level u8 Error 0 / Warn 1 / Info 2 / Debug 3, text u32-counted UTF-8)
const LOG_TAG = 1;
const LOG_PRINTS = [console.error, console.warn, console.info, console.debug];
const utf8 = new TextDecoder();

// The Log commands of an answer (u16 tag, u32 length, payload, ...) to the page console; the Error lines' texts.
function printLogs(answer) {
	const view = new DataView(answer.buffer, answer.byteOffset, answer.byteLength);
	const errors = [];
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

// The module's call function (Player.set_extension); `call.errors` the Error log lines of its last answer. `onDead(e)`
// once when it traps, after the call returns.
export async function loadModule(url, onDead = null) {
	const response = await fetch(url);
	if (!response.ok) throw new Error(`${url}: ${response.status}`);
	const {instance} = await WebAssembly.instantiate(await response.arrayBuffer(), {});
	const {memory, bsr_ext_alloc: alloc, bsr_ext_call: call, bsr_ext_free: free} = instance.exports;
	let dead = null;
	const send = message => {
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
	send.errors = [];
	return send;
}

// The SetupDocument's lists: [key, EquipCategory (bsr-ext category), hand].
const SETUP_LISTS = [
	['leftSabers', 0, 0],
	['rightSabers', 0, 1],
	['leftNotes', 5, 0],
	['rightNotes', 5, 1],
	['bombs', 6, 0],
	['leftControllers', 1, 0],
	['rightControllers', 1, 1],
	['leftMenu', 2, 0],
	['rightMenu', 2, 1],
	['platform', 3, 0],
	['headset', 4, 0],
];
const MAX_GROUPS = 4;
// the categories the module draws so far
const DRAWN_CATEGORIES = new Set([0, 3, 4, 5, 6]);

// what each player's module was last given
const setups = new WeakMap();

// The portal's viewer record of a preset, as reesabers-setup.js normalizeRecord makes it.
async function viewerRecord(presetId, presets) {
	const known = presets && presets.get(presetId);
	if (known) return known;
	const response = await fetch(net(`${getApiUrl()}/reepreset/${encodeURIComponent(presetId)}/viewer`));
	if (!response.ok) throw new Error(`preset ${presetId}: ${response.status}`);
	const record = normalizeRecord(await response.json());
	if (!record) throw new Error(`preset ${presetId}: not a preset record`);
	return record;
}

function fetchBytes(file) {
	return fetch(net(file.link)).then(r => {
		if (!r.ok) throw new Error(`${file.link}: ${r.status}`);
		return r.arrayBuffer();
	});
}

// A ReeSabers setup on the player's extension module: `setup` a SetupDocument ({version, equipped: {leftSabers: [...],
// ...}}, groups {presetId, fileId, colorSettings, tweaks, ignoreSmoothing, visibility}, as reesabers-setup.js
// normalizes it); `presets` a Map presetId -> the portal's viewer record (normalizeRecord), fetched here for an id it
// lacks; `options.fetchFile(file)` the bytes of a viewer record's file (an ArrayBuffer promise; default: fetched).
//
// The first call starts the ReeSabers module (DATA.ext.reesabers), again after it failed. Each preset file is sent once
// (keyed by its fileId); then, against this player's previous call, a slot with another file is equipped, one with
// other settings gets them, an emptied slot is unequipped and a file no slot holds any more is dropped. A setup with no
// group stops the module. Calls on one player run one after another; a call a newer one supersedes before it reaches
// the player sends nothing.
//
// A group whose preset, file record, file download or file contents fail is left out with its error (a file the module
// can't read is not sent again to this module); the others are equipped. `options.onFailure(error)`: the module
// trapped (the next call starts it over).
//
// Resolves to {module, slots: [{list, index, presetId, fileId, file, preset, author, drawn}], errors: [text]} (`drawn`:
// the module draws the slot's category: all but the controllers and menu pointers; `errors`: the groups left out), null
// when the module was stopped, {superseded: true} for a superseded call. Rejects when the module can't be loaded (the
// module's state is then as before the call).
export function loadSetup(player, setup, presets, options = {}) {
	let state = setups.get(player);
	if (!state) {
		state = {module: null, call: null, assets: new Set(), unreadable: new Map(), slots: new Map(), queue: Promise.resolve(), seq: 0};
		setups.set(player, state);
	}
	const seq = ++state.seq;
	const run = state.queue.then(() => applySetup(player, state, setup, presets, options, seq));
	state.queue = run.catch(() => {});
	return run;
}

async function applySetup(player, state, setup, presets, options, seq) {
	if (seq !== state.seq) return {superseded: true};
	const equipped = (setup && setup.equipped) || {};
	const groups = [];
	for (const [list, category, hand] of SETUP_LISTS) {
		const entries = Array.isArray(equipped[list]) ? equipped[list] : [];
		entries
			.filter(Boolean)
			.slice(0, MAX_GROUPS)
			.forEach((group, index) => groups.push({list, category, hand, index, group}));
	}
	const reset = () => Object.assign(state, {module: null, call: null, assets: new Set(), unreadable: new Map(), slots: new Map()});
	if (!groups.length) {
		if (state.module !== null) player.set_extension(null);
		reset();
		return null;
	}
	const module = DATA.ext && DATA.ext.reesabers;
	if (!module) throw new Error('this deploy has no ReeSabers module');
	// a module that failed starts over
	if (state.module !== null) {
		let status = null;
		try {
			status = JSON.parse(player.extension_status());
		} catch (e) {
			status = null;
		}
		if (!status || status.failed) reset();
	}
	const errors = [];
	const records = new Map();
	for (const presetId of new Set(groups.map(g => g.group.presetId))) {
		try {
			records.set(presetId, await viewerRecord(presetId, presets));
		} catch (e) {
			errors.push(String(e.message || e));
		}
	}
	const slotted = [];
	for (const g of groups) {
		const {presetId, fileId} = g.group;
		const record = records.get(presetId);
		const file = record && (record.files || []).find(f => f.id === fileId);
		if (!record) continue;
		if (!file) {
			errors.push(`preset ${presetId} has no file ${fileId}`);
			continue;
		}
		const settings = JSON.stringify({colorSettings: g.group.colorSettings, tweaks: g.group.tweaks, ignoreSmoothing: g.group.ignoreSmoothing === true, visibility: g.group.visibility});
		slotted.push({...g, presetId, fileId, file, record, settings, key: `${g.category}/${g.hand}/${g.index}`});
	}
	if (!slotted.length) {
		if (state.module !== null) player.set_extension(null);
		reset();
		return {module: null, slots: [], errors};
	}
	const fresh = state.module === null;
	// files this module couldn't read stay out with their errors
	const failed = new Map(fresh ? [] : state.unreadable);
	const needed = [...new Map(slotted.filter(s => (fresh || !state.assets.has(s.fileId)) && !failed.has(s.fileId)).map(s => [s.fileId, s.file])).values()];
	const fetchFile = options.fetchFile || fetchBytes;
	const fetched = needed.map(f =>
		Promise.resolve()
			.then(() => fetchFile(f))
			.then(
				bytes => ({bytes}),
				e => ({error: String(e && e.message ? e.message : e)})
			)
	);
	const [call, files] = await Promise.all([fresh ? loadModule(dataUrl(module), options.onFailure || null) : null, Promise.all(fetched)]);
	if (seq !== state.seq) return {superseded: true};
	if (fresh) {
		state.module = player.set_extension(call);
		state.call = call;
		state.assets = new Set();
		state.unreadable = new Map();
		state.slots = new Map();
	}
	needed.forEach((file, k) => {
		if (files[k].error) {
			failed.set(file.id, files[k].error);
			return;
		}
		state.call.errors = [];
		player.extension_asset(file.id, file.name, new Uint8Array(files[k].bytes));
		// a file the module can't read: its answer logs the error
		if (state.call.errors.length) {
			const e = state.call.errors.join('; ');
			failed.set(file.id, e);
			state.unreadable.set(file.id, e);
			return;
		}
		state.assets.add(file.id);
	});
	for (const e of new Set(slotted.filter(s => failed.has(s.fileId)).map(s => failed.get(s.fileId)))) errors.push(e);
	const kept = slotted.filter(s => !failed.has(s.fileId));
	if (!kept.length) {
		player.set_extension(null);
		reset();
		return {module: null, slots: [], errors};
	}
	const wanted = new Map(kept.map(s => [s.key, s]));
	for (const [key, was] of state.slots) {
		if (wanted.has(key)) continue;
		player.extension_unequip(was.category, was.hand, was.index);
		state.slots.delete(key);
	}
	for (const [key, s] of wanted) {
		const was = state.slots.get(key);
		if (!was || was.fileId !== s.fileId) player.extension_equip(s.category, s.hand, s.index, s.fileId, s.settings);
		else if (was.settings !== s.settings) player.extension_settings(s.category, s.hand, s.index, s.settings);
		state.slots.set(key, {category: s.category, hand: s.hand, index: s.index, fileId: s.fileId, settings: s.settings});
	}
	const held = new Set([...state.slots.values()].map(s => s.fileId));
	for (const id of [...state.assets]) {
		if (held.has(id)) continue;
		player.extension_drop_asset(id);
		state.assets.delete(id);
	}
	return {
		module: state.module,
		slots: kept.map(s => ({list: s.list, index: s.index, presetId: s.presetId, fileId: s.fileId, file: s.file.name, preset: s.record.name, author: s.record.author, drawn: DRAWN_CATEGORIES.has(s.category)})),
		errors,
	};
}

// A ReeSabers preset of BeatLeader's presets portal on both sabers (its first saber file, the colors of the same hand's
// notes), through loadSetup.
export async function loadReeSabers(player, presetId) {
	const id = idOf(presetId);
	if (id === null) throw new Error(`preset ${presetId}: not a preset id`);
	const info = await viewerRecord(id, null);
	const file = info.files.find(f => f.rootType === 0);
	if (!file) throw new Error(`preset ${presetId} has no saber file`);
	const group = {presetId: id, fileId: file.id, colorSettings: {type: 3}};
	const result = await loadSetup(player, {version: 1, equipped: {leftSabers: [group], rightSabers: [group]}}, new Map([[id, info]]));
	return {module: result && result.module, preset: info.name, author: info.author};
}
