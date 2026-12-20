// the game and BeatSaver take only Ogg Vorbis
import { MIXER_RATE } from "../../app/audio/decode.ts";
import type { EncodeAnswer, EncodeRequest } from "./encode-worker.ts";
import { isOggVorbis } from "./meta.ts";

export interface SongFile {
  name: string;
  bytes: Uint8Array;
  encoded: boolean;
  // the encoder's quality (0.6 = q6)
  quality: number | null;
  // s
  seconds: number | null;
  // ms
  times: Record<string, number>;
}

export type Report = (stage: string, done: number | null) => void;

// more than two channels: mixed to stereo by Web Audio's speaker rules
async function decode(bytes: Uint8Array): Promise<AudioBuffer> {
  const context = new OfflineAudioContext(2, 1, MIXER_RATE);
  const buffer = await context.decodeAudioData(bytes.slice().buffer);
  if (buffer.numberOfChannels <= 2) return buffer;
  const mix = new OfflineAudioContext(2, buffer.length, MIXER_RATE);
  const source = mix.createBufferSource();
  source.buffer = buffer;
  source.connect(mix.destination);
  source.start();
  return mix.startRendering();
}

function encode(
  buffer: AudioBuffer,
  report: Report,
): Promise<{ ogg: Uint8Array; quality: number }> {
  const channels = Array.from(
    { length: buffer.numberOfChannels },
    (_, c) => buffer.getChannelData(c).slice().buffer,
  );
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./encode-worker.ts", import.meta.url), {
      type: "module",
    });
    worker.onmessage = (event: MessageEvent<EncodeAnswer>) => {
      const answer = event.data;
      if ("done" in answer)
        return report("Encoding to Ogg Vorbis", answer.done);
      worker.terminate();
      if ("error" in answer) reject(new Error(answer.error));
      else
        resolve({ ogg: new Uint8Array(answer.ogg), quality: answer.quality });
    };
    worker.onerror = (event) => {
      worker.terminate();
      reject(new Error(event.message || "the Ogg Vorbis encoder did not load"));
    };
    worker.postMessage(
      { channels, sampleRate: buffer.sampleRate } satisfies EncodeRequest,
      channels,
    );
  });
}

export async function songFile(
  name: string,
  bytes: Uint8Array,
  report: Report,
): Promise<SongFile> {
  if (isOggVorbis(bytes))
    return {
      name: /\.(egg|ogg)$/i.test(name) ? name : "song.egg",
      bytes,
      encoded: false,
      quality: null,
      seconds: null,
      times: {},
    };
  report("Decoding the song", null);
  let start = performance.now();
  let buffer: AudioBuffer;
  try {
    buffer = await decode(bytes);
  } catch {
    throw new Error(`${name} does not decode in this browser`);
  }
  const decodeMs = performance.now() - start;
  report("Encoding to Ogg Vorbis", 0);
  start = performance.now();
  const { ogg, quality } = await encode(buffer, report);
  return {
    name: "song.egg",
    bytes: ogg,
    encoded: true,
    quality,
    seconds: buffer.duration,
    times: { decode: decodeMs, encode: performance.now() - start },
  };
}
