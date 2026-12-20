import init, { OggEncoder, qualityFor } from "../pkg-oggenc/bsr_oggenc_web.js";

export interface EncodeRequest {
  channels: ArrayBuffer[];
  sampleRate: number;
}

export type EncodeAnswer =
  { done: number } | { ogg: ArrayBuffer; quality: number } | { error: string };

const post = (message: EncodeAnswer, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

const ready = init();

self.onmessage = async (e: MessageEvent<EncodeRequest>) => {
  try {
    await ready;
    const { sampleRate } = e.data;
    const channels = e.data.channels.map((buffer) => new Float32Array(buffer));
    const frames = channels[0].length;
    const quality = qualityFor(frames / sampleRate);
    const encoder = new OggEncoder(sampleRate, channels.length, quality);
    const block = sampleRate;
    const planar = new Float32Array(block * channels.length);
    for (let start = 0; start < frames; start += block) {
      const count = Math.min(block, frames - start);
      channels.forEach((channel, c) =>
        planar.set(channel.subarray(start, start + count), c * count),
      );
      encoder.encode(planar.subarray(0, count * channels.length));
      post({ done: (start + count) / frames });
    }
    const ogg = encoder.finish();
    encoder.free();
    post({ ogg: ogg.buffer as ArrayBuffer, quality }, [ogg.buffer]);
  } catch (err) {
    post({ error: String((err as Error)?.message || err) });
  }
};
