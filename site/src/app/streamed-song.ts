// The song's decoded copy while it downloads: an AudioWorklet holds decoded prefixes of the file, plays them and reports
// stalls (the play position reached the end of what is decoded) and resumes, which the song clock follows.
// decodeAudioData only takes whole files, but an Ogg prefix cut at a page start decodes to the same samples as the whole
// song except the last few thousand (SAFE_TAIL), which depend on the data after the cut.

// A source string (a blob module): a module file of its own would be fetched before the song's download can start.
const PROCESSOR = `
class StreamedSongProcessor extends AudioWorkletProcessor {
	static get parameterDescriptors() {
		return [{name: 'playbackRate', defaultValue: 1, automationRate: 'k-rate'}];
	}

	constructor() {
		super();
		this.chunks = [];
		this.length = 0;
		this.complete = false;
		this.voice = null;
		this.port.onmessage = ({data}) => this.receive(data);
	}

	receive({chunk, complete, start, stop, read, release, reset}) {
		if (this.released) return;
		if (read) {
			const samples = new Float32Array(read.length);
			const filled = this.copyMono(read.from, samples);
			this.port.postMessage({read: read.id, samples: filled ? samples : null}, filled ? [samples.buffer] : []);
			return;
		}
		if (release) {
			// The node can outlive its song (worklet nodes aren't reliably collected), so the samples go now.
			this.released = true;
			this.chunks = [];
			this.voice = null;
			this.port.onmessage = null;
			this.port.close();
			return;
		}
		if (reset) {
			this.chunks = [];
			this.length = 0;
			this.complete = false;
		}
		if (chunk) {
			this.chunks.push({start: this.length, channels: chunk});
			this.length += chunk[0].length;
		}
		if (complete) {
			this.complete = true;
		}
		if (chunk || complete || reset) {
			this.port.postMessage({loaded: this.length, complete: this.complete});
		}
		if (start) {
			this.voice = {id: start.id, from: Math.round(start.when * sampleRate), until: Infinity, position: start.offset * sampleRate, chunk: 0, stalled: false};
		}
		if (stop && this.voice && this.voice.id === stop.id) {
			this.voice.until = Math.round(stop.when * sampleRate);
		}
	}

	copyMono(from, out) {
		if (from < 0 || from + out.length > this.length) return false;
		let written = 0;
		for (const chunk of this.chunks) {
			const length = chunk.channels[0].length;
			if (chunk.start + length <= from + written) continue;
			const left = chunk.channels[0];
			const right = chunk.channels[1] || left;
			for (let i = from + written - chunk.start; i < length && written < out.length; i++, written++) {
				out[written] = (left[i] + right[i]) / 2;
			}
			if (written === out.length) break;
		}
		return written === out.length;
	}

	chunkAt(voice, index) {
		let c = voice.chunk < this.chunks.length && this.chunks[voice.chunk].start <= index ? voice.chunk : 0;
		while (c + 1 < this.chunks.length && this.chunks[c + 1].start <= index) c++;
		voice.chunk = c;
		return this.chunks[c];
	}

	process(inputs, outputs, parameters) {
		if (this.released) return false;
		const output = outputs[0];
		output.forEach(channel => channel.fill(0));
		const voice = this.voice;
		if (!voice || voice.done) return true;

		const rate = parameters.playbackRate[0];
		// At a whole rate the voice reads whole samples: a fractional position would interpolate every sample for the
		// voice's life, a low-pass (-7 dB at 16-20 kHz halfway).
		if (Number.isInteger(rate) && !Number.isInteger(voice.position)) voice.position = Math.round(voice.position);
		for (let i = 0; i < output[0].length; i++) {
			const frame = currentFrame + i;
			if (frame < voice.from || frame >= voice.until) continue;

			const index = Math.floor(voice.position);
			if (index + 1 >= this.length && !(this.complete && index < this.length)) {
				if (this.complete) {
					voice.done = true;
				} else if (!voice.stalled) {
					voice.stalled = true;
					this.port.postMessage({stalled: voice.id, position: voice.position / sampleRate});
				}
				continue;
			}
			if (voice.stalled) {
				voice.stalled = false;
				this.port.postMessage({playing: voice.id, position: voice.position / sampleRate, time: frame / sampleRate});
			}

			const chunk = this.chunkAt(voice, index);
			const offset = index - chunk.start;
			const next = offset + 1 < chunk.channels[0].length ? chunk : this.chunks[voice.chunk + 1];
			const nextOffset = next === chunk ? offset + 1 : 0;
			const t = voice.position - index;
			for (let c = 0; c < output.length; c++) {
				const value = chunk.channels[Math.min(c, chunk.channels.length - 1)][offset];
				const following = t > 0 && next ? next.channels[Math.min(c, next.channels.length - 1)][nextOffset] : value;
				output[c][i] = value + (following - value) * t;
			}
			voice.position += rate;
		}
		return true;
	}
}
registerProcessor('streamed-song', StreamedSongProcessor);
`;

