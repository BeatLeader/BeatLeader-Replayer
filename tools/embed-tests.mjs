// Validate the real shipped configurations and load a redirected configuration through a real HTTP server.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createServer} from 'node:http';
import {fetchConfig, validateConfig, validateSettings, validateTransport} from '../web/embed.js';
import {Settings, defaults} from '../web/settings.js';
for (const name of ['tarf', 'map-pool']) {
	const config = JSON.parse(await readFile(new URL(`../web/examples/${name}.json`, import.meta.url), 'utf8'));
	assert.equal(validateConfig(config, 'https://viewer.example/examples/config.json').version, 1);
}
assert.deepEqual(validateSettings(defaults()), defaults());
assert.throws(() => validateSettings({fpsLimit: -1}), /fpsLimit/);
assert.throws(() => validateSettings({inventedSetting: true}), /unknown setting/);
assert.throws(() => validateConfig({source: {kind: 'tarf', path: 'javascript:alert(1)'}}, 'https://viewer.example'), /source URL/);
assert.throws(() => validateTransport({rate: 0}), /rate/);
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
console.log('embed-tests: shipped configs, page settings, validation, replays in previews and real HTTP redirect passed');
