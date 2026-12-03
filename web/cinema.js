// Cinema / BeatSaberTheater videos. The mod (github.com/BeatSaberTheater/BeatSaberTheater, GPL-3.0, the successor of
// Kevga/BeatSaberCinema) plays a video, usually a YouTube one, synced to the song on a screen in the environment; the map
// ships its config as cinema-video.json (or theater-video.json). Its rules ported here (attributed: Screen/Placement.cs,
// Playback/PlaybackManager.cs, PlaybackManagerPatchEventMapper.cs, Screen/ScreenManager.cs).
// The video is always muted (the mod mutes it in gameplay). The engine draws every screen (bsr_engine::cinema) from the
// frames copyFrame puts into its video texture; Chroma's copies of the screen show the same frame (a global texture).
// Debug params: ?cinemaVideo=<url> plays a test file; ?cinemaYt=<videoId> replaces the map's YouTube id;
// ?cinemaProxy=<base URL> another proxy (base + id).

import {readMapFile} from './customlevels.js';
import {zipEntry} from './loader.js';
import {net} from './net.js';

const CONFIG_NAMES = ['cinema-video.json', 'theater-video.json'];
const SETTING_KEYS = ['cinemaVideos', 'cinemaQuality', 'cinemaOverrideEnvironment', 'cinemaEnvironmentOverrides', 'cinemaCurvedScreen', 'cinemaTransparency', 'cinemaCornerRoundness', 'cinemaOffsets'];
const CAPABILITY_ZIP_MAX = 64 << 20;
// CustomVideoPlayer.MAX_BRIGHTNESS (the engine linearizes it as Material.color does)
const MAX_BRIGHTNESS = 0.92;
const FADE_IN = 0.4;
const FADE_OUT = 1;
// BeatLeader's YouTube proxy: <PROXY><videoId>?quality=<height> answers a fragmented H.264 MP4 (video only) with byte
// ranges and CORS; its errors are text/plain with CORS too.
const PROXY = 'https://ytproxy.beatleader.pro/';
// Sync: seek beyond SEEK_ERROR (or a song jump beyond JUMP), at most every SEEK_GAP s; else nudge the rate in proportion
// to the error (on above NUDGE_ON, off below NUDGE_OFF, at most NUDGE_MAX).
const SEEK_ERROR = 0.25;
const JUMP = 0.3;
const SEEK_GAP = 1.5;
const NUDGE_ON = 0.008;
const NUDGE_OFF = 0.004;
const NUDGE_MAX = 0.05;
// Seek lag before one is learned (the proxy measured 0.45-1.13 s to a decoded frame).
const FILE_SEEK_LAG = 0.05;
const PROXY_SEEK_LAG = 0.6;
// play() this early before video time 0 (a loaded, paused element starts within a frame)
const LEAD = 0.01;
// preload 'auto' from this many s before video time 0 (metadata only before)
const PRELOAD_AHEAD = 5;
// ms to wait for the video's aspect before taking the thumbnail's
const ASPECT_WAIT = 2000;
// a failing video is tried again once per page load
const RETRY_MS = 1500;
const retried = new Set();

// Placement.SoloGameplayPlacement and GetDefaultEnvironmentPlacement: [position, rotation, height, curvature (0: flat)]
const DEFAULT_PLACEMENT = [[0, 12.4, 67.8], [-7, 0, 0], 25, null];
// LightManager.OnGameSceneLoaded: the screen light's [intensity, world pitch (deg)] (2 / 15 elsewhere)
const SCREEN_LIGHTS = {BillieEnvironment: [1.2, 42], BTSEnvironment: [1.6, 55], LizzoEnvironment: [1, 42]};
const ENVIRONMENT_PLACEMENTS = {
	LinkinParkEnvironment: [[0, 6.2, 52.7], [0, 0, 0], 16, 0],
	BTSEnvironment: [[0, 12.4, 80], [-7, 0, 0], 25, null],
	OriginsEnvironment: [[0, 12.4, 66.7], [-7, 0, 0], 25, null],
	KaleidoscopeEnvironment: [[0, -0.5, 35], [0, 0, 0], 12, null],
	InterscopeEnvironment: [[0, 6.3, 37], [0, 0, 0], 12.5, null],
	CrabRaveEnvironment: [[0, 5.46, 40], [-5, 0, 0], 13, null],
	MonstercatEnvironment: [[0, 5.46, 40], [-5, 0, 0], 13, null],
	SkrillexEnvironment: [[0, 1.5, 40], [0, 0, 0], 12, null],
	WeaveEnvironment: [[0, 1.5, 21], [0, 0, 0], 4.3, 0],
	PyroEnvironment: [[0, 12, 60], [0, 0, 0], 24, 0],
	EDMEnvironment: [[0, 1.5, 25], [0, 0, 0], 8, null],
	LizzoEnvironment: [[0, 8, 63], [0, 0, 0], 16, null],
	Dragons2Environment: [[0, 5.8, 67], [0, 0, 0], 33, null],
};
// PlaybackManagerPatchEventMapper.SceneTransitionCalled's environmentWhitelist
const WHITELIST = ['BigMirrorEnvironment', 'OriginsEnvironment', 'BTSEnvironment', 'KDAEnvironment', 'RocketEnvironment', 'DragonsEnvironment', 'Dragons2Environment', 'LinkinParkEnvironment', 'KaleidoscopeEnvironment', 'GlassDesertEnvironment', 'MonstercatEnvironment', 'CrabRaveEnvironment', 'SkrillexEnvironment', 'WeaveEnvironment', 'PyroEnvironment', 'EDMEnvironment', 'LizzoEnvironment'];

