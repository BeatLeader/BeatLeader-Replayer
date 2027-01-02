// A real production TA packet capture, streamed over an actual local WebSocket into the WebGPU compositor.
// Only delivery timing is controlled; map, audio, metadata, events and poses are real and unchanged.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url),
	modulePath = process.env.PUPPETEER_MODULE || 'puppeteer-core';
const pp = require(modulePath),
	{WebSocketServer} = require(require.resolve('ws', {paths: [require.resolve(modulePath)]}));
const bytes = await readFile(new URL('./fixtures/ta-live-captured.bin', import.meta.url));
const packets = [];
for (let at = 0; at < bytes.length; ) {
	const n = bytes.readUInt32LE(at);
	at += 4;
	assert(at + n <= bytes.length);
	packets.push(bytes.subarray(at, at + n));
	at += n;
}
assert.equal(packets.length, 55);
const server = new WebSocketServer({host: '127.0.0.1', port: 0});
await new Promise((r) => server.once('listening', r));
const sockets = new Set(),
	timers = new Set();
let connections = 0;
server.on('connection', (socket) => {
	connections++;
	sockets.add(socket);
	socket.on('close', () => sockets.delete(socket));
	socket.send(packets[0]);
	for (let i = 1; i < packets.length; i++) {
		const timer = setTimeout(() => {
			timers.delete(timer);
			if (socket.readyState === 1) socket.send(packets[i]);
		}, i * 270);
		timers.add(timer);
	}
});
const browser = await pp.launch({
	executablePath: process.env.CHROME_PATH || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	headless: true,
	args: ['--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio']
});
try {
	const page = await browser.newPage();
	await page.setViewport({width: 1280, height: 720});
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));
	await page.goto(new URL('compositor.html', process.argv[2] || 'http://127.0.0.1:3020/').href);
	await page.waitForFunction(() => window.__bsr?.gpu, {timeout: 120000});
	await page.evaluate(
		(socket) =>
			window.postMessage(
				{
					type: 'replayx:configure',
					version: 1,
					config: {
						compositor: {
							players: [{id: 'live', source: {kind: 'taLive', playerId: '76561198373666538', socket, delay: 1.5}}],
							views: [
								{id: 'pov', player: 'live', rect: [0, 0, 0.49, 1]},
								{id: 'free', player: 'live', rect: [0.51, 0, 0.49, 1], camera: {mode: 'free', pz: -3, py: 2, fov: 80}}
							],
							settings: {fpsLimit: 30, pixelRatio: 0.4},
							transport: {playing: true, volume: 0.3}
						}
					}
				},
				'*'
			),
		`ws://127.0.0.1:${server.address().port}`
	);
	await page.waitForFunction(() => __bsr.state?.ready || [...__bsr.players.values()].some((p) => p.error) || __bsr.errors.length, {
		timeout: 180000
	});
	const first = await page.evaluate(() => __bsr.state);
	assert.equal(first.ready, true, JSON.stringify(first));
	assert.equal(first.diagnostics.audioTracks, 1);
	assert.equal(connections, 1, 'two perspectives use one source socket');
	await page.waitForFunction((time) => __bsr.state.time > time + 1, {timeout: 60000}, first.time);
	// a live song's rate leans most of the time: it resamples the decoded copy rather than the element's time stretch
	await page.waitForFunction(() => !__bsr.song.isMediaSource(), {timeout: 30000});
	await page.waitForFunction(() => __bsr.state.buffering, {timeout: 60000});
	const held = await page.evaluate(() => __bsr.state.time);
	await page.waitForFunction((t) => performance.now() > t + 400, {}, await page.evaluate(() => performance.now()));
	assert(Math.abs((await page.evaluate(() => __bsr.state.time)) - held) < 0.05, 'starvation holds the shared song clock');
	const last = await page.evaluate(() => ({
		...__bsr.state,
		live: [...__bsr.players.values()].map((p) => ({first: p.live.first, edge: p.live.edge, sequence: p.live.sequence}))
	}));
	assert.equal(last.live[0].sequence, 606);
	assert.equal(last.diagnostics.devices, 1);
	assert.equal(last.diagnostics.audioTracks, 1);
	assert.equal(errors.length, 0, errors.join('\n'));
	console.log(
		'compositor-live-browser-tests:',
		JSON.stringify({
			time: last.time,
			buffering: last.buffering,
			frames: last.diagnostics.frames,
			live: last.live,
			connections,
			audioTracks: last.diagnostics.audioTracks
		})
	);
	await page.evaluate(() => window.postMessage({type: 'replayx:stop', version: 1}, '*'));
	await page.waitForFunction(() => __bsr.state.players.length === 0);
	console.log(
		'compositor-live-browser-tests: real TA packets/map/audio, two cameras, single socket/audio, live advance on the decoded song, starvation hold and cleanup pass'
	);
} finally {
	await browser.close();
	for (const timer of timers) clearTimeout(timer);
	for (const socket of sockets) socket.terminate();
	await new Promise((r) => server.close(r));
}
