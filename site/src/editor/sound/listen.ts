import type { Stem } from "../analysis/types.ts";

// s
const DRIFT = 0.04;

export class StemPlayer {
  readonly #output: (() => AudioNode | null) | null;
  #context: AudioContext | null = null;
  #buffers = new WeakMap<Stem, AudioBuffer>();
  #voice: AudioBufferSourceNode | null = null;
  #stem: Stem | null = null;
  #rate = 1;
  #offset = 0;
  #start = 0;

  constructor(output: (() => AudioNode | null) | null = null) {
    this.#output = output;
  }

  follow(stem: Stem | null, playing: boolean, time: number, rate: number) {
    if (!stem || !playing) {
      this.stop();
      return;
    }
    const output = this.#output?.() ?? null;
    const context = output
      ? (output.context as AudioContext)
      : (this.#context ??= new AudioContext());
    if (context.state === "suspended") void context.resume();
    // what is heard now lags what was started by the output latency
    const latency = context.baseLatency + (context.outputLatency || 0);
    const heard =
      this.#offset + (context.currentTime - this.#start - latency) * this.#rate;
    if (
      this.#voice &&
      this.#stem === stem &&
      this.#rate === rate &&
      Math.abs(heard - time) < DRIFT
    )
      return;
    this.stop();
    let buffer = this.#buffers.get(stem);
    if (!buffer) {
      buffer = context.createBuffer(1, stem.samples.length, stem.rate);
      buffer.getChannelData(0).set(stem.samples);
      this.#buffers.set(stem, buffer);
    }
    const voice = context.createBufferSource();
    voice.buffer = buffer;
    voice.playbackRate.value = rate;
    voice.connect(output ?? context.destination);
    this.#offset = Math.max(0, time + latency * rate);
    this.#start = context.currentTime;
    voice.start(0, this.#offset);
    this.#voice = voice;
    this.#stem = stem;
    this.#rate = rate;
  }

  stop() {
    const voice = this.#voice;
    if (!voice) return;
    this.#voice = null;
    try {
      voice.stop();
    } catch {}
    voice.disconnect();
  }
}
