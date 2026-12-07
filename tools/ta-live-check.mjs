// Receive an actual TA stream; no generated packets or socket stand-in. An idle channel exits 2, not a pass.
// node tools/ta-live-check.mjs <player id> [server base] [capture directory]
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {initSync as initLive} from '../site/src/app/pkg-live/bsr_live_web.js';
import {initSync as initTarf} from '../site/src/app/pkg-tarf/bsr_tarf_web.js';

// ta-live.ts runs on the live package, its packets on the TARF package (the page fetches both)
initLive({module: await readFile(new URL('../site/src/app/pkg-live/bsr_live_web_bg.wasm', import.meta.url))});
initTarf({module: await readFile(new URL('../site/src/app/pkg-tarf/bsr_tarf_web_bg.wasm', import.meta.url))});
const {taSocketUrl} = await import('../site/src/app/live/ta-live.ts');
const {decodeTaPacket} = await import('../site/src/app/live/tarf-shell.ts');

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
		const packet = decodeTaPacket(bytes);
		if (capture) await writeFile(`${capture}/${String(packets).padStart(6, '0')}.bin`, bytes);
		packets++;
		if (packet.kind === 'start') { console.log(JSON.parse(packet.start(player).json)); started = true; }
		if (packet.kind === 'chunk') frames += packet.chunk().frameCount;
		if (packet.kind === 'end') socket.close();
		packet.free();
	}).catch(e => { console.error(e); process.exitCode = 1; socket.close(); });
};
socket.onerror = error => { console.error('TA socket failed:', error.message || 'connection error'); process.exitCode = 1; };
await new Promise(resolve => { socket.onclose = resolve; });
clearTimeout(timer);
await queue;
console.log(`${packets} packets, ${frames} frames`);
if (!process.exitCode) process.exitCode = started && frames > 0 ? 0 : 2;
