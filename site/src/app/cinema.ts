// Cinema / BeatSaberTheater videos. The mod (github.com/BeatSaberTheater/BeatSaberTheater, GPL-3.0, the successor of
// Kevga/BeatSaberCinema) plays a video, usually a YouTube one, synced to the song on a screen in the environment; the map
// ships its config as cinema-video.json (or theater-video.json). Its rules are crates/bsr-shell-play's cinema in the
// engine package (the config, the scene, the screen, the sources and the video's sync); here the page's side: the
// <video> elements, the downloads, the frame copies, the panel's offset and status and the scene's notice (their views
// drawn by the panel island's CinemaOffset and the stage's CinemaLayer).
// The video is always muted (the mod mutes it in gameplay). The engine draws every screen (bsr_engine::cinema) from the
// frames copyFrame puts into its video texture; Chroma's copies of the screen show the same frame (a global texture).
// Debug params: ?cinemaVideo=<url> plays a test file; ?cinemaYt=<videoId> replaces the map's YouTube id;
// ?cinemaProxy=<base URL> another proxy (base + id).
import {asIs, readMapFile, type MapFiles, type Reactive} from './customlevels.ts';
import {zipEntry} from './loader.ts';
import {net} from './net.ts';
import {CinemaStill, CinemaSync, cinema_color_correction, cinema_config, cinema_scene, cinema_screen, cinema_sources, cinema_user_offset} from './pkg/bsr_web.js';

const CONFIG_NAMES = ['cinema-video.json', 'theater-video.json'];
const SETTING_KEYS = ['cinemaVideos', 'cinemaQuality', 'cinemaOverrideEnvironment', 'cinemaEnvironmentOverrides', 'cinemaCurvedScreen', 'cinemaTransparency', 'cinemaCornerRoundness', 'cinemaOffsets'];
const CAPABILITY_ZIP_MAX = 64 << 20;
// a failing video is tried again once per page load
const RETRY_MS = 1500;
const retried = new Set<string>();

// the config's numbers as the mod reads them
const num = (value: unknown, fallback: number) => (typeof value === 'number' && isFinite(value) ? value : fallback);

// The engine's player as Cinema drives it.
export interface CinemaPlayer {
	map_cinema_capability(): string;
	map_extra_file(name: string): Uint8Array | undefined;
	set_cinema_env(json: string): void;
	set_cinema_screen(json: string): void;
	set_cinema_video_ready(ready: boolean): void;
	set_cinema_still(source: ImageBitmap | null, width: number, height: number): string | undefined;
	set_cinema_still_shown(on: boolean): void;
	set_cinema_brightness(brightness: number): void;
	cinema_still_ready(): boolean;
	cinema_video_texture(width: number, height: number): GPUTexture | null | undefined;
	cinema_gpu_device(): GPUDevice;
}

export interface CinemaSettings {
	get(key: string): unknown;
	num(key: string): number;
	set(key: string, value: unknown): void;
	onChange(listener: (settings: unknown, key: string | null) => void): void;
}

// main.ts's load record
export interface CinemaLoad {
	loader: {localFiles?: MapFiles | null; folderUrl?: string | null; coverZips?: string[] | null};
	scene?: string;
	replayInfo?: {hash?: string} | null;
}

export interface CinemaHooks {
	// plays the replay in that scene's pack (null: the map's); false when the viewer's own environment wins
	environment(scene: string | null): boolean;
	loadedScene(): string | null;
	// the Cinema tab shows
	cinemaMap(on: boolean): void;
	// the Cinema tab's status line
	status(text: string): void;
}

// The Cinema tab's video offset.
export interface CinemaView {
	offset: string;
}

// The scene's layer: the hidden holder of the video elements (they stop presenting frames when detached) and the notice
// of a video that cannot play.
export interface CinemaLayer {
	holder: HTMLElement | null;
	notice: string | null;
}

interface Capability {
	any?: boolean;
	played?: boolean;
}

type Source = {kind: 'local'; names: string[]} | {kind: 'youtube'; id: string; url: string} | {kind: 'file'; url: string};

