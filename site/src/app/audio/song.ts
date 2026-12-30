// The song on the page's AudioContext: its <audio> element above the pitch compensation threshold, the decoded copy below (Safari: the copy once decoded, the element muted beside it).

import { IS_FIREFOX, BROWSER, IS_SAFARI } from "./browser.ts";
import {
  setCurrentSong,
  whenPlaying,
  takePreloadedSong,
  createSongElement,
  mediaNodeOf,
  recycleSongElement,
} from "./song-elements.ts";
import { isAacSong, scaleSamples, songGain } from "./aac-song.ts";
import { audioMimeType, createSilence, decodeAudio } from "./decode.ts";
import { MediaCapture, locate } from "./media-capture.ts";
import { SongClock, SongCommand } from "../pkg/bsr_web.js";
import * as songCopy from "./song-copy.ts";
import {
  StreamedSong,
  supportsStreamedSong,
  type CopyVoice,
} from "./streamed-song.ts";

const BASE_VOLUME = 0.35;
const OUTPUT_DELAY_EASE = 0.5;
const OUTPUT_DELAY_SETTLE = 0.5;

export interface SongSpectrumSink {
  append(
    pcm: Float32Array,
    rate: number,
    from: number,
    complete: boolean,
  ): void;
  set(
    pcm: Float32Array,
    rate: number,
    atMixerRate: boolean,
    right?: Float32Array,
  ): void;
}

interface Media {
  src: string;
  audio: HTMLAudioElement;
  node: MediaElementAudioSourceNode;
  loaded: boolean;
  ready: Promise<void>;
}

type CopyNode = AudioBufferSourceNode | CopyVoice;
type Voice = CopyNode | MediaElementAudioSourceNode;

export interface LoadOptions {
  duration?: number;
  whole?: boolean;
  bytes?: Uint8Array | null;
  copyNow?: boolean;
}

interface Recovery {
  at: number;
  element: number;
  clock: number;
  readyState: number;
  paused: boolean;
  ended: boolean;
  seeking: boolean;
}

export class Song {
  context: AudioContext;
  gain: GainNode;
  ownGain: GainNode;
  mediaGain: GainNode;
  mediaLevel: GainNode;
  volume = BASE_VOLUME;
  // the media session's element when the song has none (Firefox misbehaves at volume 0)
  silentAudio: HTMLAudioElement;
  audio: HTMLAudioElement;
  onSpectrum: SongSpectrumSink | null = null;
  onTrace: ((step: string, at: number) => void) | null = null;
  onAudioStart: (() => void) | null = null;
  serial = 0;
  mediaRecoveries: Recovery[] = [];
  retiredAudio: HTMLAudioElement | null = null;
  silenceUrl: string | null = null;
  mediaCapture?: MediaCapture;
  src: string | null = null;
  bytes: Uint8Array | null = null;
  whole = false;
  media: Media | null = null;
  streamed: StreamedSong | null = null;
  buffer: AudioBuffer | null = null;
  copy: { ready: Promise<boolean> } | null = null;
  blobUrl: string | null = null;
  source: Voice | null = null;
  knownDuration = 0;
  playRequest: Promise<void> | null = null;
  metadataAudioLoading = false;
  #clock: SongClock | null = null;
  #contextResumed: Promise<void> = Promise.resolve();
  #outputDelay = 0;
  #outputAt = 0;
  #outputSettlesAt = 0;

  constructor(context: AudioContext) {
    this.context = context;
    this.gain = context.createGain();
    this.gain.connect(context.destination);
    this.gain.gain.value = BASE_VOLUME;
    this.ownGain = context.createGain();
    this.ownGain.connect(this.gain);
    this.mediaGain = context.createGain();
    this.mediaGain.connect(this.ownGain);
    this.mediaLevel = context.createGain();
    this.mediaLevel.connect(this.mediaGain);
    this.silentAudio = this.audio = document.createElement("audio");
    this.silentAudio.volume = IS_FIREFOX ? 0.0001 : 0;
    // an element the browser stopped plays again on the next gesture or context state change
    const resume = () => this.resumeStoppedAudio();
    ["click", "touchend", "keydown"].forEach((type) =>
      document.addEventListener(type, resume, true),
    );
    context.addEventListener("statechange", resume);
  }

