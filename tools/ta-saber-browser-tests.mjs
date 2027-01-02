// TournamentAssistant players' shared sabers over WebGPU: the TARF header's `sabers` fields and the live stream's
// `ta:saber` extension, with the captured TA replay and production packets and original saber files. The saber
// server is the intercepted host ta.test; bk.test answers like a per-replay saber endpoint and serves sealed sabers;
// unreachable.test refuses every connection.
//
//   node tools/ta-saber-browser-tests.mjs http://127.0.0.1:3020/ ../chroviewer/public/sabers/source
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {readFile, mkdir} from 'node:fs/promises';
import {crc32, deflateRawSync, inflateRawSync} from 'node:zlib';
import path from 'node:path';

const require = createRequire(import.meta.url);
const modulePath = process.env.PUPPETEER_MODULE || 'puppeteer-core';
const puppeteer = require(modulePath);
const {WebSocketServer} = require(require.resolve('ws', {paths: [require.resolve(modulePath)]}));

const base = process.argv[2] || 'http://127.0.0.1:3020/';
const corpus = path.resolve(process.argv[3] || '../chroviewer/public/sabers/source');
const output = process.env.SABER_TEST_OUTPUT || '/tmp/replayx-ta-saber-browser';
await mkdir(output, {recursive: true});

const SABERS = 'https://ta.test/api/sabers/';
const RED = 'd1945aaa-1a84-88ff-b612-89092f0e0cc2';
const BLUE = 'c9b999e1-1406-8555-9860-8af17ee0383c';
const MISSING = '0bad0bad-0000-8000-8000-000000000000';
const saberFiles = {
	[RED]: await readFile(path.join(corpus, 'EUC.saber')),
	[BLUE]: await readFile(path.join(corpus, 'BeatKhana.saber'))
};
const uploadFile = path.join(corpus, 'SpiderSliderSticks.saber');

// Protobuf: a length-delimited field, and a message with bytes appended to a nested message (by field path)
function varint(value) {
	const out = [];
	while (value >= 0x80) {
		out.push((value & 0x7f) | 0x80);
		value = Math.floor(value / 128);
	}
	out.push(value);
	return Buffer.from(out);
}

function field(number, payload) {
	payload = Buffer.from(payload);
	return Buffer.concat([varint((number << 3) | 2), varint(payload.length), payload]);
}

function readVarint(bytes, at) {
	let value = 0;
	for (let shift = 1; ; shift *= 128) {
		const byte = bytes[at++];
		value += (byte & 0x7f) * shift;
		if (byte < 0x80) return [value, at];
	}
}

function* fieldsOf(message) {
	let at = 0;
	while (at < message.length) {
		const start = at;
		const [tag, next] = readVarint(message, at);
		at = next;
		const wire = tag & 7;
		let value = null;
		if (wire === 0) [value, at] = readVarint(message, at);
		else if (wire === 1) at += 8;
		else if (wire === 5) at += 4;
		else {
			const [length, body] = readVarint(message, at);
			value = message.subarray(body, body + length);
			at = body + length;
		}
		yield {number: tag >> 3, wire, value, start, end: at};
	}
}

const fieldOf = (message, number) => [...fieldsOf(message)].findLast((f) => f.number === number)?.value;

function appendTo(message, path, extra) {
	if (!path.length) return Buffer.concat([message, extra]);
	const found = [...fieldsOf(message)].findLast((f) => f.number === path[0] && f.wire === 2);
	assert(found, `field ${path[0]} is missing`);
	const inner = appendTo(found.value, path.slice(1), extra);
	return Buffer.concat([message.subarray(0, found.start), field(path[0], inner), message.subarray(found.end)]);
}

// A TARF file with custom fields added to its header record, as TA 1.6.0's recorder writes them
function stampTarf(tarf, fields) {
	assert.equal(tarf[8], 1, 'the first record is the header');
	const stored = tarf.readUInt32LE(12);
	let header = tarf.subarray(24, 24 + stored);
	if (tarf[9] === 1) header = inflateRawSync(header);
	const entries = Object.entries(fields).map(([key, value]) => field(14, Buffer.concat([field(1, key), field(2, value)])));
	header = Buffer.concat([header, ...entries]);
	const packed = deflateRawSync(header);
	const head = Buffer.alloc(16);
	head.writeUInt8(1, 0);
	head.writeUInt8(1, 1);
	head.writeUInt32LE(packed.length, 4);
	head.writeUInt32LE(header.length, 8);
	head.writeUInt32LE(crc32(header), 12);
	return Buffer.concat([tarf.subarray(0, 8), head, packed, tarf.subarray(24 + stored)]);
}

