// Ogg Vorbis for Safari, whose decodeAudioData has none: one worker per file (its wasm memory goes with it).
import type { VorbisAnswer, VorbisRequest } from "./vorbis-worker.ts";

export function decodeVorbis(
  context: BaseAudioContext,
  bytes: ArrayBuffer,
): Promise<AudioBuffer> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./vorbis-worker.ts", import.meta.url), {
      type: "module",
    });
    worker.onmessage = (event: MessageEvent<VorbisAnswer>) => {
      worker.terminate();
      const answer = event.data;
      if ("error" in answer) return reject(new Error(answer.error));
      try {
        const channels = answer.channels.map(
          (channel) => new Float32Array(channel),
        );
        const buffer = context.createBuffer(
          channels.length,
          channels[0].length,
          answer.sampleRate,
        );
        channels.forEach((samples, channel) =>
          buffer.copyToChannel(samples, channel),
        );
        resolve(buffer);
      } catch (error) {
        reject(error);
      }
    };
    worker.onerror = (event) => {
      worker.terminate();
      reject(new Error(event.message || "the Ogg Vorbis decoder did not load"));
    };
    worker.postMessage({ bytes } satisfies VorbisRequest, [bytes]);
  });
}