  get speed(): number {
    return this.#clock ? this.#clock.speed : 1;
  }

  get playing(): boolean {
    return !!this.#clock && this.#clock.playing;
  }

  get checks(): unknown[] {
    return this.#clock ? JSON.parse(this.#clock.checks()) : [];
  }

  #state(): SongClock {
    return (this.#clock ??= new SongClock(BROWSER, performance.now() / 1000));
  }

  #observed(): SongClock {
    const clock = this.#state();
    const audio = this.audio;
    const voice = this.source as Partial<CopyVoice> | null;
    const resumed = voice && voice.takeResume ? voice.takeResume() : null;
    clock.observe(
      this.context.currentTime,
      performance.now() / 1000,
      this.context.state === "running",
      !!(this.media && this.media.loaded),
      this.isSafariOgg(this.src),
      voice instanceof AudioBufferSourceNode,
      this.duration,
      audio.paused,
      audio.ended,
      audio.seeking,
      audio.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA,
      audio.currentTime,
      voice && voice.stalledAt != null ? voice.stalledAt : undefined,
      resumed ? resumed.position : undefined,
      resumed ? resumed.time : 0,
    );
    return clock;
  }

  #run(): void {
    const clock = this.#clock;
    if (!clock || !clock.has_commands()) return;
    const commands = clock.take_commands();
    for (let i = 0; i < commands.length; i += 4)
      this.#command(
        commands[i],
        commands[i + 1],
        commands[i + 2],
        commands[i + 3],
      );
  }

  #command(kind: SongCommand, a: number, b: number, c: number): void {
    switch (kind) {
      case SongCommand.StartCopy: {
        const voice = this.#copyVoice();
        this.source = voice;
        if (voice) this.startVoice(voice, a, b, c);
        break;
      }
      case SongCommand.StartMedia:
        this.mediaGain.gain.value = 1;
        this.source = this.media!.node;
        break;
      case SongCommand.Stop:
        this.stopVoice(this.source);
        this.source = null;
        break;
      case SongCommand.Rate:
        if (this.source && !this.isMediaSource())
          (this.source as CopyNode).playbackRate.value = a;
        break;
      case SongCommand.Suspend:
        this.context.suspend().catch(() => {});
        break;
      case SongCommand.Resume:
        this.#contextResumed = this.context.resume().catch(() => {});
        break;
      case SongCommand.Renew:
        this.renewBufferVoice(a, b, c);
        break;
      case SongCommand.Seek:
        this.seekAudio(a);
        break;
      case SongCommand.SetTime:
        this.audio.currentTime = a;
        break;
      case SongCommand.MediaRate:
        this.audio.playbackRate = a;
        break;
      case SongCommand.Play:
        this.playMediaSession();
        break;
      case SongCommand.PlayIfPaused:
        if (this.audio.paused) this.playMediaSession();
        break;
      case SongCommand.Pause:
        this.pauseAudio();
        break;
      case SongCommand.Recovered:
        this.#recovered(a, b);
        break;
      case SongCommand.AwaitCopy:
        this.#awaitCopy();
        break;
      case SongCommand.Check:
        this.#check(a);
        break;
      case SongCommand.Session:
        if ("mediaSession" in navigator) {
          try {
            navigator.mediaSession.setPositionState({
              duration: this.duration,
              playbackRate: this.speed,
              position: a,
            });
          } catch (e) {}
        }
        break;
      case SongCommand.Want:
        if (this.streamed) this.streamed.want(a);
        break;
    }
  }

  clear(): void {
    this.src = null;
    this.bytes = null;
    this.whole = false;
    this.media = null;
    this.streamed = null;
    this.buffer = null;
    this.copy = null;
    this.blobUrl = null;
    this.source = null;
    this.knownDuration = 0;
    this.playRequest = null;
    this.metadataAudioLoading = false;
  }

  setCopyReady(ok: boolean): void {
    this.#state().copy_ready = ok;
  }

  setPitchCompensation(enabled: unknown, threshold: number): void {
    this.#observed().set_pitch_compensation(!!enabled, threshold);
    this.#run();
  }

  // Safari: vorbis.ts decodes whole files only.
  get canStream(): boolean {
    return !IS_SAFARI && supportsStreamedSong(this.context);
  }

  load(
    src: string,
    {
      duration = 0,
      whole = false,
      bytes = null,
      copyNow = false,
    }: LoadOptions = {},
  ): Promise<boolean | void> {
    this.release();
    this.src = src;
    this.whole = whole;
    this.bytes = bytes;
    setCurrentSong(src);
    this.knownDuration = duration || 0;
    const serial = this.serial;
    const stale = () => serial !== this.serial;
    const copyOnly = () =>
      songCopy.getCopy(this).then((ok) => {
        if (stale()) return;
        if (!ok) throw new Error("The song could not be decoded");
        this.setSilence();
      });
    if (this.isSafariOgg(src)) return copyOnly();
    return this.getMediaSource(src).then(
      () => {
        if (stale()) return;
        const clock = this.#state();
        const mediaFirst = clock.media_first;
        const d = this.media!.audio.duration;
        if (!(d > 0 && d <= clock.copy_limit(mediaFirst))) return;
        const streaming = mediaFirst && !/^(blob|data):/.test(src) && !copyNow;
        const copy = (
          streaming ? whenPlaying(this.media!.audio) : Promise.resolve()
        ).then(() => !stale() && songCopy.getCopy(this));
        if (!mediaFirst) return copy;
      },
      (error) => {
        if (stale()) return;
        console.warn(
          "The song does not play in an <audio> element: its decoded copy plays it",
          error,
        );
        this.dropMedia();
        return copyOnly();
      },
    );
  }

  loadBytes(
    bytes: Uint8Array,
    { whole = false, duration = 0 }: LoadOptions = {},
  ): Promise<boolean | void> {
    const src = URL.createObjectURL(
      new Blob([bytes as Uint8Array<ArrayBuffer>], {
        type: audioMimeType(bytes),
      }),
    );
    const ready = this.load(src, { duration, whole, bytes });
    this.blobUrl = src;
    return ready;
  }

  loadPushed(duration: number): StreamedSong {
    this.release();
    this.knownDuration = duration || 0;
    const serial = this.serial;
    const streamed = (this.streamed = new StreamedSong(
      this.context,
      null,
      duration,
    ));
    songCopy.watchCopy(
      this,
      streamed,
      (bytes) => serial === this.serial && this.attachBytes(bytes),
    );
    const ready = streamed.playable.then(
      () => true,
      (error) => {
        console.warn("The pushed song could not be decoded", error);
        return false;
      },
    );
    this.copy = {
      ready: ready.then(
        (ok) => (serial === this.serial && this.setCopyReady(ok), ok),
      ),
    };
    return streamed;
  }

  attachBytes(bytes: Uint8Array): void {
    if (this.blobUrl) return;
    const src = (this.blobUrl = URL.createObjectURL(
      new Blob([bytes as Uint8Array<ArrayBuffer>], {
        type: audioMimeType(bytes),
      }),
    ));
    this.src = src;
    setCurrentSong(src);
    const serial = this.serial;
    this.getMediaSource(src).then(
      () => {
        if (serial !== this.serial || !this.media) return;
        this.mediaGain.gain.value = this.isMediaSource() ? 1 : 0;
        if (this.playing) {
          this.audio.currentTime = this.currentTime();
          this.audio.playbackRate = this.#state().element_rate;
          this.playMediaSession();
        }
      },
      () => serial === this.serial && this.dropMedia(),
    );
  }

  noSong(): void {
    this.#release(true);
  }

  isSafariOgg(src: string | null): boolean {
    return IS_SAFARI && !isAacSong(src);
  }

  // a 'seeked' while still seeking is an earlier seek's
  #seeked = (event: Event): void => {
    if (event.target === this.audio && this.#clock)
      this.#clock.media_seeked(this.audio.seeking);
  };

  getMediaSource(src: string): Promise<void> {
    if (this.media && this.media.src === src) return this.media.ready;
    const audio = takePreloadedSong(src) || createSongElement(src);
    audio.addEventListener("playing", () => this.releaseRetiredAudio(), {
      once: true,
    });
    audio.addEventListener("seeked", this.#seeked);
    const node = mediaNodeOf(this.context, audio);
    this.mediaLevel.gain.value = songGain(src);
    node.connect(this.mediaLevel);
    const media: Media = (this.media = {
      src,
      audio,
      node,
      loaded: false,
      ready: Promise.resolve(),
    });
    if (this.audio !== audio) {
      this.playRequest = null;
      this.metadataAudioLoading = false;
    }
    this.audio = audio;
    media.ready = new Promise<void>((resolve, reject) => {
      const done = (error: unknown) => {
        audio.removeEventListener("loadedmetadata", onMeta);
        audio.removeEventListener("error", onError);
        if (error) return reject(error);
        media.loaded = true;
        resolve();
      };
      const onMeta = () => done(null);
      const onError = () =>
        done(audio.error || new Error("The song element failed"));
      if (isFinite(audio.duration) && audio.duration > 0) return done(null);
      if (audio.error) return done(audio.error);
      audio.addEventListener("loadedmetadata", onMeta);
      audio.addEventListener("error", onError);
    });
    media.ready.catch(() => {});
    return media.ready;
  }

  dropMedia(): void {
    const media = this.media;
    if (!media) return;
    this.media = null;
    try {
      media.node.disconnect();
    } catch (e) {}
    media.audio.pause();
    this.releaseRetiredAudio();
    this.retiredAudio = media.audio;
    if (this.audio === media.audio) this.audio = this.silentAudio;
  }

  releaseRetiredAudio(): void {
    if (this.retiredAudio) {
      recycleSongElement(this.retiredAudio);
      this.retiredAudio = null;
    }
  }

  async kept(): Promise<
    { bytes: Uint8Array } | { buffer: AudioBuffer } | null
  > {
    const serial = this.serial;
    if (this.bytes) return { bytes: this.bytes };
    if (!this.streamed && !this.buffer) {
      if (!this.src || !(await songCopy.getCopy(this))) return null;
    }
    if (serial !== this.serial) return null;
    if (this.buffer) return { buffer: this.buffer };
    const src = this.src;
    const bytes = this.streamed ? await this.streamed.finished : null;
    if (!bytes || serial !== this.serial) return null;
    if (!isAacSong(src)) return { bytes };
    const buffer = scaleSamples(
      await decodeAudio(this.context, bytes),
      songGain(src),
    );
    return serial === this.serial ? { buffer } : null;
  }

  decodeHeld(bytes: Uint8Array): Promise<number> {
    return songCopy.decodeHeld(this, bytes);
  }

  setSilence(): void {
    if (this.silenceUrl) URL.revokeObjectURL(this.silenceUrl);
    this.audio = this.silentAudio;
    this.silenceUrl = this.silentAudio.src = createSilence(this.duration || 1);
  }

  release(): void {
    this.#release(false);
  }

  #release(silent: boolean): void {
    if (this.#clock || silent) {
      this.#observed().release(silent);
      this.#run();
    }
    this.audio.pause();
    if (this.streamed) this.streamed.release();
    this.dropMedia();
    if (this.blobUrl) URL.revokeObjectURL(this.blobUrl);
    this.silentAudio.pause();
    this.audio = this.silentAudio;
    setCurrentSong(null);
    this.serial++;
    if (this.onSpectrum) this.onSpectrum.set(new Float32Array(0), 0, false);
    this.clear();
    const gain = this.gain.gain;
    gain.cancelScheduledValues(0);
    gain.value = this.volume;
  }

  isMediaSource(): boolean {
    return !!this.media && !!this.source && this.source === this.media.node;
  }

  #copyVoice(): CopyNode | null {
    let voice: CopyNode | null = null;
    if (this.streamed && this.streamed.node) {
      voice = this.streamed.createSource();
    } else if (this.buffer) {
      voice = this.context.createBufferSource();
      voice.buffer = this.buffer;
    }
    if (voice && this.media) this.mediaGain.gain.value = 0;
    return voice;
  }

  #awaitCopy(): void {
    const serial = this.serial;
    songCopy.getCopy(this).then(() => {
      if (serial !== this.serial) return;
      this.#observed().copy_settled();
      this.#run();
    });
  }

  stopVoice(source: Voice | null): void {
    if (!source || (this.media && source === this.media.node)) return;
    const voice = source as CopyNode;
    try {
      voice.stop();
    } catch (e) {}
    try {
      voice.disconnect();
    } catch (e) {}
  }

  startVoice(
    source: CopyNode,
    when: number,
    offset: number,
    rate: number,
  ): void {
    source.connect(this.ownGain);
    source.playbackRate.value = rate;
    try {
      source.start(when, offset);
    } catch (e) {
      console.log(e);
    }
  }

  playPoint(): number {
    const time = this.#observed().play_point();
    this.#run();
    return time;
  }

  start(time: number): void {
    this.#observed().start(time);
    this.#run();
  }

  // Chrome can land Ogg seeks up to a second early in parts already played (currentTime reports the target): a reload makes them exact.
  seekAudio(time: number): void {
    if (
      this.isMediaSource() &&
      this.audio.src &&
      this.audio.played.length &&
      !isAacSong(this.audio.src)
    ) {
      this.playRequest = null;
      this.metadataAudioLoading = false;
      this.audio.load();
    }
    this.audio.currentTime = time;
  }

  #recovered(position: number, expected: number): void {
    const audio = this.audio;
    this.mediaRecoveries.push({
      at: Math.round(performance.now()),
      element: +position.toFixed(3),
      clock: +expected.toFixed(3),
      readyState: audio.readyState,
      paused: audio.paused,
      ended: audio.ended,
      seeking: audio.seeking,
    });
    if (this.mediaRecoveries.length > 20) this.mediaRecoveries.shift();
    console.warn(
      `The song's element is at ${position.toFixed(2)} s where the song is at ${expected.toFixed(2)} s: it is sent there`,
    );
  }

  playMediaSession(): void {
    if (this.metadataAudioLoading) return;
    // no src yet (a pushed song): play() would never settle
    if (!this.audio.getAttribute("src")) {
      if (this.playing && this.source && this.onAudioStart) this.onAudioStart();
      return;
    }
    try {
      const playRequest = (this.playRequest = this.audio.play());
      playRequest
        .then(() => {
          if (this.playRequest !== playRequest) return;
          this.playRequest = null;
          this.metadataAudioLoading = false;
          if (this.#clock)
            this.#clock.hold_media_sync(performance.now() / 1000);
          if (this.onAudioStart) this.onAudioStart();
        })
        .catch(() => {
          if (this.playRequest !== playRequest) return;
          this.playRequest = null;
          this.metadataAudioLoading = false;
        });
      this.metadataAudioLoading = true;
    } catch (e) {
      console.log(e);
    }
  }

  pauseAudio(): void {
    if (this.playRequest) {
      const audio = this.audio;
      this.playRequest
        .then(() => {
          if (!this.playing) audio.pause();
        })
        .catch(() => {});
    } else {
      this.audio.pause();
    }
  }

  resumeStoppedAudio(): void {
    if (this.playing && this.source && this.audio.paused && !this.audio.ended) {
      this.playMediaSession();
    }
  }

  pause(): void {
    this.#observed().pause();
    this.#run();
  }

  resume(): void {
    this.#observed().resume();
    this.#run();
  }

  seek(time: number): void {
    this.#observed().seek(time);
    this.#run();
  }

  resumeContext(): Promise<void> {
    this.#contextResumed = Promise.resolve();
    this.#observed().resume_context();
    this.#run();
    return this.#contextResumed;
  }

  // The first gesture: iOS keeps an interrupted context until it is suspended and resumed.
  unlock(): void {
    this.#observed().unlock();
    this.#run();
  }

  setSpeed(rate: number): void {
    this.#observed().set_speed(rate);
    this.#run();
  }

  // Back at a whole rate an AudioBufferSourceNode keeps its fractional read position and Chrome interpolates every sample: a new voice takes over.
  renewBufferVoice(when: number, offset: number, rate: number): void {
    const old = this.source as AudioBufferSourceNode;
    const voice = this.context.createBufferSource();
    voice.buffer = old.buffer;
    old.playbackRate.value = rate;
    try {
      old.stop(when);
    } catch (e) {}
    old.onended = () => {
      try {
        old.disconnect();
      } catch (e) {}
    };
    this.source = voice;
    this.startVoice(voice, when, offset, rate);
  }

  muteOwn(mute: boolean): void {
    this.ownGain.gain.value = mute ? 0 : 1;
  }

  setVolume(v: number): void {
    this.volume = v;
    const gain = this.gain.gain;
    gain.cancelScheduledValues(0);
    gain.value = v;
  }

  currentTime(): number {
    const time = this.#observed().current_time();
    this.#run();
    return time;
  }

  // the context's latency to the speakers in song seconds (Bluetooth: ~0.2 s)
  outputDelay(): number {
    const context = this.context;
    const now = performance.now() / 1000;
    if (context.state !== "running") {
      this.#outputSettlesAt = now + OUTPUT_DELAY_SETTLE;
    } else if (this.playing) {
      const output = context.outputLatency;
      if (typeof output !== "number" || output > 0) {
        const latency = (context.baseLatency || 0) + (output || 0);
        const ease =
          now < this.#outputSettlesAt
            ? 1
            : 1 - Math.exp((this.#outputAt - now) / OUTPUT_DELAY_EASE);
        this.#outputDelay += (latency - this.#outputDelay) * ease;
        this.#outputAt = now;
      }
    }
    return this.#outputDelay * this.speed;
  }

  contextTimeAt(time: number): number | null {
    if (!this.#clock) return null;
    return this.#observed().context_time_at(time) ?? null;
  }

  #check(length: number): void {
    const audio = this.audio;
    const clock = this.#clock!;
    this.#measure(clock, length).then(
      () =>
        clock.check_finished(this.audio === audio, performance.now() / 1000),
      (error) => {
        console.error(error);
        clock.check_dropped();
      },
    );
  }

  async #measure(clock: SongClock, length: number): Promise<void> {
    const capture = await this.captureMedia(length);
    const span = clock.check_window(
      capture ? capture.time : undefined,
      this.context.sampleRate,
    );
    if (!capture || !span) return;
    const reference = await this.readSong(span[0], span[1]);
    if (!reference) return clock.check_located(undefined, 0);
    const { lag, match } = locate(reference, capture.samples, span[2]);
    clock.check_located(lag, match);
  }

  captureMedia(length: number): ReturnType<MediaCapture["capture"]> {
    if (!this.mediaCapture) {
      this.mediaCapture = new MediaCapture(this.context, this.mediaGain);
    }
    return this.mediaCapture.capture(length);
  }

  readSong(start: number, length: number): Promise<Float32Array | null> {
    if (this.streamed) {
      return this.streamed.read(start, length);
    }
    const buffer = this.buffer;
    if (!buffer || start + length > buffer.length) {
      return Promise.resolve(null);
    }
    const left = buffer.getChannelData(0);
    const right = buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : left;
    const samples = new Float32Array(length);
    for (let i = 0; i < length; i++) {
      samples[i] = (left[start + i] + right[start + i]) / 2;
    }
    return Promise.resolve(samples);
  }

  get duration(): number {
    const source = this.source as CopyNode | null;
    if (source && !this.isMediaSource() && source.buffer)
      return source.buffer.duration;
    if (
      this.media &&
      isFinite(this.media.audio.duration) &&
      this.media.audio.duration > 0
    )
      return this.media.audio.duration;
    if (this.buffer) return this.buffer.duration;
    if (this.streamed)
      return Math.max(this.knownDuration, this.streamed.duration);
    return this.knownDuration;
  }

  get loadedSeconds(): number {
    if (this.buffer) return this.buffer.duration;
    if (this.streamed)
      return this.streamed.complete
        ? this.duration
        : this.streamed.loadedFrames / this.context.sampleRate;
    return 0;
  }

  get copyLimited(): boolean {
    if (!this.streamed || this.streamed.complete) return false;
    return this.source
      ? !this.isMediaSource()
      : !(this.media && this.media.loaded);
  }

  get stalled(): boolean {
    const voice = this.source as Partial<CopyVoice> | null;
    return !!(voice && voice.stalledAt != null);
  }
}
