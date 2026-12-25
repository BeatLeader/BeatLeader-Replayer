// A map preview whose mirror stops answering: BeatLeader's folder mirror (its Info.dat) or the AAC probe takes a request
// and never answers it. The preview must still play, from the zip or the mirror's other song file, within a few seconds
// of the stall limit. Real map and network; only the held request is never answered.
// Start tools/serve.py, install puppeteer-core, then run this file. CHROME_PATH / PUPPETEER_MODULE select local tools.
//   node tools/map-stall-browser-tests.mjs [viewer url]   (default http://127.0.0.1:3020/)
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const puppeteer = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const viewerUrl = process.argv[2] || 'http://127.0.0.1:3020/';
// Feral (meganeko, abcbadq): on BeatLeader's mirror and BeatSaver
const HASH = 'b87a80768663e3528df0ab0ee47bd8d23d5e41fd';
// net.ts STALL_MS, and the time the fallback (a whole zip through the dev server's proxy) takes on top of it
const STALL_MS = 8000;
const FALLBACK_MS = 45000;
const browser = await puppeteer.launch({
	executablePath: process.env.CHROME_PATH || (process.platform === 'darwin' ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : process.platform === 'win32' ? 'C:/Program Files/Google/Chrome/Application/chrome.exe' : '/usr/bin/chromium'),
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio'],
});

async function preview(name, holds) {
	const context = await browser.createBrowserContext();
	const page = await context.newPage();
	await page.setViewport({width: 1280, height: 720});
	const held = [];
	const seen = [];
	await page.setRequestInterception(true);
	page.on('request', (request) => {
		const url = request.url();
		seen.push(url);
		if (holds(url, request.headers())) held.push(url);
		else request.continue().catch(() => {});
	});
	const errors = [];
	const warnings = [];
	page.on('pageerror', (error) => errors.push(error.message));
	page.on('console', (message) => message.type() === 'warn' && warnings.push(message.text()));
	const url = new URL(viewerUrl);
	url.searchParams.set('hash', HASH);
	await page.goto(url.href, {waitUntil: 'domcontentloaded'});
	await page.waitForFunction(() => window.__bsr?.timeBase !== undefined, {timeout: 120000});
	await page.waitForFunction(() => window.__bsr.timing.ready !== undefined, {timeout: STALL_MS + FALLBACK_MS}).catch(async (error) => {
		console.log(name, JSON.stringify(await page.evaluate(() => ({timing: window.__bsr.timing, view: window.__bsr.view?.loading}))), seen.slice(-12).join('\n'), warnings.join('\n'));
		throw error;
	});
	const timing = await page.evaluate(() => window.__bsr.timing);
	await context.close();
	assert(held.length > 0, `${name}: the held request was never sent`);
	assert.equal(errors.length, 0, errors.join('\n'));
	console.log(`map-stall-browser-tests: ${name}: ready ${timing.ready} ms after the load started, ${held.length} held`);
	return seen;
}

try {
	const folder = await preview('folder stalls', (url) => /cdn\.maps\.beatleader\.com\/[0-9a-f]+\/info\.dat$/i.test(url));
	assert(
		folder.some((url) => /beatsaver\.com\/.*\.zip$/i.test(url)),
		'a stalled folder falls back to the zip'
	);
	const probe = await preview('AAC probe stalls', (url, headers) => /\/song-aac$/.test(url) && headers.range === 'bytes=0-0');
	assert(
		probe.some((url) => /cdn\.maps\.beatleader\.com\/[0-9a-f]+\/song$/.test(url)),
		'a stalled probe plays the folder\'s other song file'
	);
	console.log('map-stall-browser-tests: a stalled folder mirror and a stalled AAC probe fall back and play');
} finally {
	await browser.close();
}
