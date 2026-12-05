import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url),
	pp = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const root = process.argv[2] || 'http://127.0.0.1:3020/';
const viewer = new URL('compositor.html', root),
	parent = new URL('embed-test.html', root);
parent.hostname = 'localhost';
parent.searchParams.set('viewer', viewer.href);
const browser = await pp.launch({
	executablePath: process.env.CHROME_PATH || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	headless: true,
	args: ['--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio']
});
try {
	const page = await browser.newPage();
	await page.goto(parent.href);
	await page.waitForFunction(() => embedTest.messages.some((m) => m.type === 'replayx:ready'), {timeout: 120000});
	await page.evaluate(() => embedTest.fromSibling({type: 'replayx:ping', version: 1, requestId: 'sibling'}));
	await page.evaluate(() => embedTest.send({type: 'replayx:ping', version: 1, requestId: 'parent'}));
	await page.waitForFunction(() => embedTest.messages.some((m) => m.requestId === 'parent'));
	assert.equal(
		await page.evaluate(() => embedTest.messages.some((m) => m.type === 'test:relay' && m.message.requestId === 'sibling')),
		false,
		'a sibling window cannot command the compositor'
	);
	await page.evaluate(() =>
		embedTest.send({
			type: 'beatkhana:replay-compositor-config',
			version: 1,
			players: [{id: 'one', tarfPath: '/fixtures/ta-captured.tarf', name: 'Captured TA', side: 0}],
			audio: 'one',
			volume: 0.3,
			layout: 'columns'
		})
	);
	await page.waitForFunction(() => embedTest.messages.some((m) => m.type === 'beatkhana:replay-compositor-state' && m.ready), {
		timeout: 180000
	});
	await page.evaluate(() =>
		embedTest.send({type: 'beatkhana:replay-compositor-transport', version: 1, time: 25, playing: false, rate: 1.5})
	);
	await page.waitForFunction(() =>
		embedTest.messages.some((m) => m.type === 'beatkhana:replay-compositor-state' && Math.abs(m.time - 25) < 0.03 && !m.playing)
	);
	const frame = page.frames().find((f) => f.url().startsWith(viewer.href));
	assert.equal(await frame.evaluate(() => __bsr.errors.length), 0);
	await page.goto(new URL('?config=/examples/compositor-recorded.json', root).href);
	await page.waitForFunction(() => location.pathname === '/compositor.html' && window.__bsr?.state?.ready, {timeout: 180000});
	assert.equal(await page.evaluate(() => __bsr.state.players.length), 2);
	console.log(
		'compositor-embed-tests: cross-origin parent, ignored sibling, legacy config/transport/state and root configuration-file routing pass'
	);
} finally {
	await browser.close();
}
