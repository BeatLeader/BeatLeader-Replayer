// The public browser control API for a framed page: commands are accepted from the parent window of any origin, and
// from the page itself. Other windows (openers, siblings) are ignored: a top-level page has first-party storage.
import {defaults} from './settings.js';
import {validateCompositor} from './compositor-protocol.js';

export const EMBED_VERSION = 1;
const commands = new Set(['ping', 'configure', 'config-url', 'load', 'settings', 'transport', 'get-state', 'go-live', 'stop']);
const object = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const own = (value, key) => Object.prototype.hasOwnProperty.call(value, key);

export function validateSettings(values) {
	if (!object(values)) throw new Error('settings must be an object');
	const known = defaults();
	const out = {};
	for (const [key, value] of Object.entries(values)) {
		if (!own(known, key)) throw new Error(`unknown setting ${key}`);
		const base = known[key];
		if (typeof base === 'boolean' && typeof value !== 'boolean') throw new Error(`${key} must be a boolean`);
		if (typeof base === 'number' && (typeof value !== 'number' || !Number.isFinite(value))) throw new Error(`${key} must be a finite number`);
		if (typeof base === 'string' && !['string', 'number'].includes(typeof value)) throw new Error(`${key} must be a string or number`);
		if (Array.isArray(base) && !Array.isArray(value)) throw new Error(`${key} must be an array`);
		if (object(base) && !object(value)) throw new Error(`${key} must be an object`);
		if (value !== null && typeof value === 'object') JSON.stringify(value); // refuse cyclic values
		out[key] = value;
	}
	if (own(out, 'lightshowMode') && !['full', 'full-lightshow'].includes(out.lightshowMode)) throw new Error('lightshowMode must be full or full-lightshow');
	if (own(out, 'fpsLimit') && (out.fpsLimit < 0 || out.fpsLimit > 240)) throw new Error('fpsLimit must be 0..240');
	if (own(out, 'pixelRatio') && !(Number(out.pixelRatio) > 0 && Number(out.pixelRatio) <= 4)) throw new Error('pixelRatio must be greater than 0 and at most 4');
	return out;
}

export function validateTransport(value) {
	if (!object(value)) throw new Error('transport must be an object');
	const out = {};
	for (const key of Object.keys(value)) if (!['playing', 'time', 'rate', 'volume', 'hitsoundVolume'].includes(key)) throw new Error(`unknown transport field ${key}`);
	if (own(value, 'playing')) {
		if (typeof value.playing !== 'boolean') throw new Error('playing must be a boolean');
		out.playing = value.playing;
	}
	for (const [key, min, max] of [['time', 0, 86400], ['rate', 0.01, 2], ['volume', 0, 1], ['hitsoundVolume', 0, 1]]) {
		if (!own(value, key)) continue;
		if (typeof value[key] !== 'number' || !Number.isFinite(value[key]) || value[key] < min || value[key] > max) throw new Error(`${key} must be ${min}..${max}`);
		out[key] = value[key];
	}
	return out;
}

function urlAt(value, base) {
	if (typeof value !== 'string' || !value.trim()) throw new Error('source URL must be a nonempty string');
	const url = new URL(value, base);
	if (!['http:', 'https:', 'blob:'].includes(url.protocol)) throw new Error('source URL must use http:, https: or blob:');
	return url.href;
}

