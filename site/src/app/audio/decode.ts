// Audio files' bytes: their type, the browsers' decoders, a silent WAV.
import { IS_SAFARI } from "./browser.ts";
import { decodeVorbis } from "./vorbis.ts";

// FMOD's mixer rate (AudioManager m_SampleRate): the game's GetSpectrumData reads the song at it.
export const MIXER_RATE = 44100;

export function createSilence(seconds = 1): string {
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
  return URL.createObjectURL(new Blob([view], { type: "audio/wav" }));
}

function isOggBytes(bytes: Uint8Array): boolean {
  return (
    bytes.length >= 4 &&
    bytes[0] === 0x4f &&
    bytes[1] === 0x67 &&
    bytes[2] === 0x67 &&
    bytes[3] === 0x53
  );
}

// From the magic bytes (Beat Saber's .egg is Ogg Vorbis).
export function audioMimeType(bytes: Uint8Array | null): string {
  if (bytes && bytes.length >= 4) {
    if (isOggBytes(bytes)) return "audio/ogg";
    if (
      bytes[0] === 0x52 &&
      bytes[1] === 0x49 &&
      bytes[2] === 0x46 &&
      bytes[3] === 0x46
    )
      return "audio/wav";
    if (bytes[0] === 0x49 && bytes[1] === 0x44 && bytes[2] === 0x33)
      return "audio/mpeg";
    if (bytes[0] === 0xff && (bytes[1] & 0xe0) === 0xe0) return "audio/mpeg";
    if (
      bytes[0] === 0x66 &&
      bytes[1] === 0x4c &&
      bytes[2] === 0x61 &&
      bytes[3] === 0x43
    )
      return "audio/flac";
  }
  if (
    bytes &&
    bytes.length >= 8 &&
    bytes[4] === 0x66 &&
    bytes[5] === 0x74 &&
    bytes[6] === 0x79 &&
    bytes[7] === 0x70
  )
    return "audio/mp4";
  return "audio/ogg";
}

// decodeAudioData detaches the buffer it is given
export function bufferCopy(bytes: Uint8Array): ArrayBuffer {
  return bytes.buffer.slice(
    bytes.byteOffset,
    bytes.byteOffset + bytes.byteLength,
  ) as ArrayBuffer;
}

// Safari can't decode Ogg Vorbis: vorbis.ts does.
export async function decodeAudio(
  context: BaseAudioContext,
  bytes: Uint8Array,
): Promise<AudioBuffer> {
  const copy = bufferCopy(bytes);
  if (IS_SAFARI && isOggBytes(bytes)) return decodeVorbis(context, copy);
  return context.decodeAudioData(copy);
}

type OfflineContext = typeof OfflineAudioContext;

export function offlineContext(): OfflineContext | undefined {
  const w = window as unknown as {
    OfflineAudioContext?: OfflineContext;
    webkitOfflineAudioContext?: OfflineContext;
  };
  return w.OfflineAudioContext || w.webkitOfflineAudioContext;
}
