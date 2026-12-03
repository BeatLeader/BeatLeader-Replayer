// The song clock and its voices on the page's AudioContext. The song's <audio> element (through Web Audio; the browser
// keeps the pitch) plays from the pitch compensation threshold up; the decoded copy below it, with pitch compensation
// off and on Safari (see wantsBufferSource). While the copy plays, the element plays on muted for the media session.
// The clock follows the context, slewed toward the element's position plus its measured lead.

import {StreamedSong, supportsStreamedSong} from './streamed-song.js';
import {MediaCapture, locate} from './media-capture.js';

const UA = navigator.userAgent.toLowerCase();
export const IS_SAFARI = UA.indexOf('safari') !== -1 && UA.indexOf('chrome') === -1;
export const IS_FIREFOX = UA.indexOf('firefox') > -1;

export const BASE_VOLUME = 0.35;
// FMOD's mixer rate (AudioManager m_SampleRate): the game's GetSpectrumData reads the song at it.
const MIXER_RATE = 44100;

const MEDIA_SEEKED_LAG = IS_SAFARI ? 0.25 : 0;
const MEDIA_START_LAG = IS_SAFARI ? 0.3 : 0;
const MEDIA_SEEK_TIMEOUT = 3;
const MEDIA_RESUME_RETRY = 1;
// First guess of how far ahead of currentTime Web Audio receives the element's audio, until checkMedia measures it.
const MEDIA_LEAD = IS_SAFARI ? 0.095 : IS_FIREFOX ? 0.02 : 0;
const MEDIA_SYNC_SETTLE = IS_SAFARI ? 1 : 0.3; // s, <audio> position is unreliable this long after a (re)start or rate change
const MEDIA_SYNC_WINDOW = 0.5; // s of song time to average over, Firefox moves <audio> currentTime in ~40 ms steps
const MEDIA_SYNC_TOLERANCE = 0.005;
const MEDIA_SYNC_SLEW = 0.25; // max share of song progress used to absorb a correction
const MEDIA_CHECK_DELAY = 0.4;
const MEDIA_CHECK_INTERVAL = 2;
const MEDIA_CHECK_RANGE = 0.5;
const MEDIA_CAPTURE = 8192;
const MEDIA_MATCH = 0.85;
const MEDIA_SAMPLES = 5;
const MEDIA_MAX_STALL = 0.06;
const MAX_CLOCK_LEAD = 0.1;
const BUFFER_START_AHEAD = 0.04;
// A seek has landed once its 'seeked' came or (outside Safari) once the element stopped seeking this close to its target.
const MEDIA_SEEK_RANGE = 0.25;
// The element's position is the song's only within this of the clock; further away, without a seek of ours, the
// element is sent where the song is (recoverMedia).
const MEDIA_TRUST_RANGE = 1;

const AAC_SONG = 'song-aac';
const MAX_SPARE_DECODE = 600;
// longer songs play from the element only (no copy)
const MAX_COPY_DURATION = 1800;
const MAX_PRELOADED_SONGS = 3;
const SPARE_ELEMENTS = MAX_PRELOADED_SONGS + 2;

// elements played once in a user gesture: iOS lets them play later without one
const spareElements = [];
const unlockedElements = new WeakSet();
const mediaNodes = new WeakMap();
const preloadedSongs = new Map();
let hadGesture = false;
let currentSongSrc = null;

export function isAacSong(src) {
	return typeof src === 'string' && src.endsWith('/' + AAC_SONG);
}

function unlockSpareElements() {
	while (spareElements.length < SPARE_ELEMENTS) {
		const audio = document.createElement('audio');
		audio.play().catch(() => {});
		audio.pause();
		unlockedElements.add(audio);
		spareElements.push(audio);
	}
}

function createSongElement(src) {
	const audio = spareElements.pop() || document.createElement('audio');
	audio.crossOrigin = 'anonymous';
	audio.preload = 'metadata';
	audio.setAttribute('src', src);
	return audio;
}

function recycleSongElement(audio) {
	audio.removeAttribute('src');
	audio.load();
	if (unlockedElements.has(audio) && spareElements.length < SPARE_ELEMENTS) {
		spareElements.push(audio);
	}
}

function whenPlaying(audio) {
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
		true
	)
);

// An element loads the song's metadata ahead, kept for the load that plays it.
export function preloadSong(src) {
	if ((hadGesture && !spareElements.length) || preloadedSongs.has(src) || src === currentSongSrc) {
		return;
	}
	preloadedSongs.set(src, createSongElement(src));
	if (preloadedSongs.size > MAX_PRELOADED_SONGS) {
		const [oldest, audio] = preloadedSongs.entries().next().value;
		preloadedSongs.delete(oldest);
		recycleSongElement(audio);
	}
}

function takePreloadedSong(src) {
	const audio = preloadedSongs.get(src);
	preloadedSongs.delete(src);
	if (audio && hadGesture && !unlockedElements.has(audio) && spareElements.length) {
		recycleSongElement(audio);
		return null;
	}
	return audio;
}

