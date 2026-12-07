// The song and its voices on the page's AudioContext. The song's <audio> element (through Web Audio; the browser keeps
// the pitch) plays from the pitch compensation threshold up; the decoded copy below it, with pitch compensation off and
// on Safari. While the copy plays, the element plays on muted for the media session. The clock is bsr-shell-play's
// SongClock (the engine package): each call is given what it reads here first, then its commands run here.

import {MediaCapture, locate} from './media-capture.ts';
import {SongBrowser, SongClock, SongCommand} from './pkg/bsr_web.js';
import {StreamedSong, supportsStreamedSong, type CopyVoice} from './streamed-song.ts';
import {decodeVorbis} from './vorbis.ts';

const UA = navigator.userAgent.toLowerCase();
const IS_SAFARI = UA.indexOf('safari') !== -1 && UA.indexOf('chrome') === -1;
const IS_FIREFOX = UA.indexOf('firefox') > -1;
const BROWSER = IS_SAFARI ? SongBrowser.Safari : IS_FIREFOX ? SongBrowser.Firefox : SongBrowser.Other;

const BASE_VOLUME = 0.35;
// FMOD's mixer rate (AudioManager m_SampleRate): the game's GetSpectrumData reads the song at it.
const MIXER_RATE = 44100;

const AAC_SONG = 'song-aac';
const MAX_PRELOADED_SONGS = 3;
const SPARE_ELEMENTS = MAX_PRELOADED_SONGS + 2;

// elements played once in a user gesture: iOS lets them play later without one
const spareElements: HTMLAudioElement[] = [];
const unlockedElements = new WeakSet<HTMLAudioElement>();
const mediaNodes = new WeakMap<HTMLAudioElement, MediaElementAudioSourceNode>();
const preloadedSongs = new Map<string, HTMLAudioElement>();
let hadGesture = false;
let currentSongSrc: string | null = null;

function isAacSong(src: string | null): boolean {
	return typeof src === 'string' && src.endsWith('/' + AAC_SONG);
}

function unlockSpareElements(): void {
	while (spareElements.length < SPARE_ELEMENTS) {
		const audio = document.createElement('audio');
		audio.play().catch(() => {});
		audio.pause();
		unlockedElements.add(audio);
		spareElements.push(audio);
	}
}

function createSongElement(src: string): HTMLAudioElement {
	const audio = spareElements.pop() || document.createElement('audio');
	audio.crossOrigin = 'anonymous';
	audio.preload = 'metadata';
	audio.setAttribute('src', src);
	return audio;
}

function recycleSongElement(audio: HTMLAudioElement): void {
	audio.removeAttribute('src');
	audio.load();
	if (unlockedElements.has(audio) && spareElements.length < SPARE_ELEMENTS) {
		spareElements.push(audio);
	}
}

function whenPlaying(audio: HTMLAudioElement): Promise<unknown> {
	if (!audio.paused && audio.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA) {
		return Promise.resolve();
	}
	return new Promise(resolve => audio.addEventListener('playing', resolve, {once: true}));
}

['click', 'touchend', 'keydown'].forEach(type =>
	document.addEventListener(
		type,
		() => {
			hadGesture = true;
			unlockSpareElements();
		},
		true,
	),
);

// An element loads the song's metadata ahead, kept for the load that plays it.
export function preloadSong(src: string): void {
	if ((hadGesture && !spareElements.length) || preloadedSongs.has(src) || src === currentSongSrc) {
		return;
	}
	preloadedSongs.set(src, createSongElement(src));
	if (preloadedSongs.size > MAX_PRELOADED_SONGS) {
		const [oldest, audio] = preloadedSongs.entries().next().value!;
		preloadedSongs.delete(oldest);
		recycleSongElement(audio);
	}
}

function takePreloadedSong(src: string): HTMLAudioElement | null | undefined {
	const audio = preloadedSongs.get(src);
	preloadedSongs.delete(src);
	if (audio && hadGesture && !unlockedElements.has(audio) && spareElements.length) {
		recycleSongElement(audio);
		return null;
	}
	return audio;
}