// A site with sealed sabers in miniature. Its opener keeps the ticket as the key request's body and, as the "cipher",
// skips as many bytes of the data as the key's answer is long.
const code = (...bytes) => [bytes.length, ...bytes];
const section = (id, ...bytes) => [id, ...varint(bytes.length), ...bytes];
const exported = (name, kind, index) => [name.length, ...Buffer.from(name), kind, index];
const [I32, I64] = [0x7f, 0x7e];
const packed = (at, length) => [...at, 0xad, 0x42, 32, 0x86, ...length, 0xad, 0x84];
const openerWasm = (imports = []) =>
	Buffer.from([
		...[0x00, 0x61, 0x73, 0x6d, 1, 0, 0, 0],
		...section(1, 3, 0x60, 1, I32, 1, I32, 0x60, 4, I32, I32, I32, I32, 1, I64, 0x60, 0, 0),
		...imports,
		...section(3, 3, 0, 1, 1),
		...section(5, 1, 0, 1),
		...section(6, 1, I32, 1, 0x41, 16, 0x0b),
		...section(7, 4, ...exported('memory', 2, 0), ...exported('alloc', 0, 0), ...exported('request', 0, 1), ...exported('open', 0, 2)),
		...section(
			10,
			3,
			// alloc: the next free address, after growing the memory by the pages that are missing
			...code(
				...[1, 1, I32, 0x23, 0, 0x21, 1, 0x23, 0, 0x20, 0, 0x6a, 0x24, 0],
				...[0x23, 0, 0x41, 0xff, 0xff, 0x03, 0x6a, 0x41, 16, 0x76, 0x3f, 0, 0x6b, 0x22, 0, 0x41, 0, 0x4a],
				...[0x04, 0x40, 0x20, 0, 0x40, 0, 0x1a, 0x0b, 0x20, 1, 0x0b]
			),
			...code(0, ...packed([0x20, 0], [0x20, 1]), 0x0b),
			...code(0, ...packed([0x20, 2, 0x20, 1, 0x6a], [0x20, 3, 0x20, 1, 0x6b]), 0x0b)
		)
	]);

const vivify = await import('../site/src/app/pkg-vivify/bsr_vivify_web.js');
vivify.initSync({module: await readFile(new URL('../site/src/app/pkg-vivify/bsr_vivify_web_bg.wasm', import.meta.url))});
const SEALED = 'https://bk.test/sabers/';
const ANSWER = Buffer.from('an answer of some length');
const sealedFiles = {
	'opener.wasm': openerWasm(),
	// the same module asking for a function of the page's
	'nosy.wasm': openerWasm(section(2, 1, 3, ...Buffer.from('env'), 1, ...Buffer.from('f'), 0, 2)),
	'1.bin': Buffer.concat([Buffer.alloc(ANSWER.length, 1), vivify.convert_custom('saber', saberFiles[BLUE])])
};
const SEALED_NAME = 'BeatKhana! Sabers';
const sealedAnswer = {sealed: 1, name: SEALED_NAME, author: 'bk.test', opener: '/files/opener.wasm', data: '/files/1.bin', key: '/keys', ticket: 'for saber 1'};
const sealedAnswers = {
	1: sealedAnswer,
	nosy: {...sealedAnswer, opener: '/files/nosy.wasm'},
	refused: {...sealedAnswer, ticket: 'for nobody'},
	newer: {...sealedAnswer, sealed: 2}
};
const keyRequests = [];

function sealedSite(request, url) {
	const cors = {'Access-Control-Allow-Origin': '*'};
	const file = url.pathname.startsWith('/files/') && sealedFiles[path.basename(url.pathname)];
	if (file) return request.respond({status: 200, headers: cors, contentType: 'application/octet-stream', body: file});
	const described = url.pathname.startsWith('/sabers/') && sealedAnswers[path.basename(url.pathname)];
	if (described) {
		assert.match(url.searchParams.get('pack'), /^\d+$/, 'the viewer says which pack version it draws');
		return request.respond({status: 200, headers: cors, contentType: 'application/json', body: JSON.stringify(described)});
	}
	if (url.pathname !== '/keys') return false;
	assert.equal(request.method(), 'POST', 'the key request needs no preflight');
	keyRequests.push(request.postData());
	const known = request.postData() === sealedAnswer.ticket;
	request.respond({status: known ? 200 : 403, headers: cors, contentType: 'application/octet-stream', body: known ? ANSWER : ''});
}