interface Still {
	image: ImageBitmap;
	aspect: number;
	warned?: boolean;
}

interface Screen {
	position: number[];
	rotation: number[];
}

interface State {
	l: CinemaLoad;
	abort: AbortController;
	phase: 'config' | 'idle' | 'playing';
	config?: Record<string, unknown>;
	configText?: string;
	configFrom?: string;
	source?: VideoSource | null;
	sync?: CinemaSync;
	scene?: string;
	placeScene?: string;
	movedEnvironment?: boolean;
	cc?: string;
	screen?: unknown;
	copied: number;
	still: Still | 'loading' | 'none' | null;
	stillAspect: number | null;
	stillCropping?: boolean;
	stillShown: boolean;
	wantFrames?: boolean;
	waiting?: boolean;
	dead?: boolean;
	retryTimer?: ReturnType<typeof setTimeout>;
	copyWarned?: boolean;
}

// The diagnostics (__bsr.cinema).
interface Diagnostics {
	state: string;
	samples: number[][];
	record?: boolean;
	copies?: number;
	failures?: number;
	config?: unknown;
	from?: string;
	scene?: string;
	source?: string;
	frames?: number[][];
	src?: VideoSource;
	still?: boolean;
	last?: Record<string, unknown>;
}

// `youtube`: the YouTube id it plays. Another origin's URL is asked for with CORS so the engine may copy its frames (a
// host without CORS fails).
class VideoSource {
	readonly kind: 'youtube' | 'file';
	readonly id: string | null;
	readonly url: string;
	revoke: boolean;
	aspect = 16 / 9;
	ready = false;
	failed: string | null = null;
	played = false;
	destroyed = false;
	// requestVideoFrameCallback's presentedFrames: copyFrame copies each new one once
	presented = 0;
	// [display time, media time] per presented frame (sync diagnostics)
	readonly frames: number[][] = [];
	readonly video: HTMLVideoElement;

	constructor(url: string, {revoke = false, youtube = null}: {revoke?: boolean; youtube?: string | null} = {}) {
		this.kind = youtube ? 'youtube' : 'file';
		this.id = youtube;
		this.url = url;
		this.revoke = revoke;
		// the media pipeline's element (the engine copies its frames), kept in the stage's hidden holder
		const v = (this.video = document.createElement('video'));
		try {
			if (!url.startsWith('blob:') && new URL(url, location.href).origin !== location.origin) v.crossOrigin = 'anonymous';
		} catch {
			// a relative test URL
		}
		v.muted = true;
		v.playsInline = true;
		v.preload = 'metadata';
		v.disablePictureInPicture = true;
		v.setAttribute('aria-hidden', 'true');
		v.style.cssText = 'display: block; width: 1px; height: 1px; pointer-events: none;';
		v.addEventListener('loadedmetadata', () => {
			if (v.videoWidth && v.videoHeight) this.aspect = v.videoWidth / v.videoHeight;
			this.ready = true;
		});
		v.addEventListener('error', () => (this.failed = `video error ${v.error ? v.error.code : ''}`.trim()));
		v.addEventListener('playing', () => (this.played = true));
		const onFrame = (now: number, meta: VideoFrameCallbackMetadata) => {
			this.presented = meta.presentedFrames || this.presented + 1;
			this.frames.push([meta.expectedDisplayTime || now, meta.mediaTime]);
			if (this.frames.length > 4000) this.frames.splice(0, 1000);
			if (!this.destroyed) v.requestVideoFrameCallback(onFrame);
		};
		if (v.requestVideoFrameCallback) v.requestVideoFrameCallback(onFrame);
		v.src = url;
	}

	get playing(): boolean {
		return !this.video.paused;
	}

	time(): number {
		return this.video.currentTime;
	}

	play() {
		if (this.video.paused) this.video.play().catch(() => {});
	}

	pause() {
		if (!this.video.paused) this.video.pause();
	}

	seek(t: number) {
		this.video.currentTime = Math.max(0, t);
	}

	rate(r: number) {
		const q = Math.min(16, Math.max(0.0625, r));
		if (Math.abs(this.video.playbackRate - q) > 1e-4) this.video.playbackRate = q;
	}

