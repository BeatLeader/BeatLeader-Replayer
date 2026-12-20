import type { Reactive } from "../library/custom-levels.ts";
import type {
  ChannelId,
  SongAnalysis,
  Stem,
  StemId,
} from "../../editor/analysis/types.ts";
import type { SongSamples } from "../../editor/analysis/cache.ts";
import { DEFAULT_SOUNDS, SOUND_COLORS } from "../../editor/sound/sounds.ts";
import { StemPlayer } from "../../editor/sound/listen.ts";
import type { ViewerStore } from "./viewer.ts";
import { isAacSong } from "../audio/aac-song.ts";
import { iconRects } from "./channel-icons.ts";

const AAC_SUFFIX = "-aac";

// the compositor has no page state
const pageState = () => import("../page/state.ts").then((m) => m.page);
type Page = Awaited<ReturnType<typeof pageState>>;

const TRACK_KEY = "songViewTrack";
const HEAR_KEY = "songViewHearTrack";
const SOUNDS_KEY = "songViewSounds";

export type TrackId = "mix" | StemId;

export interface SongViewView {
  ready: boolean;
  busy: boolean;
  analyzed: boolean;
  status: string;
  progress: number | null;
  tracks: TrackId[];
  track: TrackId;
  hear: boolean;
  channels: { id: ChannelId; label: string }[];
  sounds: ChannelId[];
}

interface SongViewPlayer {
  set_song_channels(
    colors: Float32Array,
    counts: Uint32Array,
    icons: Float32Array,
    times: Float32Array,
    strengths: Float32Array,
  ): void;
  set_song_view_source(samples: Float32Array, rate: number): void;
}

interface Decoded {
  samples: SongSamples;
  rate: number;
}

export interface SongChannel {
  id: ChannelId;
  // #rrggbb
  color: string;
  // ascending song seconds
  times: Float32Array;
  // 0..1
  strengths: Float32Array;
}

export function packChannels(
  player: unknown,
  channels: SongChannel[],
): Parameters<SongViewPlayer["set_song_channels"]> {
  const total = channels.reduce((n, c) => n + c.times.length, 0);
  const times = new Float32Array(total);
  const strengths = new Float32Array(total);
  let at = 0;
  for (const c of channels) {
    times.set(c.times, at);
    strengths.set(c.strengths.subarray(0, c.times.length), at);
    at += c.times.length;
  }
  const colors = channels.flatMap((c) =>
    [1, 3, 5].map((i) => parseInt(c.color.slice(i, i + 2), 16) / 255),
  );
  return [
    new Float32Array(colors),
    new Uint32Array(channels.map((c) => c.times.length)),
    iconRects(
      player,
      channels.map((c) => c.id),
    ),
    times,
    strengths,
  ];
}

function soundList(value: unknown): ChannelId[] {
  return typeof value === "string"
    ? (value.split(",").filter(Boolean) as ChannelId[])
    : DEFAULT_SOUNDS;
}

export class SongView {
  readonly view: SongViewView;
  readonly #player: SongViewPlayer;
  readonly #settings: ViewerStore;
  #song: object | null = null;
  #serial = -1;
  #checked = false;
  #abort: AbortController | null = null;
  #analysis: SongAnalysis | null = null;
  #source: Stem | null = null;
  #stems = new StemPlayer(() => this.#page?.song?.gain ?? null);
  #heard: Stem | null = null;
  #page: Page | null = null;
  #raf = 0;
  readonly #wanted: () => boolean;