const captured = await readFile(new URL('./fixtures/ta-captured.tarf', import.meta.url));
const replays = {
	plain: captured,
	red: stampTarf(captured, {sabers: RED, sabers_url: SABERS + RED, sabers_endpoint: SABERS}),
	blue: stampTarf(captured, {sabers: BLUE, sabers_endpoint: SABERS}),
	missing: stampTarf(captured, {sabers: MISSING, sabers_url: SABERS + MISSING, sabers_endpoint: SABERS}),
	sealed: stampTarf(captured, {sabers: MISSING, sabers_url: `${SEALED}1`, sabers_format: 'sealed'}),
	future: stampTarf(captured, {sabers: RED, sabers_url: SABERS + RED, sabers_format: 'something newer'}),
	unreachable: stampTarf(captured, {sabers: RED, sabers_url: `https://unreachable.test/api/sabers/${RED}`})
};

const requests = new Map();
async function intercept(page) {
	await page.setRequestInterception(true);
	page.on('request', (request) => {
		const url = new URL(request.url());
		const cors = {'Access-Control-Allow-Origin': '*'};
		if (url.hostname === 'unreachable.test') return request.abort('connectionrefused');
		// a per-replay saber endpoint like BeatKhana's: a redirect to the file while it is shared, else 404
		if (url.hostname === 'bk.test') {
			if (sealedSite(request, url) !== false) return;
			requests.set(url.pathname, (requests.get(url.pathname) || 0) + 1);
			if (url.pathname === '/api/replays/shared/saber')
				return request.respond({status: 302, headers: {...cors, Location: SABERS + BLUE, 'Cache-Control': 'no-store'}, body: ''});
			return request.respond({status: 404, headers: cors, body: 'Not Found'});
		}
		if (url.hostname !== 'ta.test') return request.continue();
		requests.set(url.pathname, (requests.get(url.pathname) || 0) + 1);
		const saber = url.pathname.startsWith('/api/sabers/') && saberFiles[url.pathname.slice('/api/sabers/'.length)];
		const replay = url.pathname.startsWith('/replays/') && replays[path.basename(url.pathname, '.tarf')];
		const body = saber || replay;
		if (!body) return request.respond({status: 404, headers: cors, body: 'Not Found'});
		request.respond({status: 200, headers: {...cors, 'Content-Type': 'application/octet-stream'}, body});
	});
}

let serial = 0;
function command(page, type, fields) {
	return page.evaluate(
		({type, fields, requestId}) =>
			new Promise((resolve, reject) => {
				const timer = setTimeout(() => reject(new Error(`${type} timed out`)), 30000);
				const receive = ({data}) => {
					if (data.type !== 'replayx:result' || data.requestId !== requestId) return;
					clearTimeout(timer);
					window.removeEventListener('message', receive);
					resolve(data);
				};
				window.addEventListener('message', receive);
				window.postMessage({type: `replayx:${type}`, version: 1, requestId, ...fields}, '*');
			}),
		{type, fields, requestId: `ta-saber-${++serial}`}
	);
}

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const browser = await puppeteer.launch({
	executablePath: process.env.CHROME_PATH || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
	headless: true,
	protocolTimeout: 600000,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--autoplay-policy=no-user-gesture-required', '--mute-audio']
});

const errors = [];
async function newPage(url) {
	const page = await browser.newPage();
	await page.setViewport({width: 1280, height: 720});
	page.on('pageerror', (e) => errors.push(e.message));
	if (process.env.DEBUG) page.on('console', (m) => console.log(m.type(), m.text().slice(0, 300)));
	await intercept(page);
	await page.goto(url, {waitUntil: 'domcontentloaded'});
	return page;
}