const FIRST_DECODE = 128 * 1024;
const STALL_DECODE = 64 * 1024;
const SAFE_TAIL = 8192;

const processors = new WeakMap<BaseAudioContext, Promise<void>>();

function loadProcessor(context: BaseAudioContext): Promise<void> {
	let loaded = processors.get(context);
	if (!loaded) {
		const url = URL.createObjectURL(new Blob([PROCESSOR], {type: 'application/javascript'}));
		processors.set(context, (loaded = context.audioWorklet.addModule(url)));
	}
	return loaded;
}

export function supportsStreamedSong(context: BaseAudioContext): boolean {
	return !!(context.audioWorklet && window.AudioWorkletNode && window.ReadableStream);
}

function isOggPage(bytes: Uint8Array, i: number): boolean {
	return bytes[i] === 0x4f && bytes[i + 1] === 0x67 && bytes[i + 2] === 0x67 && bytes[i + 3] === 0x53;
}

function lastOggPage(bytes: Uint8Array, length: number): number {
	for (let i = length - 4; i > 0; i--) {
		if (isOggPage(bytes, i)) {
			return i;
		}
	}
	return 0;
}

function boxType(bytes: Uint8Array, i: number): string {
	return String.fromCharCode(bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]);
}

// Where the boxes before the audio data of a faststart MP4 end, once its moov box has arrived whole within `length`
// bytes (0 before, and for any other file).
function mp4IndexEnd(bytes: Uint8Array, length: number): number {
	if (boxType(bytes, 0) !== 'ftyp') return 0;
	let moov = false;
	for (let i = 0; i + 8 <= length; ) {
		const type = boxType(bytes, i);
		if (type === 'mdat') {
			return moov ? i : 0;
		}
		moov = moov || type === 'moov';
		const size = ((bytes[i] << 24) | (bytes[i + 1] << 16) | (bytes[i + 2] << 8) | bytes[i + 3]) >>> 0;
		if (size < 8) {
			return 0;
		}
		i += size;
	}
	return 0;
}

function decodableLength(bytes: Uint8Array, length: number): number {
	if (isOggPage(bytes, 0)) {
		return lastOggPage(bytes, length);
	}
	return mp4IndexEnd(bytes, length) ? length : 0;
}

// A copy voice's resume after a stall: its song position (s) at context time `time` (s).
export interface Resumed {
	position: number;
	time: number;
}

// A voice with the AudioBufferSourceNode API the song uses.
export interface CopyVoice {
	context: BaseAudioContext;
	buffer: {readonly duration: number};
	playbackRate: AudioParam;
	readonly stalledAt: number | null;
	takeResume(): Resumed | null;
	start(when?: number, offset?: number): void;
	stop(when?: number): void;
	connect(destination: AudioNode): AudioNode;
	disconnect(): void;
}

