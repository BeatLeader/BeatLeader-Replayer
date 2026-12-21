import type { EditorState } from "../state/state.svelte.ts";
import { readJson, writeJson } from "../storage.ts";
import { SOUND_COLORS } from "./sounds.ts";

const KEY = "bsrEditor.songView3d";
const PARTS = ["grid", "spectrogram", "channels", "relief"] as const;

export type SongViewPart = (typeof PARTS)[number];

class SongViewToggles {
  grid = $state(true);
  spectrogram = $state(true);
  channels = $state(true);
  relief = $state(false);

  constructor() {
    const stored = readJson<Record<string, unknown> | null>(KEY, {}) ?? {};
    for (const part of PARTS) {
      const on = stored[part];
      if (typeof on === "boolean") this[part] = on;
    }
  }

  toggle(part: SongViewPart) {
    this[part] = !this[part];
    this.#save();
  }

  set(part: SongViewPart, on: boolean) {
    if (this[part] === on) return;
    this[part] = on;
    this.#save();
  }

  #save() {
    writeJson(KEY, {
      grid: this.grid,
      spectrogram: this.spectrogram,
      channels: this.channels,
      relief: this.relief,
    });
  }
}

export const songViewToggles = new SongViewToggles();

export function syncSongView(state: () => EditorState) {
  const t = songViewToggles;
  $effect(() => {
    const s = state();
    s.preview.songView({
      grid: t.grid,
      spectrogram: t.spectrogram,
      channels: t.channels,
      relief: t.relief,
      divisions: Math.max(1, Math.round(s.snap)),
      waveform: s.songView === "waveform",
    });
  });
  $effect(() => {
    const s = state();
    const source = s.songSource;
    const stem =
      source === "mix"
        ? null
        : (s.song.analysis?.stems.find((t) => t.id === source) ?? null);
    s.preview.songSource(
      stem ? { samples: stem.samples, rate: stem.rate } : null,
    );
  });
  $effect(() => {
    const s = state();
    s.preview.songChannels(
      s.song.soundChannels.map((c) => ({
        id: c.id,
        color: SOUND_COLORS[c.id],
        times: c.times,
        strengths: c.strengths,
      })),
    );
  });
}
