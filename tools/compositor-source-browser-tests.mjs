// Real HTTP failures, captured replay recovery, late joining and a real lightshow map preview.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const pp = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const root = process.argv[2] || 'http://127.0.0.1:3020/';
const browser = await pp.launch({
	executablePath: process.env.CHROME_PATH || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	headless: true,
	args: ['--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio']
});
try {
	const page = await browser.newPage();
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));
	await page.goto(new URL('compositor.html', root).href);
	await page.waitForFunction(() => window.__bsr?.gpu, {timeout: 120000});
	let serial = 0;
	async function configure(compositor) {
		const result = await page.evaluate(
			({compositor, id}) =>
				new Promise((resolve, reject) => {
					const timeout = setTimeout(() => reject(new Error('configure timed out')), 30000);
					const listener = (e) => {
						if (e.data.type === 'replayx:result' && e.data.requestId === id) {
							clearTimeout(timeout);
							removeEventListener('message', listener);
							resolve(e.data);
						}
					};
					addEventListener('message', listener);
					postMessage({type: 'replayx:configure', version: 1, requestId: id, config: {compositor}}, '*');
				}),
			{compositor, id: `source-${++serial}`}
		);
		assert.equal(result.ok, true, result.error);
	}
	const missing = {kind: 'tarf', path: '/fixtures/compositor-missing.tarf'};
	await configure({
		players: [{id: 'one', source: missing}],
		settings: {fpsLimit: 30, pixelRatio: 0.4},
		transport: {playing: false, time: 15}
	});
	await page.waitForFunction(() => __bsr.state?.players[0]?.status === 'error', {timeout: 30000});
	assert.equal(await page.evaluate(() => __bsr.errors.length), 0, 'source failure stays inside its tile');
	await page.evaluate(() => (window.oldEntry = __bsr.players.get('one')));
	await configure({settings: {fpsLimit: 25}});
	assert.equal(await page.evaluate(() => window.oldEntry === __bsr.players.get('one')), true, 'settings do not retry failed downloads');
	await configure({players: [{id: 'one', source: missing}]});
	assert.equal(await page.evaluate(() => window.oldEntry === __bsr.players.get('one')), false, 'an explicit failed source is retried');
	await page.waitForFunction(() => __bsr.state?.players[0]?.status === 'error');
	const source = {kind: 'tarf', path: '/fixtures/ta-captured.tarf'};
	await configure({players: [{id: 'one', source}], transport: {playing: true, time: 15}});
	await page.waitForFunction(() => __bsr.state?.ready && __bsr.state.audioReady && !__bsr.state.players.some((p) => p.error), {
		timeout: 180000
	});
	await configure({players: [{id: 'one', offsetSeconds: -1}], transport: {playing: false, time: 0}});
	await page.waitForFunction(() => __bsr.state?.time < 0.05 && !__bsr.state.playing);
	assert.equal(await page.evaluate(() => __bsr.song.playing), false, 'negative audio offset waits silently');
	await configure({transport: {playing: true}});
	await page.waitForFunction(() => __bsr.state.time > 1.2 && __bsr.song.playing, {timeout: 10000});
	await configure({players: [{id: 'one', offsetSeconds: 0}], transport: {playing: true, time: 15}});
	const songSerial = await page.evaluate(() => __bsr.song.serial);
	await configure({players: [{id: 'one'}, {id: 'two', source, offsetSeconds: 2}]});
	await page.waitForFunction(() => __bsr.state?.ready && __bsr.state.players.length === 2, {timeout: 180000});
	assert.equal(await page.evaluate(() => __bsr.song.serial), songSerial, 'late joining does not replace the song');
	const difference = await page.evaluate(() => __bsr.state.players[1].time - __bsr.state.players[0].time);
	assert(Math.abs(difference - 2) < 0.001, 'late player joins the common clock at its offset');
	await configure({
		players: [
			{
				id: 'map',
				source: {kind: 'preview', source: {hash: '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC'}, mode: 'Standard', difficulty: 'ExpertPlus'},
				settings: {lightshowMode: 'full-lightshow', zenWalls: 'nonInteractable'}
			}
		],
		transport: {playing: false, time: 15}
	});
	await page.waitForFunction(() => __bsr.state?.ready && __bsr.state.players[0]?.id === 'map', {timeout: 180000});
	assert.equal(await page.evaluate(() => __bsr.state.map.title), 'een auto');
	assert.equal(await page.evaluate(() => __bsr.state.players[0].error), null);
	const previewSong = await page.evaluate(() => __bsr.song.serial);
	await configure({
		players: [{id: 'map', settings: {lightshowMode: 'full-lightshow', zenWalls: 'nonInteractable', environment: 'classic'}}]
	});
	await page.waitForFunction(() => __bsr.players.get('map')?.pack === 'classic' && __bsr.players.get('map').envDone, {timeout: 60000});
	assert.equal(await page.evaluate(() => __bsr.song.serial), previewSong, 'environment switching keeps one existing song');

	assert.equal(await page.evaluate(() => __bsr.errors.length), 0);
	assert.equal(errors.length, 0, errors.join('\n'));
	console.log(
		'compositor-source-browser-tests: real 404 isolation/retry, TARF recovery, late join without audio restart and map lightshow/classic environment preview pass'
	);
} finally {
	await browser.close();
}