export function validateSource(value, base) {
	if (value === null) return null;
	if (!object(value)) throw new Error('source must be an object or null');
	const out = {...value};
	const requireText = key => {
		if (typeof out[key] !== 'string' || !out[key].trim()) throw new Error(`${out.kind}.${key} must be a nonempty string`);
	};
	switch (out.kind) {
		case 'tarf': out.path = urlAt(out.path, base); if (out.map) out.map = urlAt(out.map, base); break;
		case 'link': out.link = urlAt(out.link, base); break;
		case 'files': out.map = urlAt(out.map, base); out.bsor = urlAt(out.bsor, base); break;
		case 'score': requireText('scoreId'); break;
		case 'playlist': requireText('playlist'); break;
		case 'live': requireText('playerId'); break;
		case 'taLive':
			requireText('playerId');
			if (out.socket) {
				const url = new URL(out.socket, base);
				if (!['ws:', 'wss:'].includes(url.protocol)) throw new Error('TA socket must use ws: or wss:');
				out.socket = url.href;
			}
			if (out.delay !== undefined && !(Number.isFinite(out.delay) && out.delay >= 0.1 && out.delay <= 30)) throw new Error('TA delay must be 0.1..30 seconds');
			break;
		case 'preview': {
			if (!object(out.source)) throw new Error('preview.source must be an object');
			if (Object.keys(out.source).length !== 1 || !['key', 'hash', 'zip', 'leaderboard'].some(k => own(out.source, k))) throw new Error('preview.source needs exactly one key, hash, zip or leaderboard');
			if (own(out, 'replay') && out.replay !== 'beatleader') throw new Error('preview.replay must be beatleader');
			out.source = {...out.source};
			for (const [key, value] of Object.entries(out.source)) if (typeof value !== 'string' || !value.trim()) throw new Error(`preview.source.${key} must be a nonempty string`);
			if (out.source.zip) out.source.zip = urlAt(out.source.zip, base);
			break;
		}
		default: throw new Error(`unknown source kind ${out.kind}`);
	}
	return out;
}

export function validateConfig(value, base) {
	if (!object(value)) throw new Error('configuration must be an object');
	if (value.version !== undefined && value.version !== EMBED_VERSION) throw new Error('unsupported configuration version');
	for (const key of Object.keys(value)) if (!['version', 'settings', 'source', 'transport', 'view', 'showcase', 'compositor'].includes(key)) throw new Error(`unknown configuration field ${key}`);
	const out = {version: EMBED_VERSION};
	if (own(value, 'compositor')) out.compositor = validateCompositor(value.compositor, base);
	if (own(value, 'settings')) out.settings = validateSettings(value.settings);
	if (own(value, 'source')) out.source = validateSource(value.source, base);
	if (own(value, 'transport')) out.transport = validateTransport(value.transport);
	if (own(value, 'view')) {
		if (!object(value.view)) throw new Error('view must be an object');
		for (const key of Object.keys(value.view)) if (!['zen', 'hideUI', 'camera'].includes(key)) throw new Error(`unknown view field ${key}`);
		for (const key of ['zen', 'hideUI']) if (own(value.view, key) && typeof value.view[key] !== 'boolean') throw new Error(`view.${key} must be a boolean`);
		out.view = {...value.view};
		if (own(value.view, 'camera')) {
			const c = value.view.camera;
			if (!object(c) || !['free', 'pov', 'raw'].includes(c.mode)) throw new Error('view.camera.mode must be free, pov or raw');
			for (const key of Object.keys(c)) if (!['mode', 'px', 'py', 'pz', 'rx', 'ry'].includes(key)) throw new Error(`unknown camera field ${key}`);
			for (const key of ['px', 'py', 'pz', 'rx', 'ry']) if (own(c, key) && !Number.isFinite(c[key])) throw new Error(`camera.${key} must be finite`);
		}
	}
	if (own(value, 'showcase')) {
		if (value.showcase === null) out.showcase = null;
		else {
			const s = value.showcase;
			if (!object(s) || !Array.isArray(s.maps) || !s.maps.length) throw new Error('showcase.maps must be a nonempty array');
			if (s.mode !== undefined && !['preview', 'lightshow'].includes(s.mode)) throw new Error('showcase.mode must be preview or lightshow');
			out.showcase = {...s, maps: s.maps.map(m => {
				if (!object(m)) throw new Error('showcase map must be an object');
				const source = validateSource({kind: 'preview', source: m.source, mode: m.mode, difficulty: m.difficulty, ...(own(m, 'replay') ? {replay: m.replay} : {})}, base);
				for (const [key, min] of [['start', 0], ['duration', 0.1]]) if (m[key] !== undefined && !(Number.isFinite(m[key]) && m[key] >= min)) throw new Error(`showcase map ${key} is invalid`);
				return {...m, source: source.source};
			})};
			if (s.loop !== undefined && typeof s.loop !== 'boolean') throw new Error('showcase.loop must be a boolean');
		}
	}
	if (out.source && out.showcase) throw new Error('choose source or showcase in one configuration');
	return out;
}

