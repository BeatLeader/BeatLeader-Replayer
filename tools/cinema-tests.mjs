// State tests of site/src/app/cinema/cinema.ts (crates/bsr-shell-play's cinema in the engine package): the Cinema class driven
// frame by frame on a simulated clock with a fake <video> and a fake engine / GPUDevice. The map is 35276724's config
// (offset -1700 ms). The seek lag's learning is the shell crate's tests' (frames_and_sync_as_the_page).
//   node tools/cinema-tests.mjs [modules dir]   (default site/src/app/; its pkg must be built)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {bootFrom} from './boot-pkg.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
let passed = 0;
let failed = 0;
function check(name, ok, detail = '') {
	if (ok) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}${detail ? ': ' + detail : ''}`);
	}
}

let clock = 1000;
Object.defineProperty(globalThis, 'performance', {value: {now: () => clock}, configurable: true, writable: true});
globalThis.window = globalThis;
globalThis.location = new URL('http://localhost/');
const warnings = [];
console.warn = (...a) => warnings.push(a.join(' '));
console.info = () => {};
// i.ytimg.com thumbnails per id ({oar2: [w, h]} for a non-16:9 video); a missing oar2.jpg is a 404 with a 120 x 90 body
const thumbs = {};
const fetched = [];
globalThis.fetch = (url, opts) => {
	fetched.push(String(url));
	// the proxy's answer to the 1-byte range GET after a media error: media[url].reason [status, text], else 206
	if (String(url).startsWith(PROXY) || String(url).startsWith('http://127.0.0.1:3242/')) {
		const m = media[String(url)] || {};
		return Promise.resolve(m.reason ? {ok: false, status: m.reason[0], text: () => Promise.resolve(m.reason[1])} : {ok: true, status: 206, text: () => Promise.resolve('x')});
	}
	const m = String(url).match(/\/vi\/([^/]+)\/(oar2|maxresdefault|mqdefault)\.jpg$/);
	if (m) {
		const t = thumbs[decodeURIComponent(m[1])] || {};
		if (m[2] === 'oar2') return Promise.resolve(t.oar2 ? {ok: true, blob: () => Promise.resolve({width: t.oar2[0], height: t.oar2[1]})} : {ok: false, status: 404, blob: () => Promise.resolve({width: 120, height: 90})});
		return Promise.resolve({ok: true, blob: () => Promise.resolve({width: 1280, height: 720})});
	}
	return Promise.reject(new Error('no network in tests'));
};
globalThis.createImageBitmap = (blob, sx, sy, sw, sh) => Promise.resolve({width: sw !== undefined ? sw : blob.width, height: sh !== undefined ? sh : blob.height, crop: sw !== undefined ? [sx, sy, sw, sh] : null, close() {}});
Object.defineProperty(globalThis, 'navigator', {value: {userAgent: 'node', mediaDevices: {getDisplayMedia: () => (check('no getDisplayMedia call', false), Promise.reject(new Error('no')))}}, configurable: true, writable: true});

// The media served per URL: {w, h, dur, metaMs (to the metadata), seekMs (a seek's time), fail: [ms after src, ...]}
const media = {};
const videos = [];
class FakeVideo {
	constructor() {
		this.tag = 'video';
		this.style = {};
		this.paused = true;
		this.t = 0;
		this.playbackRate = 1;
		this.readyState = 0;
		this.videoWidth = 0;
		this.videoHeight = 0;
		this.duration = NaN;
		this.seeking = false;
		this.ended = false;
		this.error = null;
		this.crossOrigin = null;
		this.preload = '';
		this.listeners = {};
		this.rvfc = [];
		this.presentedFrames = 0;
		this.acc = 0;
		this.loads = 0;
		videos.push(this);
	}
	get currentTime() {
		return this.t;
	}
	set currentTime(v) {
		this.t = v;
		this.ended = false;
		this.seeking = true;
		this.seekLeft = (this.m && this.m.seekMs) || 300;
		this.seeks = (this.seeks || 0) + 1;
	}
	set src(u) {
		this.url = u;
		this.m = media[u] || {w: 1280, h: 720, dur: 120};
		this.metaLeft = this.m.metaMs || 500;
		this.born = clock;
		this.loads++;
	}
	get src() {
		return this.url;
	}
	addEventListener(n, f) {
		(this.listeners[n] = this.listeners[n] || []).push(f);
	}
	emit(n) {
		for (const f of this.listeners[n] || []) f();
	}
	requestVideoFrameCallback(f) {
		this.rvfc.push(f);
	}
	present() {
		this.presentedFrames++;
		const cbs = this.rvfc;
		this.rvfc = [];
		for (const f of cbs) f(clock, {presentedFrames: this.presentedFrames, mediaTime: this.t, expectedDisplayTime: clock});
	}
	play() {
		this.paused = false;
		return Promise.resolve();
	}
	pause() {
		this.paused = true;
	}
	load() {}
	remove() {
		this.removed = true;
	}
	setAttribute() {}
	removeAttribute(k) {
		if (k === 'src') this.url = null;
	}
	advance(dt) {
		if (this.removed || !this.url || this.error) return;
		const fails = (this.m.fail || [])[this.loads - 1];
		if (fails !== undefined && clock - this.born >= fails) {
			this.error = {code: 4};
			return this.emit('error');
		}
		if (this.metaLeft > 0) {
			this.metaLeft -= dt * 1000;
			if (this.metaLeft > 0 || fails !== undefined) return;
			[this.videoWidth, this.videoHeight, this.duration] = [this.m.w, this.m.h, this.m.dur];
			this.readyState = 1;
			this.emit('loadedmetadata');
			this.readyState = 4;
			this.present();
			return;
		}
		if (this.seeking) {
			this.seekLeft -= dt * 1000;
			if (this.seekLeft <= 0) {
				this.seeking = false;
				this.emit('seeked');
				this.present();
			}
			return;
		}
		if (!this.paused && this.readyState >= 2) {
			this.t += dt * this.playbackRate;
			if (this.t >= this.duration) {
				[this.t, this.ended, this.paused] = [this.duration, true, true];
				return;
			}
			this.acc += dt * this.playbackRate;
			while (this.acc >= 0.04) {
				this.acc -= 0.04;
				this.present();
			}
		}
	}
}
const element = tag => {
	if (tag === 'video') return new FakeVideo();
	return {tag, style: {}, children: [], appendChild(c) { this.children.push(c); }, remove() {}, setAttribute() {}, addEventListener() {}, canPlayType: () => ''};
};
const status = {textContent: ''};
globalThis.document = {createElement: element, getElementById: id => (id === 'cinemaStatus' ? status : null), querySelectorAll: () => [], querySelector: () => null, addEventListener() {}};

const device = {
	imports: 0,
	submits: 0,
	createShaderModule: d => ({d}),
	createRenderPipeline: () => ({getBindGroupLayout: () => ({})}),
	createBindGroup: () => ({}),
	importExternalTexture(d) {
		this.imports++;
		this.source = d.source;
		return {};
	},
	createCommandEncoder: () => ({beginRenderPass: d => ((device.pass = d), {setPipeline() {}, setBindGroup() {}, draw() {}, end() {}}), finish: () => ({})}),
	queue: {submit: () => device.submits++},
};

const WEB = process.argv[2] ? path.resolve(process.argv[2]) : path.join(HERE, '..', 'site', 'src', 'app');
bootFrom(WEB);
const engineGlue = await import(pathToFileURL(path.join(WEB, 'pkg', 'bsr_web.js')).href);
engineGlue.initSync({module: fs.readFileSync(path.join(WEB, 'pkg', 'bsr_web_bg.wasm'))});
const {Cinema} = await import(pathToFileURL(path.join(WEB, 'cinema/cinema.ts')).href);
const {coverCrop} = await import(pathToFileURL(path.join(WEB, 'cinema/cinema-files.ts')).href);
console.log('cinema.ts:', WEB);
// the screen as cinema.ts places it
const screenOf = (config, scene, aspect, cc, {curved = true, transparent = true, roundness = 0} = {}) => JSON.parse(engineGlue.cinema_screen(JSON.stringify(config), scene, aspect, JSON.stringify(cc), curved, transparent, roundness));

const CONFIG = {videoID: 'Qc11UPar4dQ', title: 'Lian ai Gaoji', offset: -1700, configByMapper: true};
const HASH = '8369F9EA48042051C7AC53E0E5CA4AFFA9BD3DD5';
const PROXY = 'https://ytproxy.beatleader.pro/';
// the mod's default quality
const Q = '?quality=720';
const tick = () => new Promise(r => setTimeout(r, 0));
const sleep = ms => new Promise(r => setTimeout(r, ms));

// The Cinema object with a fake engine and settings; `song` is the page's clock.
async function page({config = CONFIG, search = ''} = {}) {
	globalThis.location = new URL('http://localhost/' + search);
	const engine = {
		screen: null,
		screens: [],
		env: null,
		brightness: 0,
		shown: [],
		ready: false,
		stillShown: false,
		stillCopies: 0,
		stillSize: null,
		stillReady: false,
		prepared: true,
		textures: 0,
		map_cinema_capability: () => JSON.stringify({any: true, played: true}),
		map_extra_file: name => (name === 'cinema-video.json' && config ? new TextEncoder().encode(JSON.stringify(config)) : undefined),
		set_cinema_env(j) {
			this.env = j;
		},
		set_cinema_screen(j) {
			this.screen = j;
			this.screens.push(j);
		},
		set_cinema_brightness(b) {
			this.brightness = b;
			this.shown.push([b, this.screen]);
		},
		cinema_video_texture(w, h) {
			if (!this.prepared) return null;
			if (!this.tex || this.tex.w !== w || this.tex.h !== h) {
				this.textures++;
				this.tex = {w, h, views: [], createView(d) { this.views.push(d.format); return {}; }};
			}
			return this.tex;
		},
		cinema_gpu_device: () => device,
		set_cinema_video_ready(r) {
			this.ready = r;
		},
		set_cinema_still(src, w, h) {
			if (src) {
				this.stillCopies++;
				this.stillSize = [w, h];
			}
			this.stillReady = !!src;
			return undefined;
		},
		cinema_still_ready() {
			return this.stillReady;
		},
		set_cinema_still_shown(on) {
			this.stillShown = on;
		},
	};
	const values = {cinemaVideos: true, cinemaOffsets: {}};
	const settings = {get: k => values[k], num: () => 0, set: (k, v) => (values[k] = v), onChange() {}};
	const cinema = new Cinema(engine, settings, {hooks: {environment: () => false, loadedScene: () => 'BTSEnvironment', cinemaMap() {}, status: text => (status.textContent = text)}});
	// the stage's CinemaLayer binds it
	const holder = (cinema.layer.holder = element('div'));
	const p = {cinema, engine, settings, holder, song: {t: 0, playing: false, speed: 1}};
	p.load = async (cfg = config) => {
		engine.map_extra_file = name => (name === 'cinema-video.json' && cfg ? new TextEncoder().encode(JSON.stringify(cfg)) : undefined);
		cinema.reset();
		await cinema.open({loader: {}, scene: 'BTSEnvironment', replayInfo: {hash: HASH}});
		await tick();
	};
	p.video = () => cinema.video;
	// 60 Hz frames for `secs` of wall time
	p.run = async secs => {
		for (let i = 0; i < Math.round(secs * 60); i++) {
			const dt = 1 / 60;
			clock += dt * 1000;
			if (p.song.playing) p.song.t += dt * p.song.speed;
			for (const v of videos) v.advance(dt);
			// main.js's order around Player.frame
			cinema.beforeFrame();
			cinema.frame(p.song.t, p.song.playing, p.song.speed);
			if (i % 30 === 0) await tick();
		}
		await tick();
	};
	p.target = () => p.song.t + CONFIG.offset / 1000;
	p.error = () => p.video().currentTime - p.target();
	await p.load();
	return p;
}

// 1. A YouTube id plays from BeatLeader's proxy in a hidden, muted CORS <video>; metadata only until 5 s before its 0.
{
	media[PROXY + 'Qc11UPar4dQ' + Q] = {w: 1280, h: 720, dur: 116.5};
	const p = await page();
	const v = p.video();
	check('1 the proxy URL at 720p', v.url === PROXY + 'Qc11UPar4dQ' + Q, v.url);
	check('1 CORS', v.crossOrigin === 'anonymous');
	check('1 muted, inline', v.muted === true && v.playsInline === true);
	check('1 in the holder', p.holder.children.length === 1 && p.holder.children.includes(v));
	check('1 no YouTube script / embed', !fetched.some(u => /youtube\.com|youtube-nocookie|iframe_api|oembed/.test(u)));
	p.song.t = -10;
	await p.run(0.2);
	check('1 metadata only before -5 s', v.preload === 'metadata', v.preload);
	p.song.t = 1.7 - 4;
	await p.run(0.2);
	check('1 buffering from 5 s before 0', v.preload === 'auto', v.preload);
	const q = await page({search: '?cinemaYt=dQw4w9WgXcQ&cinemaProxy=http://127.0.0.1:3242/'});
	check('1 ?cinemaYt / ?cinemaProxy', q.video().url === 'http://127.0.0.1:3242/dQw4w9WgXcQ' + Q && globalThis.__bsr.cinema.source === 'youtube dQw4w9WgXcQ', q.video().url);
	check('1 status names the video', /YouTube video dQw4w9WgXcQ/.test(status.textContent), status.textContent);
	q.settings.set('cinemaQuality', '1080');
	await q.load();
	check('1 Video quality 1080p', q.video().url === 'http://127.0.0.1:3242/dQw4w9WgXcQ?quality=1080', q.video().url);
}

// 2. One external texture blit per presented frame; none before the video's 0, while paused after the exact frame, or
//    past the end. The screen is placed once the video's aspect is known.
{
	media[PROXY + 'Qc11UPar4dQ' + Q] = {w: 1920, h: 1080, dur: 20};
	const cfg = {...CONFIG, colorCorrection: {brightness: 1.1, contrast: 1.2, saturation: 0.8, hue: 10, exposure: 1.3, gamma: 0.9}};
	const p = await page({config: cfg});
	check('2 no screen before the aspect', p.engine.screen === null);
	p.song.t = 0;
	await p.run(0.6);
	const s = JSON.parse(p.engine.screen);
	check('2 width from the video', Math.abs(s.width / s.height - 16 / 9) < 1e-6, s.width / s.height);
	check('2 cc in the JSON', s.cc && s.cc.exposure === 1.3 && s.cc.gamma === 0.9);
	check('2 no layer fields', !('texture' in s) && !('filterColor' in s));
	const before = device.imports;
	check('2 no blit before 0', device.imports === before && !p.engine.ready);
	p.song.playing = true;
	await p.run(3);
	const n = device.imports - before;
	// the video's 0 at song 1.7 s: 1.3 s of 25 fps frames
	check('2 a blit per presented frame', n >= 30 && n <= 36, n);
	check('2 the engine marked ready', p.engine.ready === true);
	check('2 the rgba8unorm view', p.engine.tex.views.length === 1 && p.engine.tex.views[0] === 'rgba8unorm');
	check('2 the video element as the source', device.source === p.video());
	check('2 one submit per blit', device.submits >= device.imports - 1);
	check('2 brightness fades in to 0.92', Math.abs(p.engine.brightness - 0.92) < 1e-6, p.engine.brightness);
	p.song.playing = false;
	await p.run(0.5);
	p.song.t += 3;
	await p.run(1);
	const held = device.imports;
	await p.run(1);
	check('2 paused: no blits', device.imports === held, device.imports - held);
	check('2 paused: the exact time', Math.abs(p.error()) <= 0.04, p.error());
	p.engine.tex = null;
	p.song.t += 1;
	await p.run(1);
	check('2 a new texture re-acquired', p.engine.textures === 2 && p.engine.tex.views.length === 1);
	p.song.t = 30;
	p.song.playing = true;
	await p.run(0.5);
	const end = device.imports;
	await p.run(1);
	check('2 past the end: no blits, dark', device.imports === end && p.engine.brightness === 0);
}

// 3. The still: the thumbnail (maxresdefault cropped to the screen's aspect; oar2.jpg gives a vertical video's aspect)
//    until the first frame.
{
	thumbs.TcHvEFxk_78 = {oar2: [1080, 1920]};
	media[PROXY + 'TcHvEFxk_78' + Q] = {w: 1080, h: 1920, dur: 60, metaMs: 3000};
	const p = await page({config: {videoID: 'TcHvEFxk_78', offset: 0}});
	p.song.playing = true;
	await p.run(2.6);
	const s = JSON.parse(p.engine.screen);
	check('3 the thumbnail aspect while the metadata waits', Math.abs(s.width / s.height - 1080 / 1920) < 1e-6, s.width / s.height);
	check('3 the still shown before the first frame', p.engine.stillShown && p.engine.stillCopies === 1 && p.engine.brightness > 0, `${p.engine.stillShown} ${p.engine.stillCopies} ${p.engine.brightness}`);
	await p.run(1.5);
	check('3 the still off with the first frame', !p.engine.stillShown && p.engine.ready);
	const w = await coverCrop({width: 1280, height: 720, close() {}}, 9 / 16);
	check('3 cover crop centred', w.crop && w.crop[2] === 405 && w.crop[3] === 720 && w.crop[0] === 437, JSON.stringify(w.crop));
}

// 4. A video the proxy refuses: the media error carries no status, so the page asks the proxy once (its error answers
//    carry CORS) and shows the reason; no retry. A failure the proxy doesn't explain is retried once per page load.
const notices = p => [p.cinema.layer.notice].filter(Boolean);
{
	warnings.length = 0;
	media[PROXY + 'aaaaaaaaaaa' + Q] = {fail: [400], reason: [404, 'ERROR: [youtube] aaaaaaaaaaa: This video is unavailable']};
	const p = await page({config: {videoID: 'aaaaaaaaaaa', offset: 0}});
	p.song.playing = true;
	await p.run(1);
	check('4 one line with the reason', warnings.length === 1 && /aaaaaaaaaaa/.test(warnings[0]) && /This video is unavailable/.test(warnings[0]) && !/once more/.test(warnings[0]), warnings.join(' | '));
	check('4 the notice', notices(p).at(-1) === 'Cinema video unavailable: This video is unavailable', JSON.stringify(notices(p)));
	check('4 the reason asked once', fetched.filter(u => u === PROXY + 'aaaaaaaaaaa' + Q).length === 1);
	await sleep(1600);
	await p.run(1);
	check('4 no retry', videos.filter(v => v.m === media[PROXY + 'aaaaaaaaaaa' + Q]).length === 1);
	check('4 screen and environment gone', p.engine.screen === '' && p.engine.env === '' && p.engine.brightness === 0 && !p.engine.stillShown, `${p.engine.screen} ${p.engine.env}`);
	check('4 status', /cannot play: This video is unavailable/.test(status.textContent), status.textContent);
	media[PROXY + 'bbbbbbbbbbb' + Q] = {fail: [300], reason: [502, 'YouTube: Sign in to confirm you’re not a bot']};
	const f = await page({config: {videoID: 'bbbbbbbbbbb', offset: 0, forceEnvironmentModifications: true}});
	f.song.playing = true;
	await f.run(1);
	check('4 forced environment kept', f.engine.screen === '' && f.engine.env !== '' && /not a bot/.test(notices(f).at(-1) || ''), `${f.engine.env} ${notices(f)}`);
	warnings.length = 0;
	media[PROXY + 'NVMEKPw5KEY' + Q] = {w: 1280, h: 720, dur: 200, fail: [400, 400, 400]};
	const cfg = {videoID: 'NVMEKPw5KEY', offset: 29, duration: 205};
	const r = await page({config: cfg});
	r.song.playing = true;
	await r.run(1);
	check('4 unexplained: trying once more', warnings.length === 1 && /once more/.test(warnings[0]), warnings.join(' | '));
	check('4 the still while it waits', r.engine.stillShown && r.engine.brightness > 0);
	await sleep(1600);
	await r.run(1);
	check('4 retried once, then ended', videos.filter(v => v.m === media[PROXY + 'NVMEKPw5KEY' + Q]).length === 2 && r.engine.screen === '' && warnings.length === 2, `${warnings.length} ${r.engine.screen}`);
	check('4 the notice without a reason', notices(r).at(-1) === 'Cinema video unavailable: the video could not be played', JSON.stringify(notices(r)));
	await r.load(cfg);
	check('4 a new load drops the notice', r.cinema.layer.notice === null);
	r.song.t = 1;
	await r.run(1);
	await sleep(1600);
	await r.run(1);
	check('4 a new load: one element, no retry', videos.filter(v => v.m === media[PROXY + 'NVMEKPw5KEY' + Q]).length === 3, videos.filter(v => v.m === media[PROXY + 'NVMEKPw5KEY' + Q]).length);
}

// 5. A direct file without CORS (fails twice): no thumbnail, screen and environment modifications gone.
{
	const url = 'https://example.com/v.mp4';
	media[url] = {fail: [300, 300]};
	const p = await page({config: {videoUrl: url, offset: 0}});
	check('5 CORS asked', p.video().crossOrigin === 'anonymous');
	p.song.playing = true;
	await p.run(1);
	await sleep(1600);
	await p.run(1);
	check('5 screen and environment gone', p.engine.screen === '' && p.engine.env === '', `${p.engine.screen} ${p.engine.env}`);
	check('5 no thumbnail fetched', !fetched.some(u => /ytimg.*example/.test(u)));
}

// 6. Sync: a seek ahead by the learned lag when off by more than 0.25 s, a proportional rate nudge below that.
{
	media[PROXY + 'Qc11UPar4dQ' + Q] = {w: 1280, h: 720, dur: 116.5, seekMs: 600};
	const p = await page();
	p.song.t = 10;
	p.song.playing = true;
	await p.run(4);
	check('6 steady within 30 ms', Math.abs(p.error()) < 0.03, p.error());
	const seeks = p.video().seeks;
	p.song.t += 20;
	await p.run(0.3);
	check('6 one seek for the jump', p.video().seeks === seeks + 1, p.video().seeks - seeks);
	await p.run(4);
	check('6 landed within 60 ms after the jump', Math.abs(p.error()) < 0.06, p.error());
	p.video().t += 0.012;
	await p.run(0.1);
	check('6 a nudge', p.video().playbackRate < 1 && p.video().playbackRate > 0.95, p.video().playbackRate);
	await p.run(2);
	check('6 back to the base rate', Math.abs(p.video().playbackRate - 1) < 1e-3, p.video().playbackRate);
	p.song.speed = 1.5;
	await p.run(2);
	check('6 1.5x', Math.abs(p.video().playbackRate - 1.5) < 0.08 && Math.abs(p.error()) < 0.05, `${p.video().playbackRate} ${p.error()}`);
}

// 7. The screens: additionalScreens, the placement for Chroma's lookups, the user's screen settings.
{
	const cfg = {...CONFIG, screenCurvature: 0, additionalScreens: [{position: {x: -6, y: 1.5, z: -3.86}, rotation: {x: 0, y: 270, z: 0}, scale: {x: 0.2, y: 0.2, z: 0.2}}, {position: {x: 0, y: 1.5, z: 151.2}}]};
	const p = await page({config: cfg});
	await p.run(1);
	const s = JSON.parse(p.engine.screen);
	check('7 additional in the JSON', s.additional.length === 2 && s.additional[0][1][1] === 270 && s.additional[1][2][0] === 1, JSON.stringify(s.additional));
	const env = JSON.parse(p.engine.env);
	check('7 the placement for Chroma', env.screen && env.screen.position[2] === 80, JSON.stringify(env.screen));
	const flat = screenOf({}, 'BTSEnvironment', 16 / 9, null, {curved: false});
	check('7 CurvedScreen off: flat', flat.curvature === 0);
	const round = screenOf({}, 'BTSEnvironment', 16 / 9, null, {roundness: 0.5});
	check('7 corner roundness', round.vignette[0] === true && round.vignette[1] === 0.5 && round.vignette[2] === 0.02);
	// the screen light's intensity / pitch per scene: LightManager.OnGameSceneLoaded
	check('7 light', JSON.stringify(screenOf({}, 'BTSEnvironment', 16 / 9, null).light) === '[1.6,55]' && JSON.stringify(screenOf({}, 'BigMirrorEnvironment', 16 / 9, null).light) === '[2,15]' && JSON.stringify(screenOf({}, 'LizzoEnvironment', 16 / 9, null).light) === '[1,42]');
	// BloomIntensity: the config's `bloom` clamped to 0..2, else 1 (the mod's 100 %)
	check('7 bloom', s.bloom === 1 && screenOf({bloom: 1.5}, 'BTSEnvironment', 16 / 9, null).bloom === 1.5 && screenOf({bloom: 7}, 'BTSEnvironment', 16 / 9, null).bloom === 2 && screenOf({bloom: 0}, 'BTSEnvironment', 16 / 9, null).bloom === 0, String(s.bloom));
}

// 8. A same-origin test clip (?cinemaVideo): no CORS attribute, no thumbnail.
{
	const p = await page({search: '?cinemaVideo=media/timecode.mp4'});
	check('8 ?cinemaVideo', p.video().url === 'http://localhost/media/timecode.mp4' && p.video().crossOrigin === null, `${p.video().url} ${p.video().crossOrigin}`);
	check('8 a file source', globalThis.__bsr.cinema.source === 'file http://localhost/media/timecode.mp4', globalThis.__bsr.cinema.source);
	await p.run(1);
	check('8 no thumbnail for a file', !p.engine.stillShown && p.engine.stillCopies === 0);
}

// 9. A new load closes the video.
{
	const p = await page();
	await p.run(1);
	const v = p.video();
	p.cinema.reset();
	check('9 the element removed', v.removed === true && v.url === null);
	check('9 the engine emptied', p.engine.screen === '' && !p.engine.ready && !p.engine.stillShown);
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
