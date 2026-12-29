// apart from song-elements.ts: the settings import this headless (SSR)
export const AAC_SONG = "song-aac-v2";
export const MIRROR_SONG = "song";
// the mirror's AAC copies are encoded 12 dB below the map's song
const AAC_SONG_GAIN = 4;

export function isAacSong(src: string | null): boolean {
  return typeof src === "string" && src.endsWith("/" + AAC_SONG);
}

export function songGain(src: string | null): number {
  return isAacSong(src) ? AAC_SONG_GAIN : 1;
}

export function mapSongOf(src: string): string {
  return isAacSong(src) ? src.slice(0, -AAC_SONG.length) + MIRROR_SONG : src;
}

export function scale<T extends Float32Array>(samples: T, gain: number): T {
  if (gain !== 1) for (let i = 0; i < samples.length; i++) samples[i] *= gain;
  return samples;
}

export function scaleSamples(buffer: AudioBuffer, gain: number): AudioBuffer {
  for (let c = 0; c < buffer.numberOfChannels; c++)
    scale(buffer.getChannelData(c), gain);
  return buffer;
}