  constructor(player: unknown, settings: ViewerStore, reactive: Reactive) {
    this.#player = player as SongViewPlayer;
    this.#settings = settings;
    this.view = reactive({
      ready: false,
      busy: false,
      analyzed: false,
      status: "",
      progress: null,
      tracks: ["mix"],
      track: "mix",
      hear: false,
      channels: [],
      sounds: [],
    });
    const wanted = (this.#wanted = () =>
      !!settings.get("songViewChannels") ||
      (!!settings.get("songViewSpectrogram") &&
        settings.get(TRACK_KEY) !== "mix") ||
      !!settings.get(HEAR_KEY));
    settings.onChange((_, key) => {
      if (
        key === null ||
        key === "songViewChannels" ||
        key === "songViewSpectrogram" ||
        key === TRACK_KEY ||
        key === HEAR_KEY
      ) {
        if (wanted()) void this.check();
      }
      if (
        key === null ||
        key === TRACK_KEY ||
        key === HEAR_KEY ||
        key === SOUNDS_KEY
      )
        void pageState().then((page) => this.#show(page));
    });
  }

  setTrack(track: TrackId) {
    this.#settings.set(TRACK_KEY, track);
  }

  setHear(on: boolean) {
    this.#settings.set(HEAR_KEY, on);
  }

  toggleSound(id: ChannelId) {
    const shown = soundList(this.#settings.get(SOUNDS_KEY));
    const next = shown.includes(id)
      ? shown.filter((s) => s !== id)
      : [...shown, id];
    this.#settings.set(SOUNDS_KEY, next.join(","));
  }

  loaded() {
    void this.session().then(() => {
      if (this.#wanted()) void this.check();
    });
  }

  async session(): Promise<Page> {
    const page = await pageState();
    this.#page = page;
    const song = page.song ?? null;
    const serial = song?.serial ?? -1;
    if (song !== this.#song || serial !== this.#serial) {
      this.#song = song;
      this.#serial = serial;
      this.cancel();
      this.#checked = false;
      this.#analysis = null;
      this.#show(page);
      this.view.status = "";
    }
    this.view.ready = !page.editing && !!song && !!(song.bytes || song.src);
    return page;
  }

  async check(): Promise<void> {
    const page = await this.session();
    if (!this.view.ready || this.#checked || this.view.busy) return;
    this.#checked = true;
    const serial = this.#serial;
    const decoded = await this.#decode(page);
    if (serial !== this.#serial) return;
    if (!decoded) {
      this.#checked = false;
      return;
    }
    const { cachedAnalysis } = await import("../../editor/analysis/cache.ts");
    const cached = await cachedAnalysis(decoded.samples, decoded.rate);
    if (serial !== this.#serial || this.view.busy) return;
    if (cached) {
      this.#analysis = cached;
      this.#show(page);
    } else if (!this.view.analyzed) this.view.status = "Not analyzed yet.";
  }

  async analyze(): Promise<void> {
    const page = await this.session();
    if (!this.view.ready || this.view.busy) return;
    const abort = new AbortController();
    this.#abort = abort;
    const serial = this.#serial;
    const live = () => this.#abort === abort && serial === this.#serial;
    this.view.busy = true;
    this.view.progress = 0;
    this.view.status = "Decoding the song";
    try {
      const decoded = await this.#decode(page);
      if (!decoded) throw new Error("the song does not decode in this browser");
      const { analyzeSong } = await import("../../editor/analysis/pipeline.ts");
      const analysis = await analyzeSong(
        decoded.samples,
        decoded.rate,
        (p) => {
          if (!live()) return;
          this.view.status = p.stage;
          this.view.progress = p.done;
        },
        abort.signal,
      );
      if (live()) {
        this.#analysis = analysis;
        this.#show(page);
      }
    } catch (e) {
      if (live())
        this.view.status = `Analysis failed: ${(e as Error).message || e}`;
    } finally {
      if (this.#abort === abort) {
        this.#abort = null;
        this.view.busy = false;
        this.view.progress = null;
      }
    }
  }

  cancel() {
    const abort = this.#abort;
    if (!abort) return;
    this.#abort = null;
    this.view.busy = false;
    this.view.progress = null;
    this.view.status = "Cancelled.";
    abort.abort();
  }

  // not kept: minutes of float samples
  async #decode(page: Page): Promise<Decoded | null> {
    const song = page.song;
    // the mirror's AAC copy decodes to other samples: the map's own song file
    const src =
      song.src && isAacSong(song.src)
        ? song.src.slice(0, -AAC_SUFFIX.length)
        : song.src;
    try {
      const bytes =
        song.bytes ??
        (src ? new Uint8Array(await (await fetch(src)).arrayBuffer()) : null);
      if (!bytes) return null;
      const { decodeChannels } = await import("../../editor/sound/audio.ts");
      const { channels, sampleRate } = await decodeChannels(bytes);
      return {
        samples: channels.length > 1 ? [channels[0], channels[1]] : channels[0],
        rate: sampleRate,
      };
    } catch {
      return null;
    }
  }

  reapply() {
    const source = this.#source;
    this.#player.set_song_view_source(
      source ? source.samples : new Float32Array(0),
      source ? source.rate : 0,
    );
    void this.session().then((page) => this.#show(page));
  }

  #show(page: Page) {
    if (page.editing) {
      this.#heard = null;
      cancelAnimationFrame(this.#raf);
      this.#raf = 0;
      this.#stems.stop();
      page.song?.muteOwn(false);
      return;
    }
    const analysis = this.#analysis;
    const settings = this.#settings;
    const chosen = soundList(settings.get(SOUNDS_KEY));
    const stems = analysis?.stems ?? [];
    const wanted = settings.get(TRACK_KEY);
    const stem = stems.find((s) => s.id === wanted) ?? null;
    const view = this.view;
    view.analyzed = !!analysis;
    view.tracks = ["mix", ...stems.map((s) => s.id)];
    view.track = stem ? stem.id : "mix";
    view.hear = !!stem && !!settings.get(HEAR_KEY);
    view.channels = (analysis?.channels ?? []).map((c) => ({
      id: c.id,
      label: c.label,
    }));
    view.sounds = chosen;
    const channels = (analysis?.channels ?? []).filter((c) =>
      chosen.includes(c.id),
    );
    this.#player.set_song_channels(
      ...packChannels(
        this.#player,
        channels.map((c) => ({ ...c, color: SOUND_COLORS[c.id] })),
      ),
    );
    if (stem !== this.#source) {
      this.#source = stem;
      this.#player.set_song_view_source(
        stem ? stem.samples : new Float32Array(0),
        stem ? stem.rate : 0,
      );
    }
    this.#heard = view.hear ? stem : null;
    cancelAnimationFrame(this.#raf);
    this.#follow();
    if (analysis)
      view.status = `Analyzed: ${channels.map((c) => c.label).join(", ") || "no channels chosen"}.`;
  }

  #follow = () => {
    this.#raf = 0;
    const song = this.#page?.song ?? null;
    const stem = this.#heard;
    if (!song || !stem) {
      this.#stems.stop();
      song?.muteOwn(false);
      return;
    }
    song.muteOwn(true);
    this.#stems.follow(stem, song.playing, song.currentTime(), song.speed);
    this.#raf = requestAnimationFrame(this.#follow);
  };
}