// Live packets: the captured production start and chunks, each chunk sent at its song time
const capture = await readFile(new URL('./fixtures/ta-live-captured.bin', import.meta.url));
const packets = [];
for (let at = 0; at < capture.length;) {
	const length = capture.readUInt32LE(at);
	packets.push(capture.subarray(at + 4, at + 4 + length));
	at += 4 + length;
}

function songTimeMs(packet) {
	const chunk = fieldOf(packet, 11);
	return chunk ? fieldOf(fieldOf(chunk, 1), 2) || 0 : null;
}

const asPlayer = (packet, playerId) => appendTo(packet, [], field(3, playerId));

function liveStart(playerId, {saber, hsv, leftHanded}) {
	let start = asPlayer(packets[0], playerId);
	if (saber) start = appendTo(start, [10], field(14, Buffer.concat([field(1, 'ta:saber'), field(3, JSON.stringify(saber))])));
	if (hsv) start = appendTo(start, [10], field(14, Buffer.concat([field(1, 'ta.hsv-profile'), field(3, hsv)])));
	if (leftHanded) start = appendTo(start, [10, 13], Buffer.from([0x40, 0x01]));
	return start;
}

const HSV = JSON.stringify({
	majorVersion: 3,
	minorVersion: 0,
	patchVersion: 0,
	judgments: [{threshold: 0, text: '%s', color: [1, 0.2, 0.2, 1]}]
});

const server = new WebSocketServer({host: '127.0.0.1', port: 0});
await new Promise((resolve) => server.once('listening', resolve));
const socket = `ws://127.0.0.1:${server.address().port}`;
const timers = new Set();
const streams = {
	red: liveStart('red', {saber: {guid: RED, fileName: 'EUC.saber', url: SABERS + RED, endpoint: SABERS}, hsv: HSV, leftHanded: true}),
	blue: liveStart('blue', {saber: {guid: MISSING, endpoint: SABERS}}),
	sealed: liveStart('sealed', {saber: {guid: MISSING, url: `${SEALED}1`, format: 'sealed'}}),
	solo: liveStart('solo', {saber: {guid: BLUE, endpoint: SABERS}})
};
server.on('connection', (client, request) => {
	const id = decodeURIComponent(request.url.split('/').pop());
	if (!streams[id]) return;
	client.send(streams[id]);
	const first = songTimeMs(packets[1]);
	let last = first;
	for (const packet of packets.slice(1)) {
		last = songTimeMs(packet) ?? last;
		const delay = 300 + last - first;

		const timer = setTimeout(() => {
			timers.delete(timer);
			if (client.readyState === 1) client.send(asPlayer(packet, id));
		}, delay);
		timers.add(timer);
	}
});

const drawn = (page) => page.evaluate(() => __bsr.customModels.slots().length);

const bothSabers = (url) => ({customSaberLeft: url, customSaberRight: url});

const saberOf = (page, id) =>
	page.evaluate((id) => {
		const {customModels, player} = id ? __bsr.players.get(id) : __bsr;
		const snapshot = customModels.snapshot('saber');
		const reports = customModels.slots().map(({slot}) => JSON.parse(player.custom_report(slot)));
		const draws = reports.reduce((sum, report) => sum + (report?.draws || 0), 0);
		return {state: snapshot.status, name: snapshot.name || null, snapshot, draws};
	}, id);

