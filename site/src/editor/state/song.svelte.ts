import type {
  AnalysisProgress,
  Channel,
  ChannelId,
  SongAnalysis,
  StemId,
} from "../analysis/types.ts";
import type { ShownMap } from "../mount.ts";
import {
  decodeChannels,
  decodeSong,
  waveOf,
  type SongWave,
} from "../sound/audio.ts";
import { StemPlayer } from "../sound/listen.ts";
import {
  chances,
  DEFAULT_SOUNDS,
  linkNote,
  lowerBound,
  STRONG,
  type SoundLink,
} from "../sound/sounds.ts";
import { songImage, type SongImage } from "../sound/spectrogram.ts";
import { readJson, writeJson } from "../storage.ts";
import type { Editor } from "../wasm.ts";
import { selKey } from "./model.ts";
import type { EditorState } from "./state.svelte.ts";

const SONG_VIEW_KEY = "bsrEditor.songView";
const SONG_SOURCE_KEY = "bsrEditor.songSource";
const SOUNDS_KEY = "bsrEditor.sounds";

export type SongView = "spectrogram" | "waveform";

export interface SongHost {
  songFile(editor: Editor): Promise<Uint8Array | null>;
  pageSong(): ShownMap["song"];
  analysisChanged(): void;
}

export class Song {
  wave: SongWave | null = $state.raw(null);
  spectrogram: SongImage | null = $state.raw(null);
  #view: SongView = $state(
    readJson<string>(SONG_VIEW_KEY, "spectrogram") === "waveform"
      ? "waveform"
      : "spectrogram",
  );
  #source = $state(readJson<"mix" | StemId>(SONG_SOURCE_KEY, "mix"));
  stemImages: Partial<Record<StemId, SongImage>> = $state.raw({});
  #stemsPending = new Set<StemId>();
  listen: "mix" | StemId = $state("mix");
  #stemPlayer = new StemPlayer();
  #muted = false;
  analysis: SongAnalysis | null = $state.raw(null);
  soundChances: Map<ChannelId, number> = $state.raw(new Map());
  analysisProgress: AnalysisProgress | null = $state.raw(null);
  #analysisAbort: AbortController | null = null;
  #sounds = $state.raw<ChannelId[]>(readJson(SOUNDS_KEY, DEFAULT_SOUNDS));
  soundFocus: ChannelId | null = $state(null);
  soundChannels: Channel[] = $derived(
    this.analysis
      ? this.analysis.channels.filter((c) => this.sounds.includes(c.id))
      : [],
  );
  linkChannels: Channel[] = $derived(
    this.soundChannels.filter(
      (c) =>
        c.id !== "drums" ||
        !this.soundChannels.some((o) => o.parent === "drums"),
    ),
  );
  decoded: Promise<SongWave | null> = Promise.resolve(null);
  readonly #s: EditorState;
  readonly #host: SongHost;

  constructor(s: EditorState, host: SongHost) {
    this.#s = s;
    this.#host = host;
  }

  get view() {
    return this.#view;
  }
  set view(view: SongView) {
    this.#view = view;
    writeJson(SONG_VIEW_KEY, view);
  }

  get source(): "mix" | StemId {
    const source = this.#source;
    return source !== "mix" && this.analysis?.stems.some((t) => t.id === source)
      ? source
      : "mix";
  }
  set source(source: "mix" | StemId) {
    this.#source = source;
    writeJson(SONG_SOURCE_KEY, source);
    void this.#stemImage();
  }

  get shownImage(): SongImage | null {
    const source = this.source;
    return source === "mix"
      ? this.spectrogram
      : (this.stemImages[source] ?? null);
  }

  get sounds() {
    return this.#sounds;
  }
  set sounds(ids: ChannelId[]) {
    this.#sounds = ids;
    writeJson(SOUNDS_KEY, ids);
  }

  load() {
    this.decoded = this.#load();
  }

  async #load(): Promise<SongWave | null> {
    const s = this.#s;
    const editor = s.editor;
    if (!editor || !s.info) return null;
    const bytes = editor.file(s.info.songFilename);
    const kept = this.#host.pageSong();
    this.clear();
    let wave: SongWave;
    try {
      if (bytes) wave = await decodeSong(bytes);
      else {
        const song = kept ? await kept() : null;
        if (!song || s.editor !== editor) return null;
        wave =
          "bytes" in song ? await decodeSong(song.bytes) : waveOf(song.buffer);
      }
    } catch {
      s.status = "The song does not decode in this browser: no waveform.";
      return null;
    }
    if (s.editor !== editor) return null;
    this.wave = wave;
    void this.#views(wave, !!bytes);
    return wave;
  }

  async #views(wave: SongWave, own: boolean) {
    const image = await songImage(wave.samples, wave.sampleRate);
    if (this.wave === wave) this.spectrogram = image;
    // the mirror's AAC copy is not the map's song file
    if (!own) return;
    const { cachedAnalysis } = await import("../analysis/cache.ts");
    const cached = await cachedAnalysis(wave.samples, wave.sampleRate);
    if (cached && this.wave === wave && !this.analysis)
      this.setAnalysis(cached);
  }

  clear() {
    this.wave = null;
    this.spectrogram = null;
    this.setAnalysis(null);
  }

  async analyze() {
    const s = this.#s;
    const editor = s.editor;
    if (!editor || !s.info || this.#analysisAbort) return;
    let bytes = editor.file(s.info.songFilename);
    if (!bytes && !s.partial) return;
    const abort = new AbortController();
    this.#analysisAbort = abort;
    try {
      if (!bytes) {
        this.analysisProgress = { stage: "Downloading the song", done: 0 };
        bytes = (await this.#host.songFile(editor)) ?? undefined;
        if (abort.signal.aborted) return;
        if (!bytes) throw new Error("the song did not download");
      }
      this.analysisProgress = { stage: "Decoding the song", done: 0 };
      const { channels, sampleRate } = await decodeChannels(bytes);
      const { analyzeSong } = await import("../analysis/pipeline.ts");
      const analysis = await analyzeSong(
        channels.length > 1 ? [channels[0], channels[1]] : channels[0],
        sampleRate,
        (p) => {
          if (this.#analysisAbort === abort) this.analysisProgress = p;
        },
        abort.signal,
      );
      if (s.editor === editor && !abort.signal.aborted)
        this.setAnalysis(analysis);
    } catch (e) {
      if (!abort.signal.aborted)
        s.status = `Song analysis failed: ${(e as Error).message || e}`;
    } finally {
      if (this.#analysisAbort === abort) {
        this.#analysisAbort = null;
        this.analysisProgress = null;
      }
    }
  }

  cancelAnalysis() {
    const abort = this.#analysisAbort;
    this.#analysisAbort = null;
    this.analysisProgress = null;
    abort?.abort();
  }

  setAnalysis(analysis: SongAnalysis | null) {
    if (!analysis) this.cancelAnalysis();
    this.analysis = analysis;
    this.listen = "mix";
    this.soundChances = analysis ? chances(analysis) : new Map();
    this.stemImages = {};
    this.#stemsPending.clear();
    void this.#stemImage();
    this.#host.analysisChanged();
  }

  async #stemImage() {
    const analysis = this.analysis;
    const stem = analysis?.stems.find((t) => t.id === this.#source);
    if (!stem || this.stemImages[stem.id] || this.#stemsPending.has(stem.id))
      return;
    this.#stemsPending.add(stem.id);
    const image = await songImage(stem.samples, stem.rate);
    if (this.analysis === analysis)
      this.stemImages = { ...this.stemImages, [stem.id]: image };
  }

  noteSound(beat: number): SoundLink | null {
    return this.linkChannels.length
      ? linkNote(this.#s.beatToTime(beat), this.linkChannels, this.soundChances)
      : null;
  }

  seekSound(dir: 1 | -1): boolean {
    const channel =
      this.soundChannels.find((c) => c.id === this.soundFocus) ??
      this.soundChannels[0];
    if (!channel) return false;
    const { times, strengths } = channel;
    let i = lowerBound(times, this.#s.time + dir * 0.005) - (dir < 0 ? 1 : 0);
    while (i >= 0 && i < times.length && strengths[i] < STRONG) i += dir;
    if (i < 0 || i >= times.length) return false;
    this.soundFocus = channel.id;
    this.#s.seek(times[i]);
    return true;
  }

  selectOnSound(id: ChannelId) {
    const s = this.#s;
    const chosen = s
      .selected()
      .filter((x) => x.kind === "note")
      .map((x) => x.obj);
    const pool = chosen.length > 1 ? chosen : s.lists.note;
    const keys = pool
      .filter((o) => this.noteSound(o.b)?.channel === id)
      .map((o) => selKey("note", o.id));
    s.selection = new Set(keys);
    const name = this.analysis?.channels.find((c) => c.id === id)?.label ?? id;
    s.status = `${keys.length} of ${pool.length} ${chosen.length > 1 ? "selected " : ""}notes sit on ${name} hits.`;
  }

  follow() {
    const s = this.#s;
    const stem =
      this.listen === "mix"
        ? null
        : (this.analysis?.stems.find((t) => t.id === this.listen) ?? null);
    this.#stemPlayer.follow(stem, s.playing, s.time, s.rate);
    if (!!stem !== this.#muted) {
      this.#muted = !!stem;
      s.preview.muteSong(this.#muted);
    }
  }

  stop() {
    this.#stemPlayer.stop();
    this.#muted = false;
  }
}
