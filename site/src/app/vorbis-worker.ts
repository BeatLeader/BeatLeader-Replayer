// Decodes an Ogg Vorbis file with ./pkg-vorbis (crates/bsr-vorbis-web: lewton), off the main thread.
//   in:  {bytes: ArrayBuffer}
//   out: {sampleRate, channels: ArrayBuffer[] (Float32Array buffers)} or {error}
import init, {decode} from './pkg-vorbis/bsr_vorbis_web.js';

export interface VorbisRequest {
	bytes: ArrayBuffer;
}

export type VorbisAnswer = {sampleRate: number; channels: ArrayBuffer[]} | {error: string};

const post = (message: VorbisAnswer, transfer: Transferable[] = []) => self.postMessage(message, {transfer});

const ready = init();

self.onmessage = async (e: MessageEvent<VorbisRequest>) => {
	try {
		await ready;
		const decoded = decode(new Uint8Array(e.data.bytes));
		const channels = Array.from({length: decoded.channelCount}, (_, channel) => decoded.takeChannel(channel).buffer as ArrayBuffer);
		const sampleRate = decoded.sampleRate;
		decoded.free();
		post({sampleRate, channels}, channels);
	} catch (err) {
		post({error: String((err as Error)?.message || err)});
	}
};