// A silent 8 kHz 8-bit WAV: the media session's element when the song has none.
function createSilence(seconds = 1): string {
	const sampleRate = 8000;
	const numChannels = 1;
	const bitsPerSample = 8;
	const blockAlign = (numChannels * bitsPerSample) / 8;
	const byteRate = sampleRate * blockAlign;
	const dataSize = Math.ceil(seconds * sampleRate) * blockAlign;
	const chunkSize = 36 + dataSize;
	const byteLength = 8 + chunkSize;
	const buffer = new ArrayBuffer(byteLength);
	const view = new DataView(buffer);
	view.setUint32(0, 0x52494646, false); // 'RIFF'
	view.setUint32(4, chunkSize, true);
	view.setUint32(8, 0x57415645, false); // 'WAVE'
	view.setUint32(12, 0x666d7420, false); // 'fmt '
	view.setUint32(16, 16, true);
	view.setUint16(20, 1, true);
	view.setUint16(22, numChannels, true);
	view.setUint32(24, sampleRate, true);
	view.setUint32(28, byteRate, true);
	view.setUint16(32, blockAlign, true);
	view.setUint16(34, bitsPerSample, true);
	view.setUint32(36, 0x64617461, false); // 'data'
	view.setUint32(40, dataSize, true);
	for (let offset = 44; offset < byteLength; offset++) {
		view.setUint8(offset, 128);
	}
	return URL.createObjectURL(new Blob([view], {type: 'audio/wav'}));
}

function isOggBytes(bytes: Uint8Array): boolean {
	return bytes.length >= 4 && bytes[0] === 0x4f && bytes[1] === 0x67 && bytes[2] === 0x67 && bytes[3] === 0x53;
}

// From the magic bytes (Beat Saber's .egg is Ogg Vorbis).
function audioMimeType(bytes: Uint8Array | null): string {
	if (bytes && bytes.length >= 4) {
		if (isOggBytes(bytes)) return 'audio/ogg';
		if (bytes[0] === 0x52 && bytes[1] === 0x49 && bytes[2] === 0x46 && bytes[3] === 0x46) return 'audio/wav';
		if (bytes[0] === 0x49 && bytes[1] === 0x44 && bytes[2] === 0x33) return 'audio/mpeg';
		if (bytes[0] === 0xff && (bytes[1] & 0xe0) === 0xe0) return 'audio/mpeg';
		if (bytes[0] === 0x66 && bytes[1] === 0x4c && bytes[2] === 0x61 && bytes[3] === 0x43) return 'audio/flac';
	}
	if (bytes && bytes.length >= 8 && bytes[4] === 0x66 && bytes[5] === 0x74 && bytes[6] === 0x79 && bytes[7] === 0x70) return 'audio/mp4';
	return 'audio/ogg';
}

// decodeAudioData detaches the buffer it is given
function bufferCopy(bytes: Uint8Array): ArrayBuffer {
	return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
}

// Safari can't decode Ogg Vorbis: vorbis.ts does.
export async function decodeAudio(context: BaseAudioContext, bytes: Uint8Array): Promise<AudioBuffer> {
	const copy = bufferCopy(bytes);
	if (IS_SAFARI && isOggBytes(bytes)) return decodeVorbis(context, copy);
	return context.decodeAudioData(copy);
}

type OfflineContext = typeof OfflineAudioContext;

function offlineContext(): OfflineContext | undefined {
	const w = window as unknown as {OfflineAudioContext?: OfflineContext; webkitOfflineAudioContext?: OfflineContext};
	return w.OfflineAudioContext || w.webkitOfflineAudioContext;
}

// Channel 0 (and 1) for the spectrogram. The playback decode stands in while the copy streams; the whole file decoded at
// the mixer rate replaces it.
export interface SongSpectrumSink {
	append(pcm: Float32Array, rate: number, from: number, complete: boolean): void;
	set(pcm: Float32Array, rate: number, atMixerRate: boolean, right?: Float32Array): void;
}

interface Media {
	src: string;
	audio: HTMLAudioElement;
	node: MediaElementAudioSourceNode;
	loaded: boolean;
	ready: Promise<void>;
}

type CopyNode = AudioBufferSourceNode | CopyVoice;
type Voice = CopyNode | MediaElementAudioSourceNode;

export interface LoadOptions {
	duration?: number;
	whole?: boolean;
	bytes?: Uint8Array | null;
	copyNow?: boolean;
}

// An element sent where the song is (diagnostics)
interface Recovery {
	at: number;
	element: number;
	clock: number;
	readyState: number;
	paused: boolean;
	ended: boolean;
	seeking: boolean;
}

