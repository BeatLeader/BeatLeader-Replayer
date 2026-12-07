// Vivify: a map's own prefabs, materials, Animators and post effects, only for a difficulty that requires it. The
// Windows bundle is converted in vivify-worker.ts (the Android bundle's GLSL stands in where a DXBC program fails to
// translate), then uploaded into the player in slices between tasks. The replay starts once this is done or failed.
import {fetchOk, net, vivifyMirrorBundle, vivifyRepoBundle} from './net.ts';
import {readMapFile} from './customlevels.ts';
import {yieldTask, zipEntry, type Loader} from './loader.ts';
import {vivify_content_fits, vivify_text_drawn, type Player} from './pkg/bsr_web.js';
import type {VivifyAnswer, VivifyRequest} from './vivify-worker.ts';

const WINDOWS = 'bundleWindows2021.vivify';
const ANDROID = 'bundleAndroid2021.vivify';
// main-thread budget of one Player.vivify_step call (ms)
const STEP_MS = 8;

// Player.vivify_request's answer, as far as the page reads it
interface ConversionRequest {
	prefabs: unknown[];
	materials: unknown[];
	windows_crc: number | null;
	android_crc: number | null;
	game_version?: string | null;
	[key: string]: unknown;
}

type Converted = Extract<VivifyAnswer, {pack: ArrayBuffer}>;

// What a conversion holds that another replay may draw differently: whether it draws text for its replay's game
// version, whether its prefabs have any
export interface VivifyContent {
	textDrawn: boolean;
	hasText: boolean;
}

// The load a map's Vivify content is for: its loader, its replay's info; the page's status line (`message`) and the
// map's BeatSaver zip once one bundle needed it (`vivifyZip`).
export interface VivifyLoad {
	loader: Loader;
	replayInfo?: {gameVersion?: string} | null;
	message?: string;
	vivifyZip?: Promise<ArrayBuffer | null>;
}

interface VideoStats {
	path: 'video' | 'external' | 'bitmap';
	frames: number;
	copies: number;
	copyMs: number;
	maxCopyMs: number;
	bitmaps: number;
	bitmapCallMs: number;
	maxBitmapCallMs: number;
	bitmapWaitMs: number;
	error: string | null;
	perTick?: boolean;
}

// A load's diagnostics (window.__bsr.vivify)
export interface VivifyInfo {
	at: number;
	steps: Record<string, number>;
	request?: {prefabs: number; materials: number; windowsCrc: number | null; androidCrc: number | null; inMap: unknown; gameVersion: string | null};
	from?: Record<string, string>;
	bytes?: {windows: number; android: number};
	androidWanted?: number;
	worker?: {initMs: number; convertMs: number; finishMs: number; packBytes: number};
	beginMs?: number;
	slices?: number;
	maxSliceMs?: number;
	report?: unknown;
	totalMs?: number;
	content?: VivifyContent;
	error?: string;
	keptAt?: number;
	copyMs?: Record<string, number>;
	video?: VideoStats;
}

// A clip's video element and what of it each texture holds
interface Clip {
	el: HTMLVideoElement;
	url: string;
	last: {now: number; time: number} | null;
	frame: number;
	copied: Map<number, number>;
	bitmap: ImageBitmap | null;
	bitmapFrame: number;
	pending: boolean;
	closed: boolean;
	perTick: boolean;
	cbAt: number | null;
}

