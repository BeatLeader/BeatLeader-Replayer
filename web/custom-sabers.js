// A local selection is shared by the main view and compositor players. The uploaded file lives in IndexedDB, never in
// the JSON settings, and is converted again on each load. GPU installation is sliced and keeps the previous model until
// the replacement works.
const MAX_BYTES = 64 * 1024 * 1024;
let selection;
const remote = new Map();
const pause = () => new Promise((resolve) => setTimeout(resolve, 0));

async function database(write) {
	return new Promise((resolve, reject) => {
		const open = indexedDB.open('replayx-custom-sabers', 1);
		open.onupgradeneeded = () => open.result.createObjectStore('selection');
		open.onerror = () => reject(open.error);
		open.onsuccess = () => {
			const db = open.result;
			const tx = db.transaction('selection', write ? 'readwrite' : 'readonly');
			const store = tx.objectStore('selection');
			const request = write ? store.put(write, 'current') : store.get('current');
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

function convert(bytes, signal) {
	if (signal?.aborted) return Promise.reject(new Error('Saber conversion cancelled.'));
	if (!bytes.byteLength || bytes.byteLength > MAX_BYTES) return Promise.reject(new Error('Choose a nonempty saber file up to 64 MiB.'));
	return new Promise((resolve, reject) => {
		const worker = new Worker(new URL('./saber-worker.js', import.meta.url), {type: 'module'});
		const finish = (error, pack) => {
			clearTimeout(timer);
			worker.terminate();
			signal?.removeEventListener('abort', abort);
			if (error) reject(new Error(error));
			else resolve(pack);
		};
		const abort = () => finish('Saber conversion cancelled.');
		signal?.addEventListener('abort', abort, {once: true});
		const timer = setTimeout(() => finish('Saber conversion took too long. The previous selection is still available.'), 90000);
		worker.onerror = (event) => finish(event.message || 'Saber converter failed.');
		worker.onmessage = ({data}) => finish(data.error, data.pack);
		worker.postMessage(bytes, [bytes]);
	});
}

function saved() {
	if (!selection) {
		const pending = database()
			.catch(() => null)
			.then(async (stored) => stored && {name: stored.name, pack: await convert(stored.bytes.slice(0))});
		pending.catch(() => selection === pending && (selection = null));
		selection = pending;
	}
	return selection;
}

async function fromUrl(source) {
	const url = new URL(source, location.href);
	if (!['http:', 'https:', 'blob:'].includes(url.protocol)) throw new Error('Saber URL must use HTTP, HTTPS or blob.');
	if (!remote.has(url.href))
		remote.set(
			url.href,
			(async () => {
				const response = await fetch(url, {signal: AbortSignal.timeout(60000)});
				if (!response.ok) throw new Error(`Saber download: HTTP ${response.status}`);
				if (Number(response.headers.get('content-length')) > MAX_BYTES) throw new Error('Saber file exceeds 64 MiB.');
				const bytes = await response.arrayBuffer();
				return {name: decodeURIComponent(url.pathname.split('/').pop()) || 'Custom saber', pack: await convert(bytes)};
			})().catch((error) => {
				remote.delete(url.href);
				throw error;
			})
		);
	return remote.get(url.href);
}

export class CustomSabers {
	constructor(player, settings, {headless = false, onActiveChange = () => {}} = {}) {
		this.player = player;
		this.settings = settings;
		this.onActiveChange = onActiveChange;
		this.serial = 0;
		this.gone = false;
		this.active = null;
		this.state = 'default';
		this.error = '';
		this.root = headless ? null : document.getElementById('customSabers');
		this.file = this.root?.querySelector('input[type=file]');
		this.status = this.root?.querySelector('[role=status]');
		this.check = this.root?.querySelector('input[type=checkbox]');
		this.file?.addEventListener('change', () => {
			const file = this.file.files[0];
			this.file.value = '';
			if (file) this.upload(file);
		});
		this.root?.querySelector('button').addEventListener('click', () => this.file.click());
		this.check?.addEventListener('change', () => settings.set('customSaberEnabled', this.check.checked));
		this.changed = () => this.restore();
		window.addEventListener('replayx-saber-selection', this.changed);
		settings.onChange((_, key) => {
			if (!this.quiet && (key === null || key === 'customSaberEnabled' || key === 'customSaberUrl') && this.desired !== this.intent())
				this.restore();
		});
		this.restore();
	}

	intent() {
		return JSON.stringify([!!this.settings.get('customSaberEnabled'), this.settings.get('customSaberUrl')]);
	}

	activate(record) {
		if (this.active === record) return;
		this.active = record;
		this.onActiveChange();
	}

	render(text = '') {
		if (this.check) this.check.checked = !!this.settings.get('customSaberEnabled');
		if (this.status) {
			const info = this.active && this.report?.saber;
			const chosen = this.active
				? `Using ${info?.name || this.active.name}${info?.author ? ` by ${info.author}` : ''}.`
				: 'Using the default sabers.';
			this.status.textContent = text || this.error || chosen;
			this.status.dataset.error = this.error ? 'true' : 'false';
		}
	}

	async install(record, token) {
		if (this.gone || token !== this.serial) return false;
		this.state = 'loading';
		this.render(`Preparing ${record.name}…`);
		this.player.saber_begin(new Uint8Array(record.pack));
		const deadline = performance.now() + 120000;
		for (;;) {
			if (this.gone || token !== this.serial) return false;
			if (performance.now() > deadline) throw new Error('Saber GPU setup took too long.');
			if (this.player.saber_step(6) === 2) break;
			await pause();
		}
		this.activate(record);
		this.report = JSON.parse(this.player.saber_report());
		this.state = 'active';
		this.error = '';
		const info = this.report.saber;
		this.render(
			`Using ${info.name || record.name}${info.author ? ` by ${info.author}` : ''}${this.report.stats.programs_failed ? ' (some effects could not be translated)' : ''}.`
		);
		return true;
	}

	failed(error, token) {
		if (this.gone || token !== this.serial) return;
		this.player.saber_cancel();
		this.state = this.active ? 'active' : 'error';
		this.error = String(error.message || error);
		this.render();
	}

	async upload(file) {
		const token = ++this.serial;
		this.conversion?.abort();
		const controller = new AbortController();
		this.conversion = controller;
		this.player.saber_cancel();
		this.state = 'converting';
		this.error = '';
		this.render(`Converting ${file.name}…`);
		try {
			if (file.size > MAX_BYTES) throw new Error('Saber file exceeds 64 MiB.');
			const bytes = await file.arrayBuffer();
			const record = {name: file.name, pack: await convert(bytes.slice(0), controller.signal)};
			if (!(await this.install(record, token))) return;
			selection = Promise.resolve(record);
			this.quiet = true;
			try {
				this.settings.set('customSaberUrl', '');
				this.settings.set('customSaberEnabled', true);
			} finally {
				this.quiet = false;
			}
			this.render();
			try {
				await database({name: file.name, bytes});
			} catch {
				this.render(`Using ${record.name}. Browser storage is unavailable; upload it again after reloading.`);
			}
			if (!this.gone && token === this.serial) window.dispatchEvent(new Event('replayx-saber-selection'));
		} catch (error) {
			this.failed(error, token);
		}
	}

	async restore() {
		if (this.gone) return;
		this.desired = this.intent();
		const token = ++this.serial;
		this.conversion?.abort();
		this.player.saber_cancel();
		if (!this.settings.get('customSaberEnabled')) {
			this.player.saber_clear();
			this.activate(null);
			this.state = 'default';
			this.error = '';
			this.render();
			return;
		}
		this.state = 'loading';
		this.error = '';
		this.render('Loading custom sabers…');
		try {
			const source = this.settings.get('customSaberUrl');
			const record = source ? await fromUrl(source) : await saved();
			if (!record) throw new Error('Upload a .saber, .whacker or .qsaber file to choose your custom sabers.');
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
		const info = this.active && this.report?.saber;
		return {
			status: this.state,
			name: info?.name || this.active?.name || null,
			author: info?.author || null,
			url: this.settings.get('customSaberUrl') || null,
			error: this.error || null
		};
	}

	dispose() {
		this.gone = true;
		this.serial++;
		this.conversion?.abort();
		window.removeEventListener('replayx-saber-selection', this.changed);
	}
}