try {
	console.log('single viewer: TARF sabers');
	const page = await newPage(new URL('?tarfPath=https://ta.test/replays/red.tarf&time=15000&reesetup=none', base).href);
	await page.waitForFunction(() => window.__bsr?.load?.ready || window.__bsr?.error, {timeout: 180000});
	assert.equal(await page.evaluate(() => __bsr.error || null), null);
	await page.evaluate(() => {
		for (const [key, value] of Object.entries({fpsLimit: 30, mirrorQuality: 'off', showHud: false, pixelRatio: 0.6}))
			__bsr.settings.set(key, value);
	});
	await page.waitForFunction(() => __bsr.customModels.snapshot('saber').status === 'active', {timeout: 180000});
	let saber = await saberOf(page);
	assert.equal(saber.snapshot.player.url, SABERS + RED, 'the URL field is used');
	assert.equal(saber.snapshot.player.active, true);
	assert(saber.draws > 0, 'the TA saber draws');
	await page.screenshot({path: path.join(output, 'single-red.png')});
	const redName = saber.name;

	const load = async (name) => {
		assert.equal((await command(page, 'load', {source: {kind: 'tarf', path: `https://ta.test/replays/${name}.tarf`}})).ok, true);
		await page.waitForFunction(() => __bsr.load?.ready, {timeout: 180000});
	};
	const settle = (predicate, ...args) => page.waitForFunction(predicate, {timeout: 120000}, ...args);

	await load('blue');
	await settle(() => __bsr.customModels.snapshot('saber').status === 'active' && __bsr.customModels.snapshot('saber').player?.active);
	saber = await saberOf(page);
	assert.equal(saber.snapshot.player.url, SABERS + BLUE, 'the endpoint and the guid make the URL');
	assert.notEqual(saber.name, redName, 'another replay, another saber');

	await load('plain');
	await settle(() => __bsr.customModels.snapshot('saber').status === 'default');
	assert.equal(await drawn(page), 0, 'a replay without a saber shows the defaults');

	for (const name of ['missing', 'unreachable']) {
		await load(name);
		await settle(() => __bsr.customModels.snapshot('saber').player?.error && __bsr.customModels.snapshot('saber').status === 'error');
		assert.equal(await drawn(page), 0, `${name}: falls back to the defaults`);
	}

	console.log("single viewer: the viewer's own saber over the player's");
	await page.mouse.move(640, 500);
	await page.mouse.move(640, 700, {steps: 5});
	await page.waitForFunction(() => document.body.classList.contains('showControls'));
	await page.click('#settingsButton');
	await page.waitForFunction(() => document.querySelector('#settingsContainer.settingsActive #customModel-saber'));
	await page.click('#settingsClose');
	await (await page.$('#customModel-saber input[type=file]')).uploadFile(uploadFile);
	await settle(() => __bsr.customModels.snapshot('saber').status === 'active' && __bsr.customModels.snapshot('saber').name);
	const uploaded = (await saberOf(page)).name;
	await load('red');
	await settle(() => __bsr.load?.ready && __bsr.customModels.snapshot('saber').status === 'active');
	assert.equal((await saberOf(page)).name, uploaded, "the viewer's upload wins over the player's saber");
	assert.equal((await saberOf(page)).snapshot.player, undefined);

	assert.equal((await command(page, 'settings', {settings: {customSaberEnabled: false}})).ok, true);
	await settle(() => __bsr.customModels.snapshot('saber').player?.active);
	assert.equal((await saberOf(page)).name, redName, "without a saber of the viewer's own the player's is drawn");
	assert.equal((await command(page, 'settings', {settings: {playerSaber: false}})).ok, true);
	await settle(() => __bsr.customModels.snapshot('saber').status === 'default');
	assert.equal(await drawn(page), 0, "Player's saber off: the defaults");
	assert.equal((await command(page, 'settings', {settings: {playerSaber: true}})).ok, true);
	await settle(() => __bsr.customModels.snapshot('saber').player?.active);

	// what an integration does: point the viewer at a per-replay endpoint, which redirects to the saber file
	assert.equal((await command(page, 'settings', {settings: {customSaberEnabled: true, ...bothSabers('https://bk.test/api/replays/shared/saber')}})).ok, true);
	await settle(() => __bsr.customModels.snapshot('saber').status === 'active' && !__bsr.customModels.snapshot('saber').player);
	assert.notEqual((await saberOf(page)).name, redName, "the endpoint's saber, not the stream's");
	assert.equal((await command(page, 'settings', {settings: bothSabers('https://bk.test/api/replays/removed/saber')})).ok, true);
	await settle(() => __bsr.customModels.snapshot('saber').status === 'error');
	assert.equal(await drawn(page), 0, 'an endpoint that answers 404 draws the defaults');
	assert.equal((await command(page, 'settings', {settings: {customSaberEnabled: false, ...bothSabers('')}})).ok, true);
	await settle(() => __bsr.customModels.snapshot('saber').player?.active);
	assert.equal(requests.get(`/api/sabers/${RED}`), 1, 'a saber URL downloads once per page');

	console.log('single viewer: sealed sabers, recorded and as a setting');
	await load('sealed');
	await settle(() => __bsr.customModels.snapshot('saber').status === 'active' && __bsr.customModels.snapshot('saber').player?.active);
	saber = await saberOf(page);
	assert.equal(saber.snapshot.player.url, `sealed:${SEALED}1`);
	assert.equal(saber.name, SEALED_NAME, 'the site names a sealed saber');
	assert(saber.draws > 0, 'the sealed saber draws');
	assert.deepEqual(keyRequests, [sealedAnswer.ticket], 'one key request, made by the opener');
	await page.screenshot({path: path.join(output, 'single-sealed.png')});

	await load('future');
	await settle(() => __bsr.customModels.snapshot('saber').status === 'default');
	assert.equal(await drawn(page), 0, 'an unknown saber format shows the defaults');

	assert.equal((await command(page, 'settings', {settings: {customSaberEnabled: true}})).ok, true);
	for (const [name, message] of Object.entries({
		nosy: "The sealed saber couldn't be opened.",
		newer: "The sealed saber couldn't be opened.",
		refused: 'Saber download: HTTP 403',
		gone: 'Saber download: HTTP 404'
	})) {
		assert.equal((await command(page, 'settings', {settings: bothSabers(`sealed:${SEALED}${name}`)})).ok, true);
		await settle(
			(source) => __bsr.customModels.snapshot('saber').parts.saberLeft.choice === source && __bsr.customModels.snapshot('saber').status === 'error',
			`sealed:${SEALED}${name}`
		);
		assert.equal(await page.evaluate(() => __bsr.customModels.snapshot('saber').parts.saberLeft.error), message);
		assert.equal(await drawn(page), 0, `${name}: a sealed saber that fails draws the defaults`);
	}
	assert.equal((await command(page, 'settings', {settings: bothSabers(`sealed:${SEALED}1`)})).ok, true);
	await settle(() => __bsr.customModels.snapshot('saber').status === 'active');
	assert.equal((await saberOf(page)).name, SEALED_NAME, 'a sealed saber as the setting');
	assert.equal((await command(page, 'settings', {settings: {customSaberEnabled: false, ...bothSabers('')}})).ok, true);
	await page.close();

	console.log('compositor: a saber per player');
	const compositor = await newPage(new URL('compositor.html', base).href);
	await compositor.waitForFunction(() => window.__bsr?.gpu, {timeout: 120000});
	const tarfPlayer = (id, name) => ({id, source: {kind: 'tarf', path: `https://ta.test/replays/${name}.tarf`}});
	const configured = await command(compositor, 'configure', {
		config: {
			compositor: {
				players: [tarfPlayer('red', 'red'), tarfPlayer('blue', 'blue'), tarfPlayer('green', 'missing')],
				settings: {fpsLimit: 30, pixelRatio: 0.4, customSaberEnabled: false},
				transport: {playing: false, time: 15}
			}
		}
	});
	assert.equal(configured.ok, true);
	await compositor.waitForFunction(
		() =>
			__bsr.state?.ready &&
			['red', 'blue'].every((id) => __bsr.players.get(id).customModels.snapshot('saber').status === 'active') &&
			__bsr.players.get('green').customModels.snapshot('saber').player?.error,
		{timeout: 240000}
	);
	const [red, blue, green] = await Promise.all(['red', 'blue', 'green'].map((id) => saberOf(compositor, id)));
	assert(red.draws > 0 && blue.draws > 0, 'both players draw their own saber');
	assert.notEqual(red.name, blue.name, 'each player has their own saber');
	assert.equal(green.state, 'error', 'a player whose saber fails reports it');
	assert.equal(green.draws, 0, 'and keeps the defaults');
	const reported = (await command(compositor, 'get-state', {})).state.players;
	assert.deepEqual(
		reported.map((p) => [p.id, p.sabers.player.url, p.sabers.player.active]),
		[
			['red', SABERS + RED, true],
			['blue', SABERS + BLUE, true],
			['green', SABERS + MISSING, false]
		],
		"the state reports each player's saber"
	);
	await compositor.screenshot({path: path.join(output, 'compositor-tarf.png'), omitBackground: true});

	console.log('compositor: live sabers, HSV, handedness and buffering');
	const liveConfigured = await command(compositor, 'configure', {
		config: {
			compositor: {
				players: [
					{id: 'red', source: {kind: 'taLive', playerId: 'red', socket}},
					{id: 'blue', source: {kind: 'taLive', playerId: 'blue', socket}},
					{id: 'sealed', source: {kind: 'taLive', playerId: 'sealed', socket}}
				],
				settings: {fpsLimit: 30, pixelRatio: 0.4, customSaberEnabled: false, hitScores: true},
				transport: {playing: true, volume: 0.2}
			}
		}
	});
	assert.equal(liveConfigured.ok, true);
	await compositor.waitForFunction(
		() =>
			__bsr.state?.ready &&
			__bsr.state.playing &&
			['red', 'blue', 'sealed'].every((id) => __bsr.players.get(id).ready) &&
			['red', 'sealed'].every((id) => __bsr.players.get(id).customModels.snapshot('saber').status === 'active'),
		{timeout: 240000}
	);
	const live = await compositor.evaluate(() =>
		['red', 'blue'].map((id) => {
			const entry = __bsr.players.get(id);
			return {
				saber: entry.customModels.snapshot('saber'),
				state: entry.customModels.snapshot('saber').status,
				name: entry.customModels.snapshot('saber').name || null,
				mirrored: entry.session?.mirrored,
				hsv: entry.hitScoresUi.active
			};
		})
	);
	assert.equal(live[0].saber.player.url, SABERS + RED, 'the live start packet shares the saber');
	assert.equal(live[0].name, redName);
	assert.equal(live[1].state, 'error', 'a live saber that fails is reported');
	assert.equal((await saberOf(compositor, 'sealed')).name, SEALED_NAME, 'a live start packet can name a sealed saber');
	assert.deepEqual(live.map((p) => p.mirrored), [true, false], 'each player has their own left-handed setting');
	// red shares its profile as TA's own extension, blue's start packet is a released plugin's (ScoreSaber's codec)
	const recorded = "The replay's recorded HitScoreVisualizer profile";
	assert.deepEqual(live.map((p) => p.hsv), [recorded, recorded], "each player's HSV profile");

	// Chunks arrive on time: the delay settles near the chunk interval, well under the old fixed 1.5 s
	const samples = [];
	for (let i = 0; i < 12; i++) {
		await pause(300);
		samples.push(
			await compositor.evaluate(() => {
				const entries = ['red', 'blue'].map((id) => __bsr.players.get(id));
				const edge = Math.min(...entries.map((e) => e.live.edge));
				return {behind: edge - __bsr.state.time, buffering: __bsr.state.buffering, delays: entries.map((e) => e.live.delay)};
			})
		);
	}
	const settled = samples.slice(-6);
	const behind = settled.reduce((n, s) => n + s.behind, 0) / settled.length;
	console.log(JSON.stringify({behind, delays: settled.at(-1).delays, holds: samples.filter((s) => s.buffering).length}));
	assert(settled.at(-1).delays.every((delay) => delay < 0.9), 'the measured delay stays small');
	assert(behind < 1.2, `playback follows the streams closely (${behind.toFixed(2)} s behind)`);
	assert(behind > 0.1, 'and still keeps a buffer');
	assert(settled.every((s) => !s.buffering), 'without holding once settled');
	await compositor.screenshot({path: path.join(output, 'compositor-live.png'), omitBackground: true});
	await command(compositor, 'stop', {});
	await compositor.close();

	console.log('single viewer: live saber');
	const solo = await newPage(new URL(`?taLive=solo&taSocket=${encodeURIComponent(socket)}`, base).href);
	// the upload from the first page is still this browser's own choice
	await solo.waitForFunction(() => window.__bsr?.customModels?.snapshot('saber').status === 'active', {timeout: 240000});
	assert.equal((await saberOf(solo)).name, uploaded, "the viewer's kept upload wins over a live player's saber");
	assert.equal((await command(solo, 'settings', {settings: {customSaberEnabled: false}})).ok, true);
	await solo.waitForFunction(() => __bsr.customModels.snapshot('saber').player?.active, {timeout: 120000});
	assert.equal((await saberOf(solo)).snapshot.player.url, SABERS + BLUE);
	await solo.close();

	assert.equal(errors.length, 0, errors.join('\n'));
	console.log(
		'ta-saber-browser-tests: TARF and live sabers, sealed sabers, fallbacks, uploads, per-player sabers, HSV and handedness, live buffering pass'
	);
} finally {
	await browser.close();
	for (const timer of timers) clearTimeout(timer);
	await new Promise((resolve) => server.close(resolve));
}
