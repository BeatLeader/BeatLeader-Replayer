// Real original Unity bundles, a captured TA replay, its downloaded map and WebGPU. No substituted renderer/data.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {inflateSync} from 'node:zlib';
import {createHash} from 'node:crypto';
import {readdir, mkdir, writeFile, readFile} from 'node:fs/promises';
import path from 'node:path';
const require = createRequire(import.meta.url);
const puppeteer = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const base = process.argv[2] || 'http://127.0.0.1:3020/';
const corpus = path.resolve(process.argv[3] || '../chroviewer/public/sabers/source');
const output = process.env.SABER_TEST_OUTPUT || '/tmp/replayx-saber-browser';
await mkdir(output, {recursive: true});
const files = (await readdir(corpus)).filter((name) => /\.(saber|saber2|whacker|qsaber)$/.test(name) || name === 'CubeCommunityV1').sort();
assert(files.length, 'supply a directory containing real .saber, .saber2, .whacker or .qsaber files');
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

const md5Of = async (file) => createHash('md5').update(await readFile(file)).digest('hex');
const sabers = (page) =>
	page.evaluate(() => {
		const {parts} = __bsr.customModels.snapshot('saber');
		return {left: parts.saberLeft, right: parts.saberRight};
	});
const reportOf = (page, source) =>
	page.evaluate((source) => {
		const slot = __bsr.customModels.slots().find((s) => s.source === source);
		return slot ? JSON.parse(__bsr.player.custom_report(slot.slot)) : null;
	}, source);
