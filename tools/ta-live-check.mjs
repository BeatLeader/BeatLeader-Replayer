// Receive an actual TA stream; no generated packets or socket stand-in. An idle channel exits 2, not a pass.
// node tools/ta-live-check.mjs <player id> [server base] [capture directory]
import {mkdir, writeFile} from 'node:fs/promises';
import {decode} from '../web/protobuf.js';
import {TA_LIVE} from '../web/ta-schema.js';
import {taSocketUrl, taStartInfo, taChunkRecords} from '../web/ta-live.js';

const [player, base, capture] = process.argv.slice(2);
if (!player) throw new Error('Supply an actively streaming TA player ID');
if (capture) await mkdir(capture, {recursive: true});
let frames = 0;
let packets = 0;
let started = false;
let queue = Promise.resolve();
const socket = new WebSocket(taSocketUrl(player, base));
socket.binaryType = 'arraybuffer';
const timer = setTimeout(() => socket.close(), 15000);
socket.onopen = () => console.log('Connected to TA; waiting for a real replay');
socket.onmessage = event => {
	queue = queue.then(async () => {
		const bytes = new Uint8Array(event.data);
		const packet = decode(TA_LIVE, 'ReplayStreamPacket', bytes);
		if (capture) await writeFile(`${capture}/${String(packets).padStart(6, '0')}.bin`, bytes);
		packets++;
		if (packet.start) { console.log(taStartInfo(packet.start, player)); started = true; }
		if (packet.chunk) frames += taChunkRecords(packet.chunk).frames.length;
		if (packet.end) socket.close();
	}).catch(e => { console.error(e); process.exitCode = 1; socket.close(); });
};
socket.onerror = error => { console.error('TA socket failed:', error.message || 'connection error'); process.exitCode = 1; };
await new Promise(resolve => { socket.onclose = resolve; });
clearTimeout(timer);
await queue;
console.log(`${packets} packets, ${frames} frames`);
if (!process.exitCode) process.exitCode = started && frames > 0 ? 0 : 2;
