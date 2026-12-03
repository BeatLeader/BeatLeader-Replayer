// Exercise captured TA motion and events, then walk every adapted record independently with the BSOR stream reader.
// Extra paths / URLs exercise real recordings without modifying this test. No network is needed for the default run.
import assert from 'node:assert/strict';
import {readFile, writeFile, mkdir} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
import {parseTarf} from '../web/tarf.js';
import {walkSections, playerCalls} from '../web/live-protocol.js';

const args = process.argv.slice(2);
const dirAt = args.indexOf('--bsor-dir');
const outDir = dirAt >= 0 ? args.splice(dirAt, 2)[1] : null;
if (outDir) await mkdir(outDir, {recursive: true});
const fixture = fileURLToPath(new URL('./fixtures/ta-captured.tarf', import.meta.url));
const sources = [fixture, ...args];
let checks = 0;
for (const [index, source] of sources.entries()) {
	const bytes = new Uint8Array(/^https?:/.test(source) ? await (await fetch(source)).arrayBuffer() : await readFile(source));
	const replay = await parseTarf(bytes);
	assert(replay.frames.length > 0);
	assert(replay.frames.every(f => Number.isFinite(f.time) && Number.isFinite(f.head.position.y)));
	assert(replay.frames.slice(1).every((f, i) => f.time >= replay.frames[i].time));
	const {sections, used} = walkSections(replay.bsor, 5);
	assert.equal(used, replay.bsor.length);
	const calls = playerCalls(replay.bsor, sections);
	assert.equal(calls.find(c => c.kind === 'info').info.hash, replay.info.hash);
	assert.equal(calls.filter(c => c.kind === 'frames').reduce((n, c) => n + c.count, 0), replay.frames.length);
	const noteCount = replay.events.filter(e => e.note && e.note.kind >= 1 && e.note.kind <= 4).length;
	assert.equal(calls.find(c => c.kind === 'events' && c.type === 2).count, noteCount);
	if (index === 0) {
		assert.equal(replay.frames.length, 3098);
		assert.equal(replay.events.length, 1073);
		assert.equal(noteCount, 1073);
		assert.equal(replay.events.filter(e => e.note?.kind === 1).length, 1061);
		assert.equal(replay.info.hash, '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC');
		const headerLength = new DataView(bytes.buffer).getUint32(12, true);
		const records = bytes.subarray(24 + headerLength);
		assert.equal(createHash('sha256').update(records).digest('hex'), 'db578f2dfc45767aae4a2ae35c662e0149d1bce259223a8387d34622059bd0dc');
		const corrupt = bytes.slice();
		corrupt[20] ^= 1; // decoded header CRC
		await assert.rejects(parseTarf(corrupt), /checksum/);
		const partial = await parseTarf(bytes.subarray(0, bytes.length - 1));
		assert(partial.interrupted);
		assert.equal(partial.frames.length, replay.frames.length);
		assert.equal(partial.footer, null);
		const version = bytes.slice(); version[4] = 2;
		await assert.rejects(parseTarf(version), /major version/);
		checks += 10;
	}
	if (outDir) await writeFile(path.join(outDir, `replay-${index}.bsor`), replay.bsor);
	console.log(`${source}: ${replay.frames.length} frames, ${noteCount} notes, ${replay.mapFiles?.size || 0} embedded files`);
	checks += 6;
}
console.log(`tarf-tests: ${checks} checks passed`);