// A silent 8 kHz 8-bit WAV: the media session's element when the song has none.
function createSilence(seconds = 1) {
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

function isOggBytes(bytes) {
	return bytes.length >= 4 && bytes[0] === 0x4f && bytes[1] === 0x67 && bytes[2] === 0x67 && bytes[3] === 0x53;
}

// From the magic bytes (Beat Saber's .egg is Ogg Vorbis).
function audioMimeType(bytes) {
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

// Safari can't decode Ogg Vorbis: oggdec.js does. Its instance is a thenable, so only its function is resolved.
let oggdec = null;
function loadOggdec() {
	if (!oggdec) {
		oggdec = new Promise((resolve, reject) => {
			const script = document.createElement('script');
			script.src = new URL('./oggdec.js', import.meta.url).href;
			script.onload = () => {
				const instance = window.Module();
				resolve({decodeOggData: instance.decodeOggData});
			};
			script.onerror = () => reject(new Error('oggdec.js did not load'));
			document.head.appendChild(script);
		});
	}
	return oggdec;
}

// decodeAudioData detaches the buffer it is given
function bufferCopy(bytes) {
	return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
}

export async function decodeAudio(context, bytes) {
	const copy = bufferCopy(bytes);
	if (IS_SAFARI && isOggBytes(bytes)) {
		const {decodeOggData} = await loadOggdec();
		return decodeOggData(copy);
	}
	return context.decodeAudioData(copy);
}

function learn(samples, value) {
	samples.push(value);
	if (samples.length > MEDIA_SAMPLES) samples.shift();
	const sorted = [...samples].sort((a, b) => a - b);
	return sorted[sorted.length >> 1];
}

// The clock holds at the seek's target (Safari: minus its seek lag) until the element has landed there, at most
// MEDIA_SEEK_TIMEOUT: until then the element reports its old position or a seek the browser has not applied yet.
function holdSeek(song, time) {
	if (MEDIA_SEEKED_LAG) song.seekHeld = true;
	const audio = song.audio;
	const seek = (song.mediaSeek = {target: time, position: time - song.seekLag, until: performance.now() / 1000 + MEDIA_SEEK_TIMEOUT, landed: false});
	// a 'seeked' while still seeking is an earlier seek's
	const seeked = () => {
		if (song.mediaSeek === seek && audio.seeking) return;
		seek.landed = true;
		audio.removeEventListener('seeked', seeked);
	};
	audio.addEventListener('seeked', seeked);
}

function clockAt(rows, t, column) {
	let i = 0;
	while (i < rows.length - 2 && rows[i + 1][0] < t) i++;
	const [a, b] = [rows[i], rows[i + 1]];
	if (b[0] - a[0] > MEDIA_MAX_STALL || t < a[0] - MEDIA_MAX_STALL || t > b[0] + MEDIA_MAX_STALL) return null;
	return a[column] + ((t - a[0]) / (b[0] - a[0])) * (b[column] - a[column]);
}

export class Song {
	constructor(context) {
		this.context = context;
		this.gain = context.createGain();
		this.gain.connect(context.destination);
		this.volume = BASE_VOLUME;
		this.gain.gain.value = BASE_VOLUME;
		// the element's gain: 1 while it is the voice, else 0
		this.mediaGain = context.createGain();
		this.mediaGain.connect(this.gain);
		// the media session's element when the song has none (Firefox misbehaves at volume 0)
		this.silentAudio = this.audio = document.createElement('audio');
		this.silentAudio.volume = IS_FIREFOX ? 0.0001 : 0;
		this.speed = 1;
		this.pitch = {enabled: true, threshold: 0.1};
		this.mediaLead = MEDIA_LEAD;
		this.leadSamples = [MEDIA_LEAD];
		this.seekLag = MEDIA_SEEKED_LAG;
		this.seekLagSamples = [MEDIA_SEEKED_LAG];
		this.firefoxZeroed = false;
		this.suspended = false;
		// Channel 0 (and 1) for the spectrogram: {append(pcm, rate, from, complete), set(pcm, rate, atMixerRate, channel1)}.
		// The playback decode stands in while the copy streams; the whole file decoded at the mixer rate replaces it.
		this.onSpectrum = null;
		this.onTrace = null;
		this.onAudioStart = null;
		// bumped per song: async work of a released song is dropped
		this.serial = 0;
		// diagnostics: the last lead measurements and element recoveries
		this.checks = [];
		this.mediaRecoveries = [];
		this.retiredAudio = null;
		this.silenceUrl = null;
		this.clear();
		// an element the browser stopped plays again on the next gesture or context state change
		const resume = () => this.resumeStoppedAudio();
		['click', 'touchend', 'keydown'].forEach(type => document.addEventListener(type, resume, true));
		context.addEventListener('statechange', resume);
	}

	clear() {
		this.src = null;
		this.bytes = null;
		this.whole = false;
		this.media = null;
		this.streamed = null;
		this.buffer = null;
		this.copy = null;
		this.copyReady = false;
		this.awaitedCopy = null;
		this.blobUrl = null;
		this.source = null;
		this.playing = false;
		this.silent = false;
		this.silentStart = 0;
		this.heldTime = 0;
		this.pendingSeek = null;
		this.knownDuration = 0;
		this.songStartTime = undefined;
		this.lastCurrentTime = null;
		this.lastContextTime = null;
		this.lastFrameNow = null;
		this.playRequest = null;
		this.metadataAudioLoading = false;
		this.mediaSeek = null;
		this.seekHeld = false;
		this.resumeRetryAt = 0;
		this.mediaClock = null;
		this.resetMediaSync();
	}

	// Re-picks the voice at once; while paused the new voice starts at the resume (setSpeed's pendingSeek).
	setPitchCompensation(enabled, threshold) {
		this.pitch = {enabled: !!enabled, threshold: isFinite(threshold) && threshold > 0 ? threshold : 0.1};
		this.setSpeed(this.speed);
	}

	// Safari: oggdec decodes whole files only.
	get canStream() {
		return !IS_SAFARI && supportsStreamedSong(this.context);
	}

	// `src`: a URL or a blob URL. `whole`: the copy decodes the whole file at once. `copyNow`: the copy downloads at the
	// element's metadata, not its first play (the map view's spectrum comes from the copy). Resolves once a voice can
	// start; rejects when nothing plays the song.
	load(src, {duration = 0, whole = false, bytes = null, copyNow = false} = {}) {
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
				const mediaFirst = this.pitch.enabled && this.speed >= this.pitch.threshold;
				const d = this.media.audio.duration;
				if (!(d > 0 && d <= (mediaFirst && IS_SAFARI ? MAX_SPARE_DECODE : MAX_COPY_DURATION))) return;
				// a URL's copy downloads once the element plays, not competing with its start
				const streaming = mediaFirst && !/^(blob|data):/.test(src) && !copyNow;
				const copy = (streaming ? whenPlaying(this.media.audio) : Promise.resolve()).then(() => !stale() && this.getCopy());
				if (!mediaFirst) return copy;
			},
			error => {
				if (stale()) return;
				console.warn('The song does not play in an <audio> element: its decoded copy plays it', error);
				this.dropMedia();
				return copyOnly();
			}
		);
	}

	loadBytes(bytes, {whole = false, duration = 0} = {}) {
		const src = URL.createObjectURL(new Blob([bytes], {type: audioMimeType(bytes)}));
		const ready = this.load(src, {duration, whole, bytes});
		this.blobUrl = src;
		return ready;
	}

	// The bytes are pushed as they arrive (a zip entry as it inflates): the copy plays until they are all in, then a blob
	// of them gets the element (from the next start).
	loadPushed(duration) {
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
			}
		);
		this.copy = {ready: ready.then(ok => (serial === this.serial && (this.copyReady = ok), ok))};
		return streamed;
	}

	attachBytes(bytes) {
		if (this.blobUrl) return;
		const src = (this.blobUrl = URL.createObjectURL(new Blob([bytes], {type: audioMimeType(bytes)})));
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
					this.audio.playbackRate = Math.max(this.speed, this.pitch.threshold);
					this.playMediaSession();
				}
			},
			() => serial === this.serial && this.dropMedia()
		);
	}

	noSong() {
		this.release();
		this.silent = true;
	}

	isSafariOgg(src) {
		return IS_SAFARI && !isAacSong(src);
	}

	getMediaSource(src) {
		if (this.media && this.media.src === src) return this.media.ready;
		const audio = takePreloadedSong(src) || createSongElement(src);
		audio.addEventListener('playing', () => this.releaseRetiredAudio(), {once: true});
		const node = mediaNodes.get(audio) || this.context.createMediaElementSource(audio);
		mediaNodes.set(audio, node);
		node.connect(this.mediaGain);
		const media = (this.media = {src, audio, node, loaded: false});
		// a play request of the element it replaces no longer counts
		if (this.audio !== audio) {
			this.playRequest = null;
			this.metadataAudioLoading = false;
		}
		this.audio = audio;
		media.ready = new Promise((resolve, reject) => {
			const done = error => {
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
	dropMedia() {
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

	releaseRetiredAudio() {
		if (this.retiredAudio) {
			recycleSongElement(this.retiredAudio);
			this.retiredAudio = null;
		}
	}

	// The decoded copy, made once per song: resolves true once it can play.
	getCopy() {
		if (this.copy) return this.copy.ready;
		const serial = this.serial;
		const src = this.src;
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
		let ready;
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
				}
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
				if (serial === this.serial) this.copyReady = ok;
				return ok && serial === this.serial;
			});
		this.copy = {ready};
		return ready;
	}

	watchCopy(streamed, onBytes = null) {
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
	async mixerDecode(bytes, serial) {
		const Offline = window.OfflineAudioContext || window.webkitOfflineAudioContext;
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
	async decodeHeld(bytes) {
		const serial = this.serial;
		const Offline = window.OfflineAudioContext || window.webkitOfflineAudioContext;
		let decoded;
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
	setSilence() {
		if (this.silenceUrl) URL.revokeObjectURL(this.silenceUrl);
		this.audio = this.silentAudio;
		this.silenceUrl = this.silentAudio.src = createSilence(this.duration || 1);
	}

	release() {
		const wasSuspended = this.suspended;
		if (this.source && !this.isMediaSource()) {
			try {
				this.source.stop();
			} catch (e) {}
			try {
				this.source.disconnect();
			} catch (e) {}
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
		// the next song starts on a running context
		if (wasSuspended) this.resumeContext();
	}

	isMediaSource() {
		return !!this.media && !!this.source && this.source === this.media.node;
	}

	isBufferSource() {
		return this.isSafariOgg(this.src) || !this.pitch.enabled;
	}

	// Safari's <audio> ignores playbackRate once routed through WebAudio, so other speeds play the decoded copy there.
	wantsBufferSource() {
		const duration = this.duration;
		const isBufferSource = this.isBufferSource();
		const canUseBuffer = duration > 0 ? duration <= (isBufferSource || !IS_SAFARI ? MAX_COPY_DURATION : MAX_SPARE_DECODE) : true;
		const speed = this.speed;
		// Back at 1x Safari stays on the copy until the next seek (start() drops the voice first): switching to <audio>
		// would hold song time back by seekLag.
		const safariCopy = IS_SAFARI && (speed !== 1 || (!!this.source && !this.isMediaSource()));
		return canUseBuffer && (isBufferSource || speed < this.pitch.threshold || safariCopy);
	}

	activateSource() {
		const wants = this.wantsBufferSource();
		const buffer = wants && this.activateBufferSource();
		if (buffer) {
			return buffer;
		}
		if (wants && this.awaitedCopy !== this.serial) {
			this.switchToCopyWhenDecoded();
		}
		const media = this.activateMediaSource();
		if (media) {
			return media;
		}
		// no element (a pushed song before its bytes are in, a failed element): the copy
		return this.activateBufferSource();
	}

	// activateSource's pick without its side effects: true = the element
	picksMedia() {
		if (this.wantsBufferSource() && this.copyReady) return false;
		return !!(this.media && this.media.loaded);
	}

	activateBufferSource() {
		// a copy voice that plays stays
		if (this.source && !this.isMediaSource()) return this.source;
		let voice = null;
		if (this.copyReady && this.streamed && this.streamed.node) {
			voice = this.streamed.createSource();
		} else if (this.copyReady && this.buffer) {
			voice = this.context.createBufferSource();
			voice.buffer = this.buffer;
		}
		if (voice && this.media) this.mediaGain.gain.value = 0;
		return voice;
	}

	activateMediaSource() {
		if (!this.media || !this.media.loaded) return null;
		this.mediaGain.gain.value = 1;
		return this.media.node;
	}

	switchToCopyWhenDecoded() {
		const serial = (this.awaitedCopy = this.serial);
		this.getCopy().then(() => {
			if (this.awaitedCopy === serial) this.awaitedCopy = null;
			const stillWanted = serial === this.serial && this.isMediaSource() && this.wantsBufferSource();
			if (!stillWanted || !this.copyReady) return;
			if (this.playing) this.setSpeed(this.speed);
			// decoded while paused: the resume starts it at the held time
			else if (this.pendingSeek === null) this.pendingSeek = this.currentTime();
		});
	}

	stopVoice(source) {
		if (!source || (this.media && source === this.media.node)) return;
		try {
			source.stop();
		} catch (e) {}
		try {
			source.disconnect();
		} catch (e) {}
	}

	startVoice(source, when, offset) {
		source.connect(this.gain);
		source.playbackRate.value = this.speed;
		try {
			source.start(when, offset);
		} catch (e) {
			console.log(e);
		}
	}

	// where the copy decodes first
	playPoint() {
		if (this.pendingSeek !== null) return this.pendingSeek;
		return this.songStartTime !== undefined ? this.currentTime() : this.heldTime;
	}

	start(time) {
		this.stopVoice(this.source);
		this.source = null;
		this.pauseAudio();
		if (this.suspended) this.resumeContext();
		else if (this.context.state !== 'running' && !this.firefoxZeroed) this.context.resume().catch(() => {});
		this.playing = true;
		this.pendingSeek = null;
		this.source = this.silent ? null : this.activateSource();
		if (!this.source) {
			// no song or nothing decoded yet: the clock runs on performance.now
			this.silentStart = performance.now() / 1000 - time / Math.max(this.speed, 0.01);
			this.heldTime = time;
			this.songStartTime = undefined;
			return;
		}
		const media = this.isMediaSource();
		const startAt = this.context.currentTime + (media ? 0 : BUFFER_START_AHEAD);
		this.songStartTime = (startAt * this.speed - time) / (this.speed > 0.01 ? this.speed : 0.01);
		if (!media) this.startVoice(this.source, startAt, time);
		// held before seekAudio: a clock read in between must not take the element's old position
		else holdSeek(this, time);

		this.lastCurrentTime = this.speed > 0.01 ? 0 : time;
		this.lastContextTime = null;
		this.lastFrameNow = null;
		this.mediaSync.pending = 0;
		this.holdMediaSync();

		this.seekAudio(time);
		this.audio.playbackRate = Math.max(this.speed, this.pitch.threshold);

		if (this.speed > 0 && 'mediaSession' in navigator) {
			try {
				navigator.mediaSession.setPositionState({duration: this.duration, playbackRate: this.speed, position: time});
			} catch (e) {}
		}

		this.playMediaSession();
		if (this.streamed) this.streamed.want(time);
	}

	// Chrome can land Ogg seeks up to a second early in parts of the file it already played, while currentTime reports
	// the target. Reloading the element first makes the seek exact.
	seekAudio(time) {
		if (this.isMediaSource() && this.audio.src && this.audio.played.length && !isAacSong(this.audio.src)) {
			this.playRequest = null;
			this.metadataAudioLoading = false;
			this.audio.load();
		}
		this.holdUntilSeeked(time);
		this.audio.currentTime = time;
	}

	holdUntilSeeked(time) {
		if (this.isMediaSource()) holdSeek(this, time);
	}

	seekLanded(seek) {
		if (seek.landed || MEDIA_SEEKED_LAG) return seek.landed;
		const audio = this.audio;
		return !audio.seeking && Math.abs(audio.currentTime - seek.target) <= MEDIA_SEEK_RANGE;
	}

	// The element is at `position`, far from the clock's `expected`, without a seek of ours: it is sent where the song is
	// (the clock holds until it lands; clock reads meanwhile do not recover again).
	recoverMedia(position, expected) {
		if (this.recovering) return;
		const audio = this.audio;
		this.mediaRecoveries.push({at: Math.round(performance.now()), element: +position.toFixed(3), clock: +expected.toFixed(3), readyState: audio.readyState, paused: audio.paused, ended: audio.ended, seeking: audio.seeking});
		if (this.mediaRecoveries.length > 20) this.mediaRecoveries.shift();
		console.warn(`The song's element is at ${position.toFixed(2)} s where the song is at ${expected.toFixed(2)} s: it is sent there`);
		this.recovering = true;
		try {
			this.seekAudio(Math.max(0, expected));
			// an ended element, or one the Ogg reload stopped, plays again
			if (this.playing && this.audio.paused) this.playMediaSession();
		} finally {
			this.recovering = false;
		}
	}

	playMediaSession() {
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
					this.holdMediaSync();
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

	pauseAudio() {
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

	resumeStoppedAudio() {
		if (this.playing && this.source && this.audio.paused && !this.audio.ended) {
			this.playMediaSession();
		}
	}

	// The context suspends (the song time stops with it) and the element pauses.
	pause() {
		if (!this.playing) return;
		if (!this.source) {
			this.heldTime = this.currentTime();
			this.playing = false;
			return;
		}
		this.suspendContext();
		this.pauseAudio();
		this.playing = false;
	}

	// A seek or a voice change made while paused starts the voice there.
	resume() {
		if (this.playing) return;
		if (this.pendingSeek !== null || !this.source) {
			this.start(this.pendingSeek !== null ? this.pendingSeek : this.heldTime);
			return;
		}
		this.resumeContext();
		this.playing = true;
		this.playMediaSession();
	}

	seek(time) {
		time = Math.max(0, time);
		if (this.playing) {
			this.start(time);
		} else {
			this.pendingSeek = time;
			this.heldTime = time;
		}
	}

	suspendContext() {
		this.suspended = true;
		this.context.suspend().catch(() => {});
	}

	resumeContext() {
		this.suspended = false;
		if (!this.firefoxZeroed) return this.context.resume().catch(() => {});
		return Promise.resolve();
	}

	// Firefox does not like zero rates: the context suspends at speed 0.
	zeroFirefox() {
		this.firefoxZeroed = true;
		this.suspendContext();
	}

	unzeroFirefox(startPlaying) {
		this.firefoxZeroed = false;
		this.suspended = false;
		if (startPlaying) this.resumeContext();
	}

	// The first gesture: iOS keeps an interrupted context until it is suspended and resumed.
	unlock() {
		if (this.suspended || this.firefoxZeroed) return;
		this.context.suspend().catch(() => {});
		this.context.resume().catch(() => {});
	}

	setSpeed(rate) {
		if (IS_FIREFOX) {
			if (rate == 0) this.zeroFirefox();
			else if (this.firefoxZeroed) this.unzeroFirefox(this.playing);
		}
		if (!this.playing) {
			// a change of voice starts the new one at the resume (a copy not decoded yet is awaited, as in activateSource)
			const t = this.currentTime();
			const previousRate = this.speed;
			this.speed = rate;
			if (this.source) {
				if (this.picksMedia() !== this.isMediaSource()) {
					if (this.pendingSeek === null) this.pendingSeek = t;
				} else if (!this.isMediaSource()) {
					this.source.playbackRate.value = rate;
					// back at a whole rate: a new voice from the resume (renewBufferVoice)
					if (this.source instanceof AudioBufferSourceNode && Number.isInteger(rate) && !Number.isInteger(previousRate) && this.pendingSeek === null) this.pendingSeek = t;
				} else if (this.wantsBufferSource() && !this.copyReady && this.awaitedCopy !== this.serial) {
					this.switchToCopyWhenDecoded();
				}
				this.audio.playbackRate = Math.max(rate, this.pitch.threshold);
				this.holdMediaSync();
			}
			return;
		}
		if (!this.source) {
			const t = this.currentTime();
			this.speed = rate;
			this.silentStart = performance.now() / 1000 - t / Math.max(rate, 0.01);
			return;
		}
		// brings the clock state to now
		this.currentTime();
		this.setPlaybackRate(rate);
	}

	setPlaybackRate(rate) {
		const rateChanged = rate !== this.speed;
		const previousRate = this.speed;
		const now = this.context.currentTime;
		if (this.lastContextTime && now > this.lastContextTime) {
			this.lastCurrentTime += (now - this.lastContextTime) * this.speed;
			this.lastContextTime = now;
			this.lastFrameNow = performance.now() / 1000;
		}
		this.speed = rate;

		const newSource = this.activateSource();

		if (newSource && newSource !== this.source) {
			this.stopVoice(this.source);
			this.source = newSource;
			const media = this.isMediaSource();
			const startAt = now + (media ? 0 : BUFFER_START_AHEAD);
			const position = Math.max(0, (this.lastCurrentTime || 0) + (startAt - now) * rate);
			if (!media) this.startVoice(this.source, startAt, position);
			if (this.lastCurrentTime !== undefined) {
				this.holdUntilSeeked(position);
				this.audio.currentTime = position;
			}
			this.resetMediaSync();
		} else if (rateChanged) {
			this.holdMediaSync();
			if (this.source instanceof AudioBufferSourceNode && Number.isInteger(rate) && !Number.isInteger(previousRate)) {
				this.renewBufferVoice(now, rate);
			}
		}

		if (this.source && !this.isMediaSource()) this.source.playbackRate.value = rate;
		this.audio.playbackRate = Math.max(rate, this.pitch.threshold);
	}

	// Back at a whole rate, an AudioBufferSourceNode keeps the fractional read position the other rate left and Chrome
	// interpolates every sample: a low-pass until the next seek. A new voice takes over at BUFFER_START_AHEAD (Chrome
	// and Firefox round a start offset to a whole sample). The streamed copy's worklet rounds by itself.
	renewBufferVoice(now, rate) {
		const old = this.source;
		const startAt = now + BUFFER_START_AHEAD;
		const position = Math.max(0, (this.lastCurrentTime || 0) + (startAt - now) * rate);
		const voice = this.context.createBufferSource();
		voice.buffer = old.buffer;
		old.playbackRate.value = rate;
		try {
			old.stop(startAt);
		} catch (e) {}
		old.onended = () => {
			try {
				old.disconnect();
			} catch (e) {}
		};
		this.source = voice;
		this.startVoice(voice, startAt, position);
	}

	setVolume(v) {
		this.volume = v;
		const gain = this.gain.gain;
		gain.cancelScheduledValues(0);
		gain.value = v;
	}

	// The song time now, without the sound delay.
	currentTime() {
		if (!this.playing && this.pendingSeek !== null) return this.pendingSeek;
		if (!this.source) {
			if (!this.playing) return this.heldTime;
			return Math.max(0, (performance.now() / 1000 - this.silentStart) * this.speed);
		}
		if (this.songStartTime === undefined) return this.heldTime;

		let lastCurrentTime = this.lastCurrentTime;
		let currentTime = this.context.currentTime;

		const nowSeconds = performance.now() / 1000;
		const frameDelta = this.lastFrameNow != null ? Math.max(0, nowSeconds - this.lastFrameNow) : 0;
		const clockMoving = this.isClockMoving(currentTime);

		// The context clock moves in render quanta: between its updates the frame time carries it on, at most
		// MAX_CLOCK_LEAD past the clock.
		if (this.lastContextTime && currentTime - this.lastContextTime < 1e-6) {
			currentTime = Math.min(this.lastContextTime + (clockMoving ? frameDelta : 0), currentTime + MAX_CLOCK_LEAD);
		}

		let newCurrent;
		if (lastCurrentTime) {
			newCurrent = lastCurrentTime + (currentTime - this.lastContextTime) * this.speed;
		} else {
			newCurrent = (currentTime - this.songStartTime) * this.speed;
		}

		const streamPosition = this.streamPosition(currentTime, newCurrent);
		if (streamPosition !== null) {
			newCurrent = streamPosition;
			this.songStartTime = currentTime - newCurrent / (this.speed > 0.01 ? this.speed : 0.01);
			this.mediaSync.pending = 0;
			this.holdMediaSync();
		} else {
			newCurrent = this.syncToMedia(newCurrent, newCurrent - (lastCurrentTime || 0), nowSeconds);
		}
		const clock = this.mediaClock;
		if (clock && (!clock.length || currentTime > clock[clock.length - 1][0])) {
			clock.push([currentTime, newCurrent, this.audio.currentTime]);
		}
		this.checkMedia(nowSeconds);

		this.lastCurrentTime = newCurrent;
		this.lastContextTime = currentTime;
		this.lastFrameNow = nowSeconds;
		return Math.max(0, newCurrent);
	}

	// Around suspend() and resume() Safari reports 'running' for ~40 ms while the clock stands still, so song time runs
	// ahead of the clock only once it has moved while playing.
	isClockMoving(time) {
		if (!this.playing || this.context.state !== 'running') {
			this.stillClockTime = time;
		} else if (time !== this.stillClockTime) {
			this.stillClockTime = null;
		}
		return this.stillClockTime === null;
	}

	// The context time at which the music reaches song time `t` as the clock runs now, the pending media-sync correction
	// slewed in as syncToMedia slews it (the hit sounds start there). null while the clock is held or not on the context.
	contextTimeAt(t) {
		if (!this.playing || !this.source || this.songStartTime === undefined || this.lastContextTime == null || !(this.speed > 0.01)) return null;
		if (this.clockHeld()) return null;
		const advance = t - this.lastCurrentTime;
		const pending = this.isMediaSource() ? this.mediaSync.pending : 0;
		let raw = advance;
		if (pending) {
			const slewed = advance / (1 - Math.sign(pending) * MEDIA_SYNC_SLEW);
			raw = slewed <= Math.abs(pending) / MEDIA_SYNC_SLEW ? slewed : advance + pending;
		}
		return this.lastContextTime + raw / this.speed;
	}

	// streamPosition's holds, without its side effects
	clockHeld() {
		if (!this.isMediaSource()) return this.source.stalledAt != null;
		const seek = this.mediaSeek;
		if (seek && !this.seekLanded(seek) && performance.now() / 1000 < seek.until) return true;
		const audio = this.audio;
		return (audio.paused && !audio.ended) || audio.readyState < HTMLMediaElement.HAVE_FUTURE_DATA;
	}

	// The element holds the song time while it starts, seeks, buffers or was stopped; a stalled copy voice holds it at its
	// stall position. `expected`: where the clock has the song now. null: not held.
	streamPosition(contextTime, expected) {
		if (!this.playing || !this.source) {
			return null;
		}
		if (this.isMediaSource()) {
			const seek = this.mediaSeek;
			if (seek && !this.seekLanded(seek) && performance.now() / 1000 < seek.until) {
				return seek.position;
			}
			this.mediaSeek = null;
			const audio = this.audio;
			const stopped = audio.paused && !audio.ended;
			const running = !stopped && audio.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA;
			const position = running ? null : audio.currentTime - (stopped ? 0 : MEDIA_START_LAG);
			if (position !== null && Math.abs(position - expected) > MEDIA_TRUST_RANGE) {
				this.recoverMedia(position, expected);
				return this.mediaSeek ? this.mediaSeek.position : expected;
			}
			if (stopped && performance.now() / 1000 > (this.resumeRetryAt || 0)) {
				this.resumeRetryAt = performance.now() / 1000 + MEDIA_RESUME_RETRY;
				this.resumeStoppedAudio();
			}
			if (running) {
				return null;
			}
			this.seekHeld = false;
			return position;
		}
		if (this.source.stalledAt != null) {
			return this.source.stalledAt;
		}
		const resumed = this.source.takeResume && this.source.takeResume();
		return resumed ? resumed.position + Math.max(0, contextTime - resumed.time) * this.speed : null;
	}

	resetMediaSync() {
		this.mediaSync = {pending: 0, holds: 0, nextCheckAt: 0};
		this.holdMediaSync();
	}

	holdMediaSync() {
		const sync = this.mediaSync;
		const now = performance.now() / 1000;
		sync.sum = sync.count = 0;
		sync.settleAt = now + MEDIA_SYNC_SETTLE;
		sync.checkAt = now + MEDIA_CHECK_DELAY;
		sync.holds++;
	}

	// The element loses a bit of position on starts, seeks, rate changes and resumes, while song time follows the context
	// clock: their offset is kept at the element's lead, corrections slewed in.
	syncToMedia(current, advanced, now) {
		const sync = this.mediaSync;
		if (!this.playing || !this.isMediaSource() || this.audio.paused) return current;

		const step = Math.sign(sync.pending) * Math.min(Math.abs(sync.pending), Math.max(0, advanced) * MEDIA_SYNC_SLEW);
		sync.pending -= step;
		current -= step;

		if (now < sync.settleAt) return current;
		// too far to slew toward (that took a minute): the element is sent where the song is
		const position = this.audio.currentTime;
		if (Math.abs(current - sync.pending - position - this.mediaLead) > MEDIA_TRUST_RANGE) {
			this.recoverMedia(position, current);
			return current;
		}
		if (!sync.count) sync.windowStart = current;
		sync.sum += current - sync.pending - position;
		sync.count++;
		if (current - sync.windowStart < MEDIA_SYNC_WINDOW) return current;

		const offset = sync.sum / sync.count;
		sync.sum = sync.count = 0;
		if (Math.abs(offset - this.mediaLead) > MEDIA_SYNC_TOLERANCE) sync.pending += offset - this.mediaLead;
		return current;
	}

	// At speed 1, a capture of what Web Audio receives from the element, located in the copy, finds where it really plays:
	// the first check after a (re)start corrects the song time to it, later ones learn the lead (a median).
	checkMedia(now) {
		const sync = this.mediaSync;
		const playing = this.playing && this.isMediaSource() && !this.audio.paused && this.speed === 1;
		const early = sync.checkAt !== null && now >= sync.checkAt;
		if (this.mediaCheck || !playing || !(early || (now >= sync.settleAt && now >= sync.nextCheckAt))) return;
		sync.checkAt = null;
		sync.nextCheckAt = now + MEDIA_CHECK_INTERVAL;
		const audio = this.audio;
		const holds = sync.holds;
		this.mediaCheck = this.measureMedia()
			.then(result => {
				const measured = this.measured;
				this.measured = null;
				const current = this.audio === audio && this.mediaSync === sync && sync.holds === holds;
				if (measured) {
					this.checks.push({at: Math.round(performance.now()), early, used: current && !!result, ...measured, lead: this.mediaLead});
					if (this.checks.length > 100) this.checks.shift();
				}
				if (!current) return;
				if (!result) {
					if (early) sync.checkAt = performance.now() / 1000 + MEDIA_CHECK_DELAY;
				} else if (early) {
					sync.pending = result.song - result.real;
					if (this.seekHeld) {
						this.seekHeld = false;
						this.seekLag = learn(this.seekLagSamples, this.seekLag - (result.real - result.song));
					}
				} else {
					this.mediaLead = learn(this.leadSamples, result.real - result.element);
				}
			})
			.catch(console.error)
			.finally(() => (this.mediaCheck = null));
	}

	async measureMedia() {
		const clock = (this.mediaClock = []);
		const capture = await this.captureMedia(MEDIA_CAPTURE);
		this.mediaClock = null;
		const song = capture && clock.length > 1 ? clockAt(clock, capture.time, 1) : null;
		if (song === null) {
			this.measured = {failed: capture ? 'clock' : 'capture'};
			return null;
		}
		const rate = this.context.sampleRate;
		const from = Math.max(0, Math.round((song - MEDIA_CHECK_RANGE) * rate));
		const reference = await this.readSong(from / rate, MEDIA_CAPTURE + Math.round(2 * MEDIA_CHECK_RANGE * rate));
		if (!reference) {
			this.measured = {failed: 'reference', song};
			return null;
		}
		const {lag, match} = locate(reference, capture.samples);
		const element = clockAt(clock, capture.time, 2);
		this.measured = {song, real: (from + lag) / rate, element, match};
		return match < MEDIA_MATCH ? null : {real: (from + lag) / rate, song, element};
	}

	captureMedia(length) {
		if (!this.mediaCapture) {
			this.mediaCapture = new MediaCapture(this.context, this.mediaGain);
		}
		return this.mediaCapture.capture(length);
	}

	// `length` mono samples of the copy from `from` s (null until decoded there).
	readSong(from, length) {
		const start = Math.round(from * this.context.sampleRate);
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

	get duration() {
		if (this.source && !this.isMediaSource() && this.source.buffer) return this.source.buffer.duration;
		if (this.media && isFinite(this.media.audio.duration) && this.media.audio.duration > 0) return this.media.audio.duration;
		if (this.buffer) return this.buffer.duration;
		if (this.streamed) return Math.max(this.knownDuration, this.streamed.duration);
		return this.knownDuration;
	}

	get loadedSeconds() {
		if (this.buffer) return this.buffer.duration;
		if (this.streamed) return this.streamed.complete ? this.duration : this.streamed.loadedFrames / this.context.sampleRate;
		return 0;
	}

	// The copy is (or will be) the voice and still decoding: the song plays only as far as it has.
	get copyLimited() {
		if (!this.streamed || this.streamed.complete) return false;
		return this.source ? !this.isMediaSource() : !(this.media && this.media.loaded);
	}

	get stalled() {
		return !!(this.source && this.source.stalledAt != null);
	}
}