// One worker per conversion: wasm memory never shrinks, so the decoded bundles (~100 MB for larger maps) go with the
// worker. `android(n)`: the Android bundle or null, asked for when n passes wait for its GLSL.
function convertInWorker(windows: Uint8Array, request: ConversionRequest, android: (wanted: number) => Promise<Uint8Array | null>): Promise<Converted> {
	return new Promise((resolve, reject) => {
		const worker = new Worker(new URL('./vivify-worker.ts', import.meta.url), {type: 'module'});
		const post = (message: VivifyRequest, transfer: Transferable[]) => worker.postMessage(message, transfer);
		worker.onmessage = async (e: MessageEvent<VivifyAnswer>) => {
			const d = e.data;
			if ('androidWanted' in d) {
				let bytes: Uint8Array | null = null;
				try {
					bytes = await android(d.androidWanted);
				} catch {}
				post({id: 1, android: bytes ? (bytes.buffer as ArrayBuffer) : null}, bytes ? [bytes.buffer] : []);
				return;
			}
			worker.terminate();
			if ('error' in d) reject(new Error(d.error));
			else resolve(d);
		};
		worker.onerror = e => {
			worker.terminate();
			reject(new Error(e.message || 'Vivify worker failed'));
		};
		post({id: 1, windows: windows.buffer as ArrayBuffer, request: JSON.stringify(request)}, [windows.buffer]);
	});
}

export class Vivify {
	scheduleFrame: (tick: () => void) => unknown;
	player: Player;
	mark: (name: string, at?: number) => void;
	// the last load's diagnostics
	info: VivifyInfo | null = null;
	// the loaded content's {textDrawn, hasText}
	content: VivifyContent | null = null;

	// `scheduleFrame`: the next video tick (requestAnimationFrame by default)
	constructor(player: Player, {mark, scheduleFrame = tick => requestAnimationFrame(tick)}: {mark: (name: string, at?: number) => void; scheduleFrame?: (tick: () => void) => unknown}) {
		this.scheduleFrame = scheduleFrame;
		this.player = player;
		this.mark = mark;
	}

	// The content kept from a switch serves load `l`.
	fits(l: Pick<VivifyLoad, 'replayInfo'>): boolean {
		const content = this.content;
		return !!content && vivify_content_fits(content.textDrawn, content.hasText, (l.replayInfo && l.replayInfo.gameVersion) || null);
	}

	// The kept content plays on for load `l`: its videos follow `l`.
	kept(l: VivifyLoad, isCurrent: () => boolean) {
		if (this.info) this.info.keptAt = Math.round(performance.now());
		this.playVideos(isCurrent);
	}

	// Resolves when the content draws, when the difficulty has none, or after a failure (logged; the replay then plays
	// without it).
	async open(l: VivifyLoad, isCurrent: () => boolean): Promise<void> {
		const text = this.player.vivify_request();
		if (text === 'null') return;
		this.content = null;
		const t0 = performance.now();
		const info: VivifyInfo = (this.info = {at: Math.round(t0), steps: {}});
		const lap = (name: string, since: number) => (info.steps[name] = Math.round(performance.now() - since));
		const {request, bundles}: {request: ConversionRequest; bundles: unknown} = JSON.parse(text);
		// the game's version-dependent behaviours (no TextMeshPro text from 1.42.1)
		request.game_version = (l.replayInfo && l.replayInfo.gameVersion) || null;
		info.request = {prefabs: request.prefabs.length, materials: request.materials.length, windowsCrc: request.windows_crc, androidCrc: request.android_crc, inMap: bundles, gameVersion: request.game_version};
		l.message = 'Vivify…';
		try {
			// a streamed zip may bring the bundles after the played difficulty
			await l.loader.mapComplete;
			if (!isCurrent()) return;
			const t1 = performance.now();
			const from: Record<string, string> = (info.from = {});
			const windows = await this.bundle(l, WINDOWS, request.windows_crc, from, null);
			lap('bundles', t1);
			if (!isCurrent()) return;
			if (!windows) throw new Error(`no ${WINDOWS} (map files, mirror, repository by CRC ${request.windows_crc})`);
			const sizes = (info.bytes = {windows: windows.length, android: 0});
			this.mark('vivifyBundles');
			const t2 = performance.now();
			const android = async (wanted: number) => {
				const ta = performance.now();
				info.androidWanted = wanted;
				const bytes = isCurrent() ? await this.bundle(l, ANDROID, request.android_crc, from, from[WINDOWS]) : null;
				lap('android', ta);
				sizes.android = bytes ? bytes.length : 0;
				if (!bytes) console.info(`Vivify: no ${ANDROID}: ${wanted} pass(es) whose DXBC translation fails draw nothing`);
				return bytes;
			};
			const out = await convertInWorker(windows, request, android);
			lap('worker', t2);
			info.worker = {initMs: Math.round(out.initMs), convertMs: Math.round(out.convertMs), finishMs: Math.round(out.finishMs), packBytes: out.pack.byteLength};
			if (!isCurrent()) return;
			this.mark('vivifyConverted');
			const t3 = performance.now();
			const tb = performance.now();
			this.player.vivify_begin(new Uint8Array(out.pack));
			info.beginMs = +(performance.now() - tb).toFixed(1);
			let slices = 0;
			let maxSlice = 0;
			for (;;) {
				const ts = performance.now();
				const state = this.player.vivify_step(STEP_MS);
				maxSlice = Math.max(maxSlice, performance.now() - ts);
				slices++;
				if (state === 2) break;
				// only the async pipeline compiles are left: look again in a frame's time
				if (state === 1) await new Promise(resolve => setTimeout(resolve, 16));
				else await yieldTask();
				if (!isCurrent()) return;
			}
			lap('upload', t3);
			info.slices = slices;
			info.maxSliceMs = +maxSlice.toFixed(1);
			info.report = JSON.parse(this.player.vivify_report());
			info.totalMs = Math.round(performance.now() - t0);
			this.content = {textDrawn: vivify_text_drawn(request.game_version), hasText: out.hasText};
			info.content = this.content;
			this.mark('vivifyReady');
			this.playVideos(isCurrent);
		} catch (e) {
			console.warn('Vivify', e);
			info.error = String((e as Error)?.message || e);
		} finally {
			if (isCurrent() && l.message === 'Vivify…') l.message = '';
		}
	}

