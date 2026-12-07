// Ogg Vorbis for Safari, whose decodeAudioData has none: vorbis-worker.ts decodes a file with ./pkg-vorbis, one worker
// per file (its wasm memory goes with it). The buffer keeps the file's rate: playback resamples it.
import type {VorbisAnswer, VorbisRequest} from './vorbis-worker.ts';

// `bytes` is transferred to the worker.
export function decodeVorbis(context: BaseAudioContext, bytes: ArrayBuffer): Promise<AudioBuffer> {
	return new Promise((resolve, reject) => {
		const worker = new Worker(new URL('./vorbis-worker.ts', import.meta.url), {type: 'module'});
		worker.onmessage = (e: MessageEvent<VorbisAnswer>) => {
			worker.terminate();
			const answer = e.data;
			if ('error' in answer) return reject(new Error(answer.error));
			try {
				const channels = answer.channels.map(channel => new Float32Array(channel));
				const buffer = context.createBuffer(channels.length, channels[0].length, answer.sampleRate);
				channels.forEach((samples, channel) => buffer.copyToChannel(samples, channel));
				resolve(buffer);
			} catch (error) {
				reject(error);
			}
		};
		worker.onerror = e => {
			worker.terminate();
			reject(new Error(e.message || 'the Ogg Vorbis decoder did not load'));
		};
		worker.postMessage({bytes} satisfies VorbisRequest, [bytes]);
	});
}
