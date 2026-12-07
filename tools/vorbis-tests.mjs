// Tests of Safari's Ogg Vorbis decoding in node: the wasm package site/src/app/pkg-vorbis (crates/bsr-vorbis-web: lewton)
// against what the page's former decoder, libvorbis (vorbis-tools' oggdec, Emscripten), made of the bundled hit sounds
// (tools/fixtures/vorbis-oggdec.json: frames, and 16-bit samples on a grid and around each peak), site/src/app/audio/vorbis.ts
// with its worker in this thread, and that the startup graph leaves the package out. Build the package first (README).
//   node tools/vorbis-tests.mjs [path to the modules folder]   (default site/src/app/)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const app = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app'));
const SOUNDS = path.join(HERE, '..', 'web', 'assets', 'sounds');
const REFERENCE = JSON.parse(fs.readFileSync(path.join(HERE, 'fixtures', 'vorbis-oggdec.json'), 'utf8'));
const load = name => import(pathToFileURL(path.join(app, name)).href);

let passed = 0;
let failed = 0;
function eq(name, got, want) {
	const a = JSON.stringify(got);
	const b = JSON.stringify(want);
	if (a === b) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}\n  got  ${a}\n  want ${b}`);
	}
}

const glue = await load('pkg-vorbis/bsr_vorbis_web.js');
glue.initSync({module: fs.readFileSync(path.join(app, 'pkg-vorbis', 'bsr_vorbis_web_bg.wasm'))});

function decode(bytes) {
	const decoded = glue.decode(bytes);
	const out = {sampleRate: decoded.sampleRate, channels: Array.from({length: decoded.channelCount}, (_, c) => decoded.takeChannel(c))};
	decoded.free();
	return out;
}

// oggdec's 16-bit samples: rounded and clipped at full scale
const int16 = x => Math.max(-32768, Math.min(32767, Math.round(x * 32768)));
// the frames whose rounding lands more than one step off libvorbis's
function offFrames(channel, reference, at) {
	const off = [];
	reference.forEach((want, i) => Math.abs(int16(channel[at(i)]) - want) > 1 && off.push(at(i)));
	return off;
}

for (const [name, want] of Object.entries(REFERENCE.sounds)) {
	const got = decode(new Uint8Array(fs.readFileSync(path.join(SOUNDS, name))));
	eq(`${name}: channels, rate, frames`, [got.channels.length, got.sampleRate, got.channels[0].length], [want.channels, want.sampleRate, want.frames]);
	got.channels.forEach((channel, c) => {
		eq(`${name} channel ${c}: the grid's samples`, offFrames(channel, want.samples[c], i => i * REFERENCE.step), []);
		eq(`${name} channel ${c}: the samples around the peak`, offFrames(channel, want.dense[c], i => want.from + i), []);
	});
}

// samples past full scale stay (oggdec clipped them): the iOS keyboard click peaks at 1.69
{
	const got = decode(new Uint8Array(fs.readFileSync(path.join(SOUNDS, 'ios-keyboard-click.ogg'))));
	const peak = Math.max(...got.channels.map(channel => channel.reduce((m, v) => Math.max(m, Math.abs(v)), 0)));
	eq('the iOS click is not clipped', peak > 1.6 && peak < 1.8, true);
}

// what is not Ogg Vorbis, or holds no audio, is an error
{
	const error = bytes => {
		try {
			decode(bytes);
			return null;
		} catch (e) {
			return String(e.message || e);
		}
	};
	// its pages start at 0, 58 (the comment and setup headers) and 4423
	const click = new Uint8Array(fs.readFileSync(path.join(SOUNDS, 'defaulthitsound.ogg')));
	eq('not Ogg', error(new TextEncoder().encode('RIFF....WAVEfmt ')) !== null, true);
	eq('nothing', error(new Uint8Array(0)) !== null, true);
	eq('cut in the headers', error(click.subarray(0, 4200)) !== null, true);
	eq('headers only', error(click.subarray(0, 4423)), 'no audio in the Ogg Vorbis stream');
}