	// The prefabs' VideoPlayers: each clip plays in a muted video element kept on the player's clip time as Vivify's
	// VideoPlayerSyncController keeps it on the song (the song's rate, a seek past 0.2 s of drift), and each new frame is
	// copied into the textures that show it: the element itself where the browser copies video elements, else an external
	// texture draw, else an ImageBitmap (Firefox refuses video elements as copyExternalImageToTexture sources).
	playVideos(isCurrent: () => boolean) {
		if (this.player.vivify_video_clip_type(0) === undefined) return;
		const clips = new Map<number | string, Clip | null>();
		const stats: VideoStats = (this.info!.video = {path: 'video', frames: 0, copies: 0, copyMs: 0, maxCopyMs: 0, bitmaps: 0, bitmapCallMs: 0, maxBitmapCallMs: 0, bitmapWaitMs: 0, error: null});
		// without frame callbacks every animation frame counts as a new frame
		const callbacks = typeof HTMLVideoElement !== 'undefined' && 'requestVideoFrameCallback' in HTMLVideoElement.prototype;
		const open = (clip: number): Clip | null => {
			const bytes = this.player.vivify_video_clip(clip);
			if (!bytes) return null;
			const type = this.player.vivify_video_clip_type(clip) || 'webm';
			const url = URL.createObjectURL(new Blob([bytes as Uint8Array<ArrayBuffer>], {type: `video/${type}`}));
			const el = document.createElement('video');
			el.muted = true;
			el.playsInline = true;
			el.preload = 'auto';
			el.src = url;
			// frame: a counter of the element's frames; copied: per texture the frame it holds; cbAt: the element's time at
			// its last frame callback, seeked or loadeddata
			const c: Clip = {el, url, last: null, frame: 0, copied: new Map(), bitmap: null, bitmapFrame: -1, pending: false, closed: false, perTick: !callbacks, cbAt: null};
			if (callbacks) {
				const onFrame = () => {
					c.frame++;
					c.cbAt = el.currentTime;
					stats.frames++;
					if (!c.closed) el.requestVideoFrameCallback(onFrame);
				};
				el.requestVideoFrameCallback(onFrame);
				const fresh = () => {
					c.frame++;
					c.cbAt = el.currentTime;
				};
				el.addEventListener('seeked', fresh);
				el.addEventListener('loadeddata', fresh);
			}
			return c;
		};
		const timed = <T>(fn: () => T, key: 'copyMs' | 'bitmapCallMs', maxKey: 'maxCopyMs' | 'maxBitmapCallMs'): T => {
			const t0 = performance.now();
			const r = fn();
			const ms = performance.now() - t0;
			stats[key] += ms;
			stats[maxKey] = Math.max(stats[maxKey], ms);
			return r;
		};
		// The 'external' path: the element imported as an external texture and drawn into the target by a pass of our own
		// (rows flipped as the copy's flipY; an sRGB target gets decoded values, as the copy writes). A validation error
		// turns it off (the bitmap path then).
		const external: {pipes: Map<GPUTextureFormat, GPURenderPipeline>; sampler: GPUSampler | null; broken: boolean} = {pipes: new Map(), sampler: null, broken: false};
		const EXTERNAL_WGSL = `
@group(0) @binding(0) var src: texture_external;
@group(0) @binding(1) var smp: sampler;
struct V { @builtin(position) p: vec4f, @location(0) uv: vec2f };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
	let x = f32((i << 1u) & 2u);
	let y = f32(i & 2u);
	var o: V;
	o.p = vec4f(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
	o.uv = vec2f(x, y);
	return o;
}
fn lin(c: vec3f) -> vec3f { return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045)); }
@fragment fn fs(v: V) -> @location(0) vec4f { return textureSampleBaseClampToEdge(src, smp, v.uv); }
@fragment fn fs_srgb(v: V) -> @location(0) vec4f { let c = textureSampleBaseClampToEdge(src, smp, v.uv); return vec4f(lin(c.rgb), c.a); }`;
		const drawExternal = (el: HTMLVideoElement, texture: number): string | undefined => {
			const device: GPUDevice | null | undefined = this.player.gpu_device();
			const target: GPUTexture | null | undefined = this.player.vivify_video_texture(texture);
			if (!device || !target || typeof device.importExternalTexture !== 'function') return 'no GPUDevice.importExternalTexture';
			let ext: GPUExternalTexture;
			try {
				ext = device.importExternalTexture({source: el});
			} catch (e) {
				return String((e as Error)?.message || e);
			}
			let pipe = external.pipes.get(target.format);
			if (!pipe) {
				const module = device.createShaderModule({label: 'vivify video external', code: EXTERNAL_WGSL});
				const srgb = String(target.format).endsWith('-srgb');
				pipe = device.createRenderPipeline({
					label: 'vivify video external',
					layout: 'auto',
					vertex: {module, entryPoint: 'vs'},
					fragment: {module, entryPoint: srgb ? 'fs_srgb' : 'fs', targets: [{format: target.format}]},
					primitive: {topology: 'triangle-list'},
				});
				external.pipes.set(target.format, pipe);
				external.sampler = external.sampler || device.createSampler({magFilter: 'linear', minFilter: 'linear'});
			}
			device.pushErrorScope('validation');
			const group = device.createBindGroup({layout: pipe.getBindGroupLayout(0), entries: [{binding: 0, resource: ext}, {binding: 1, resource: external.sampler!}]});
			const enc = device.createCommandEncoder({label: 'vivify video external'});
			const pass = enc.beginRenderPass({colorAttachments: [{view: target.createView(), loadOp: 'clear', clearValue: [0, 0, 0, 0], storeOp: 'store'}]});
			pass.setPipeline(pipe);
			pass.setBindGroup(0, group);
			pass.draw(3);
			pass.end();
			device.queue.submit([enc.finish()]);
			device.popErrorScope().then(err => {
				if (err && !external.broken) {
					external.broken = true;
					stats.error = err.message;
					console.warn('Vivify video: the external-texture draw failed; copying ImageBitmaps of the frames', err.message);
				}
			});
			return undefined;
		};
		// copies clip c's newest frame into `texture`: the frame `texture` holds afterwards (undefined: none yet)
		const copy = (c: Clip, texture: number): number | undefined => {
			const el = c.el;
			if (stats.path === 'external' && external.broken) stats.path = 'bitmap';
			if (stats.path === 'external') {
				const err = timed(() => drawExternal(el, texture), 'copyMs', 'maxCopyMs');
				if (err === undefined) {
					stats.copies++;
					return c.frame;
				}
				console.info(`Vivify video: no external-texture import (${err}); copying ImageBitmaps of the frames`);
				stats.error = err;
				stats.path = 'bitmap';
			}
			if (stats.path === 'video') {
				const err = timed(() => this.player.vivify_video_frame(texture, el, el.videoWidth, el.videoHeight), 'copyMs', 'maxCopyMs');
				if (err === undefined) {
					stats.copies++;
					return c.frame;
				}
				console.info(`Vivify video: the browser does not copy video elements (${err}); drawing an imported external texture of the element`);
				stats.error = err;
				stats.path = 'external';
				return copy(c, texture);
			}
			// an ImageBitmap, not a canvas: cheaper in Firefox (one in flight per clip)
			// the newest bitmap, even when the element has a newer frame by now (up to an animation frame behind): waiting
			// for the very newest copied nothing whenever frames came faster than bitmaps resolve
			let held = c.copied.get(texture);
			if (c.bitmap && (held === undefined || c.bitmapFrame > held)) {
				const b = c.bitmap;
				const err = timed(() => this.player.vivify_video_frame(texture, b, b.width, b.height), 'copyMs', 'maxCopyMs');
				if (err !== undefined) {
					if (stats.error !== err) console.warn('Vivify video: the frame copy failed', err);
					stats.error = err;
				} else stats.copies++;
				held = c.bitmapFrame;
			}
			if (!c.pending && c.bitmapFrame !== c.frame) {
				// copied on the animation frame after it resolves
				c.pending = true;
				const frame = c.frame;
				const asked = performance.now();
				const p = timed(() => createImageBitmap(el), 'bitmapCallMs', 'maxBitmapCallMs');
				p.then(
					b => {
						c.pending = false;
						stats.bitmaps++;
						stats.bitmapWaitMs += performance.now() - asked;
						if (c.closed) return b.close();
						if (c.bitmap) c.bitmap.close();
						c.bitmap = b;
						c.bitmapFrame = frame;
					},
					() => (c.pending = false),
				);
			}
			return held;
		};
		const sync = (c: Clip, time: number, playing: boolean, now: number) => {
			const el = c.el;
			// the song's rate from the clip times (0 while paused or held)
			const rate = c.last && now > c.last.now ? (time - c.last.time) / ((now - c.last.now) / 1000) : 0;
			c.last = {now, time};
			const running = playing && rate > 0.05;
			const drift = Math.abs(el.currentTime - time);
			if (running) {
				const r = Math.min(16, Math.max(0.0625, rate));
				if (Math.abs(el.playbackRate - r) > 0.05 * r) el.playbackRate = r;
				if (drift > 0.2 && !el.seeking) el.currentTime = time;
				if (el.paused) el.play().catch(() => {});
			} else {
				if (!el.paused) el.pause();
				if (drift > 0.004 && !el.seeking) el.currentTime = time;
			}
		};
		const tick = () => {
			if (!isCurrent()) {
				for (const c of clips.values()) {
					if (!c) continue;
					c.closed = true;
					if (c.bitmap) c.bitmap.close();
					c.bitmap = null;
					c.el.pause();
					c.el.removeAttribute('src');
					c.el.load();
					URL.revokeObjectURL(c.url);
				}
				return;
			}
			// [clip, texture, clip time, playing]
			let frames: [number, number, number, boolean][] = [];
			try {
				frames = JSON.parse(this.player.vivify_video_frames());
			} catch {}
			const now = performance.now();
			// The players of one clip at one clip time share an element, synced once per animation frame (synced per player,
			// it saw no time pass at the second one and kept seeking); a player at another time gets its own ("<clip>/<n>").
			const groups = new Map<number | string, {clip: number; time: number; playing: boolean; textures: number[]}>();
			const slots = new Map<number, number[]>();
			for (const [clip, texture, time, playing] of frames) {
				let times = slots.get(clip);
				if (!times) slots.set(clip, (times = []));
				let n = times.findIndex(t => Math.abs(t - time) < 0.001);
				if (n < 0) n = times.push(time) - 1;
				const key = n ? `${clip}/${n}` : clip;
				const g = groups.get(key);
				if (g) g.textures.push(texture);
				else groups.set(key, {clip, time, playing, textures: [texture]});
			}
			const shown = new Set<number | string>();
			for (const [key, g] of groups) {
				let c = clips.get(key);
				if (c === undefined) clips.set(key, (c = open(g.clip)));
				if (!c) continue;
				// A playing element whose frame callbacks stopped coming copies every animation frame from then on. Only judged
				// with data and a callback time: Firefox reads a time sent before the metadata with readyState 0, not seeking.
				if (!c.perTick && c.cbAt !== null && c.el.readyState >= 2 && !c.el.paused && !c.el.seeking && Math.abs(c.el.currentTime - c.cbAt) > 0.5) {
					c.perTick = true;
					stats.perTick = true;
				}
				if (c.perTick) c.frame++;
				shown.add(key);
				sync(c, g.time, g.playing, now);
				for (const texture of g.textures) {
					if (c.el.readyState >= 2 && c.copied.get(texture) !== c.frame) {
						const held = copy(c, texture);
						if (held !== undefined) c.copied.set(texture, held);
					}
				}
			}
			for (const [key, c] of clips) if (c && !shown.has(key) && !c.el.paused) c.el.pause();
			this.scheduleFrame(tick);
		};
		this.scheduleFrame(tick);
	}

