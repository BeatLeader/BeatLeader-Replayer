// Real container playback on a non-localhost hostname. Chrome's test flags stand in for public HTTPS locally;
// actual deployments should terminate TLS at their reverse proxy.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const puppeteer = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const origin = `http://replayx.test:${process.env.REPLAYX_TEST_PORT || 8080}`;
const browser = await puppeteer.launch({
	executablePath: process.env.CHROME_PATH || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	headless: true,
	args: [
		'--no-sandbox',
		'--enable-unsafe-webgpu',
		'--autoplay-policy=no-user-gesture-required',
		'--mute-audio',
		'--no-proxy-server',
		'--host-resolver-rules=MAP replayx.test 127.0.0.1',
		`--unsafely-treat-insecure-origin-as-secure=${origin}`
	]
});
try {
	const page = await browser.newPage();
	const errors = [],
		requests = [];
	page.on('pageerror', (e) => errors.push(e.message));
	page.on('request', (r) => requests.push(r.url()));
	await page.goto(`${origin}/?config=/examples/compositor-recorded.json`);
	await page.waitForFunction(() => location.pathname === '/compositor.html' && window.__bsr?.state?.ready, {timeout: 180000});
	const state = await page.evaluate(() => __bsr.state);
	assert.equal(state.players.length, 2);
	assert.equal(state.diagnostics.devices, 1);
	assert.equal(state.diagnostics.audioTracks, 1);
	assert(
		requests.some((url) => url.startsWith(origin + '/proxy/api.beatleader.com/')),
		'public origin uses the container API proxy'
	);
	assert(
		requests.some((url) => url.startsWith(origin + '/data/')),
		'public origin uses the container asset proxy'
	);
	assert.equal(errors.length, 0, errors.join('\n'));
	assert.equal(await page.evaluate(() => __bsr.errors.length), 0);
	console.log(
		'docker-browser-tests: real two-player rendering on a public-hostname alias, API/CDN proxy, configuration routing and one GPU/audio owner pass'
	);
} finally {
	await browser.close();
}
