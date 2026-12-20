import { decodeAudio } from "../../app/audio/decode.ts";

export interface SongWave {
  duration: number;
  // buckets per second
  rate: number;
  peaks: Float32Array;
  samples: Float32Array;
  sampleRate: number;
}

export const WAVE_RATE = 400;

export async function decodeSong(bytes: Uint8Array): Promise<SongWave> {
  const context = new OfflineAudioContext(1, 1, 44100);
  return waveOf(await decodeAudio(context, bytes));
}

export function waveOf(buffer: AudioBuffer): SongWave {
  const channels = Array.from({ length: buffer.numberOfChannels }, (_, i) =>
    buffer.getChannelData(i),
  );
  const length = buffer.length;
  const samples = new Float32Array(length);
  for (const channel of channels)
    for (let i = 0; i < length; i++) samples[i] += channel[i] / channels.length;
  const per = buffer.sampleRate / WAVE_RATE;
  const peaks = new Float32Array(Math.ceil(length / per));
  for (let p = 0; p < peaks.length; p++) {
    let max = 0;
    const end = Math.min(length, Math.floor((p + 1) * per));
    for (let i = Math.floor(p * per); i < end; i++)
      max = Math.max(max, Math.abs(samples[i]));
    peaks[p] = max;
  }
  return {
    duration: buffer.duration,
    rate: WAVE_RATE,
    peaks,
    samples,
    sampleRate: buffer.sampleRate,
  };
}

export async function decodeChannels(
  bytes: Uint8Array,
): Promise<{ channels: Float32Array[]; sampleRate: number }> {
  const context = new OfflineAudioContext(1, 1, 44100);
  const buffer = await decodeAudio(context, bytes);
  return {
    channels: Array.from({ length: buffer.numberOfChannels }, (_, i) =>
      buffer.getChannelData(i),
    ),
    sampleRate: buffer.sampleRate,
  };
}