	// A bundle's bytes (null: nowhere; `where[name]` records the source): the map's own files, BeatLeader's map mirror
	// (the map folder, then the repository copies by CRC), and only when the mirror holds no bundle of the map (`other`:
	// the Windows bundle's source) the repository, then the BeatSaver zip whole. A mirror that holds one bundle holds all
	// the zip and the repository have.
	async bundle(l: VivifyLoad, name: string, crc: number | null | undefined, where: Record<string, string>, other: string | null | undefined): Promise<Uint8Array | null> {
		const loader = l.loader;
		const tc = performance.now();
		const own = this.player.map_extra_file(name);
		const info: Partial<VivifyInfo> = this.info || {};
		(info.copyMs || (info.copyMs = {}))[name] = +(performance.now() - tc).toFixed(1);
		if (own) return (where[name] = 'map'), own;
		if (loader.localFiles) {
			const bytes = await readMapFile(loader.localFiles, name).catch(() => null);
			if (bytes) return (where[name] = 'folder'), bytes;
		}
		if (loader.folderUrl) {
			try {
				const r = await fetch(net(loader.folderUrl + name), {signal: loader.signal});
				if (r.ok) return (where[name] = 'mirror'), new Uint8Array(await r.arrayBuffer());
			} catch {}
		}
		if (crc !== null && crc !== undefined) {
			try {
				const bytes = await vivifyMirrorBundle(crc, loader.signal);
				if (bytes) return (where[name] = 'mirror by CRC'), bytes;
			} catch {}
		}
		if (other && other.startsWith('mirror')) return null;
		if (crc !== null && crc !== undefined) {
			try {
				const bytes = await vivifyRepoBundle(crc, loader.signal);
				if (bytes) return (where[name] = 'repository'), bytes;
			} catch (e) {
				console.warn(`Vivify: the bundle repository has no ${name} (CRC ${crc})`, e);
			}
		}
		// BeatSaver's CDNs ignore ranges: the zip whole, once for both bundles
		if (!loader.folderUrl) return null;
		if (!l.vivifyZip) {
			l.vivifyZip = (async () => {
				for (const url of loader.coverZips || []) {
					try {
						return await (await fetchOk(url, {signal: loader.signal})).arrayBuffer();
					} catch {}
				}
				return null;
			})();
		}
		const buffer = await l.vivifyZip;
		const bytes = buffer && (await zipEntry(buffer, name));
		if (bytes) return (where[name] = 'beatsaver zip'), bytes;
		return null;
	}
}
