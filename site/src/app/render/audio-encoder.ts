// A render's mixed sound, encoded.
import { audioConfig, bytesOf, type AudioCodec } from "./codecs.ts";
import { AUDIO_RATE } from "./spec.ts";
import { dequeued } from "./tasks.ts";

export interface EncodedAudio {
  codec: AudioCodec;
  config: Uint8Array;
  // [bytes, duration in AUDIO_RATE ticks]
  chunks: [Uint8Array, number][];
}

const BLOCK = AUDIO_RATE / 10;
const QUEUE = 16;
const AAC_FRAME = 1024;

// An Opus identification header for an encoder that gives none: stereo, 48 kHz, libopus' usual pre-skip.
function opusHead(): Uint8Array {
  const head = new Uint8Array(19);
  head.set(new TextEncoder().encode("OpusHead"));
  const view = new DataView(head.buffer);
  view.setUint8(8, 1);
  view.setUint8(9, 2);
  view.setUint16(10, 312, true);
  view.setUint32(12, AUDIO_RATE, true);
  return head;
}

export async function encodeAudio(
  buffer: AudioBuffer,
  progress: (done: number) => void,
): Promise<EncodedAudio | null> {
  const chosen = await audioConfig();
  if (!chosen) return null;
  const chunks: [Uint8Array, number][] = [];
  let config: Uint8Array | null = null;
  let failure: unknown = null;
  const encoder = new AudioEncoder({
    output(chunk, metadata) {
      const description = metadata && metadata.decoderConfig?.description;
      if (description && !config) config = bytesOf(description);
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      const ticks =
        chosen.codec === "aac"
          ? AAC_FRAME
          : Math.round(((chunk.duration || 20000) * AUDIO_RATE) / 1e6);
      chunks.push([data, ticks]);
    },
    error(e) {
      failure = e;
    },
  });
  try {
    encoder.configure(chosen.config);
    const left = buffer.getChannelData(0);
    const right = buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : left;
    for (let at = 0; at < buffer.length && !failure; at += BLOCK) {
      const frames = Math.min(BLOCK, buffer.length - at);
      const data = new Float32Array(frames * 2);
      data.set(left.subarray(at, at + frames), 0);
      data.set(right.subarray(at, at + frames), frames);
      const audio = new AudioData({
        format: "f32-planar",
        sampleRate: AUDIO_RATE,
        numberOfFrames: frames,
        numberOfChannels: 2,
        timestamp: Math.round((at * 1e6) / AUDIO_RATE),
        data,
      });
      try {
        encoder.encode(audio);
      } finally {
        audio.close();
      }
      if (encoder.encodeQueueSize > QUEUE) await dequeued(encoder, QUEUE);
      progress(at / buffer.length);
    }
    if (!failure) await encoder.flush();
  } catch (e) {
    failure ??= e;
  } finally {
    // closed by its error
    if (encoder.state !== "closed") encoder.close();
  }
  if (failure) throw failure;
  return {
    codec: chosen.codec,
    config: config ?? (chosen.codec === "opus" ? opusHead() : new Uint8Array()),
    chunks,
  };
}