export class Song {
	context: AudioContext;
	gain: GainNode;
	// the element's gain: 1 while it is the voice, else 0
	mediaGain: GainNode;
	volume = BASE_VOLUME;
	// the media session's element when the song has none (Firefox misbehaves at volume 0)
	silentAudio: HTMLAudioElement;
	audio: HTMLAudioElement;
	onSpectrum: SongSpectrumSink | null = null;
	onTrace: ((step: string, at: number) => void) | null = null;
	onAudioStart: (() => void) | null = null;
	// bumped per song: async work of a released song is dropped
	serial = 0;
	mediaRecoveries: Recovery[] = [];
	retiredAudio: HTMLAudioElement | null = null;
	silenceUrl: string | null = null;
	mediaCapture?: MediaCapture;
	src: string | null = null;
	bytes: Uint8Array | null = null;
	whole = false;
	media: Media | null = null;
	streamed: StreamedSong | null = null;
	buffer: AudioBuffer | null = null;
	copy: {ready: Promise<boolean>} | null = null;
	blobUrl: string | null = null;
	source: Voice | null = null;
	knownDuration = 0;
	playRequest: Promise<void> | null = null;
	metadataAudioLoading = false;
	// made at the first call that needs it: the engine package is initialized by then
	#clock: SongClock | null = null;
	#contextResumed: Promise<void> = Promise.resolve();

	constructor(context: AudioContext) {
		this.context = context;
		this.gain = context.createGain();
		this.gain.connect(context.destination);
		this.gain.gain.value = BASE_VOLUME;
		this.mediaGain = context.createGain();
		this.mediaGain.connect(this.gain);
		this.silentAudio = this.audio = document.createElement('audio');
		this.silentAudio.volume = IS_FIREFOX ? 0.0001 : 0;
		// an element the browser stopped plays again on the next gesture or context state change
		const resume = () => this.resumeStoppedAudio();
		['click', 'touchend', 'keydown'].forEach(type => document.addEventListener(type, resume, true));
		context.addEventListener('statechange', resume);
	}

	get speed(): number {
		return this.#clock ? this.#clock.speed : 1;
	}

	get playing(): boolean {
		return !!this.#clock && this.#clock.playing;
	}

	// diagnostics: the last lead measurements
	get checks(): unknown[] {
		return this.#clock ? JSON.parse(this.#clock.checks()) : [];
	}

	#state(): SongClock {
		return (this.#clock ??= new SongClock(BROWSER, performance.now() / 1000));
	}