const drawnBy = (page, source) =>
	page.waitForFunction(
		(source) => {
			const {parts} = __bsr.customModels.snapshot('saber');
			const p = parts.saberLeft;
			return (p.choice === source && p.error) || (p.choice === source && p.status === 'active' && parts.saberRight.status === 'active');
		},
		{timeout: 180000},
		source
	);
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
	const md5s = {};
	for (const name of files) {
		console.log('add', name);
		const md5 = (md5s[name] = await md5Of(path.join(corpus, name)));
		await (await page.$('#customModel-saber input[type=file]')).uploadFile(path.join(corpus, name));
		await drawnBy(page, md5);
		assert.equal((await sabers(page)).left.error, null, name);
		await new Promise((resolve) => setTimeout(resolve, 1200));
		const report = await reportOf(page, md5);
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
	assert(await page.$eval('#customModel-saber button', (el) => el.offsetParent !== null), "add control is visible in the Sabers tab's Custom model");
	await page.screenshot({path: path.join(output, 'upload-ui.png')});
	assert(await page.$eval('#customModel-saber .cmLine[data-part=saberLeft]', (el) => el.dataset.state === 'active'));
	await page.click('#settingsClose');
	const previousName = files[files.length - 1];
	const previous = md5s[previousName];
	const invalid = path.join(output, 'invalid.saber');
	await writeFile(invalid, 'invalid Unity bundle');
	const invalidMd5 = await md5Of(invalid);
	await (await page.$('#customModel-saber input[type=file]')).uploadFile(invalid);
	await page.waitForFunction((md5) => {
		const p = __bsr.customModels.snapshot('saber').parts.saberLeft;
		return p.choice === md5 && !!p.error;
	}, {}, invalidMd5);
	assert.equal((await sabers(page)).left.status, 'active', 'bad input retains the working model');
	assert((await reportOf(page, previous))?.draws > 0, 'the previous file still draws');
	await page.evaluate((md5) => __bsr.customModels.remove('saber', md5), invalidMd5);
	await page.evaluate((md5) => {
		__bsr.settings.set('customSaberLeft', md5);
		__bsr.settings.set('customSaberRight', md5);
	}, previous);
	await drawnBy(page, previous);
	await page.evaluate(() => __bsr.settings.set('customSaberEnabled', false));
	await page.waitForFunction(() => __bsr.customModels.slots().length === 0);
	assert.equal(await page.evaluate(() => __bsr.player.custom_report(0)), 'null', 'toggle restores default');
	await page.evaluate(() => __bsr.settings.set('customSaberEnabled', true));
	await drawnBy(page, previous);
	console.log('reload kept selection');
	await page.reload({waitUntil: 'domcontentloaded'});
	await page.waitForFunction(() => window.__bsr?.load?.ready && window.__bsr.customModels?.snapshot('saber').status === 'active', {timeout: 180000});
	assert.equal((await sabers(page)).left.choice, previous, 'IndexedDB survives reload');
	console.log('URL selection');
	const saved = (await readFile(path.join(corpus, previousName))).toString('base64');
	const blob = await page.evaluate((binary) => URL.createObjectURL(new Blob([Uint8Array.from(atob(binary), (c) => c.charCodeAt(0))])), saved);
	assert.equal((await command(page, 'settings', {settings: {customSaberLeft: blob, customSaberRight: blob, customSaberEnabled: true}})).ok, true);
	await drawnBy(page, blob);
	assert.equal((await sabers(page)).left.error, null);
	assert.equal((await command(page, 'settings', {settings: {customSaberLeft: previous, customSaberRight: previous}})).ok, true);
	await drawnBy(page, previous);
	assert.equal((await command(page, 'load', {source: {kind: 'tarf', path: '/fixtures/ta-captured.tarf'}})).ok, true);
	await page.waitForFunction(() => __bsr.load?.ready, {timeout: 180000});
	assert.equal((await sabers(page)).left.status, 'active', 'replay switch retains installed model');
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
						settings: {customSaberEnabled: true, customSaberLeft: previous, customSaberRight: previous, fpsLimit: 30, pixelRatio: 0.4},
						transport: {playing: false, time: 15}
					}
				}
			})
		).ok,
		true
	);
	await compositor.waitForFunction(
		() => __bsr.state?.ready && [...__bsr.players.values()].every((p) => p.customModels.snapshot('saber').status === 'active'),
		{timeout: 240000}
	);
	await new Promise((resolve) => setTimeout(resolve, 1500));
	const composed = await compositor.evaluate(() => {
		const players = [...__bsr.players.values()];
		return {
			shared: players[0].customModels.snapshot('saber').name === players[1].customModels.snapshot('saber').name,
			reports: players.map((p) => JSON.parse(p.player.custom_report(p.customModels.slots()[0].slot))),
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
	const differentFile = files.find((name) => name !== previousName) || files[0];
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
	const drawing = (id, url) => {
		const {parts} = __bsr.players.get(id).customModels.snapshot('saber');
		return parts.saberLeft.choice === url && parts.saberLeft.status === 'active' && parts.saberRight.status === 'active';
	};
	const both = (url) => ({customSaberLeft: url, customSaberRight: url});
	assert.equal((await command(compositor, 'settings', {playerId: 'one', settings: {...both(urls[0]), saberWidth: 75}})).ok, true);
	await compositor.waitForFunction(`(${drawing})('one', ${JSON.stringify(urls[0])})`, {timeout: 180000});
	assert.equal((await command(compositor, 'settings', {playerId: 'two', settings: both(urls[0])})).ok, true);
	await compositor.waitForFunction(`(${drawing})('two', ${JSON.stringify(urls[0])})`, {timeout: 180000});
	assert.equal(saberRequests, 1, 'same saber URL downloads and converts once for both players');
	assert.equal((await command(compositor, 'settings', {playerId: 'two', settings: both(urls[1])})).ok, true);
	await compositor.waitForFunction(
		`(${drawing})('two', ${JSON.stringify(urls[1])}) && (${drawing})('one', ${JSON.stringify(urls[0])})`,
		{timeout: 180000}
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
	await vivify.waitForFunction(() => __bsr.customModels?.snapshot('saber').status === 'active', {timeout: 180000});
	await new Promise((resolve) => setTimeout(resolve, 1500));
	const map = await vivify.evaluate(() => ({
		controlled: JSON.parse(__bsr.player.vivify_controlled()),
		map: JSON.parse(__bsr.player.vivify_report()),
		saber: JSON.parse(__bsr.player.custom_report(__bsr.customModels.slots()[0].slot))
	}));
	assert(map.controlled.sabers && map.controlled.trails, 'real map assigns both models and trails');
	assert(map.map.report.includes('prefab'), 'the map Vivify renderer stays loaded');
	assert(!/^instance /m.test(map.saber.frame), 'uploaded models/trails yield to the real map assignments');
	await vivify.screenshot({path: path.join(output, 'vivify-map.png')});
	await vivify.close();
	assert.equal(errors.length, 0, errors.join('\n'));
	console.log(
		`custom-saber-browser-tests: ${files.length} original bundles rendered; invalid file, default toggle, URL config, replay switch, persistence, compositor and real Vivify map priority pass`
	);
} finally {
	await browser.close();
}
