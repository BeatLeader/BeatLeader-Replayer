// The song's decoded copy: streamed while it downloads, else the whole file decoded; the spectrogram's samples.
import type { Song } from "./song.ts";
import {
  decodeAudio,
  MIXER_RATE,
  offlineContext,
  bufferCopy,
} from "./decode.ts";
import { IS_SAFARI } from "./browser.ts";
import { scaleSamples, songGain } from "./aac-song.ts";
import { StreamedSong } from "./streamed-song.ts";

export function getCopy(song: Song): Promise<boolean> {
  if (song.copy) return song.copy.ready;
  const serial = song.serial;
  const src = song.src!;
  const decodeWhole = async () => {
    const bytes =
      song.bytes || new Uint8Array(await (await fetch(src)).arrayBuffer());
    const buffer = scaleSamples(
      await decodeAudio(song.context, bytes),
      songGain(src),
    );
    if (serial !== song.serial) return false;
    song.buffer = buffer;
    if (song.onSpectrum) {
      const mixer = buffer.sampleRate === MIXER_RATE;
      song.onSpectrum.set(
        buffer.getChannelData(0),
        buffer.sampleRate,
        mixer,
        buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : undefined,
      );
      if (!mixer) mixerDecode(song, bytes, serial);
    }
    return true;
  };
  let ready: Promise<boolean>;
  if (song.canStream && !song.whole) {
    const duration =
      song.media && isFinite(song.media.audio.duration)
        ? song.media.audio.duration
        : song.knownDuration;
    const streamed = (song.streamed = new StreamedSong(
      song.context,
      src,
      duration,
    ));
    watchCopy(song, streamed);
    streamed.want(song.playPoint());
    ready = streamed.playable.then(
      () => true,
      (error) => {
        if (streamed.controller.signal.aborted || serial !== song.serial)
          return false;
        console.warn("Could not stream the song", error);
        streamed.release();
        if (song.streamed === streamed) song.streamed = null;
        return decodeWhole();
      },
    );
  } else {
    ready = decodeWhole();
  }
  ready = ready
    .catch((error) => {
      console.warn("The song could not be decoded", error);
      return false;
    })
    .then((ok) => {
      if (serial === song.serial) song.setCopyReady(ok);
      return ok && serial === song.serial;
    });
  song.copy = { ready };
  return ready;
}

export function watchCopy(
  song: Song,
  streamed: StreamedSong,
  onBytes: ((bytes: Uint8Array) => void) | null = null,
): void {
  const serial = song.serial;
  streamed.onTrace = (step, at) =>
    song.onTrace && serial === song.serial && song.onTrace(step, at);
  streamed.onChannel0 = (pcm, rate, from, complete) => {
    if (song.onSpectrum && song.serial === serial)
      song.onSpectrum.append(pcm, rate, from, !!complete);
  };
  streamed.onComplete = (bytes) => {
    if (onBytes) onBytes(bytes);
    mixerDecode(song, bytes, serial);
  };
}

// An OfflineAudioContext decodes (resamples) to its own rate: the spectrogram reads the song at the mixer rate.
export async function mixerDecode(
  song: Song,
  bytes: Uint8Array,
  serial: number,
): Promise<void> {
  const Offline = offlineContext();
  if (!Offline || !song.onSpectrum || IS_SAFARI) return;
  const gain = songGain(song.src);
  try {
    const decoded = scaleSamples(
      await new Offline(1, 1, MIXER_RATE).decodeAudioData(bufferCopy(bytes)),
      gain,
    );
    if (song.onSpectrum && song.serial === serial)
      song.onSpectrum.set(
        decoded.getChannelData(0),
        MIXER_RATE,
        true,
        decoded.numberOfChannels > 1 ? decoded.getChannelData(1) : undefined,
      );
  } catch (error) {
    console.warn(
      "mixer-rate decode failed: the playback decode stands in for the spectrogram",
      error,
    );
  }
}

export async function decodeHeld(
  song: Song,
  bytes: Uint8Array,
): Promise<number> {
  const serial = song.serial;
  const Offline = offlineContext();
  let decoded: AudioBuffer;
  try {
    if (Offline && !IS_SAFARI) {
      decoded = await new Offline(1, 1, MIXER_RATE).decodeAudioData(
        bufferCopy(bytes),
      );
    } else {
      decoded = await decodeAudio(song.context, bytes);
    }
  } catch (error) {
    console.warn("The song could not be decoded", error);
    return 0;
  }
  if (!song.onSpectrum || serial !== song.serial) return 0;
  song.onSpectrum.set(
    decoded.getChannelData(0),
    decoded.sampleRate,
    decoded.sampleRate === MIXER_RATE,
    decoded.numberOfChannels > 1 ? decoded.getChannelData(1) : undefined,
  );
  return decoded.duration;
}