export async function fetchConfig(path, base) {
	const url = urlAt(path, base);
	const response = await fetch(url);
	if (!response.ok) throw new Error(`configuration returned HTTP ${response.status}`);
	return validateConfig(await response.json(), response.url || url);
}

let startup = null;

// boot.js and main.js share the page's ?config= request.
export function startupConfig(path, base) {
	startup ??= fetchConfig(path, base);
	return startup;
}

export class EmbedControl {
	constructor(actions, host = window) {
		this.actions = actions;
		this.host = host;
		this.queue = Promise.resolve()
			.then(() => actions.initialConfig && actions.configure(actions.initialConfig))
			.catch(error => this.emit({type: 'replayx:error', error: `configuration: ${error.message || error}`}));
		this.onMessage = event => {
			const m = event.data;
			if (!object(m) || typeof m.type !== 'string' || !m.type.startsWith('replayx:')) return;
			const command = m.type.slice(8);
			if (!commands.has(command) || !this.accepts(event)) return;
			this.queue = this.queue.then(async () => {
				try {
					if (m.version !== EMBED_VERSION) throw new Error('unsupported message version');
					const result = await this.command(command, m, this.host.location.href);
					this.reply(event.source, {type: 'replayx:result', requestId: m.requestId ?? null, command, ok: true, state: this.actions.state(), ...result});
				} catch (error) {
					this.reply(event.source, {type: 'replayx:result', requestId: m.requestId ?? null, command, ok: false, error: String(error.message || error)});
				}
			});
		};
		host.addEventListener('message', this.onMessage);
		this.queue.then(() => this.ready());
	}

	accepts(event) {
		return event.source === this.host || (this.host.parent !== this.host && event.source === this.host.parent);
	}

	reply(target, message) {
		if (target) {
			try { target.postMessage({version: EMBED_VERSION, ...message}, '*'); } catch (e) {}
		}
	}

	emit(message) {
		if (this.host.parent !== this.host) this.reply(this.host.parent, message);
	}

	ready() {
		this.emit({type: 'replayx:ready', commands: [...commands], settings: defaults(), features: this.actions.features || []});
	}

	async configUrl(path, base = this.host.location.href) {
		const config = await fetchConfig(path, base);
		await this.actions.configure(config);
		return config;
	}

	async command(command, message, base) {
		if (command === 'ping') this.ready();
		else if (command === 'configure') await this.actions.configure(validateConfig(message.config, base));
		else if (command === 'config-url') await this.configUrl(message.url, base);
		else if (command === 'load') await this.actions.configure(validateConfig({source: message.source}, base));
		else if (command === 'settings') {
			if (own(message, 'playerId')) {
				this.requirePlayer(message.playerId);
				await this.actions.playerSettings(message.playerId, validateSettings(message.settings));
			} else await this.actions.configure(validateConfig({settings: message.settings}, base));
		}
		else if (command === 'transport') await this.actions.transport(validateTransport(message.transport));
		else if (command === 'go-live') this.actions.goLive();
		else if (command === 'stop') this.actions.stop();
		if (command === 'get-state') {
			if (own(message, 'playerId')) this.requirePlayer(message.playerId);
			return {settings: this.actions.settings(message.playerId), ...(own(message, 'playerId') ? {playerId: message.playerId} : {})};
		}
	}

	requirePlayer(id) {
		if (typeof id !== 'string' || !id.trim() || id.length > 128) throw new Error('playerId must be a nonempty compositor player ID, at most 128 characters');
		if (!this.actions.playerSettings) throw new Error('playerId is only supported by the compositor');
	}

	dispose() {
		this.host.removeEventListener('message', this.onMessage);
	}
}