	// The clock, given what it reads now.
	#observed(): SongClock {
		const clock = this.#state();
		const audio = this.audio;
		const voice = this.source as Partial<CopyVoice> | null;
		const resumed = voice && voice.takeResume ? voice.takeResume() : null;
		clock.observe(
			this.context.currentTime,
			performance.now() / 1000,
			this.context.state === 'running',
			!!(this.media && this.media.loaded),
			this.isSafariOgg(this.src),
			voice instanceof AudioBufferSourceNode,
			this.duration,
			audio.paused,
			audio.ended,
			audio.seeking,
			audio.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA,
			audio.currentTime,
			voice && voice.stalledAt != null ? voice.stalledAt : undefined,
			resumed ? resumed.position : undefined,
			resumed ? resumed.time : 0,
		);
		return clock;
	}

	// The commands the clock's calls left.
	#run(): void {
		const clock = this.#clock;
		if (!clock || !clock.has_commands()) return;
		const commands = clock.take_commands();
		for (let i = 0; i < commands.length; i += 4) this.#command(commands[i], commands[i + 1], commands[i + 2], commands[i + 3]);
	}

	#command(kind: SongCommand, a: number, b: number, c: number): void {
		switch (kind) {
			case SongCommand.StartCopy: {
				const voice = this.#copyVoice();
				this.source = voice;
				if (voice) this.startVoice(voice, a, b, c);
				break;
			}
			case SongCommand.StartMedia:
				this.mediaGain.gain.value = 1;
				this.source = this.media!.node;
				break;
			case SongCommand.Stop:
				this.stopVoice(this.source);
				this.source = null;
				break;
			case SongCommand.Rate:
				if (this.source && !this.isMediaSource()) (this.source as CopyNode).playbackRate.value = a;
				break;
			case SongCommand.Suspend:
				this.context.suspend().catch(() => {});
				break;
			case SongCommand.Resume:
				this.#contextResumed = this.context.resume().catch(() => {});
				break;
			case SongCommand.Renew:
				this.renewBufferVoice(a, b, c);
				break;
			case SongCommand.Seek:
				this.seekAudio(a);
				break;
			case SongCommand.SetTime:
				this.audio.currentTime = a;
				break;
			case SongCommand.MediaRate:
				this.audio.playbackRate = a;
				break;
			case SongCommand.Play:
				this.playMediaSession();
				break;
			case SongCommand.PlayIfPaused:
				if (this.audio.paused) this.playMediaSession();
				break;
			case SongCommand.Pause:
				this.pauseAudio();
				break;
			case SongCommand.Recovered:
				this.#recovered(a, b);
				break;
			case SongCommand.AwaitCopy:
				this.#awaitCopy();
				break;
			case SongCommand.Check:
				this.#check(a);
				break;
			case SongCommand.Session:
				if ('mediaSession' in navigator) {
					try {
						navigator.mediaSession.setPositionState({duration: this.duration, playbackRate: this.speed, position: a});
					} catch (e) {}
				}
				break;
			case SongCommand.Want:
				if (this.streamed) this.streamed.want(a);
				break;
		}
	}

	clear(): void {
		this.src = null;
		this.bytes = null;
		this.whole = false;
		this.media = null;
		this.streamed = null;
		this.buffer = null;
		this.copy = null;
		this.blobUrl = null;
		this.source = null;
		this.knownDuration = 0;
		this.playRequest = null;
		this.metadataAudioLoading = false;
	}

	// Re-picks the voice at once; while paused the new voice starts at the resume.
	setPitchCompensation(enabled: unknown, threshold: number): void {
		this.#observed().set_pitch_compensation(!!enabled, threshold);
		this.#run();
	}

	// Safari: vorbis.ts decodes whole files only.
	get canStream(): boolean {
		return !IS_SAFARI && supportsStreamedSong(this.context);
	}

	// `src`: a URL or a blob URL. `whole`: the copy decodes the whole file at once. `copyNow`: the copy downloads at the
	// element's metadata, not its first play (the map view's spectrum comes from the copy). Resolves once a voice can
	// start; rejects when nothing plays the song.
	load(src: string, {duration = 0, whole = false, bytes = null, copyNow = false}: LoadOptions = {}): Promise<boolean | void> {
		this.release();
		this.src = src;
		this.whole = whole;
		this.bytes = bytes;
		currentSongSrc = src;
		this.knownDuration = duration || 0;
		const serial = this.serial;
		const stale = () => serial !== this.serial;
		const copyOnly = () =>
			this.getCopy().then(ok => {
				if (stale()) return;
				if (!ok) throw new Error('The song could not be decoded');
				this.setSilence();
			});
		if (this.isSafariOgg(src)) return copyOnly();
		return this.getMediaSource(src).then(
			() => {
				if (stale()) return;
				const clock = this.#state();
				const mediaFirst = clock.media_first;
				const d = this.media!.audio.duration;
				if (!(d > 0 && d <= clock.copy_limit(mediaFirst))) return;
				// a URL's copy downloads once the element plays, not competing with its start
				const streaming = mediaFirst && !/^(blob|data):/.test(src) && !copyNow;
				const copy = (streaming ? whenPlaying(this.media!.audio) : Promise.resolve()).then(() => !stale() && this.getCopy());
				if (!mediaFirst) return copy;
			},
			error => {
				if (stale()) return;
				console.warn('The song does not play in an <audio> element: its decoded copy plays it', error);
				this.dropMedia();
				return copyOnly();
			},
		);
	}

	loadBytes(bytes: Uint8Array, {whole = false, duration = 0}: LoadOptions = {}): Promise<boolean | void> {
		const src = URL.createObjectURL(new Blob([bytes as Uint8Array<ArrayBuffer>], {type: audioMimeType(bytes)}));
		const ready = this.load(src, {duration, whole, bytes});
		this.blobUrl = src;
		return ready;
	}

	// The bytes are pushed as they arrive (a zip entry as it inflates): the copy plays until they are all in, then a blob
	// of them gets the element (from the next start).
	loadPushed(duration: number): StreamedSong {
		this.release();
		this.knownDuration = duration || 0;
		const serial = this.serial;
		const streamed = (this.streamed = new StreamedSong(this.context, null, duration));
		this.watchCopy(streamed, bytes => serial === this.serial && this.attachBytes(bytes));
		const ready = streamed.playable.then(
			() => true,
			error => {
				console.warn('The pushed song could not be decoded', error);
				return false;
			},
		);
		this.copy = {ready: ready.then(ok => (serial === this.serial && (this.#state().copy_ready = ok), ok))};
		return streamed;
	}

	attachBytes(bytes: Uint8Array): void {
		if (this.blobUrl) return;
		const src = (this.blobUrl = URL.createObjectURL(new Blob([bytes as Uint8Array<ArrayBuffer>], {type: audioMimeType(bytes)})));
		this.src = src;
		currentSongSrc = src;
		const serial = this.serial;
		this.getMediaSource(src).then(
			() => {
				if (serial !== this.serial || !this.media) return;
				// the copy plays on: the element follows it muted for the media session
				this.mediaGain.gain.value = this.isMediaSource() ? 1 : 0;
				if (this.playing) {
					this.audio.currentTime = this.currentTime();
					this.audio.playbackRate = this.#state().element_rate;
					this.playMediaSession();
				}
			},
			() => serial === this.serial && this.dropMedia(),
		);
	}

	noSong(): void {
		this.#release(true);
	}

	isSafariOgg(src: string | null): boolean {
		return IS_SAFARI && !isAacSong(src);
	}

	// the clock's: the element's 'seeked' of its seek (still seeking: an earlier seek's)
	#seeked = (event: Event): void => {
		if (event.target === this.audio && this.#clock) this.#clock.media_seeked(this.audio.seeking);
	};

	getMediaSource(src: string): Promise<void> {
		if (this.media && this.media.src === src) return this.media.ready;
		const audio = takePreloadedSong(src) || createSongElement(src);
		audio.addEventListener('playing', () => this.releaseRetiredAudio(), {once: true});
		audio.addEventListener('seeked', this.#seeked);
		const node = mediaNodes.get(audio) || this.context.createMediaElementSource(audio);
		mediaNodes.set(audio, node);
		node.connect(this.mediaGain);
		const media: Media = (this.media = {src, audio, node, loaded: false, ready: Promise.resolve()});
		// a play request of the element it replaces no longer counts
		if (this.audio !== audio) {
			this.playRequest = null;
			this.metadataAudioLoading = false;
		}
		this.audio = audio;
		media.ready = new Promise<void>((resolve, reject) => {
			const done = (error: unknown) => {
				audio.removeEventListener('loadedmetadata', onMeta);
				audio.removeEventListener('error', onError);
				if (error) return reject(error);
				media.loaded = true;
				resolve();
			};
			const onMeta = () => done(null);
			const onError = () => done(audio.error || new Error('The song element failed'));
			if (isFinite(audio.duration) && audio.duration > 0) return done(null);
			if (audio.error) return done(audio.error);
			audio.addEventListener('loadedmetadata', onMeta);
			audio.addEventListener('error', onError);
		});
		media.ready.catch(() => {});
		return media.ready;
	}

	// The element pauses and is recycled once the next song's element plays.
	dropMedia(): void {
		const media = this.media;
		if (!media) return;
		this.media = null;
		try {
			media.node.disconnect();
		} catch (e) {}
		media.audio.pause();
		this.releaseRetiredAudio();
		this.retiredAudio = media.audio;
		if (this.audio === media.audio) this.audio = this.silentAudio;
	}

	releaseRetiredAudio(): void {
		if (this.retiredAudio) {
			recycleSongElement(this.retiredAudio);
			this.retiredAudio = null;
		}
	}

	// The decoded copy, made once per song: resolves true once it can play.
	getCopy(): Promise<boolean> {
		if (this.copy) return this.copy.ready;
		const serial = this.serial;
		const src = this.src!;
		const decodeWhole = async () => {
			const bytes = this.bytes || new Uint8Array(await (await fetch(src)).arrayBuffer());
			const buffer = await decodeAudio(this.context, bytes);
			if (serial !== this.serial) return false;
			this.buffer = buffer;
			if (this.onSpectrum) {
				const mixer = buffer.sampleRate === MIXER_RATE;
				// channel 1 too, for AudioLink
				this.onSpectrum.set(buffer.getChannelData(0), buffer.sampleRate, mixer, buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : undefined);
				if (!mixer) this.mixerDecode(bytes, serial);
			}
			return true;
		};
		let ready: Promise<boolean>;
		if (this.canStream && !this.whole) {
			const d = this.media && isFinite(this.media.audio.duration) ? this.media.audio.duration : this.knownDuration;
			const streamed = (this.streamed = new StreamedSong(this.context, src, d));
			this.watchCopy(streamed);
			streamed.want(this.playPoint());
			ready = streamed.playable.then(
				() => true,
				error => {
					if (streamed.controller.signal.aborted || serial !== this.serial) return false;
					console.warn('Could not stream the song', error);
					streamed.release();
					if (this.streamed === streamed) this.streamed = null;
					return decodeWhole();
				},
			);
		} else {
			ready = decodeWhole();
		}
		ready = ready
			.catch(error => {
				console.warn('The song could not be decoded', error);
				return false;
			})
			.then(ok => {
				if (serial === this.serial) this.#state().copy_ready = ok;
				return ok && serial === this.serial;
			});
		this.copy = {ready};
		return ready;
	}

	watchCopy(streamed: StreamedSong, onBytes: ((bytes: Uint8Array) => void) | null = null): void {
		const serial = this.serial;
		streamed.onTrace = (step, at) => this.onTrace && serial === this.serial && this.onTrace(step, at);
		streamed.onChannel0 = (pcm, rate, from, complete) => {
			if (this.onSpectrum && this.serial === serial) this.onSpectrum.append(pcm, rate, from, !!complete);
		};
		streamed.onComplete = bytes => {
			if (onBytes) onBytes(bytes);
			this.mixerDecode(bytes, serial);
		};
	}

	// The spectrogram reads the song at the mixer rate: an OfflineAudioContext decodes (resamples) to its own rate.
	async mixerDecode(bytes: Uint8Array, serial: number): Promise<void> {
		const Offline = offlineContext();
		if (!Offline || !this.onSpectrum || IS_SAFARI) return;
		try {
			const decoded = await new Offline(1, 1, MIXER_RATE).decodeAudioData(bufferCopy(bytes));
			if (this.onSpectrum && this.serial === serial) this.onSpectrum.set(decoded.getChannelData(0), MIXER_RATE, true, decoded.numberOfChannels > 1 ? decoded.getChannelData(1) : undefined);
		} catch (e) {
			console.warn('mixer-rate decode failed: the playback decode stands in for the spectrogram', e);
		}
	}

	// A held page (?t=, ?bench: nothing plays) decodes the song for the spectrogram and AudioLink only. Resolves to its
	// length in seconds, 0 when it was not decoded.
	async decodeHeld(bytes: Uint8Array): Promise<number> {
		const serial = this.serial;
		const Offline = offlineContext();
		let decoded: AudioBuffer;
		try {
			if (Offline && !IS_SAFARI) {
				decoded = await new Offline(1, 1, MIXER_RATE).decodeAudioData(bufferCopy(bytes));
			} else {
				decoded = await decodeAudio(this.context, bytes);
			}
		} catch (e) {
			console.warn('The song could not be decoded', e);
			return 0;
		}
		if (!this.onSpectrum || serial !== this.serial) return 0;
		this.onSpectrum.set(decoded.getChannelData(0), decoded.sampleRate, decoded.sampleRate === MIXER_RATE, decoded.numberOfChannels > 1 ? decoded.getChannelData(1) : undefined);
		return decoded.duration;
	}

	// The media session plays a silent WAV of the song's length.
	setSilence(): void {
		if (this.silenceUrl) URL.revokeObjectURL(this.silenceUrl);
		this.audio = this.silentAudio;
		this.silenceUrl = this.silentAudio.src = createSilence(this.duration || 1);
	}

	release(): void {
		this.#release(false);
	}

	// `silent`: no song at all, the clock runs on performance.now. A clock not made yet is a released one.
	#release(silent: boolean): void {
		if (this.#clock || silent) {
			this.#observed().release(silent);
			this.#run();
		}
		this.audio.pause();
		if (this.streamed) this.streamed.release();
		this.dropMedia();
		if (this.blobUrl) URL.revokeObjectURL(this.blobUrl);
		this.silentAudio.pause();
		this.audio = this.silentAudio;
		currentSongSrc = null;
		this.serial++;
		if (this.onSpectrum) this.onSpectrum.set(new Float32Array(0), 0, false);
		this.clear();
		const gain = this.gain.gain;
		gain.cancelScheduledValues(0);
		gain.value = this.volume;
	}

	isMediaSource(): boolean {
		return !!this.media && !!this.source && this.source === this.media.node;
	}

	// A copy voice: the streamed copy's, else the decoded buffer's.
	#copyVoice(): CopyNode | null {
		let voice: CopyNode | null = null;
		if (this.streamed && this.streamed.node) {
			voice = this.streamed.createSource();
		} else if (this.buffer) {
			voice = this.context.createBufferSource();
			voice.buffer = this.buffer;
		}
		if (voice && this.media) this.mediaGain.gain.value = 0;
		return voice;
	}

	// The copy is wanted but not decoded: once it is, the clock may switch to it (while paused from the resume).
	#awaitCopy(): void {
		const serial = this.serial;
		this.getCopy().then(() => {
			if (serial !== this.serial) return;
			this.#observed().copy_settled();
			this.#run();
		});
	}

	stopVoice(source: Voice | null): void {
		if (!source || (this.media && source === this.media.node)) return;
		const voice = source as CopyNode;
		try {
			voice.stop();
		} catch (e) {}
		try {
			voice.disconnect();
		} catch (e) {}
	}

	startVoice(source: CopyNode, when: number, offset: number, rate: number): void {
		source.connect(this.gain);
		source.playbackRate.value = rate;
		try {
			source.start(when, offset);
		} catch (e) {
			console.log(e);
		}
	}

	// Where the copy decodes first.
	playPoint(): number {
		const t = this.#observed().play_point();
		this.#run();
		return t;
	}

	start(time: number): void {
		this.#observed().start(time);
		this.#run();
	}

	// Chrome can land Ogg seeks up to a second early in parts of the file it already played, while currentTime reports
	// the target. Reloading the element first makes the seek exact.
	seekAudio(time: number): void {
		if (this.isMediaSource() && this.audio.src && this.audio.played.length && !isAacSong(this.audio.src)) {
			this.playRequest = null;
			this.metadataAudioLoading = false;
			this.audio.load();
		}
		this.audio.currentTime = time;
	}

	// The element was far from the song without a seek of ours: it is sent there.
	#recovered(position: number, expected: number): void {
		const audio = this.audio;
		this.mediaRecoveries.push({at: Math.round(performance.now()), element: +position.toFixed(3), clock: +expected.toFixed(3), readyState: audio.readyState, paused: audio.paused, ended: audio.ended, seeking: audio.seeking});
		if (this.mediaRecoveries.length > 20) this.mediaRecoveries.shift();
		console.warn(`The song's element is at ${position.toFixed(2)} s where the song is at ${expected.toFixed(2)} s: it is sent there`);
	}

	playMediaSession(): void {
		if (this.metadataAudioLoading) return;
		// no src yet (a pushed song): play() would never settle, the copy's voice is what starts
		if (!this.audio.getAttribute('src')) {
			if (this.playing && this.source && this.onAudioStart) this.onAudioStart();
			return;
		}
		try {
			const playRequest = (this.playRequest = this.audio.play());
			playRequest
				.then(() => {
					if (this.playRequest !== playRequest) return;
					this.playRequest = null;
					this.metadataAudioLoading = false;
					if (this.#clock) this.#clock.hold_media_sync(performance.now() / 1000);
					if (this.onAudioStart) this.onAudioStart();
				})
				.catch(() => {
					if (this.playRequest !== playRequest) return;
					this.playRequest = null;
					this.metadataAudioLoading = false;
				});
			this.metadataAudioLoading = true;
		} catch (e) {
			console.log(e);
		}
	}

	pauseAudio(): void {
		if (this.playRequest) {
			const audio = this.audio;
			this.playRequest
				.then(() => {
					if (!this.playing) audio.pause();
				})
				.catch(() => {});
		} else {
			this.audio.pause();
		}
	}

	resumeStoppedAudio(): void {
		if (this.playing && this.source && this.audio.paused && !this.audio.ended) {
			this.playMediaSession();
		}
	}

	// The context suspends (the song time stops with it) and the element pauses.
	pause(): void {
		this.#observed().pause();
		this.#run();
	}

	// A seek or a voice change made while paused starts the voice there.
	resume(): void {
		this.#observed().resume();
		this.#run();
	}

	seek(time: number): void {
		this.#observed().seek(time);
		this.#run();
	}

	resumeContext(): Promise<void> {
		this.#contextResumed = Promise.resolve();
		this.#observed().resume_context();
		this.#run();
		return this.#contextResumed;
	}

	// The first gesture: iOS keeps an interrupted context until it is suspended and resumed.
	unlock(): void {
		this.#observed().unlock();
		this.#run();
	}

	setSpeed(rate: number): void {
		this.#observed().set_speed(rate);
		this.#run();
	}

	// Back at a whole rate, an AudioBufferSourceNode keeps the fractional read position the other rate left and Chrome
	// interpolates every sample: a new voice takes over at `when` (Chrome and Firefox round a start offset to a whole
	// sample). The streamed copy's worklet rounds by itself.
	renewBufferVoice(when: number, offset: number, rate: number): void {
		const old = this.source as AudioBufferSourceNode;
		const voice = this.context.createBufferSource();
		voice.buffer = old.buffer;
		old.playbackRate.value = rate;
		try {
			old.stop(when);
		} catch (e) {}
		old.onended = () => {
			try {
				old.disconnect();
			} catch (e) {}
		};
		this.source = voice;
		this.startVoice(voice, when, offset, rate);
	}

	setVolume(v: number): void {
		this.volume = v;
		const gain = this.gain.gain;
		gain.cancelScheduledValues(0);
		gain.value = v;
	}

	// The song time now, without the sound delay.
	currentTime(): number {
		const t = this.#observed().current_time();
		this.#run();
		return t;
	}

	// The context time at which the music reaches song time `t` as the clock runs now (the hit sounds start there); null
	// while the clock is held or not on the context.
	contextTimeAt(t: number): number | null {
		if (!this.#clock) return null;
		return this.#observed().context_time_at(t) ?? null;
	}

	// A check of the element's lead: a capture of what Web Audio receives from it, located in the copy.
	#check(length: number): void {
		const audio = this.audio;
		const clock = this.#clock!;
		this.#measure(clock, length).then(
			() => clock.check_finished(this.audio === audio, performance.now() / 1000),
			error => {
				console.error(error);
				clock.check_dropped();
			},
		);
	}

	async #measure(clock: SongClock, length: number): Promise<void> {
		const capture = await this.captureMedia(length);
		const span = clock.check_window(capture ? capture.time : undefined, this.context.sampleRate);
		if (!capture || !span) return;
		const reference = await this.readSong(span[0], span[1]);
		if (!reference) return clock.check_located(undefined, 0);
		const {lag, match} = locate(reference, capture.samples);
		clock.check_located(lag, match);
	}

	captureMedia(length: number): ReturnType<MediaCapture['capture']> {
		if (!this.mediaCapture) {
			this.mediaCapture = new MediaCapture(this.context, this.mediaGain);
		}
		return this.mediaCapture.capture(length);
	}

	// `length` mono samples of the copy from sample `start` (null until decoded there).
	readSong(start: number, length: number): Promise<Float32Array | null> {
		if (this.streamed) {
			return this.streamed.read(start, length);
		}
		const buffer = this.buffer;
		if (!buffer || start + length > buffer.length) {
			return Promise.resolve(null);
		}
		const left = buffer.getChannelData(0);
		const right = buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : left;
		const samples = new Float32Array(length);
		for (let i = 0; i < length; i++) {
			samples[i] = (left[start + i] + right[start + i]) / 2;
		}
		return Promise.resolve(samples);
	}

	get duration(): number {
		const source = this.source as CopyNode | null;
		if (source && !this.isMediaSource() && source.buffer) return source.buffer.duration;
		if (this.media && isFinite(this.media.audio.duration) && this.media.audio.duration > 0) return this.media.audio.duration;
		if (this.buffer) return this.buffer.duration;
		if (this.streamed) return Math.max(this.knownDuration, this.streamed.duration);
		return this.knownDuration;
	}

	get loadedSeconds(): number {
		if (this.buffer) return this.buffer.duration;
		if (this.streamed) return this.streamed.complete ? this.duration : this.streamed.loadedFrames / this.context.sampleRate;
		return 0;
	}

	// The copy is (or will be) the voice and still decoding: the song plays only as far as it has.
	get copyLimited(): boolean {
		if (!this.streamed || this.streamed.complete) return false;
		return this.source ? !this.isMediaSource() : !(this.media && this.media.loaded);
	}

	get stalled(): boolean {
		const voice = this.source as Partial<CopyVoice> | null;
		return !!(voice && voice.stalledAt != null);
	}
}