	duration(): number {
		return isFinite(this.video.duration) ? this.video.duration : 0;
	}

	// A new element of the same video; a local copy's object URL passes to it.
	reopen(): VideoSource {
		const next = new VideoSource(this.url, {revoke: this.revoke, youtube: this.id});
		this.revoke = false;
		return next;
	}

	destroy(keepUrl = false) {
		this.destroyed = true;
		this.video.pause();
		this.video.removeAttribute('src');
		this.video.load();
		this.video.remove();
		if (this.revoke && !keepUrl) URL.revokeObjectURL(this.url);
	}
}

// An importExternalTexture blit (Firefox refuses video elements and VideoFrames as copyExternalImageToTexture sources):
// the sRGB-encoded texels go into the texture's rgba8unorm view, so its rgba8unorm-srgb view samples the decoded colour.
const BLIT_WGSL = `
@group(0) @binding(0) var frame: texture_external;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
	let x = f32((i << 1u) & 2u);
	let y = f32(i & 2u);
	return vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {
	return vec4f(textureLoad(frame, vec2u(p.xy)).rgb, 1.0);
}`;

class FrameBlit {
	readonly device: GPUDevice;
	readonly #pipeline: GPURenderPipeline;
	readonly #views = new WeakMap<GPUTexture, GPUTextureView>();

	constructor(device: GPUDevice) {
		this.device = device;
		const module = device.createShaderModule({label: 'cinema frame', code: BLIT_WGSL});
		this.#pipeline = device.createRenderPipeline({label: 'cinema frame', layout: 'auto', vertex: {module, entryPoint: 'vs'}, fragment: {module, entryPoint: 'fs', targets: [{format: 'rgba8unorm'}]}, primitive: {topology: 'triangle-list'}});
	}

