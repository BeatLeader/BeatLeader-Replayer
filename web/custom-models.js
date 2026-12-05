// Models uploaded from the mods: sabers, notes and walls. A local selection is shared by the main view and compositor
// players. The uploaded file lives in IndexedDB, never in the JSON settings, and is converted again on each load. GPU
// installation is sliced and keeps the previous model until the replacement works.
const MAX_BYTES = 64 * 1024 * 1024;
const KINDS = {
	saber: {one: 'saber', many: 'sabers', enabled: 'customSaberEnabled', url: 'customSaberUrl', files: '.saber, .whacker or .qsaber'},
	note: {one: 'note', many: 'notes', enabled: 'customNoteEnabled', url: 'customNoteUrl', files: '.cyoob or .qbloq'},
	wall: {one: 'wall', many: 'walls', enabled: 'customWallEnabled', url: 'customWallUrl', files: '.box or .qwall'}
};
const selections = {};
const remote = new Map();
const pause = () => new Promise((resolve) => setTimeout(resolve, 0));
const capital = (kind) => KINDS[kind].one[0].toUpperCase() + KINDS[kind].one.slice(1);

async function database(kind, write) {
	return new Promise((resolve, reject) => {
		const open = indexedDB.open('replayx-custom-models', 1);
		open.onupgradeneeded = () => open.result.createObjectStore('selection');
		open.onerror = () => reject(open.error);
		open.onsuccess = () => {
			const db = open.result;
			const tx = db.transaction('selection', write ? 'readwrite' : 'readonly');
			const store = tx.objectStore('selection');
			const request = write ? store.put(write, kind) : store.get(kind);
			tx.oncomplete = () => {
				db.close();
				resolve(request.result);
			};
			tx.onerror = () => {
				db.close();
				reject(tx.error);
			};
			tx.onabort = tx.onerror;
		};
	});
}

function convert(kind, bytes, signal) {
	if (signal?.aborted) return Promise.reject(new Error(`${capital(kind)} conversion cancelled.`));
	if (!bytes.byteLength || bytes.byteLength > MAX_BYTES) return Promise.reject(new Error(`Choose a nonempty ${KINDS[kind].one} file up to 64 MiB.`));
	return new Promise((resolve, reject) => {
		const worker = new Worker(new URL('./custom-model-worker.js', import.meta.url), {type: 'module'});
		const finish = (error, pack) => {
			clearTimeout(timer);
			worker.terminate();
			signal?.removeEventListener('abort', abort);
			if (error) reject(new Error(error));
			else resolve(pack);
		};
		const abort = () => finish(`${capital(kind)} conversion cancelled.`);
		signal?.addEventListener('abort', abort, {once: true});
		const timer = setTimeout(() => finish(`${capital(kind)} conversion took too long. The previous selection is still available.`), 90000);
		worker.onerror = (event) => finish(event.message || `${capital(kind)} converter failed.`);
		worker.onmessage = ({data}) => finish(data.error, data.pack);
		worker.postMessage({kind, bytes}, [bytes]);
	});
}

function saved(kind) {
	if (!selections[kind]) {
		const pending = database(kind)
			.catch(() => null)
			.then(async (stored) => stored && {name: stored.name, pack: await convert(kind, stored.bytes.slice(0))});
		pending.catch(() => selections[kind] === pending && (selections[kind] = null));
		selections[kind] = pending;
	}
	return selections[kind];
}

async function fromUrl(kind, source) {
	const url = new URL(source, location.href);
	if (!['http:', 'https:', 'blob:'].includes(url.protocol)) throw new Error(`${capital(kind)} URL must use HTTP, HTTPS or blob.`);
	const key = `${kind} ${url.href}`;
	if (!remote.has(key))
		remote.set(
			key,
			(async () => {
				const response = await fetch(url, {signal: AbortSignal.timeout(60000)});
				if (!response.ok) throw new Error(`${capital(kind)} download: HTTP ${response.status}`);
				if (Number(response.headers.get('content-length')) > MAX_BYTES) throw new Error(`${capital(kind)} file exceeds 64 MiB.`);
				const bytes = await response.arrayBuffer();
				return {name: decodeURIComponent(url.pathname.split('/').pop()) || `Custom ${KINDS[kind].one}`, pack: await convert(kind, bytes)};
			})().catch((error) => {
				remote.delete(key);
				throw error;
			})
		);
	return remote.get(key);
}

// One kind's selection on one player: the page's #customModel-<kind> block unless headless.
export class CustomModel {
	constructor(kind, player, settings, {headless = false, onActiveChange = () => {}} = {}) {
		this.kind = kind;
		this.spec = KINDS[kind];
		this.player = player;
		this.settings = settings;
		this.onActiveChange = onActiveChange;
		this.serial = 0;
		this.gone = false;
		this.active = null;
		this.report = null;
		this.state = 'default';
		this.error = '';
		this.root = headless ? null : document.getElementById(`customModel-${kind}`);
		this.file = this.root?.querySelector('input[type=file]');
		this.status = this.root?.querySelector('[role=status]');
		this.check = this.root?.querySelector('input[type=checkbox]');
		this.file?.addEventListener('change', () => {
			const file = this.file.files[0];
			this.file.value = '';
			if (file) this.upload(file);
		});
		this.root?.querySelector('button').addEventListener('click', () => this.file.click());
		this.check?.addEventListener('change', () => settings.set(this.spec.enabled, this.check.checked));
		this.changed = () => this.restore();
		window.addEventListener(`replayx-custom-${kind}`, this.changed);
		settings.onChange((_, key) => {
			if (!this.quiet && (key === null || key === this.spec.enabled || key === this.spec.url) && this.desired !== this.intent()) this.restore();
		});
		this.restore();
	}