interface Decode {
	end: number;
	received: number;
	at: number;
	ms?: number;
	seconds?: number;
}

interface ProcessorMessage {
	loaded?: number;
	complete?: boolean;
	stalled?: number;
	playing?: number;
	position?: number;
	time?: number;
	read?: number;
	samples?: Float32Array | null;
}

export class StreamedSong {
	context: BaseAudioContext;
	src: string | null;
	mediaDuration: number;
	loadedFrames = 0;
	sentFrames = 0;
	decodedBytes = 0;
	complete = false;
	voices = 0;
	voice = 0;
	stalledAt: number | null = null;
	resumed: Resumed | null = null;
	reads = new Map<number, (samples: Float32Array | null) => void>();
	lastRead = 0;
	controller = new AbortController();
	bytes = new Uint8Array(1 << 20);
	received = 0;
	total = 0;
	decoding: Promise<void> | null = null;
	wantAt = 0;
	ended = false;
	finishing = false;
	node?: AudioWorkletNode;
	playable: Promise<void>;
	ready: Promise<void>;
	// load diagnostics: the first time of each step (performance.now()), the partial decodes
	steps?: Record<string, number>;
	decodes?: Decode[];
	onTrace: ((step: string, at: number) => void) | null = null;
	// channel 0 of each chunk sent (at sample `from`; `complete`: the whole file's decode)
	onChannel0: ((pcm: Float32Array, rate: number, from: number, complete: boolean) => void) | null = null;
	// the whole file's bytes, once decoded
	onComplete: ((bytes: Uint8Array) => void) | null = null;
	private onPlayable!: () => void;
	private onFailed!: (error: unknown) => void;

	// `src`: a URL to fetch, or null for bytes pushed with push() / end(). `mediaDuration`: the song length if known.
	constructor(context: BaseAudioContext, src: string | null, mediaDuration: number) {
		this.context = context;
		this.src = src;
		this.mediaDuration = mediaDuration || 0;
		this.playable = new Promise<void>((resolve, reject) => {
			this.onPlayable = resolve;
			this.onFailed = reject;
		});
		this.playable.catch(() => {});
		this.ready = loadProcessor(context).then(() => {
			this.controller.signal.throwIfAborted();
			this.node = new AudioWorkletNode(context, 'streamed-song', {numberOfInputs: 0, outputChannelCount: [2]});
			this.node.port.onmessage = ({data}: MessageEvent<ProcessorMessage>) => this.receive(data);
			// bytes pushed before the worklet was up
			this.decodeMore();
		});
		this.ready.catch(error => this.onFailed(error));
		if (src) {
			this.ready
				.then(() => this.load())
				.catch(error => {
					if (this.node && !this.controller.signal.aborted) {
						this.node.port.postMessage({complete: true});
					}
					this.onFailed(error);
				});
		}
	}

	trace(step: string): void {
		const t = (this.steps = this.steps || {});
		if (t[step] === undefined) {
			t[step] = performance.now();
			if (this.onTrace) this.onTrace(step, t[step]);
		}
	}

	get duration(): number {
		return this.mediaDuration || this.loadedFrames / this.context.sampleRate;
	}

	async load(): Promise<void> {
		this.trace('fetch');
		const response = await fetch(this.src!, {signal: this.controller.signal});
		this.trace('response');
		if (!response.ok) {
			throw new Error(`${response.status} ${this.src}`);
		}
		this.total = +response.headers.get('content-length')! || 0;
		if (this.total > this.bytes.length) this.bytes = new Uint8Array(this.total);
		const reader = response.body!.getReader();
		while (true) {
			const {done, value} = await reader.read();
			if (done) {
				break;
			}
			this.push(value);
		}
		await this.end();
	}

	push(value: Uint8Array): void {
		if (this.received + value.length > this.bytes.length) {
			const grown = new Uint8Array(Math.max(this.bytes.length * 2, this.received + value.length));
			grown.set(this.bytes.subarray(0, this.received));
			this.bytes = grown;
		}
		this.bytes.set(value, this.received);
		this.received += value.length;
		this.decodeMore();
	}

