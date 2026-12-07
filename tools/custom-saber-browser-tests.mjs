// Real original Unity bundles, a captured TA replay, its downloaded map and WebGPU. No substituted renderer/data.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {inflateSync} from 'node:zlib';
import {readdir, mkdir, writeFile, readFile} from 'node:fs/promises';
import path from 'node:path';
const require = createRequire(import.meta.url);
const puppeteer = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const base = process.argv[2] || 'http://127.0.0.1:3020/';
const corpus = path.resolve(process.argv[3] || '../chroviewer/public/sabers/source');
const output = process.env.SABER_TEST_OUTPUT || '/tmp/replayx-saber-browser';
await mkdir(output, {recursive: true});
const files = (await readdir(corpus)).filter((name) => /\.(saber|whacker|qsaber)$/.test(name) || name === 'CubeCommunityV1').sort();
assert(files.length, 'supply a directory containing real .saber, .whacker or .qsaber files');
const browser = await puppeteer.launch({
	executablePath: process.env.CHROME_PATH || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio']
});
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

let serial = 0;
async function command(page, type, fields) {
	return page.evaluate(
		({type, fields, requestId}) =>
			new Promise((resolve, reject) => {
				const timer = setTimeout(() => reject(new Error('command timed out')), 30000);
				const receive = ({data}) => {
					if (data.type !== 'replayx:result' || data.requestId !== requestId) return;
					clearTimeout(timer);
					window.removeEventListener('message', receive);
					resolve(data);
				};
				window.addEventListener('message', receive);
				window.postMessage({type: `replayx:${type}`, version: 1, requestId, ...fields}, '*');
			}),
		{type, fields, requestId: `saber-${++serial}`}
	);
}
try {
	const page = await browser.newPage();
	await page.setViewport({width: 1280, height: 720});
	const errors = [];
	page.on('pageerror', (e) => {
		errors.push(e.message);
		console.log('pageerror', e.stack);
	});
	page.on('console', (m) => {
		if (m.type() === 'error' && !m.text().startsWith('Failed to load resource:')) {
			errors.push(m.text());
			console.log('error', m.text());
		}
	});
	// the bar hides below the view after 3 s without pointer activity: bring it back before clicking its buttons
	const showControls = async () => {
		await page.mouse.move(640, 500);
		await page.mouse.move(640, 700, {steps: 5});
		await page.waitForFunction(() => {
			const rect = document.getElementById('settingsButton')?.getBoundingClientRect();
			return document.body.classList.contains('showControls') && !!rect && rect.bottom <= innerHeight;
		});
	};
	// the settings panel opens with a transition (display: none before it): its controls are clickable once it is in view
	const openSettings = async () => {
		await showControls();
		await page.click('#settingsButton');
		await page.waitForFunction(() => {
			const rect = document.getElementById('settingsClose')?.getBoundingClientRect();
			return !!document.querySelector('#settingsContainer.settingsActive') && !!rect && rect.width > 0 && rect.bottom <= innerHeight && rect.right <= innerWidth;
		});
	};
	const url = new URL('?tarfPath=/fixtures/ta-captured.tarf&t=15&reesetup=none', base);
	await page.goto(url.href, {waitUntil: 'domcontentloaded'});
	await page.waitForFunction(() => window.__bsr?.load?.ready || window.__bsr?.error, {timeout: 180000});
	assert.equal(await page.evaluate(() => __bsr.error || null), null);
	await page.evaluate(() => {
		for (const [key, value] of Object.entries({fpsLimit: 30, mirrorQuality: 'off', showHud: false, pixelRatio: 0.6}))
			__bsr.settings.set(key, value);
	});
	// the Custom model blocks are the settings panel island's, in once the panel has opened
	await openSettings();
	await page.click('#settingsClose');
	await new Promise((resolve) => setTimeout(resolve, 1500));
	const baseline = png(Buffer.from(await page.screenshot()));
	const results = [];
	for (const name of files) {
		console.log('upload', name);
		await (await page.$('#customModel-saber input[type=file]')).uploadFile(path.join(corpus, name));
		await page.waitForFunction(
			(name) => {
				const s = __bsr.customModels.saber;
				return s.error || (s.state === 'active' && s.active?.name === name);
			},
			{timeout: 180000},
			name
		);
		assert.equal(await page.evaluate(() => __bsr.customModels.saber.error), '', name);
		await new Promise((resolve) => setTimeout(resolve, 1200));
		const report = await page.evaluate(() => JSON.parse(__bsr.player.custom_report('saber')));
		assert(report.draws > 0, `${name}: GPU draw commands exist`);
		assert.equal(report.stats.programs_failed, 0, `${name}: every shader translates`);
		assert(
			[...report.frame.matchAll(/: (\d+) draws/g)].reduce((n, m) => n + Number(m[1]), 0) > 0,
			`${name}: actual visible draws are reported: ${report.frame}`
		);
		const capture = Buffer.from(await page.screenshot({path: path.join(output, `${name}.png`)}));
		const image = png(capture);
		let different = 0;
		for (let y = 150; y < 650; y += 2)
			for (let x = 50; x < 1200; x += 2) {
				const a = baseline.pixel(x, y),
					b = image.pixel(x, y);
				if (a.slice(0, 3).some((n, i) => Math.abs(n - b[i]) > 8)) different++;
			}
		assert(different > 50, `${name}: custom model changes actual replay pixels (${different})`);
		results.push({file: name, different, report});
		console.log(JSON.stringify({file: name, different, draws: report.draws, programs: report.stats.programs_ok}));
	}
	await openSettings();
	await page.click('button.settings-tab-button[data-tab=sabers]');
	await page.click('.settings-tab-pane[data-tab=sabers] .subTabs [data-sub=custom]');
	await page.$eval('#customModel-saber', (el) => el.scrollIntoView({block: 'center'}));
	assert(await page.$eval('#customModel-saber button', (el) => el.offsetParent !== null), "upload control is visible in the Sabers tab's Custom model");
	await page.screenshot({path: path.join(output, 'upload-ui.png')});
	assert(await page.$eval('#customModel-saber [role=status]', (el) => el.textContent.includes('Using')));
	await page.click('#settingsClose');
	const previous = await page.evaluate(() => __bsr.customModels.saber.active.name);
	const invalid = path.join(output, 'invalid.saber');
	await writeFile(invalid, 'invalid Unity bundle');
	await (await page.$('#customModel-saber input[type=file]')).uploadFile(invalid);
	await page.waitForFunction(() => !!__bsr.customModels.saber.error);
	assert.equal(await page.evaluate(() => __bsr.customModels.saber.active.name), previous, 'bad input retains working model');
	assert(await page.evaluate(() => JSON.parse(__bsr.player.custom_report('saber')).draws > 0));
	await page.evaluate(() => __bsr.settings.set('customSaberEnabled', false));
	assert.equal(await page.evaluate(() => __bsr.player.custom_report('saber')), 'null', 'toggle restores default');
	await page.evaluate(() => __bsr.settings.set('customSaberEnabled', true));
	await page.waitForFunction(() => __bsr.customModels.saber.state === 'active');
	console.log('reload saved selection');
	await page.reload({waitUntil: 'domcontentloaded'});
	await page.waitForFunction(() => window.__bsr?.load?.ready && window.__bsr.customModels?.saber.state === 'active', {timeout: 180000});
	assert.equal(await page.evaluate(() => __bsr.customModels.saber.active.name), previous, 'IndexedDB survives reload');
	console.log('URL selection');
	const saved = (await readFile(path.join(corpus, previous))).toString('base64');
	const blob = await page.evaluate((binary) => URL.createObjectURL(new Blob([Uint8Array.from(atob(binary), (c) => c.charCodeAt(0))])), saved);
	assert.equal((await command(page, 'settings', {settings: {customSaberUrl: blob, customSaberEnabled: true}})).ok, true);
	await page.waitForFunction(
		(name) => {
			const s = __bsr.customModels.saber;
			return s.state === 'active' && !s.error && s.active.name !== name;
		},
		{timeout: 180000},
		previous
	);
	assert.equal((await command(page, 'settings', {settings: {customSaberUrl: ''}})).ok, true);
	await page.waitForFunction((name) => __bsr.customModels.saber.active?.name === name, {timeout: 180000}, previous);
	assert.equal((await command(page, 'load', {source: {kind: 'tarf', path: '/fixtures/ta-captured.tarf'}})).ok, true);
	await page.waitForFunction(() => __bsr.load?.ready, {timeout: 180000});
	assert.equal(await page.evaluate(() => __bsr.customModels.saber.state), 'active', 'replay switch retains installed model');
	console.log('compositor selection');
	const compositor = await browser.newPage();
	compositor.on('pageerror', (e) => errors.push(e.message));
	await compositor.setViewport({width: 1280, height: 720});
	await compositor.goto(new URL('compositor.html', base).href, {waitUntil: 'domcontentloaded'});
	await compositor.waitForFunction(() => window.__bsr?.gpu, {timeout: 120000});
	assert.equal(
		(
			await command(compositor, 'configure', {
				config: {
					compositor: {
						players: [
							{id: 'one', source: {kind: 'tarf', path: '/fixtures/ta-captured.tarf'}},
							{id: 'two', source: {kind: 'tarf', path: '/fixtures/ta-captured.tarf'}}
						],
						views: [
							{id: 'a', player: 'one'},
							{id: 'b', player: 'one'},
							{id: 'c', player: 'two'}
						],
						settings: {customSaberEnabled: true, fpsLimit: 30, pixelRatio: 0.4},
						transport: {playing: false, time: 15}
					}
				}
			})
		).ok,
		true
	);
	await compositor.waitForFunction(
		() => __bsr.state?.ready && [...__bsr.players.values()].every((p) => p.customModels.saber.state === 'active'),
		{timeout: 240000}
	);
	await new Promise((resolve) => setTimeout(resolve, 1500));
	const composed = await compositor.evaluate(() => {
		const players = [...__bsr.players.values()];
		return {
			shared: players[0].customModels.saber.active === players[1].customModels.saber.active,
			reports: players.map((p) => JSON.parse(p.player.custom_report('saber'))),
			audio: __bsr.state.diagnostics.audioTracks,
			errors: __bsr.errors
		};
	});
	assert(composed.shared, 'players reuse the same converted selection');
	assert.equal(composed.audio, 1);
	assert.equal(composed.errors.length, 0);
	assert(
		composed.reports.every((r) => /: [1-9]\d* draws/.test(r.frame)),
		'custom sabers render for both compositor players'
	);
	const differentFile = files.find((name) => name !== previous) || files[0];
	const binary = (await readFile(path.join(corpus, differentFile))).toString('base64');
	const urls = await compositor.evaluate(
		({blob, binary}) => {
			window.saberUpdateBefore = {
				entries: [...__bsr.players.values()],
				gpu: __bsr.gpu,
				song: __bsr.song,
				serial: __bsr.song.serial,
				time: __bsr.state.time
			};
			const second = URL.createObjectURL(new Blob([Uint8Array.from(atob(binary), (c) => c.charCodeAt(0))]));
			return [blob, second];
		},
		{blob, binary}
	);
	let saberRequests = 0;
	compositor.on('request', (request) => {
		if (request.url() === urls[0]) saberRequests++;
	});
	assert.equal((await command(compositor, 'settings', {playerId: 'one', settings: {customSaberUrl: urls[0], saberWidth: 75}})).ok, true);
	await compositor.waitForFunction(
		(url) =>
			__bsr.players.get('one').customModels.saber.active?.name === url.split('/').pop() &&
			__bsr.players.get('one').customModels.saber.snapshot().url === url &&
			__bsr.players.get('one').customModels.saber.state === 'active',
		{},
		urls[0]
	);
	assert.equal((await command(compositor, 'settings', {playerId: 'two', settings: {customSaberUrl: urls[0]}})).ok, true);
	await compositor.waitForFunction(() => __bsr.players.get('one').customModels.saber.active === __bsr.players.get('two').customModels.saber.active);
	assert.equal(saberRequests, 1, 'same saber URL downloads and converts once for both players');
	assert.equal((await command(compositor, 'settings', {playerId: 'two', settings: {customSaberUrl: urls[1]}})).ok, true);
	await compositor.waitForFunction(
		() =>
			__bsr.players.get('two').customModels.saber.state === 'active' &&
			__bsr.players.get('one').customModels.saber.active !== __bsr.players.get('two').customModels.saber.active
	);
	assert.equal((await command(compositor, 'settings', {settings: {fpsLimit: 45}})).ok, true);
	const scoped = await command(compositor, 'get-state', {playerId: 'one'});
	assert.equal(scoped.settings.saberWidth, 75, 'player settings patch survives subsequent patches');
	assert.equal(scoped.playerId, 'one');
	assert(
		scoped.state.players.every((p) => p.sabers.status === 'active'),
		'saber state is available over postMessage'
	);
	assert.equal((await command(compositor, 'settings', {playerId: 'absent', settings: {saberWidth: 1}})).ok, false);
	assert.equal(
		(await command(page, 'settings', {playerId: 'one', settings: {saberWidth: 1}})).ok,
		false,
		'single viewer rejects player scope'
	);
	assert(
		await compositor.evaluate(() => {
			const before = window.saberUpdateBefore,
				entries = [...__bsr.players.values()];
			return (
				entries.length === before.entries.length &&
				entries.every((p, i) => p === before.entries[i]) &&
				__bsr.gpu === before.gpu &&
				__bsr.song === before.song &&
				__bsr.song.serial === before.serial &&
				Math.abs(__bsr.state.time - before.time) < 0.02
			);
		}),
		'live settings retain replay players, GPU, song and paused clock'
	);
	console.log('scoped settings, independent saber files and URL sharing pass');
	await compositor.screenshot({path: path.join(output, 'compositor.png'), omitBackground: true});
	await command(compositor, 'stop', {});
	await compositor.close();
	await writeFile(path.join(output, 'results.json'), JSON.stringify(results, null, 2));
	console.log('Vivify map priority');
	const vivify = await browser.newPage();
	vivify.on('pageerror', (e) => errors.push(e.message));
	await vivify.setViewport({width: 1280, height: 720});
	await vivify.goto(new URL('?id=512ea&t=30&reesetup=none', base).href, {waitUntil: 'domcontentloaded'});
	await vivify.waitForFunction(() => window.__bsr?.load?.ready || window.__bsr?.error, {timeout: 240000});
	assert.equal(await vivify.evaluate(() => __bsr.error || null), null);
	await vivify.waitForFunction(() => __bsr.customModels?.saber.state === 'active', {timeout: 180000});
	await new Promise((resolve) => setTimeout(resolve, 1500));
	const map = await vivify.evaluate(() => ({
		controlled: JSON.parse(__bsr.player.vivify_controlled()),
		map: JSON.parse(__bsr.player.vivify_report()),
		saber: JSON.parse(__bsr.player.custom_report('saber'))
	}));
	assert(map.controlled.sabers && map.controlled.trails, 'real map assigns both models and trails');
	assert(map.map.report.includes('prefab'), 'the map Vivify renderer stays loaded');
	assert(!/^instance /m.test(map.saber.frame), 'uploaded models/trails yield to the real map assignments');
	await vivify.screenshot({path: path.join(output, 'vivify-map.png')});
	await vivify.close();
	assert.equal(errors.length, 0, errors.join('\n'));
	console.log(
		`custom-saber-browser-tests: ${files.length} original bundles rendered; invalid upload, default toggle, URL config, replay switch, persistence, compositor and real Vivify map priority pass`
	);
} finally {
	await browser.close();
}
