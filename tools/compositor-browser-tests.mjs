// Real captured replay, real map downloads and the actual WebGPU renderer. No fetch/clock/renderer substitutes.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {inflateSync} from 'node:zlib';
const require = createRequire(import.meta.url);
const puppeteer = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const url = new URL('compositor.html', process.argv[2] || 'http://127.0.0.1:3020/').href;
const browser = await puppeteer.launch({
	executablePath: process.env.CHROME_PATH || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio']
});
// Chrome screenshots use PNG color type 6. Decode its scanline filters to inspect actual output alpha/pixels.
function png(buffer) {
	let width, height, bits, type;
	const parts = [];
	for (let at = 8; at < buffer.length; ) {
		const n = buffer.readUInt32BE(at),
			name = buffer.toString('ascii', at + 4, at + 8),
			bytes = buffer.subarray(at + 8, at + 8 + n);
		if (name === 'IHDR') {
			width = bytes.readUInt32BE(0);
			height = bytes.readUInt32BE(4);
			bits = bytes[8];
			type = bytes[9];
		}
		if (name === 'IDAT') parts.push(bytes);
		at += n + 12;
	}
	assert.equal(bits, 8);
	assert([2, 6].includes(type));
	const stride = type === 6 ? 4 : 3,
		raw = inflateSync(Buffer.concat(parts)),
		pixels = Buffer.alloc(width * height * stride);
	const paeth = (a, b, c) => {
		const p = a + b - c,
			x = Math.abs(p - a),
			y = Math.abs(p - b),
			z = Math.abs(p - c);
		return x <= y && x <= z ? a : y <= z ? b : c;
	};
	for (let y = 0; y < height; y++) {
		const filter = raw[y * (width * stride + 1)];
		for (let x = 0; x < width * stride; x++) {
			const at = y * width * stride + x,
				left = x >= stride ? pixels[at - stride] : 0,
				up = y ? pixels[at - width * stride] : 0,
				corner = y && x >= stride ? pixels[at - width * stride - stride] : 0;
			const prediction = [0, left, up, Math.floor((left + up) / 2), paeth(left, up, corner)][filter];
			pixels[at] = (raw[y * (width * stride + 1) + 1 + x] + prediction) & 255;
		}
	}
	return {pixel: (x, y) => [...pixels.subarray((y * width + x) * stride, (y * width + x + 1) * stride)], width, height, stride};
}
try {
	const page = await browser.newPage();
	await page.setViewport({width: 1280, height: 720});
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));
	page.on('requestfailed', (r) => {
		if (r.failure()?.errorText !== 'net::ERR_ABORTED') console.log('request failed:', r.url(), r.failure()?.errorText);
	});
	page.on('console', (m) => {
		if (m.type() === 'error') errors.push(m.text());
	});
	await page.goto(url, {waitUntil: 'domcontentloaded'});
	await page.waitForFunction(() => window.__bsr?.gpu || window.__bsr?.errors?.length, {timeout: 120000});
	assert.equal(await page.evaluate(() => window.__bsr.errors.length), 0);
	let serial = 0;
	async function command(type, fields) {
		return page.evaluate(
			({type, fields, requestId}) =>
				new Promise((resolve, reject) => {
					const timer = setTimeout(() => reject(new Error('command timed out')), 30000);
					const receive = (event) => {
						if (event.data.type === 'replayx:result' && event.data.requestId === requestId) {
							clearTimeout(timer);
							window.removeEventListener('message', receive);
							resolve(event.data);
						}
					};
					window.addEventListener('message', receive);
					window.postMessage({type: `replayx:${type}`, version: 1, requestId, ...fields}, '*');
				}),
			{type, fields, requestId: `compositor-${++serial}`}
		);
	}
	const source = {kind: 'tarf', path: '/fixtures/ta-captured.tarf'};
	const configure = async (c) => {
		const result = await command('configure', {config: c});
		assert.equal(result.ok, true, result.error);
	};
	await configure({
		compositor: {
			players: [{id: 'one', source}],
			views: [
				{id: 'pov', player: 'one', rect: [0, 0, 0.45, 0.8]},
				{id: 'free', player: 'one', rect: [0.55, 0, 0.45, 0.8], camera: {mode: 'free', px: 1, py: 2, pz: -3, ry: -15, rx: 10, fov: 80}}
			],
			settings: {fpsLimit: 30, pixelRatio: 0.4},
			transport: {playing: false, time: 15}
		}
	});
	await page.waitForFunction(
		() => window.__bsr.state?.ready || [...window.__bsr.players.values()].some((p) => p.error) || window.__bsr.errors.length,
		{timeout: 180000}
	);
	let state = (await command('get-state', {})).state;
	assert.equal(state.ready, true, JSON.stringify(state));
	assert.equal(state.diagnostics.devices, 1);
	assert(state.beat > 0, 'state reports the actual beat');
	assert(state.map.title, 'state includes the loaded map title');
	assert(state.players[0].playerId, 'state retains replay player identity');
	assert.equal(state.diagnostics.audioTracks, 1);
	await page.waitForFunction(() => window.__bsr.rendered > 10);
	const before = await page.evaluate(() => ({p: __bsr.prepared, r: __bsr.rendered}));
	await page.waitForFunction((r) => __bsr.rendered >= r + 10, {}, before.r);
	const after = await page.evaluate(() => ({p: __bsr.prepared, r: __bsr.rendered}));
	assert.equal(after.r - before.r, 2 * (after.p - before.p), 'two camera draws share one prepared simulation');
	const image = png(Buffer.from(await page.screenshot({omitBackground: true})));
	assert.equal(image.stride, 4, 'transparent screenshot has an alpha channel');
	assert.equal(image.pixel(640, 350)[3], 0, 'the gap between POVs is transparent');
	assert.equal(image.pixel(100, 650)[3], 0, 'unused canvas below POVs is transparent');
	assert.equal(image.pixel(250, 300)[3], 255, 'POVs are opaque inside their rectangles');
	let lit = 0,
		different = 0;
	for (let y = 100; y < 500; y += 13)
		for (let x = 50; x < 500; x += 13) {
			const a = image.pixel(x, y),
				b = image.pixel(x + 704, y);
			if (a[0] + a[1] + a[2] > 15) lit++;
			if (a.slice(0, 3).some((n, i) => Math.abs(n - b[i]) > 5)) different++;
		}
	assert(lit > 10, 'POV renders real scene content');
	assert(different > 10, 'free perspective differs from POV');
	await configure({compositor: {players: [{id: 'one', settings: {showHud: true, hitScores: true, hitScoreConfig: 'hsv-vanilla'}}]}});
	await page.waitForFunction(
		() => {
			const p = __bsr.players.get('one');
			return p.hud?.ready && p.hitScores.loaded && p.hitScores.entry.kind === 'hsv';
		},
		{timeout: 30000}
	);
	assert.equal((await command('transport', {transport: {playing: true, time: 20, rate: 1.25}})).ok, true);
	await page.waitForFunction(() => __bsr.state.time > 20.3);
	await command('transport', {transport: {playing: false}});
	const paused = (await command('get-state', {})).state.time;
	await page.waitForFunction((t) => performance.now() > t + 350, {}, await page.evaluate(() => performance.now()));
	assert(Math.abs((await command('get-state', {})).state.time - paused) < 0.03, 'pause holds the shared clock');
	for (const count of [2, 6, 8]) {
		await configure({
			compositor: {
				players: Array.from({length: count}, (_, i) => ({id: `p${i}`, source, offsetSeconds: i === 1 ? 1.5 : 0})),
				views: Array.from({length: count}, (_, i) => ({id: `v${i}`, player: `p${i}`})),
				audio: 'p0',
				focus: null,
				transport: {playing: false, time: 15}
			}
		});
		await page.waitForFunction(
			(n) => __bsr.state?.players.length === n && (__bsr.state.ready || __bsr.state.players.some((p) => p.error)),
			{timeout: 240000},
			count
		);
		state = (await command('get-state', {})).state;
		assert.equal(state.ready, true, JSON.stringify(state));
		assert(!state.players.some((p) => p.error), JSON.stringify(state));
		assert.equal(state.diagnostics.targets, count);
		assert.equal(state.diagnostics.audioTracks, 1);
		assert(Math.abs(state.players[1].time - state.players[0].time - 1.5) < 0.001, 'player offsets use the same timeline');
		const start = await page.evaluate(() => ({at: performance.now(), p: __bsr.prepared, r: __bsr.rendered}));
		await page.waitForFunction((r) => __bsr.rendered >= r + 20, {}, start.r);
		const end = await page.evaluate(() => ({at: performance.now(), p: __bsr.prepared, r: __bsr.rendered}));
		console.log(
			JSON.stringify({
				players: count,
				output: '1280x720',
				frames: (end.r - start.r) / count,
				elapsedMs: Math.round(end.at - start.at),
				assets: state.diagnostics.assets,
				gpuAssets: state.diagnostics.gpuAssets
			})
		);
	}
	await configure({compositor: {focus: 'v0'}});
	await page.waitForFunction(() => __bsr.state.views.length === 1 && __bsr.state.diagnostics.targets === 1);
	await page.setViewport({width: 900, height: 600});
	await page.waitForFunction(() => document.querySelector('canvas').width === 900);
	await configure({compositor: {audio: 'p1', focus: null, transport: {time: 30, playing: false}}});
	await page.waitForFunction(() => __bsr.state.audio === 'p1' && __bsr.state.audioReady && __bsr.state.time >= 29.9);
	assert.equal((await command('get-state', {})).state.diagnostics.audioTracks, 1);
	assert.equal((await command('stop', {})).ok, true);
	await page.waitForFunction(() => __bsr.state.players.length === 0 && __bsr.state.diagnostics.targets === 0);
	assert.equal(errors.length, 0, errors.join('\n'));
	console.log(
		'compositor-browser-tests: real TARF/map, two cameras, transparent gaps, transport, 2/6/8 players, focus, resize, audio handover and cleanup pass'
	);
} finally {
	await browser.close();
}
