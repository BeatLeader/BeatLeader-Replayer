// The one place a ReeSabers setup reaches the extension module: ext.ts loadSetup puts each group in its slot (list,
// hand, index) with its settings; an empty setup stops the module.
import {loadSetup, type ExtSetup, type SetupResult, type SetupSlot} from './ext.ts';
import {getApiUrl, net} from './net.ts';
import type {Player} from './pkg/bsr_web.js';
import type {PresetFile, PresetRecord} from './reesabers-shown.ts';

// reesabers-setup.ts, imported with the first viewer record or setup; then records are normalized in the answer's own
// step
let setups: typeof import('./reesabers-setup.ts') | null = null;
const loadSetups = async () => (setups ??= await import('./reesabers-setup.ts'));

// apply's answer: loadSetup's, plus the first drawn saber slot's preset, author, file, presetId and fileId
export interface Applied {
	module: string | null;
	slots: SetupSlot[];
	errors: string[];
	preset?: string;
	author?: string;
	file?: string;
	presetId?: number;
	fileId?: number;
}

export class ReeSabersAdapter {
	player: Player;
	onFailure: ((error: unknown) => void) | null;
	// the newest apply's number and promise; the apply on its way ({key, p})
	seq = 0;
	last: Promise<Applied | null> | null = null;
	pending: {key: string; p: Promise<Applied | null>} | null = null;
	files = new Map<number, Promise<ArrayBuffer>>();
	viewers = new Map<number, Promise<PresetRecord>>();
	// preset id -> the error of a preset the portal doesn't have (404): not asked for again on this page
	missing = new Map<number, string>();

	// `onFailure(error)`: the module trapped; the next apply starts it over.
	constructor(player: Player, {onFailure = null}: {onFailure?: ((error: unknown) => void) | null} = {}) {
		this.player = player;
		this.onFailure = onFailure;
	}

	// The portal's viewer record of a preset (normalizeRecord), from `presets` or fetched.
	async viewer(presetId: number, presets: Map<number, PresetRecord> | null): Promise<PresetRecord> {
		const known = presets && presets.get(presetId);
		if (known) return known;
		if (this.missing.has(presetId)) throw new Error(this.missing.get(presetId));
		let viewer = this.viewers.get(presetId);
		if (!viewer) {
			const p = fetch(net(`${getApiUrl()}/reepreset/${encodeURIComponent(presetId)}/viewer`))
				.then(async r => {
					const rs = await loadSetups();
					if (!r.ok) {
						const error = rs.recordError(presetId, r.status);
						if (r.status === 404) this.missing.set(presetId, error);
						throw new Error(error);
					}
					const record = rs.normalizeRecord(await r.json());
					if (!record) throw new Error(rs.recordError(presetId));
					return record;
				});
			p.catch(() => this.viewers.delete(presetId));
			this.viewers.set(presetId, (viewer = p));
		}
		return viewer;
	}

	fileBytes(file: PresetFile): Promise<ArrayBuffer> {
		let bytes = this.files.get(file.id);
		if (!bytes) {
			const p = fetch(net(file.link!)).then(async r => {
				if (!r.ok) throw new Error((await loadSetups()).fileError(file.link!, r.status));
				return r.arrayBuffer();
			});
			p.catch(() => this.files.delete(file.id));
			this.files.set(file.id, (bytes = p));
			while (this.files.size > setups!.FILE_CACHE) this.files.delete(this.files.keys().next().value!);
		}
		return bytes;
	}

	// Equips `setup` (null: nothing). Resolves to null when nothing is equipped and nothing failed; a call a newer one
	// supersedes resolves as the newest does.
	// The setup already on its way is not applied again: a second apply would supersede the first after it loaded the
	// module and the files, and load them again (the page applies again when the replay player's setup answers).
	apply(setup: ExtSetup | null | undefined, presets: Map<number, PresetRecord> | null): Promise<Applied | null> {
		const key = JSON.stringify(setup || null);
		if (this.pending && this.pending.key === key) return this.pending.p;
		const p = this.applyNow(setup, presets, ++this.seq);
		this.last = p;
		const pending = {key, p};
		this.pending = pending;
		const done = () => {
			if (this.pending === pending) this.pending = null;
		};
		p.then(done, done);
		return p;
	}

	async applyNow(setup: ExtSetup | null | undefined, presets: Map<number, PresetRecord> | null, seq: number): Promise<Applied | null> {
		const rs = setup ? await loadSetups() : null;
		const equipped = (setup && setup.equipped) || {};
		const ids = new Set(Object.values(equipped).flatMap(list => (Array.isArray(list) ? list.flatMap(g => (g ? [Number(g.presetId)] : [])) : [])));
		const records = new Map(presets || []);
		// the viewer records cached here; a preset the portal lacks is left out with its error, another failure is left
		// to loadSetup's errors
		for (const id of ids) if (id > 0 && !records.has(id)) await this.viewer(id, null).then(r => records.set(id, r), () => {});
		const left = rs ? rs.leaveOut(setup, this.missing, records.keys()) : {setup, errors: []};
		// a newer call may have reached loadSetup while this one fetched
		if (seq !== this.seq) return this.last!;
		const result: SetupResult = await loadSetup(this.player, left.setup, records, {fetchFile: f => this.fileBytes(f), onFailure: e => this.onFailure && this.onFailure(e)});
		if (result && result.superseded) return this.last!;
		const errors = [...left.errors, ...((result && result.errors) || [])];
		if (!result) return errors.length ? {module: null, slots: [], errors} : null;
		const index = rs!.firstSaber(result.slots);
		const first: Partial<SetupSlot> = index === null ? {} : result.slots[index];
		return {...result, errors, preset: first.preset, author: first.author, file: first.file, presetId: first.presetId, fileId: first.fileId};
	}

	status(): {failed?: boolean; [key: string]: unknown} | null {
		try {
			return JSON.parse(this.player.extension_status());
		} catch {
			return null;
		}
	}
}