const num = (v, d) => (typeof v === 'number' && isFinite(v) ? v : d);
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const vec = v => (v && typeof v === 'object' ? [num(v.x, 0), num(v.y, 0), num(v.z, 0)] : null);

// TheaterFileHelpers.ReplaceIllegalFilesystemChars: Windows' invalid file name characters and '.' -> '_'
function fileSafe(s) {
	return String(s).replace(/[<>:"/\\|?*\u0000-\u001f.]/g, '_');
}

function youtubeId(url) {
	try {
		const u = new URL(url);
		const host = u.hostname.replace(/^www\.|^m\./, '');
		if (host === 'youtu.be') return u.pathname.slice(1).split('/')[0] || null;
		if (/(^|\.)youtube(-nocookie)?\.com$/.test(host)) {
			if (u.searchParams.get('v')) return u.searchParams.get('v');
			const m = u.pathname.match(/^\/(embed|shorts|live|v)\/([^/?#]+)/);
			return m ? m[2] : null;
		}
	} catch (e) {}
	return null;
}

const isMediaUrl = url => /^https?:\/\/[^?#]+\.(mp4|webm|m4v|mov|ogv)([?#].*)?$/i.test(url || '');

// `youtube`: the YouTube id it plays. Another origin's URL is asked for with CORS so the engine may copy its frames (a
// host without CORS fails).
class VideoSource {
	constructor(url, {revoke = false, youtube = null} = {}) {
		this.kind = youtube ? 'youtube' : 'file';
		this.id = youtube;
		this.url = url;
		this.revoke = revoke;
		this.aspect = 16 / 9;
		this.ready = false;
		this.failed = null;
		// requestVideoFrameCallback's presentedFrames: copyFrame copies each new one once
		this.presented = 0;
		const v = (this.video = document.createElement('video'));
		try {
			if (!url.startsWith('blob:') && new URL(url, location.href).origin !== location.origin) v.crossOrigin = 'anonymous';
		} catch (e) {}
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
		// [display time, media time] per presented frame (sync diagnostics)
		this.frames = [];
		const onFrame = (now, meta) => {
			this.presented = meta.presentedFrames || this.presented + 1;
			this.frames.push([meta.expectedDisplayTime || now, meta.mediaTime]);
			if (this.frames.length > 4000) this.frames.splice(0, 1000);
			if (!this.destroyed) v.requestVideoFrameCallback(onFrame);
		};
		if (v.requestVideoFrameCallback) v.requestVideoFrameCallback(onFrame);
		v.src = url;
		this.element = v;
	}
	get playing() {
		return !this.video.paused;
	}
	get seeking() {
		return this.video.seeking;
	}
	get aspectKnown() {
		return this.ready;
	}
	get ended() {
		return this.video.ended;
	}
	time() {
		return this.video.currentTime;
	}
	play() {
		if (this.video.paused) this.video.play().catch(() => {});
	}
	pause() {
		if (!this.video.paused) this.video.pause();
	}
	seek(t) {
		this.video.currentTime = Math.max(0, t);
	}
	rate(r) {
		const q = clamp(r, 0.0625, 16);
		if (Math.abs(this.video.playbackRate - q) > 1e-4) this.video.playbackRate = q;
	}
	duration() {
		return isFinite(this.video.duration) ? this.video.duration : 0;
	}
	// A new element of the same video; a local copy's object URL passes to it.
	reopen() {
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
	constructor(device) {
		this.device = device;
		const module = device.createShaderModule({label: 'cinema frame', code: BLIT_WGSL});
		this.pipeline = device.createRenderPipeline({label: 'cinema frame', layout: 'auto', vertex: {module, entryPoint: 'vs'}, fragment: {module, entryPoint: 'fs', targets: [{format: 'rgba8unorm'}]}, primitive: {topology: 'triangle-list'}});
		this.views = new WeakMap();
	}
	draw(video, texture) {
		const d = this.device;
		let view = this.views.get(texture);
		if (!view) this.views.set(texture, (view = texture.createView({format: 'rgba8unorm'})));
		const group = d.createBindGroup({layout: this.pipeline.getBindGroupLayout(0), entries: [{binding: 0, resource: d.importExternalTexture({source: video})}]});
		const enc = d.createCommandEncoder({label: 'cinema frame'});
		const pass = enc.beginRenderPass({colorAttachments: [{view, loadOp: 'clear', clearValue: [0, 0, 0, 1], storeOp: 'store'}]});
		pass.setPipeline(this.pipeline);
		pass.setBindGroup(0, group);
		pass.draw(3);
		pass.end();
		d.queue.submit([enc.finish()]);
	}
}

// The map's own entry, a local folder's file, else (only when a difficulty names the capability) the map folder's file
// or the BeatSaver zip's entry (downloaded whole: its CDNs ignore ranges).
async function findConfig(player, loader, capability, signal) {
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
			} catch (e) {
				if (signal.aborted) return null;
			}
		}
		for (const url of loader.coverZips || []) {
			try {
				const r = await fetch(net(url), {signal});
				if (!r.ok) continue;
				if (+r.headers.get('content-length') > CAPABILITY_ZIP_MAX) return null;
				const buf = await r.arrayBuffer();
				for (const name of CONFIG_NAMES) {
					const bytes = await zipEntry(buf, name);
					if (bytes) return {name, bytes, from: 'beatsaver zip'};
				}
				return null;
			} catch (e) {
				if (signal.aborted) return null;
			}
		}
	}
	return null;
}

function parseConfig(bytes) {
	let text = new TextDecoder().decode(bytes);
	if (text.charCodeAt(0) === 0xfeff) text = text.slice(1);
	const c = JSON.parse(text);
	return c && typeof c === 'object' ? c : null;
}

// VideoConfig.EnvironmentModified
const environmentModified = c => (Array.isArray(c.environment) && c.environment.length > 0) || !!c.screenPosition || c.screenHeight != null;

// SceneTransitionCalled. PluginConfig: ForceDisableEnvironmentOverrides = !overrides, OverrideEnvironment = bigMirror.
export function cinemaScene(config, mapScene, {overrides = true, bigMirror = true} = {}) {
	if (!overrides) return mapScene;
	if (config.environmentName) return String(config.environmentName);
	if (environmentModified(config) || !bigMirror) return mapScene;
	return WHITELIST.includes(mapScene) ? mapScene : 'BigMirrorEnvironment';
}

// Placement.CreatePlacementForConfig + the screen's shape for bsr_engine::cinema::Screen. PluginConfig: CurvedScreen
// (curved), TransparencyEnabled (transparent), CornerRoundness (roundness 0..1).
export function screenOf(config, scene, aspect, cc, {curved = true, transparent = true, roundness = 0} = {}) {
	const d = ENVIRONMENT_PLACEMENTS[scene] || DEFAULT_PLACEMENT;
	const height = num(config.screenHeight, d[2]);
	const hasVignette = !!config.vignette && typeof config.vignette === 'object';
	const v = hasVignette ? config.vignette : {};
	const type = String(v.type || '').toLowerCase();
	// SetVignette: the config's, else the user's corner roundness, else the plain screen
	const round = !hasVignette && roundness > 0;
	const vignette = round ? [true, 1 - clamp(roundness, 0, 1), 0.02] : [type === 'oval' || type === 'elliptical' || type === 'ellipse', clamp(num(v.radius, 1), 0, 1), clamp(num(v.softness, 0.005), 0, 1)];
	const curvature = config.screenCurvature != null ? num(config.screenCurvature, null) : d[3];
	return {
		position: vec(config.screenPosition) || d[0],
		rotation: vec(config.screenRotation) || d[1],
		height,
		width: height * aspect,
		// CurvedSurface: CurvedScreen off makes the automatic curvature flat
		curvature: curvature === null && !curved ? 0 : curvature,
		subsurfaces: config.screenSubsurfaces != null ? Math.round(num(config.screenSubsurfaces, 32)) : null,
		curveY: config.curveYAxis === true,
		vignette,
		// Cinema's documented `transparency` (Theater inverted it, an upstream bug): false = an opaque body
		body: config.transparency === false || (config.transparency == null && !transparent),
		cc: cc || null,
		// EnvironmentManipulator.CreateAdditionalScreens: [world position, euler angles, local scale] per entry
		additional: (Array.isArray(config.additionalScreens) ? config.additionalScreens : []).map(e => {
			const o = e && typeof e === 'object' ? e : {};
			return [vec(o.position) || [0, 0, 0], vec(o.rotation) || [0, 0, 0], vec(o.scale) || [1, 1, 1]];
		}),
		// CustomBloomPrePass.BloomIntensity
		bloom: clamp(num(config.bloom, 1), 0, 2),
		light: SCREEN_LIGHTS[scene] || [2, 15],
	};
}

// ScreenManager.SetShaderParameters' colorCorrection clamps (Shadows / Midtones / Highlights keep the material's 1).
function ccOf(config) {
	const cc = config.colorCorrection;
	if (!cc || typeof cc !== 'object') return null;
	const f = (k, lo, hi, d) => clamp(num(cc[k], d), lo, hi);
	return {brightness: f('brightness', 0, 2, 1), contrast: f('contrast', 0, 5, 1), saturation: f('saturation', 0, 5, 1), hue: f('hue', -360, 360, 0), exposure: f('exposure', 0, 5, 1), gamma: f('gamma', 0, 5, 1)};
}

// The screens' still before the first frame: oar2.jpg has the upload's own aspect (none for 16:9 videos), else
// maxresdefault / mqdefault (16:9). A missing one answers 404 with a 120 x 90 placeholder. i.ytimg.com allows CORS.
export async function thumbnailImage(id) {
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
		} catch (e) {}
	}
	return null;
}

// Centred cover crop to `aspect` (the image itself when it already has it).
export async function coverCrop(image, aspect) {
	const [w, h] = [image.width, image.height];
	const a = aspect > 0 ? aspect : w / h;
	const [sw, sh] = w / h > a ? [Math.round(h * a), h] : [w, Math.round(w / a)];
	if (sw === w && sh === h) return image;
	return createImageBitmap(image, Math.floor((w - sw) / 2), Math.floor((h - sh) / 2), sw, sh);
}

// The proxy's error text for a 1-byte range GET ("ERROR: [youtube] <id>:" stripped); null when it serves the video or
// cannot be asked.
export async function proxyReason(url, id) {
	try {
		const r = await fetch(url, {headers: {Range: 'bytes=0-0'}});
		if (r.ok) return null;
		const text = (await r.text()).trim().replace(/^ERROR:\s*(\[[^\]]*\]\s*)?([^:\s]+:\s*)?/i, '');
		return (text || `HTTP ${r.status}`).slice(0, 200);
	} catch (e) {
		return null;
	}
}

export class Cinema {
	// hooks: environment(scene | null) plays the replay in that scene's pack (null: the map's; false when the viewer's
	// own environment wins), loadedScene(), cinemaMap(on)
	constructor(player, settings, {stage, hooks}) {
		this.player = player;
		this.settings = settings;
		this.stage = stage;
		this.hooks = hooks;
		this.params = new URLSearchParams(location.search);
		this.state = null;
		// in the page: a detached element stops presenting frames in Chrome
		const holder = (this.holder = document.createElement('div'));
		holder.id = 'cinemaVideo';
		holder.setAttribute('aria-hidden', 'true');
		holder.style.cssText = 'position: absolute; left: 0; top: 0; width: 1px; height: 1px; overflow: hidden; opacity: 0; pointer-events: none;';
		stage.appendChild(holder);
		this.diag = (window.__bsr = window.__bsr || {}).cinema = {state: 'off', samples: []};
		this.blit = null;
		settings.onChange((s, key) => {
			if (key !== null && !SETTING_KEYS.includes(key)) return;
			this.showOffset();
			if (!this.load) return;
			if (key === null || key === 'cinemaVideos' || key === 'cinemaQuality' || key === 'cinemaOverrideEnvironment' || key === 'cinemaEnvironmentOverrides') {
				if (key !== 'cinemaVideos' && key !== null) this.close('environment setting');
				if (settings.get('cinemaVideos')) this.open(this.load);
				else this.close('setting off');
			} else if (this.state && this.state.phase === 'playing' && this.state.config) {
				// the screen's shape; offset changes reach target() by themselves
				this.placeScreen(this.state);
			}
		});
		document.querySelectorAll('.cinemaOffset button').forEach(b => b.addEventListener('click', () => this.adjustOffset(+b.dataset.offset)));
		this.cinemaMap = false;
		this.status('Off.');
	}

	reset() {
		this.close('new load');
		this.load = null;
		this.setCinemaMap(false);
		this.showOffset();
	}

	// `l`: main.js' load record ({loader, scene, session, replayInfo}). A Cinema map (its settings tab shows): a difficulty
	// names the capability or the map's own files hold a config.
	async open(l) {
		this.load = l;
		const capability = JSON.parse(this.player.map_cinema_capability() || 'null');
		this.setCinemaMap(!!(capability && capability.any) || CONFIG_NAMES.some(n => this.player.map_extra_file(n)));
		this.showOffset();
		if (!this.settings.get('cinemaVideos')) return this.status('Off.');
		if (this.state) return;
		const abort = new AbortController();
		const state = (this.state = {l, abort, phase: 'config'});
		this.diag.state = 'looking';
		this.status('Looking for the video config…');
		try {
			const found = await findConfig(this.player, l.loader, capability, abort.signal);
			if (this.state !== state) return;
			if (!found) return this.idle(state, 'no config', 'No video config for this map.');
			const config = parseConfig(found.bytes);
			if (!config) return this.idle(state, 'unreadable config', 'The video config cannot be read.');
			this.setCinemaMap(true);
			state.config = config;
			state.configFrom = `${found.from}: ${found.name}`;
			// DifficultySelected
			if (capability && capability.any && capability.played === false) return this.idle(state, 'the played difficulty does not suggest Cinema', 'This difficulty has no video (another one of the map has).');
			const source = await this.sourceOf(config, l);
			if (this.state !== state) return source && source.destroy();
			if (!source && !config.forceEnvironmentModifications) return this.idle(state, 'no playable video', 'The config names no video the viewer can play.');
			state.source = source;
			this.start(state);
			this.status(source ? (source.kind === 'youtube' ? `YouTube video ${source.id}` : 'Video file') + ` (config: ${found.from}).` : 'Environment changes only (no video).');
		} catch (e) {
			console.warn('Cinema', e);
			if (this.state === state) this.idle(state, String(e), 'The video could not be set up.');
		}
	}

	idle(state, why, text) {
		state.phase = 'idle';
		this.diag.state = 'idle: ' + why;
		if (text) this.status(text);
	}

	status(text) {
		const el = document.getElementById('cinemaStatus');
		if (el) el.textContent = text;
	}

	setCinemaMap(on) {
		if (this.cinemaMap === on) return;
		this.cinemaMap = on;
		if (this.hooks.cinemaMap) this.hooks.cinemaMap(on);
	}

	offsetKey() {
		const hash = this.load && this.load.replayInfo && this.load.replayInfo.hash;
		return hash ? String(hash).toUpperCase() : null;
	}

	// ms, per map: the mod's Customize offset (+ starts the video earlier)
	userOffset() {
		const key = this.offsetKey();
		const all = this.settings.get('cinemaOffsets') || {};
		return key ? num(all[key], 0) : 0;
	}

	adjustOffset(delta) {
		const key = this.offsetKey();
		if (!key) return;
		const all = Object.assign({}, this.settings.get('cinemaOffsets') || {});
		const next = delta === 0 ? 0 : num(all[key], 0) + delta;
		if (next === 0) delete all[key];
		else all[key] = next;
		this.settings.set('cinemaOffsets', all);
	}

	showOffset() {
		const el = document.getElementById('cinemaOffsetValue');
		if (!el) return;
		const user = this.userOffset();
		const config = this.state && this.state.config ? num(this.state.config.offset, 0) : null;
		const fmt = ms => `${ms > 0 ? '+' : ''}${Math.round(ms)} ms`;
		el.textContent = config === null ? (user ? `${fmt(user)} (yours)` : fmt(0)) : user ? `${fmt(config + user)} (map ${fmt(config)})` : fmt(config);
	}

	async sourceOf(config, l) {
		const test = this.params.get('cinemaVideo');
		if (test) return new VideoSource(new URL(test, location.href).href);
		// the viewer's downloaded copy next to the map (videoFile, else the mod's file name)
		const files = l.loader.localFiles;
		if (files) {
			const names = [config.videoFile, ...['.mp4', '.webm', '.vp9.mp4'].map(ext => fileSafe(config.title || config.videoID || 'video') + ext)].filter(Boolean);
			for (const name of names) {
				const bytes = await readMapFile(files, name).catch(() => null);
				if (bytes) return new VideoSource(URL.createObjectURL(new Blob([bytes])), {revoke: true});
			}
		}
		const url = typeof config.videoUrl === 'string' ? config.videoUrl : null;
		let id = typeof config.videoID === 'string' && config.videoID.trim() ? config.videoID.trim() : url ? youtubeId(url) : null;
		if (id && this.params.get('cinemaYt')) id = this.params.get('cinemaYt');
		// Theater's QualityMode (720 by default)
		const quality = ['1080', '720', '480'].includes(String(this.settings.get('cinemaQuality'))) ? String(this.settings.get('cinemaQuality')) : '720';
		if (id) return new VideoSource(`${this.params.get('cinemaProxy') || PROXY}${encodeURIComponent(id)}?quality=${quality}`, {youtube: id});
		if (isMediaUrl(url)) return new VideoSource(url);
		return null;
	}

	start(state) {
		const {config, l} = state;
		state.phase = 'playing';
		const mapScene = l.scene || '';
		state.scene = cinemaScene(config, mapScene, {overrides: this.settings.get('cinemaEnvironmentOverrides') !== false, bigMirror: this.settings.get('cinemaOverrideEnvironment') !== false});
		// the viewer's own environment (?env=, the Environment setting) wins: the screen is placed for the drawn scene
		if (state.scene !== mapScene && this.hooks.environment(state.scene)) {
			state.movedEnvironment = true;
			state.placeScene = state.scene;
		} else {
			state.placeScene = this.hooks.loadedScene() || mapScene;
		}
		const mods = {defaults: config.disableDefaultModifications !== true, environment: Array.isArray(config.environment) ? config.environment : []};
		if (state.source) {
			// the screen as Chroma's environment enhancement finds it (it can duplicate it and put copies on tracks): its
			// GameSceneLoaded placement, before Chroma's DelayedStart
			const placed = screenOf(config, state.placeScene, 16 / 9, null);
			mods.screen = {position: placed.position, rotation: placed.rotation};
		}
		this.player.set_cinema_env(JSON.stringify(mods));
		if (!state.source) {
			this.diag.state = 'environment only (forceEnvironmentModifications)';
			return;
		}
		state.cc = ccOf(config);
		state.aspect = null;
		state.startedAt = performance.now();
		state.fade = 0;
		state.seekLag = [];
		state.lastSeek = -Infinity;
		state.prevTarget = null;
		state.prevWall = null;
		// copied: VideoSource.presented of the last copied frame; still: {image, aspect} | 'loading' | 'none'
		state.copied = -1;
		state.still = null;
		state.stillAspect = null;
		state.stillShown = false;
		this.attach(state, state.source);
		if (state.source.kind === 'youtube') this.loadStill(state);
		this.showOffset();
		this.diag.state = 'on';
		this.diag.config = config;
		this.diag.from = state.configFrom;
		this.diag.scene = state.scene;
	}

	attach(state, s) {
		this.holder.appendChild(s.element);
		state.copied = -1;
		try {
			this.player.set_cinema_video_ready(false);
		} catch (e) {}
		this.diag.source = s.kind === 'youtube' ? `youtube ${s.id}` : `file ${s.url.slice(0, 80)}`;
		this.diag.frames = s.frames;
		this.diag.src = s;
	}

	placeScreen(state) {
		if (!state.aspect) return;
		const s = this.settings;
		const screen = screenOf(state.config, state.placeScene, state.aspect, state.cc, {curved: s.get('cinemaCurvedScreen') !== false, transparent: s.get('cinemaTransparency') !== false, roundness: clamp(s.num('cinemaCornerRoundness') || 0, 0, 100) / 100});
		state.screen = screen;
		this.player.set_cinema_screen(JSON.stringify(screen));
	}

	close(why) {
		const state = this.state;
		this.state = null;
		if (state) {
			state.abort.abort();
			clearTimeout(state.retryTimer);
			if (state.source) state.source.destroy();
			if (state.phase === 'playing') {
				this.player.set_cinema_screen('');
				this.player.set_cinema_env('');
				if (state.movedEnvironment) this.hooks.environment(null);
			}
			if (state.still && state.still.image && state.still.image.close) state.still.image.close();
			state.still = null;
		}
		this.dropEngine();
		this.dropNotice();
		this.diag.state = 'off: ' + why;
		this.status('Off.');
		this.showOffset();
	}

	dropEngine() {
		try {
			this.player.set_cinema_video_ready(false);
			this.player.set_cinema_still(null, 0, 0);
			this.player.set_cinema_still_shown(false);
		} catch (e) {}
	}

	loadStill(state) {
		state.still = 'loading';
		const s = state.source;
		thumbnailImage(s.id).then(t => {
			if (this.state !== state) return t && t.image.close && t.image.close();
			state.still = t || 'none';
			if (!t) console.info('Cinema: no thumbnail for', s.id);
		});
	}

	// The still cropped to the screen's aspect in the engine (copied again for another aspect or a new engine texture).
	stillReady(state) {
		const st = state.still;
		if (!st || st === 'loading' || st === 'none' || !state.aspect) return false;
		if (state.stillAspect === state.aspect && this.player.cinema_still_ready()) return true;
		if (state.stillCropping) return false;
		state.stillCropping = true;
		const aspect = state.aspect;
		coverCrop(st.image, aspect).then(bitmap => {
			state.stillCropping = false;
			if (this.state !== state || state.still !== st) return;
			const err = this.player.set_cinema_still(bitmap, bitmap.width, bitmap.height);
			if (bitmap !== st.image) bitmap.close();
			if (err === undefined) state.stillAspect = aspect;
			else if (err !== 'not ready' && !st.warned) {
				st.warned = true;
				console.warn('Cinema: the thumbnail copy failed', err);
			}
		}, () => (state.stillCropping = false));
		return false;
	}

	// Every animation frame before Player.frame: the blit is submitted before the frame's own submit on the same GPUQueue,
	// so the frame samples it. The engine's texture and device are asked for every time (they are remade on resize / GPU
	// changes).
	beforeFrame() {
		const state = this.state;
		if (!state || state.phase !== 'playing' || !state.source || !state.wantFrames || state.waiting || state.dead) return;
		const s = state.source;
		const v = s.video;
		if (s.failed || v.readyState < 2 || !v.videoWidth || s.presented === state.copied) return;
		this.copyFrame(state, v);
	}

	copyFrame(state, v) {
		try {
			const texture = this.player.cinema_video_texture(v.videoWidth, v.videoHeight);
			if (!texture) return;
			const device = this.player.cinema_gpu_device();
			if (!this.blit || this.blit.device !== device) this.blit = new FrameBlit(device);
			this.blit.draw(v, texture);
			state.copied = state.source.presented;
			this.player.set_cinema_video_ready(true);
			this.diag.copies = (this.diag.copies || 0) + 1;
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
	async sourceFailed(state, why) {
		const s = state.source;
		state.waiting = true;
		this.diag.failures = (this.diag.failures || 0) + 1;
		s.destroy(true);
		state.copied = -1;
		try {
			this.player.set_cinema_video_ready(false);
		} catch (e) {}
		const reason = s.kind === 'youtube' ? await proxyReason(s.url, s.id) : null;
		if (this.state !== state) return;
		const key = s.id || s.url;
		const again = !reason && !retried.has(key);
		const name = s.id ? `YouTube video ${s.id}` : `video ${s.url.slice(0, 120)}`;
		console.warn(`Cinema: the ${name} did not load (${reason || why})${again ? '; trying once more' : ''}`);
		if (again) {
			retried.add(key);
			this.status(`The ${name} stopped (${why}): trying once more.`);
			state.retryTimer = setTimeout(() => {
				if (this.state !== state) return;
				state.source = s.reopen();
				state.waiting = false;
				this.attach(state, state.source);
				state.lastSeek = -Infinity;
				state.prevTarget = null;
				state.checkSeek = null;
			}, RETRY_MS);
			return;
		}
		if (s.revoke) URL.revokeObjectURL(s.url);
		state.dead = true;
		state.waiting = false;
		this.diag.state = `video failed: ${reason || why}`;
		this.player.set_cinema_screen('');
		this.player.set_cinema_brightness(0);
		this.player.set_cinema_still_shown(false);
		if (!state.config.forceEnvironmentModifications) {
			this.player.set_cinema_env('');
			if (state.movedEnvironment) this.hooks.environment(null);
			state.movedEnvironment = false;
		}
		this.status(`The ${name} cannot play: ${reason || why}.`);
		this.notice(`Cinema video unavailable: ${reason || 'the video could not be played'}`);
	}

	notice(text) {
		this.dropNotice();
		const n = (this.noticeEl = document.createElement('div'));
		n.className = 'panelToast shown cinemaNotice';
		n.setAttribute('role', 'status');
		n.style.cssText = 'position: absolute; top: 12px; bottom: auto; z-index: 40;';
		const t = document.createElement('span');
		t.textContent = text;
		const b = document.createElement('button');
		b.type = 'button';
		b.className = 'settingButton';
		b.textContent = '×';
		b.setAttribute('aria-label', 'Dismiss');
		b.addEventListener('click', () => this.dropNotice());
		n.appendChild(t);
		n.appendChild(b);
		this.stage.appendChild(n);
	}

	dropNotice() {
		if (this.noticeEl) this.noticeEl.remove();
		this.noticeEl = null;
	}

	// Video time of song time `t`.
	target(state, t) {
		const c = state.config;
		let v = t * num(c.playbackSpeed, 1) + (num(c.offset, 0) + this.userOffset()) / 1000;
		const dur = this.duration(state);
		if (c.loop === true && dur > 0) v = ((v % dur) + dur) % dur;
		return v;
	}

	// The element's length, else the config's `duration`.
	duration(state) {
		const d = state.source && !state.dead && !state.waiting ? state.source.duration() : 0;
		return d > 0 ? d : num(state.config.duration, 0);
	}

	// Every animation frame after Player.frame.
	frame(t, playing, speed) {
		const state = this.state;
		if (!state || state.phase !== 'playing' || !state.source) return;
		if (state.source.failed && !state.dead && !state.waiting) this.sourceFailed(state, state.source.failed);
		if (state.dead) return;
		const s = state.source;
		const broken = !!state.waiting;
		// the video's aspect, else after ASPECT_WAIT (or a failure) the thumbnail's or 16:9
		const now = performance.now();
		const still = state.still && state.still.image ? state.still : null;
		const aspect = !broken && s.aspectKnown ? s.aspect : broken || now - state.startedAt > ASPECT_WAIT ? (still ? still.aspect : state.still === 'loading' ? null : 16 / 9) : null;
		if (aspect && aspect !== state.aspect) {
			state.aspect = aspect;
			this.placeScreen(state);
		}
		// no frame for 500 ms (a hidden tab, the overlay closed by its host): the video pauses; the next sync resumes it
		clearTimeout(this.idleTimer);
		this.idleTimer = setTimeout(() => {
			if (this.state === state && state.source) state.source.pause();
		}, 500);
		const c = state.config;
		const v = this.target(state, t);
		const dur = this.duration(state);
		const end = c.endVideoAt != null ? num(c.endVideoAt, Infinity) : c.loop === true ? Infinity : dur > 0 ? dur : Infinity;
		const visible = v >= 0 && v < end;
		// frames are copied while the screen is due; the screens show them once one is there, else the thumbnail
		state.wantFrames = visible && !!state.aspect;
		const framed = !broken && state.copied >= 0;
		const stillOn = !framed && !!state.aspect && s.kind === 'youtube' && this.stillReady(state);
		const shows = visible && !!state.aspect && (framed || stillOn);
		if (stillOn !== state.stillShown) {
			state.stillShown = stillOn;
			this.player.set_cinema_still_shown(stillOn);
		}
		const dt = state.prevWall === null ? 0 : (now - state.prevWall) / 1000;
		if (!shows) state.fade = 0;
		else if (playing && (stillOn || s.playing)) state.fade = Math.min(1, state.fade + dt / FADE_IN);
		else if (!playing && state.fade === 0) state.fade = 1;
		const out = isFinite(end) ? clamp((end - v) / FADE_OUT, 0, 1) : 1;
		const brightness = shows ? MAX_BRIGHTNESS * state.fade * out : 0;
		this.player.set_cinema_brightness(brightness);
		state.brightness = brightness;
		if (!broken) this.sync(state, v, visible, playing, speed, now, end);
		state.prevWall = now;
		// diagnostics
		if (!broken && s.ready && visible) {
			const err = s.time() - v;
			const d = this.diag;
			d.last = {t, target: v, video: s.time(), error: err, playing, rate: s.video.playbackRate, still: stillOn, copied: state.copied};
			if (d.record) d.samples.push([now, t, v, s.time(), playing ? 1 : 0]);
		}
		this.diag.still = stillOn;
	}

	sync(state, v, visible, playing, speed, now, end) {
		const s = state.source;
		if (v > -PRELOAD_AHEAD && v < end && s.video.preload !== 'auto') s.video.preload = 'auto';
		if (!s.ready) return;
		const base = num(state.config.playbackSpeed, 1) * speed;
		// a song jump: the target moved unlike the wall clock
		const jumped = state.prevTarget !== null && state.prevWall !== null && Math.abs(v - state.prevTarget - ((now - state.prevWall) / 1000) * base * (state.prevPlaying ? 1 : 0)) > JUMP;
		state.prevTarget = v;
		state.prevPlaying = playing;
		if (!visible) {
			// before the start: cued at 0, played LEAD early so its first frame lands at 0
			if (v < 0 && v > -LEAD && playing) {
				s.rate(base);
				s.play();
				return;
			}
			if (v >= 0 && s.ended) return;
			s.pause();
			const rest = v < 0 ? 0 : Math.min(v, end);
			if (!s.seeking && Math.abs(s.time() - rest) > 0.05) s.seek(rest);
			return;
		}
		if (!playing) {
			// paused: the exact frame (a seek during a seek retargets it)
			s.pause();
			if (Math.abs(s.time() - v) > 0.04 || jumped) s.seek(v);
			return;
		}
		// an ended element is sought (which clears its end) instead of play(), which would restart it from 0
		const ended = s.ended;
		if (!ended) s.play();
		// while seeking, currentTime is the seek's target
		if (s.seeking) return;
		const err = s.time() - v;
		// learn the lag 1.5 s after a seek, not on a jump's frame nor while buffering (its time is then where the seek put
		// it, not a lag)
		if (state.checkSeek && now >= state.checkSeek.at && !jumped) {
			if (s.playing && s.video.readyState >= 3) {
				state.seekLag.push(clamp(state.checkSeek.lag - err / Math.max(base, 0.05), 0, 3));
				if (state.seekLag.length > 5) state.seekLag.shift();
			}
			state.checkSeek = null;
		}
		if ((Math.abs(err) > SEEK_ERROR || jumped || ended) && now / 1000 - state.lastSeek > (jumped || ended ? 0.2 : SEEK_GAP)) {
			// seek ahead by the median of the last landings' lag
			const lags = state.seekLag.slice().sort((a, b) => a - b);
			const lag = clamp(lags.length ? lags[lags.length >> 1] : s.kind === 'youtube' ? PROXY_SEEK_LAG : FILE_SEEK_LAG, 0, 3);
			s.seek(v + lag * base);
			state.lastSeek = now / 1000;
			state.checkSeek = {at: now + 1500, lag};
			s.rate(base);
			return;
		}
		if (Math.abs(err) > NUDGE_ON) state.nudge = err > 0 ? -1 : 1;
		else if (Math.abs(err) < NUDGE_OFF) state.nudge = 0;
		const step = clamp(Math.abs(err), 0.002, NUDGE_MAX) * Math.max(base, 0.25);
		s.rate(base * (1 + ((state.nudge || 0) * step) / Math.max(base, 0.25)));
	}
}
