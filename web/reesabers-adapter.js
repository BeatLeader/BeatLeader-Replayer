// The one place a ReeSabers setup reaches the extension module: ext.js loadSetup puts each group in its slot (list,
// hand, index) with its settings; an empty setup stops the module.
import {loadSetup} from './ext.js';
import {getApiUrl, net} from './net.js';
import {normalizeRecord} from './reesabers-setup.js';

// preset files kept for a module restart (some are tens of megabytes)
const FILE_CACHE = 4;

export class ReeSabersAdapter {
	// `onFailure(error)`: the module trapped; the next apply starts it over.
	constructor(player, {onFailure = null} = {}) {
		this.player = player;
		this.onFailure = onFailure;
		// the newest apply's number and promise; the apply on its way ({key, p})
		this.seq = 0;
		this.last = null;
		this.pending = null;
		this.files = new Map();
		this.viewers = new Map();
		// preset id -> the error of a preset the portal doesn't have (404): not asked for again on this page
		this.missing = new Map();
	}

	// The portal's viewer record of a preset (normalizeRecord), from `presets` or fetched.
	async viewer(presetId, presets) {
		const known = presets && presets.get(presetId);
		if (known) return known;
		if (this.missing.has(presetId)) throw new Error(this.missing.get(presetId));
		if (!this.viewers.has(presetId)) {
			const p = fetch(net(`${getApiUrl()}/reepreset/${encodeURIComponent(presetId)}/viewer`))
				.then(r => {
					if (r.status === 404) this.missing.set(presetId, `preset ${presetId}: 404`);
					if (!r.ok) throw new Error(`preset ${presetId}: ${r.status}`);
					return r.json();
				})
				.then(json => {
					const record = normalizeRecord(json);
					if (!record) throw new Error(`preset ${presetId}: not a preset record`);
					return record;
				});
			p.catch(() => this.viewers.delete(presetId));
			this.viewers.set(presetId, p);
		}
		return this.viewers.get(presetId);
	}

	fileBytes(file) {
		if (!this.files.has(file.id)) {
			const p = fetch(net(file.link)).then(r => {
				if (!r.ok) throw new Error(`${file.link}: ${r.status}`);
				return r.arrayBuffer();
			});
			p.catch(() => this.files.delete(file.id));
			this.files.set(file.id, p);
			while (this.files.size > FILE_CACHE) this.files.delete(this.files.keys().next().value);
		}
		return this.files.get(file.id);
	}

	// Equips `setup` (null: nothing). Resolves to null when nothing is equipped and nothing failed, else {module, slots:
	// [{list, index, presetId, fileId, file, preset, author, drawn}], errors: [text]} plus the first drawn saber slot's
	// preset, author, file, presetId and fileId (left before right); a call a newer one supersedes resolves as the newest
	// does.
	// The setup already on its way is not applied again: a second apply would supersede the first after it loaded the
	// module and the files, and load them again (the page applies again when the replay player's setup answers).
	apply(setup, presets) {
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

	async applyNow(setup, presets, seq) {
		const equipped = (setup && setup.equipped) || {};
		const ids = new Set(Object.values(equipped).flatMap(list => (Array.isArray(list) ? list.map(g => g && Number(g.presetId)) : [])));
		const records = new Map(presets || []);
		// the viewer records cached here; a preset the portal lacks is left out with its error, another failure is left
		// to loadSetup's errors
		for (const id of ids) if (id > 0 && !records.has(id)) await this.viewer(id, null).then(r => records.set(id, r), () => {});
		const missing = [...ids].filter(id => !records.has(id) && this.missing.has(id));
		const kept = {...setup, equipped: Object.fromEntries(Object.entries(equipped).map(([k, list]) => [k, Array.isArray(list) ? list.filter(g => !(g && missing.includes(Number(g.presetId)))) : list]))};
		// a newer call may have reached loadSetup while this one fetched
		if (seq !== this.seq) return this.last;
		const result = await loadSetup(this.player, setup ? kept : setup, records, {fetchFile: f => this.fileBytes(f), onFailure: e => this.onFailure && this.onFailure(e)});
		if (result && result.superseded) return this.last;
		const errors = [...missing.map(id => this.missing.get(id)), ...((result && result.errors) || [])];
		if (!result) return errors.length ? {module: null, slots: [], errors} : null;
		const sabers = ['leftSabers', 'rightSabers'].flatMap(list => result.slots.filter(s => s.list === list && s.drawn));
		const first = sabers[0] || {};
		return {...result, errors, preset: first.preset, author: first.author, file: first.file, presetId: first.presetId, fileId: first.fileId};
	}

	status() {
		try {
			return JSON.parse(this.player.extension_status());
		} catch (e) {
			return null;
		}
	}
}
