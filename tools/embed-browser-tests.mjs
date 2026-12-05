// Real browser windows, WebGPU, captured TA replay data and the real BeatSaver map. No mocked fetch or renderer.
// Start tools/serve.py, install puppeteer-core, then run this file. CHROME_PATH / PUPPETEER_MODULE select local tools.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const puppeteer = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const viewerUrl = process.argv[2] || 'http://127.0.0.1:3020/';
const parentUrl = new URL('/embed-test.html', viewerUrl);
parentUrl.hostname = parentUrl.hostname === '127.0.0.1' ? 'localhost' : '127.0.0.1';
parentUrl.searchParams.set('viewer', viewerUrl);
const browser = await puppeteer.launch({
	executablePath: process.env.CHROME_PATH || (process.platform === 'darwin' ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : process.platform === 'win32' ? 'C:/Program Files/Google/Chrome/Application/chrome.exe' : '/usr/bin/chromium'),
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio'],
});
try {
	const page = await browser.newPage();
	await page.setViewport({width: 1280, height: 900});
	await page.goto(parentUrl.href, {waitUntil: 'domcontentloaded'});
	await page.waitForFunction(() => window.embedTest.messages.some(m => m.type === 'replayx:ready'), {timeout: 120000});
	const frame = page.frames().find(f => f.url().startsWith(viewerUrl));
	assert(frame, 'viewer iframe is present');
	let serial = 0;
	async function command(type, fields = {}) {
		const requestId = `check-${++serial}`;
		await page.evaluate(({type, fields, requestId}) => window.embedTest.send({type: `replayx:${type}`, version: 1, requestId, ...fields}), {type, fields, requestId});
		await page.waitForFunction(id => window.embedTest.messages.some(m => m.requestId === id), {timeout: 120000}, requestId);
		return page.evaluate(id => window.embedTest.messages.find(m => m.requestId === id), requestId);
	}
	await page.evaluate(() => window.embedTest.fromSibling({type: 'replayx:ping', version: 1, requestId: 'sibling'}));
	assert.equal((await command('ping')).ok, true);
	assert.equal(await page.evaluate(() => window.embedTest.messages.some(m => m.type === 'test:relay' && m.message.requestId === 'sibling')), false, 'a sibling window cannot command the viewer');
	const source = {kind: 'tarf', path: '/fixtures/ta-captured.tarf'};
	assert.equal((await command('configure', {config: {
		source, settings: {fpsLimit: 30, pixelRatio: 0.5, mirrorQuality: 'off', pauseOnUnfocus: false},
		view: {hideUI: true, camera: {mode: 'pov'}}, transport: {playing: false, time: 10, volume: 0.25},
	}})).ok, true);
	await frame.waitForFunction(() => window.__bsr?.load?.ready || window.__bsr?.error, {timeout: 120000});
	const ready = (await command('get-state')).state;
	assert.equal(ready.error, null);
	assert.equal(ready.ready, true);
	assert.equal(ready.playing, false);
	assert.equal(ready.time, 10);
	assert.equal(await frame.evaluate(() => window.__bsr.replay.unmatchedEvents), 0);
	assert.equal((await command('transport', {transport: {playing: true}})).ok, true);
	await frame.waitForFunction(() => window.__bsr.embed.actions.state().time > 11, {timeout: 30000});
	await command('transport', {transport: {playing: false}});
	const paused = (await command('get-state')).state.time;
	await new Promise(resolve => setTimeout(resolve, 300));
	assert(Math.abs((await command('get-state')).state.time - paused) < 0.05, 'paused clock holds');
	assert.equal((await command('settings', {settings: {fpsLimit: -1}})).ok, false);
	assert.equal((await command('settings', {settings: {fpsLimit: 30}})).ok, true);
	const state = await command('get-state');
	assert.equal(state.settings.fpsLimit, 30);
	const saved = await frame.evaluate(() => JSON.parse(localStorage.getItem('settings') || '{}'));
	assert.notEqual(saved.fpsLimit, 30, 'embedded setting is not saved as a user preference');
	const drawn = await frame.evaluate(async () => {
		const previous = window.__bsr.frames.at(-1);
		await new Promise(resolve => setTimeout(resolve, 1000));
		return window.__bsr.frames.length - window.__bsr.frames.indexOf(previous) - 1;
	});
	assert(drawn >= 15 && drawn <= 34, `30 FPS cap drew ${drawn} frames`);
	const map = {source: {hash: '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC'}, difficulty: 'ExpertPlus', mode: 'Standard', start: 10, duration: 0.75};
	assert.equal((await command('configure', {config: {showcase: {mode: 'lightshow', loop: false, maps: [map, map]}, transport: {playing: true}}})).ok, true);
	await page.waitForFunction(() => window.embedTest.messages.filter(m => m.type === 'replayx:showcase-map').length >= 2, {timeout: 120000});
	assert.equal(await frame.evaluate(() => window.__bsr.load.preview), true);
	await frame.waitForFunction(() => window.__bsr.load?.ready || window.__bsr.error, {timeout: 120000});
	assert.equal(await frame.evaluate(() => window.__bsr.replay.notes), 0, 'Zen showcase has no gameplay notes');
	await command('stop');
	assert.equal((await command('get-state')).state.status, 'idle');
	console.log(`embed-browser-tests: TARF playback, ${drawn} FPS, pause, settings, two-map lightshow and ignored sibling commands passed`);
} finally { await browser.close(); }
