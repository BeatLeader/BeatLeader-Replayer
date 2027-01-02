// Validate the real shipped configurations and load a redirected configuration through a real HTTP server.
import './boot-pkg.mjs';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createServer} from 'node:http';
import {EmbedControl, fetchConfig, validateConfig, validateSettings, validateTransport} from '../site/src/app/embed/embed.ts';
import {Settings, defaults} from '../site/src/app/settings/settings.ts';
for (const name of ['tarf', 'map-pool']) {
	const config = JSON.parse(await readFile(new URL(`../web/examples/${name}.json`, import.meta.url), 'utf8'));
	assert.equal(validateConfig(config, 'https://viewer.example/examples/config.json').version, 1);
}
assert.deepEqual(validateSettings(defaults()), defaults());
assert.throws(() => validateSettings({fpsLimit: -1}), /fpsLimit/);
assert.throws(() => validateSettings({inventedSetting: true}), /unknown setting/);
assert.throws(() => validateConfig({source: {kind: 'tarf', path: 'javascript:alert(1)'}}, 'https://viewer.example'), /source URL/);
assert.throws(() => validateTransport({rate: 0}), /rate/);
const reportSource = {kind: 'anticheat', path: '/reports/play.bkacr', mark: 61.25};
assert.equal(validateConfig({source: reportSource}, 'https://viewer.example').source.path, 'https://viewer.example/reports/play.bkacr');
assert.throws(() => validateConfig({source: {...reportSource, mark: -1}}, 'https://viewer.example'), /mark must be/);
assert.throws(() => validateConfig({source: {...reportSource, path: 'javascript:alert(1)'}}, 'https://viewer.example'), /source URL/);
const settings = new Settings();
const before = settings.user.pixelRatio;
settings.setPage({pixelRatio: 0.5});
assert.equal(settings.get('pixelRatio'), 0.5);
assert.equal(settings.user.pixelRatio, before);
const server = createServer((request, response) => {
	if (request.url === '/redirect') { response.writeHead(302, {Location: '/folder/config.json'}); response.end(); }
	else { response.setHeader('Content-Type', 'application/json'); response.end(JSON.stringify({version: 1, source: {kind: 'tarf', path: './recording.tarf'}})); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
try {
	const base = `http://127.0.0.1:${server.address().port}`;
	const config = await fetchConfig('/redirect', base);
	assert.equal(config.source.path, `${base}/folder/recording.tarf`);
} finally { await new Promise(resolve => server.close(resolve)); }
const pool = validateConfig({showcase: {maps: [{source: {key: '3f2a1'}, replay: 'beatleader', start: 5}]}});
assert.equal(pool.showcase.maps[0].replay, 'beatleader');
assert.throws(() => validateConfig({showcase: {maps: [{source: {key: '3f2a1'}, replay: 'scoresaber'}]}}), /replay must be beatleader/);
assert.equal(defaults().hidePlatform, false);
async function inspected(messages, actions = {}) {
	const replies = [];
	let listener = null;
	const parent = {postMessage: message => replies.push(message)};
	const host = {location: {href: 'https://viewer.example/'}, parent, addEventListener: (_, fn) => (listener = fn), removeEventListener() {}};
	const embed = new EmbedControl({state: () => ({}), configure: async () => {}, settings: () => ({}), features: [], ...actions}, host);
	for (const message of messages) listener({source: parent, origin: 'https://site.example', data: {version: 1, type: 'replayx:inspect', requestId: 'inspect', ...message}});
	await embed.queue;
	return replies.filter(m => m.requestId === 'inspect');
}
const opened = [];
const inspectReplies = await inspected([{}, {open: false}, {open: 'yes'}], {inspect: open => opened.push(open)});
assert.deepEqual(inspectReplies.map(m => m.ok), [true, true, false]);
assert.deepEqual(opened, [true, false]);
assert.match((await inspected([{}]))[0].error, /single viewer/, 'the compositor has no Inspect tool');
async function control(framed) {
	const posted = [];
	const parent = {postMessage: message => posted.push({to: 'parent', ...message})};
	const sibling = {postMessage: message => posted.push({to: 'sibling', ...message})};
	const opener = {postMessage: message => posted.push({to: 'opener', ...message})};
	let listener = null;
	const host = {location: {href: 'https://viewer.example/'}, addEventListener: (_, fn) => (listener = fn), removeEventListener() {}};
	host.parent = framed ? parent : host;
	const embed = new EmbedControl({state: () => ({}), configure: async () => {}, settings: () => ({secret: 1}), features: []}, host);
	await embed.queue;
	const send = (source, requestId) => listener({source, origin: 'https://site.example', data: {type: 'replayx:get-state', version: 1, requestId}});
	send(sibling, 'sibling');
	send(opener, 'opener');
	send(host.parent, 'parent');
	await embed.queue;
	return posted;
}
const framed = await control(true);
assert(framed.some(m => m.type === 'replayx:ready' && m.to === 'parent'));
assert(framed.some(m => m.requestId === 'parent' && m.ok && m.to === 'parent'));
assert(!framed.some(m => ['sibling', 'opener'].includes(m.requestId) || ['sibling', 'opener'].includes(m.to)), 'only the parent can command a framed viewer');
const top = await control(false);
assert(!top.some(m => ['sibling', 'opener'].includes(m.requestId)), 'a top-level viewer ignores other windows');
assert(!top.some(m => m.type === 'replayx:ready'), 'a top-level viewer emits nothing');
console.log('embed-tests: shipped configs, page settings, validation, replays in previews, parent-only commands and real HTTP redirect passed');