// a file cut in its last page plays its whole pages, to the last one's granule position (11072; pages at 4154 and 9215)
{
	const hihat = new Uint8Array(fs.readFileSync(path.join(SOUNDS, 'quiet-hihat.ogg')));
	const whole = decode(hihat);
	const cut = decode(hihat.subarray(0, 9300));
	eq('a cut file: frames', cut.channels[0].length, 11072);
	eq('a cut file: samples', [0, 1].map(c => cut.channels[c].every((v, i) => v === whole.channels[c][i])), [true, true]);
}

// vorbis.ts: its worker (here in this thread) decodes, the buffer is the context's
{
	const scope = (globalThis.self = {onmessage: null, postMessage: null});
	await load('audio/vorbis-worker.ts');
	const workers = [];
	globalThis.Worker = class {
		constructor(url, options) {
			this.url = String(url);
			this.options = options;
			this.terminated = false;
			workers.push(this);
		}
		postMessage(message, transfer) {
			scope.postMessage = (answer, {transfer: back}) => setTimeout(() => this.onmessage({data: structuredClone(answer, {transfer: back})}));
			scope.onmessage({data: structuredClone(message, {transfer})});
		}
		terminate() {
			this.terminated = true;
		}
	};
	const context = {
		createBuffer(numberOfChannels, length, sampleRate) {
			const data = Array.from({length: numberOfChannels}, () => new Float32Array(length));
			return {numberOfChannels, length, sampleRate, getChannelData: c => data[c], copyToChannel: (source, c) => data[c].set(source)};
		},
	};
	const {decodeVorbis} = await load('audio/vorbis.ts');
	const bytes = new Uint8Array(fs.readFileSync(path.join(SOUNDS, 'tongue-click.ogg')));
	const direct = decode(bytes);
	const sent = bytes.slice().buffer;
	const buffer = await decodeVorbis(context, sent);
	eq('vorbis.ts: a module worker', [workers.length, workers[0].url.endsWith('/vorbis-worker.ts'), workers[0].options], [1, true, {type: 'module'}]);
	eq('vorbis.ts: the bytes are transferred, the worker ended', [sent.byteLength, workers[0].terminated], [0, true]);
	eq('vorbis.ts: the buffer', [buffer.numberOfChannels, buffer.length, buffer.sampleRate], [2, 15000, 48000]);
	eq('vorbis.ts: the samples', [0, 1].map(c => buffer.getChannelData(c).every((v, i) => v === direct.channels[c][i])), [true, true]);
	const failure = await decodeVorbis(context, new Uint8Array(64).buffer).then(
		() => null,
		e => e instanceof Error
	);
	eq('vorbis.ts: an undecodable file rejects', [failure, workers[1].terminated], [true, true]);
}

// the startup graph (boot.ts, early.ts, main.ts and their static imports) holds vorbis.ts, not its worker or package
{
	const graph = new Set();
	const visit = file => {
		if (graph.has(file) || !/\.(js|ts)$/.test(file) || !fs.existsSync(path.join(app, file))) return;
		graph.add(file);
		const text = fs.readFileSync(path.join(app, file), 'utf8');
		// type-only imports are erased
		for (const m of text.matchAll(/^\s*(?:import|export)\b(?!\s+type\b)[^'"();]*?\bfrom\s*['"](\.[^'"]+)['"]|^\s*import\s*['"](\.[^'"]+)['"]/gm)) visit(path.posix.join(path.posix.dirname(file), m[1] || m[2]));
	};
	['boot.ts', 'early.ts', 'main.ts'].forEach(visit);
	eq('the startup graph leaves the decoder out', [...graph].filter(f => f === 'audio/vorbis-worker.ts' || f.startsWith('pkg-vorbis/')), []);
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