	// A partial decode when due: FIRST_DECODE, then twice the bytes decoded, or 2 s past a stall. Each takes the prefix up
	// to that target, not all received: decodeAudioData time grows with the prefix (2 MB ~0.4 s in Chrome) and would
	// delay the first audio. A decode that did not advance (an MP4 whose moov box is larger than the prefix) waits for the
	// next push: chaining it again would never yield to the download.
	decodeMore(): void {
		if (this.decoding || !this.node || this.ended) return;
		const doubling = Math.max(FIRST_DECODE, this.decodedBytes * 2);
		const at = this.wantedPoint();
		const stall = at !== null ? this.bytesUntil(at + 2, this.total) : Infinity;
		const target = Math.min(doubling, stall);
		if (this.received < target) return;
		let length = Math.min(this.received, Math.max(doubling, at !== null ? stall : 0));
		// an MP4 index longer than the prefix: once the index is in, FIRST_DECODE past it; before, all received
		if (length < this.received && !decodableLength(this.bytes, length)) {
			const index = mp4IndexEnd(this.bytes, this.received);
			length = index ? Math.min(this.received, Math.max(length, index + FIRST_DECODE)) : this.received;
		}
		const before = this.decodedBytes;
		this.decoding = this.decode(this.bytes, length, false).finally(() => {
			this.decoding = null;
			if (this.decodedBytes > before) this.decodeMore();
		});
	}

	async end(): Promise<void> {
		if (this.finishing) return;
		this.finishing = true;
		await this.ready;
		await this.decoding;
		// The whole file's decode can take a second or more: a partial one goes first when nothing is decoded yet or a
		// start / stall lies past the decoded audio.
		if (!this.decodedBytes || this.wantedPoint() !== null) {
			this.decodeMore();
			await this.decoding;
		}
		this.ended = true;
		await this.decoding;
		try {
			await this.decode(this.bytes, this.received, true);
		} catch (error) {
			this.node!.port.postMessage({complete: true});
			this.onFailed(error);
		}
	}

	// The pushed bytes were another file: everything decoded so far goes.
	async restart(): Promise<void> {
		await this.ready;
		await this.decoding;
		this.received = this.decodedBytes = this.sentFrames = 0;
		this.ended = this.finishing = false;
		this.node!.port.postMessage({reset: true});
	}

	bytesUntil(seconds: number, total: number): number {
		// the byte rate from the file's length and duration, else from the decoded part (+25 %: it varies along the file)
		const decodedSeconds = this.sentFrames / this.context.sampleRate;
		const estimate = total && this.mediaDuration ? (seconds / this.mediaDuration) * total : decodedSeconds > 1 ? (1.25 * seconds * this.decodedBytes) / decodedSeconds : 0;
		return Math.ceil(Math.max(estimate, this.decodedBytes * 1.05 + STALL_DECODE));
	}

	// A stalled voice's position, or a start past the decoded audio: decodes reach 2 s past it.
	wantedPoint(): number | null {
		if (this.stalledAt !== null) return this.stalledAt;
		return this.wantAt + 2 > this.sentFrames / this.context.sampleRate && this.wantAt > 0 ? this.wantAt : null;
	}

	want(seconds: number): void {
		this.wantAt = seconds;
		this.decodeMore();
	}