	draw(video: HTMLVideoElement, texture: GPUTexture) {
		const d = this.device;
		let view = this.#views.get(texture);
		if (!view) this.#views.set(texture, (view = texture.createView({format: 'rgba8unorm'})));
		const group = d.createBindGroup({layout: this.#pipeline.getBindGroupLayout(0), entries: [{binding: 0, resource: d.importExternalTexture({source: video})}]});
		const encoder = d.createCommandEncoder({label: 'cinema frame'});
		const pass = encoder.beginRenderPass({colorAttachments: [{view, loadOp: 'clear', clearValue: [0, 0, 0, 1], storeOp: 'store'}]});
		pass.setPipeline(this.#pipeline);
		pass.setBindGroup(0, group);
		pass.draw(3);
		pass.end();
		d.queue.submit([encoder.finish()]);
	}
}

// The map's own entry, a local folder's file, else (only when a difficulty names the capability) the map folder's file
// or the BeatSaver zip's entry (downloaded whole: its CDNs ignore ranges).
async function findConfig(player: CinemaPlayer, loader: CinemaLoad['loader'], capability: Capability | null, signal: AbortSignal): Promise<{name: string; bytes: Uint8Array; from: string} | null> {
	for (const name of CONFIG_NAMES) {
		const bytes = player.map_extra_file(name);
		if (bytes) return {name, bytes, from: 'map'};
	}
	if (loader.localFiles) {
		for (const name of CONFIG_NAMES) {
			const bytes = await readMapFile(loader.localFiles, name).catch(() => null);
			if (bytes) return {name, bytes, from: 'folder'};
		}
	}
	if (loader.folderUrl) {
		if (!capability || !capability.any) return null;
		for (const name of CONFIG_NAMES) {
			try {
				const r = await fetch(net(loader.folderUrl + name), {signal});
				if (r.ok) return {name, bytes: new Uint8Array(await r.arrayBuffer()), from: 'mirror'};
			} catch {
				if (signal.aborted) return null;
			}
		}
		for (const url of loader.coverZips || []) {
			try {
				const r = await fetch(net(url), {signal});
				if (!r.ok) continue;
				if (+(r.headers.get('content-length') ?? 0) > CAPABILITY_ZIP_MAX) return null;
				const buffer = await r.arrayBuffer();
				for (const name of CONFIG_NAMES) {
					const bytes = await zipEntry(buffer, name);
					if (bytes) return {name, bytes, from: 'beatsaver zip'};
				}
				return null;
			} catch {
				if (signal.aborted) return null;
			}
		}
	}
	return null;
}

// The screens' still before the first frame: oar2.jpg has the upload's own aspect (none for 16:9 videos), else
// maxresdefault / mqdefault (16:9). A missing one answers 404 with a 120 x 90 placeholder. i.ytimg.com allows CORS.
export async function thumbnailImage(id: string): Promise<Still | null> {
	const base = `https://i.ytimg.com/vi/${encodeURIComponent(id)}/`;
	for (const name of ['oar2.jpg', 'maxresdefault.jpg', 'mqdefault.jpg']) {
		try {
			const r = await fetch(base + name, {mode: 'cors'});
			if (!r.ok) continue;
			const image = await createImageBitmap(await r.blob());
			if (!(image.width > 120 && image.height > 0)) {
				if (image.close) image.close();
				continue;
			}
			return {image, aspect: name === 'oar2.jpg' ? image.width / image.height : 16 / 9};
		} catch {
			// the next name
		}
	}
	return null;
}

// Centred cover crop to `aspect` (the image itself when it already has it).
export async function coverCrop(image: ImageBitmap, aspect: number): Promise<ImageBitmap> {
	const [w, h] = [image.width, image.height];
	const a = aspect > 0 ? aspect : w / h;
	const [sw, sh] = w / h > a ? [Math.round(h * a), h] : [w, Math.round(w / a)];
	if (sw === w && sh === h) return image;
	return createImageBitmap(image, Math.floor((w - sw) / 2), Math.floor((h - sh) / 2), sw, sh);
}

// The proxy's error text for a 1-byte range GET ("ERROR: [youtube] <id>:" stripped); null when it serves the video or
// cannot be asked.
export async function proxyReason(url: string): Promise<string | null> {
	try {
		const r = await fetch(url, {headers: {Range: 'bytes=0-0'}});
		if (r.ok) return null;
		const text = (await r.text()).trim().replace(/^ERROR:\s*(\[[^\]]*\]\s*)?([^:\s]+:\s*)?/i, '');
		return (text || `HTTP ${r.status}`).slice(0, 200);
	} catch {
		return null;
	}
}

const offsetText = (ms: number) => `${ms > 0 ? '+' : ''}${Math.round(ms)} ms`;

export class Cinema {
	readonly view: CinemaView;
	readonly layer: CinemaLayer;
	readonly #player: CinemaPlayer;
	readonly #settings: CinemaSettings;
	readonly #hooks: CinemaHooks;
	readonly #params = new URLSearchParams(location.search);
	readonly #diag: Diagnostics;
	#state: State | null = null;
	#load: CinemaLoad | null = null;
	#blit: FrameBlit | null = null;
	#cinemaMap = false;
	#idleTimer: ReturnType<typeof setTimeout> | undefined;

	constructor(player: CinemaPlayer, settings: CinemaSettings, {hooks, reactive = asIs}: {hooks: CinemaHooks; reactive?: Reactive}) {
		this.#player = player;
		this.#settings = settings;
		this.#hooks = hooks;
		this.view = reactive({offset: '0 ms'});
		this.layer = reactive({holder: null, notice: null});
		const bsr = ((window as unknown as {__bsr?: Record<string, unknown>}).__bsr ??= {});
		this.#diag = bsr.cinema = {state: 'off', samples: []};
		settings.onChange((_, key) => {
			if (key !== null && !SETTING_KEYS.includes(key)) return;
			this.#showOffset();
			if (!this.#load) return;
			if (key === null || key === 'cinemaVideos' || key === 'cinemaQuality' || key === 'cinemaOverrideEnvironment' || key === 'cinemaEnvironmentOverrides') {
				if (key !== 'cinemaVideos' && key !== null) this.#close('environment setting');
				if (settings.get('cinemaVideos')) this.open(this.#load);
				else this.#close('setting off');
			} else if (this.#state && this.#state.phase === 'playing' && this.#state.config) {
				// the screen's shape; offset changes reach the sync by themselves
				this.#placeScreen(this.#state);
			}
		});
		this.#status('Off.');
	}

	// the playing video's element (diagnostics, tests)
	get video(): HTMLVideoElement | null {
		return this.#state?.source?.video ?? null;
	}

	reset() {
		this.#close('new load');
		this.#load = null;
		this.#setCinemaMap(false);
		this.#showOffset();
	}

	// A Cinema map (its settings tab shows): a difficulty names the capability or the map's own files hold a config.
	async open(l: CinemaLoad) {
		this.#load = l;
		const capability: Capability | null = JSON.parse(this.#player.map_cinema_capability() || 'null');
		this.#setCinemaMap(!!(capability && capability.any) || CONFIG_NAMES.some(n => this.#player.map_extra_file(n)));
		this.#showOffset();
		if (!this.#settings.get('cinemaVideos')) return this.#status('Off.');
		if (this.#state) return;
		const abort = new AbortController();
		const state: State = (this.#state = {l, abort, phase: 'config', copied: -1, still: null, stillAspect: null, stillShown: false});
		this.#diag.state = 'looking';
		this.#status('Looking for the video config…');
		try {
			const found = await findConfig(this.#player, l.loader, capability, abort.signal);
			if (this.#state !== state) return;
			if (!found) return this.#idle(state, 'no config', 'No video config for this map.');
			const configText = cinema_config(found.bytes);
			if (!configText) return this.#idle(state, 'unreadable config', 'The video config cannot be read.');
			this.#setCinemaMap(true);
			state.configText = configText;
			state.config = JSON.parse(configText);
			state.configFrom = `${found.from}: ${found.name}`;
			// DifficultySelected
			if (capability && capability.any && capability.played === false) return this.#idle(state, 'the played difficulty does not suggest Cinema', 'This difficulty has no video (another one of the map has).');
			const source = await this.#sourceOf(state, l);
			if (this.#state !== state) return source && source.destroy();
			if (!source && !state.config!.forceEnvironmentModifications) return this.#idle(state, 'no playable video', 'The config names no video the viewer can play.');
			state.source = source;
			this.#start(state);
			this.#status(source ? (source.kind === 'youtube' ? `YouTube video ${source.id}` : 'Video file') + ` (config: ${found.from}).` : 'Environment changes only (no video).');
		} catch (e) {
			console.warn('Cinema', e);
			if (this.#state === state) this.#idle(state, String(e), 'The video could not be set up.');
		}
	}

	#idle(state: State, why: string, text: string) {
		state.phase = 'idle';
		this.#diag.state = 'idle: ' + why;
		this.#status(text);
	}

	#status(text: string) {
		this.#hooks.status(text);
	}

	#setCinemaMap(on: boolean) {
		if (this.#cinemaMap === on) return;
		this.#cinemaMap = on;
		this.#hooks.cinemaMap(on);
	}

	#offsetKey(): string | null {
		const hash = this.#load?.replayInfo?.hash;
		return hash ? String(hash).toUpperCase() : null;
	}

	// ms, per map: the mod's Customize offset (+ starts the video earlier)
	#userOffset(): number {
		return cinema_user_offset(JSON.stringify(this.#settings.get('cinemaOffsets') ?? null), this.#offsetKey() ?? undefined);
	}

	adjustOffset(delta: number) {
		const key = this.#offsetKey();
		if (!key) return;
		const all: Record<string, unknown> = {...((this.#settings.get('cinemaOffsets') as Record<string, unknown>) || {})};
		const next = delta === 0 ? 0 : num(all[key], 0) + delta;
		if (next === 0) delete all[key];
		else all[key] = next;
		this.#settings.set('cinemaOffsets', all);
	}

	#showOffset() {
		const user = this.#userOffset();
		const config = this.#state?.config ? num(this.#state.config.offset, 0) : null;
		this.view.offset = config === null ? (user ? `${offsetText(user)} (yours)` : offsetText(0)) : user ? `${offsetText(config + user)} (map ${offsetText(config)})` : offsetText(config);
	}

	async #sourceOf(state: State, l: CinemaLoad): Promise<VideoSource | null> {
		const test = this.#params.get('cinemaVideo');
		const sources: Source[] = JSON.parse(
			cinema_sources(state.configText!, !!l.loader.localFiles, JSON.stringify(this.#settings.get('cinemaQuality') ?? null), test ? new URL(test, location.href).href : undefined, this.#params.get('cinemaYt') ?? undefined, this.#params.get('cinemaProxy') ?? undefined),
		);
		for (const source of sources) {
			if (source.kind === 'local') {
				// the viewer's downloaded copy next to the map (videoFile, else the mod's file name)
				for (const name of source.names) {
					const bytes = await readMapFile(l.loader.localFiles!, name).catch(() => null);
					if (bytes) return new VideoSource(URL.createObjectURL(new Blob([bytes as BlobPart])), {revoke: true});
				}
			} else if (source.kind === 'youtube') return new VideoSource(source.url, {youtube: source.id});
			else return new VideoSource(source.url);
		}
		return null;
	}

	#start(state: State) {
		const config = state.config!;
		const configText = state.configText!;
		state.phase = 'playing';
		const mapScene = state.l.scene || '';
		state.scene = cinema_scene(configText, mapScene, this.#settings.get('cinemaEnvironmentOverrides') !== false, this.#settings.get('cinemaOverrideEnvironment') !== false);
		// the viewer's own environment (?env=, the Environment setting) wins: the screen is placed for the drawn scene
		if (state.scene !== mapScene && this.#hooks.environment(state.scene)) {
			state.movedEnvironment = true;
			state.placeScene = state.scene;
		} else {
			state.placeScene = this.#hooks.loadedScene() || mapScene;
		}
		const mods: {defaults: boolean; environment: unknown[]; screen?: Screen} = {defaults: config.disableDefaultModifications !== true, environment: Array.isArray(config.environment) ? config.environment : []};
		if (state.source) {
			// the screen as Chroma's environment enhancement finds it (it can duplicate it and put copies on tracks): its
			// GameSceneLoaded placement, before Chroma's DelayedStart
			const placed: Screen = JSON.parse(cinema_screen(configText, state.placeScene, 16 / 9, 'null', true, true, 0));
			mods.screen = {position: placed.position, rotation: placed.rotation};
		}
		this.#player.set_cinema_env(JSON.stringify(mods));
		if (!state.source) {
			this.#diag.state = 'environment only (forceEnvironmentModifications)';
			return;
		}
		state.cc = cinema_color_correction(configText);
		state.sync = new CinemaSync(configText, state.source.kind === 'youtube', performance.now());
		this.#attach(state, state.source);
		if (state.source.kind === 'youtube') this.#loadStill(state);
		this.#showOffset();
		this.#diag.state = 'on';
		this.#diag.config = config;
		this.#diag.from = state.configFrom;
		this.#diag.scene = state.scene;
	}

	#attach(state: State, source: VideoSource) {
		this.layer.holder?.appendChild(source.video);
		state.copied = -1;
		try {
			this.#player.set_cinema_video_ready(false);
		} catch {
			// no engine texture yet
		}
		this.#diag.source = source.kind === 'youtube' ? `youtube ${source.id}` : `file ${source.url.slice(0, 80)}`;
		this.#diag.frames = source.frames;
		this.#diag.src = source;
	}

	#placeScreen(state: State) {
		const aspect = state.sync?.aspect();
		if (!aspect) return;
		const s = this.#settings;
		const screen = cinema_screen(state.configText!, state.placeScene!, aspect, state.cc ?? 'null', s.get('cinemaCurvedScreen') !== false, s.get('cinemaTransparency') !== false, Math.min(100, Math.max(0, s.num('cinemaCornerRoundness') || 0)) / 100);
		state.screen = JSON.parse(screen);
		this.#player.set_cinema_screen(screen);
	}

	#close(why: string) {
		const state = this.#state;
		this.#state = null;
		if (state) {
			state.abort.abort();
			clearTimeout(state.retryTimer);
			if (state.source) state.source.destroy();
			if (state.phase === 'playing') {
				this.#player.set_cinema_screen('');
				this.#player.set_cinema_env('');
				if (state.movedEnvironment) this.#hooks.environment(null);
			}
			if (state.still && typeof state.still === 'object') state.still.image.close?.();
			state.still = null;
		}
		this.#dropEngine();
		this.layer.notice = null;
		this.#diag.state = 'off: ' + why;
		this.#status('Off.');
		this.#showOffset();
	}

	#dropEngine() {
		try {
			this.#player.set_cinema_video_ready(false);
			this.#player.set_cinema_still(null, 0, 0);
			this.#player.set_cinema_still_shown(false);
		} catch {
			// no engine texture yet
		}
	}

	#loadStill(state: State) {
		state.still = 'loading';
		const id = state.source!.id!;
		thumbnailImage(id).then(t => {
			if (this.#state !== state) return t?.image.close?.();
			state.still = t || 'none';
			if (!t) console.info('Cinema: no thumbnail for', id);
		});
	}

	// The still cropped to the screen's aspect into the engine (copied again for another aspect or a new engine texture).
	#cropStill(state: State) {
		const still = state.still;
		const aspect = state.sync?.aspect();
		if (!still || typeof still !== 'object' || !aspect || state.stillCropping) return;
		state.stillCropping = true;
		coverCrop(still.image, aspect).then(
			bitmap => {
				state.stillCropping = false;
				if (this.#state !== state || state.still !== still) return;
				const err = this.#player.set_cinema_still(bitmap, bitmap.width, bitmap.height);
				if (bitmap !== still.image) bitmap.close();
				if (err === undefined) state.stillAspect = aspect;
				else if (err !== 'not ready' && !still.warned) {
					still.warned = true;
					console.warn('Cinema: the thumbnail copy failed', err);
				}
			},
			() => (state.stillCropping = false),
		);
	}

	// Every animation frame before Player.frame: the blit is submitted before the frame's own submit on the same GPUQueue,
	// so the frame samples it. The engine's texture and device are asked for every time (they are remade on resize / GPU
	// changes).
	beforeFrame() {
		const state = this.#state;
		if (!state || state.phase !== 'playing' || !state.source || !state.wantFrames || state.waiting || state.dead) return;
		const source = state.source;
		const v = source.video;
		if (source.failed || v.readyState < 2 || !v.videoWidth || source.presented === state.copied) return;
		this.#copyFrame(state, v);
	}

	#copyFrame(state: State, v: HTMLVideoElement) {
		try {
			const texture = this.#player.cinema_video_texture(v.videoWidth, v.videoHeight);
			if (!texture) return;
			const device = this.#player.cinema_gpu_device();
			if (!this.#blit || this.#blit.device !== device) this.#blit = new FrameBlit(device);
			this.#blit.draw(v, texture);
			state.copied = state.source!.presented;
			this.#player.set_cinema_video_ready(true);
			this.#diag.copies = (this.#diag.copies || 0) + 1;
		} catch (e) {
			if (!state.copyWarned) {
				state.copyWarned = true;
				console.warn('Cinema: the video frame copy failed', e);
			}
		}
	}

	// A media error carries no status, so the proxy is asked why. Its refusal ends the video; anything else is tried again
	// once per page load. A video that cannot play ends as the mod's without its download (PlaybackManager): no screen,
	// and the environment modifications only with forceEnvironmentModifications.
	async #sourceFailed(state: State, why: string) {
		const source = state.source!;
		state.waiting = true;
		this.#diag.failures = (this.#diag.failures || 0) + 1;
		source.destroy(true);
		state.copied = -1;
		try {
			this.#player.set_cinema_video_ready(false);
		} catch {
			// no engine texture yet
		}
		const reason = source.kind === 'youtube' ? await proxyReason(source.url) : null;
		if (this.#state !== state) return;
		const key = source.id || source.url;
		const again = !reason && !retried.has(key);
		const name = source.id ? `YouTube video ${source.id}` : `video ${source.url.slice(0, 120)}`;
		console.warn(`Cinema: the ${name} did not load (${reason || why})${again ? '; trying once more' : ''}`);
		if (again) {
			retried.add(key);
			this.#status(`The ${name} stopped (${why}): trying once more.`);
			state.retryTimer = setTimeout(() => {
				if (this.#state !== state) return;
				state.source = source.reopen();
				state.waiting = false;
				this.#attach(state, state.source);
				state.sync!.reopened();
			}, RETRY_MS);
			return;
		}
		if (source.revoke) URL.revokeObjectURL(source.url);
		state.dead = true;
		state.waiting = false;
		this.#diag.state = `video failed: ${reason || why}`;
		this.#player.set_cinema_screen('');
		this.#player.set_cinema_brightness(0);
		this.#player.set_cinema_still_shown(false);
		if (!state.config!.forceEnvironmentModifications) {
			this.#player.set_cinema_env('');
			if (state.movedEnvironment) this.#hooks.environment(null);
			state.movedEnvironment = false;
		}
		this.#status(`The ${name} cannot play: ${reason || why}.`);
		this.layer.notice = `Cinema video unavailable: ${reason || 'the video could not be played'}`;
	}

	// Every animation frame after Player.frame.
	frame(t: number, playing: boolean, speed: number) {
		const state = this.#state;
		if (!state || state.phase !== 'playing' || !state.source) return;
		if (state.source.failed && !state.dead && !state.waiting) this.#sourceFailed(state, state.source.failed);
		if (state.dead) return;
		const source = state.source;
		const sync = state.sync!;
		const broken = !!state.waiting;
		const now = performance.now();
		// no frame for 500 ms (a hidden tab, the overlay closed by its host): the video pauses; the next sync resumes it
		clearTimeout(this.#idleTimer);
		this.#idleTimer = setTimeout(() => {
			if (this.#state === state && state.source) state.source.pause();
		}, 500);
		const still = state.still;
		const stillKind = still === null ? CinemaStill.Off : still === 'loading' ? CinemaStill.Loading : still === 'none' ? CinemaStill.Missing : CinemaStill.Image;
		const v = source.video;
		const duration = sync.duration(source.duration(), broken);
		const out: {placed: number | null; wantFrames: boolean; wantStill: boolean; stillShown: boolean; brightness: number; target: number; acts: [string, number | null][]} = JSON.parse(
			sync.frame(
				t,
				playing,
				speed,
				now,
				broken,
				!broken && source.ready ? source.aspect : undefined,
				stillKind,
				typeof still === 'object' && still ? still.aspect : 0,
				state.stillAspect ?? undefined,
				this.#player.cinema_still_ready(),
				state.copied >= 0,
				duration,
				this.#userOffset(),
				source.ready,
				source.playing,
				v.seeking,
				v.ended,
				v.readyState >= 3,
				v.preload === 'auto',
				source.time(),
			),
		);
		if (out.placed !== null) this.#placeScreen(state);
		state.wantFrames = out.wantFrames;
		if (out.wantStill && !out.stillShown) this.#cropStill(state);
		if (out.stillShown !== state.stillShown) {
			state.stillShown = out.stillShown;
			this.#player.set_cinema_still_shown(out.stillShown);
		}
		this.#player.set_cinema_brightness(out.brightness);
		if (!broken)
			for (const [act, value] of out.acts) {
				if (act === 'preloadAuto') v.preload = 'auto';
				else if (act === 'play') source.play();
				else if (act === 'pause') source.pause();
				else if (act === 'seek') source.seek(value!);
				else if (act === 'rate') source.rate(value!);
			}
		// diagnostics while the screen is due
		if (!broken && source.ready && out.wantFrames) {
			const error = source.time() - out.target;
			this.#diag.last = {t, target: out.target, video: source.time(), error, playing, rate: v.playbackRate, still: out.stillShown, copied: state.copied};
			if (this.#diag.record) this.#diag.samples.push([now, t, out.target, source.time(), playing ? 1 : 0]);
		}
		this.#diag.still = out.stillShown;
	}
}
