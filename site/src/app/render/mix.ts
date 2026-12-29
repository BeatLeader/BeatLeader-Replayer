// A render's sound: the song and the hit sounds mixed offline on the video's clock (not recorded).
import * as boot from "../boot-pkg.ts";
import { decodeAudio } from "../audio/decode.ts";
import { scaleSamples, songGain } from "../audio/aac-song.ts";
import { HIT_SOUND_GAIN } from "../audio/hit-sounds.ts";
import { volumeLevels } from "../audio/volume.ts";
import { page, settings } from "../page/state.ts";
import { AUDIO_RATE, RENDER_VOLUME } from "./spec.ts";

const BATCH_SECONDS = 10;
const BATCH_LEAD = 1;

async function songBuffer(context: BaseAudioContext): Promise<AudioBuffer> {
  const song = page.song;
  if (song.buffer) return song.buffer;
  let bytes = song.bytes;
  if (!bytes && song.src)
    bytes = new Uint8Array(await (await fetch(song.src)).arrayBuffer());
  if (!bytes) throw new Error("the song is not loaded");
  return scaleSamples(await decodeAudio(context, bytes), songGain(song.src));
}

// Video time v plays the song at from + v * speed.
export async function mix(
  from: number,
  until: number,
  speed: number,
): Promise<{ buffer: AudioBuffer; hits: number }> {
  const length = Math.max(1, Math.ceil(((until - from) / speed) * AUDIO_RATE));
  const context = new OfflineAudioContext(2, length, AUDIO_RATE);
  const levels = volumeLevels(boot, (key) => settings.get(key));
  const lightshow = settings.get("lightshowMode") === "full-lightshow";

  const song = context.createBufferSource();
  song.buffer = await songBuffer(context);
  song.playbackRate.value = speed;
  const songGain = context.createGain();
  songGain.gain.value = RENDER_VOLUME * levels.music;
  song.connect(songGain).connect(context.destination);
  if (from >= 0) song.start(0, from);
  else song.start(-from / speed, 0);

  const hitGain = context.createGain();
  hitGain.gain.value = lightshow
    ? 0
    : RENDER_VOLUME * levels.hits * HIT_SOUND_GAIN;
  hitGain.connect(context.destination);
  const start = await page.hitSounds.mixer(
    { context, gain: hitGain, at: (time) => (time - from) / speed },
    from,
    until,
    speed,
  );
  // a context renders every node it holds, started or not: the sounds join a batch at a time where it can pause
  const seconds = length / AUDIO_RATE;
  let hits = 0;
  if (typeof context.suspend === "function") {
    hits += start(-Infinity, BATCH_SECONDS);
    const next = (at: number) => {
      if (at >= seconds) return;
      context.suspend(at - BATCH_LEAD).then(() => {
        hits += start(at, at + BATCH_SECONDS);
        next(at + BATCH_SECONDS);
        context.resume();
      });
    };
    next(BATCH_SECONDS);
  } else hits = start(-Infinity, Infinity);
  return { buffer: await context.startRendering(), hits };
}