	async decode(bytes: Uint8Array, length: number, final: boolean): Promise<void> {
		const end = final ? length : decodableLength(bytes, length);
		if (!end) {
			return;
		}
		// a prefix that does not reach past the last decode adds nothing
		if (!final && end <= this.decodedBytes) {
			this.decodedBytes = Math.max(this.decodedBytes, length);
			return;
		}
		this.decodedBytes = end;
		let buffer: AudioBuffer;
		const log: Decode = {end, received: this.received, at: Math.round(performance.now())};
		(this.decodes = this.decodes || []).push(log);
		try {
			this.trace('decode');
			buffer = await this.context.decodeAudioData(bytes.slice(0, end).buffer);
			log.ms = Math.round(performance.now() - log.at);
			log.seconds = +buffer.duration.toFixed(1);
			this.trace('decoded');
		} catch (error) {
			if (final) throw error;
			return;
		}
		if (this.controller.signal.aborted) {
			return;
		}
		const node = this.node!;
		const usable = final ? buffer.length : buffer.length - SAFE_TAIL;
		if (usable > this.sentFrames) {
			const chunk: Float32Array<ArrayBuffer>[] = [];
			for (let c = 0; c < buffer.numberOfChannels; c++) {
				chunk.push(buffer.getChannelData(c).slice(this.sentFrames, usable));
			}
			// before the transfer detaches it
			if (this.onChannel0) this.onChannel0(chunk[0], this.context.sampleRate, this.sentFrames, final);
			this.sentFrames = usable;
			node.port.postMessage(
				{chunk},
				chunk.map(channel => channel.buffer),
			);
		} else if (final && this.onChannel0) {
			// the whole file added nothing: the parts sent so far are the whole song
			this.onChannel0(new Float32Array(0), this.context.sampleRate, this.sentFrames, true);
		}
		if (final) {
			node.port.postMessage({complete: true});
			if (this.onComplete) this.onComplete(bytes.subarray(0, end));
		}
	}

	// `length` mono samples (the channels' mean) from sample `from`, null when not decoded.
	read(from: number, length: number): Promise<Float32Array | null> {
		const node = this.node;
		if (!node || from + length > this.loadedFrames) {
			return Promise.resolve(null);
		}
		const id = ++this.lastRead;
		return new Promise(resolve => {
			this.reads.set(id, resolve);
			node.port.postMessage({read: {id, from, length}});
		});
	}

	receive({loaded, complete, stalled, playing, position, time, read, samples}: ProcessorMessage): void {
		if (read !== undefined) {
			const resolve = this.reads.get(read);
			this.reads.delete(read);
			if (resolve) resolve(samples ?? null);
			return;
		}
		if (loaded !== undefined) {
			this.trace('loaded');
			this.loadedFrames = loaded;
			this.complete = !!complete;
			if (loaded || complete) {
				this.onPlayable();
			}
		}
		if (stalled === this.voice) {
			this.stalledAt = position!;
		}
		if (playing === this.voice) {
			this.stalledAt = null;
			this.resumed = {position: position!, time: time!};
		}
	}

	createSource(): CopyVoice {
		const song = this;
		const node = this.node!;
		const id = ++this.voices;
		return {
			context: this.context,
			buffer: {
				get duration() {
					return song.duration;
				},
			},
			playbackRate: node.parameters.get('playbackRate')!,
			get stalledAt() {
				return song.voice === id ? song.stalledAt : null;
			},
			takeResume() {
				const resumed = song.voice === id ? song.resumed : null;
				song.resumed = null;
				return resumed;
			},
			start(when = 0, offset = 0) {
				song.voice = id;
				song.resumed = null;
				song.stalledAt = !song.complete && offset * song.context.sampleRate >= song.loadedFrames - 1 ? offset : null;
				node.port.postMessage({start: {id, when, offset}});
			},
			stop(when = 0) {
				node.port.postMessage({stop: {id, when}});
			},
			connect(destination: AudioNode) {
				node.connect(destination);
				return destination;
			},
			disconnect() {
				try {
					node.disconnect();
				} catch (e) {}
			},
		};
	}

	release(): void {
		this.controller.abort();
		this.reads.forEach(resolve => resolve(null));
		this.reads.clear();
		if (this.node) {
			this.node.port.postMessage({release: true});
			this.node.port.onmessage = null;
			try {
				this.node.disconnect();
			} catch (e) {}
		}
	}
}