	intent() {
		return JSON.stringify([!!this.settings.get(this.spec.enabled), this.settings.get(this.spec.url)]);
	}

	activate(record, report = null) {
		this.report = report;
		if (this.active === record) return;
		this.active = record;
		this.onActiveChange(this.kind);
	}

	// What the model is (custom_report's `model`: name, author and the kind's fields), null while the default shows.
	model() {
		return (this.active && this.report?.model) || null;
	}

	render(text = '') {
		if (this.check) this.check.checked = !!this.settings.get(this.spec.enabled);
		if (!this.status) return;
		const info = this.model();
		const chosen = this.active
			? `Using ${info?.name || this.active.name}${info?.author ? ` by ${info.author}` : ''}${this.report?.stats?.programs_failed ? ' (some effects could not be translated)' : ''}.`
			: `Using the default ${this.spec.many}.`;
		this.status.textContent = text || this.error || chosen;
		this.status.dataset.error = this.error ? 'true' : 'false';
	}

	async install(record, token) {
		if (this.gone || token !== this.serial) return false;
		this.state = 'loading';
		this.render(`Preparing ${record.name}…`);
		this.player.custom_begin(this.kind, new Uint8Array(record.pack));
		const deadline = performance.now() + 120000;
		for (;;) {
			if (this.gone || token !== this.serial) return false;
			if (performance.now() > deadline) throw new Error(`${capital(this.kind)} GPU setup took too long.`);
			if (this.player.custom_step(this.kind, 6) === 2) break;
			await pause();
		}
		this.state = 'active';
		this.error = '';
		this.activate(record, JSON.parse(this.player.custom_report(this.kind)));
		this.render();
		return true;
	}

	failed(error, token) {
		if (this.gone || token !== this.serial) return;
		this.player.custom_cancel(this.kind);
		this.state = this.active ? 'active' : 'error';
		this.error = String(error.message || error);
		this.render();
	}

	async upload(file) {
		const token = ++this.serial;
		this.conversion?.abort();
		const controller = new AbortController();
		this.conversion = controller;
		this.player.custom_cancel(this.kind);
		this.state = 'converting';
		this.error = '';
		this.render(`Converting ${file.name}…`);
		try {
			if (file.size > MAX_BYTES) throw new Error(`${capital(this.kind)} file exceeds 64 MiB.`);
			const bytes = await file.arrayBuffer();
			const record = {name: file.name, pack: await convert(this.kind, bytes.slice(0), controller.signal)};
			if (!(await this.install(record, token))) return;
			selections[this.kind] = Promise.resolve(record);
			this.quiet = true;
			try {
				this.settings.set(this.spec.url, '');
				this.settings.set(this.spec.enabled, true);
			} finally {
				this.quiet = false;
			}
			this.render();
			try {
				await database(this.kind, {name: file.name, bytes});
			} catch {
				this.render(`Using ${record.name}. Browser storage is unavailable; upload it again after reloading.`);
			}
			if (!this.gone && token === this.serial) window.dispatchEvent(new Event(`replayx-custom-${this.kind}`));
		} catch (error) {
			this.failed(error, token);
		}
	}

	async restore() {
		if (this.gone) return;
		this.desired = this.intent();
		const token = ++this.serial;
		this.conversion?.abort();
		this.player.custom_cancel(this.kind);
		if (!this.settings.get(this.spec.enabled)) {
			this.player.custom_clear(this.kind);
			this.state = 'default';
			this.error = '';
			this.activate(null);
			this.render();
			return;
		}
		this.state = 'loading';
		this.error = '';
		this.render(`Loading custom ${this.spec.many}…`);
		try {
			const source = this.settings.get(this.spec.url);
			const record = source ? await fromUrl(this.kind, source) : await saved(this.kind);
			if (!record) throw new Error(`Upload a ${this.spec.files} file to choose your custom ${this.spec.many}.`);
			if (this.gone || token !== this.serial) return;
			if (this.active === record) {
				this.state = 'active';
				this.render();
				return;
			}
			await this.install(record, token);
		} catch (error) {
			this.failed(error, token);
		}
	}

	snapshot() {
		const info = this.model();
		return {
			status: this.state,
			name: info?.name || this.active?.name || null,
			author: info?.author || null,
			url: this.settings.get(this.spec.url) || null,
			error: this.error || null
		};
	}

	dispose() {
		this.gone = true;
		this.serial++;
		this.conversion?.abort();
		window.removeEventListener(`replayx-custom-${this.kind}`, this.changed);
	}
}

// {saber, note, wall}: a CustomModel of each kind on the player.
export function customModels(player, settings, options) {
	return Object.fromEntries(Object.keys(KINDS).map((kind) => [kind, new CustomModel(kind, player, settings, options)]));
}
