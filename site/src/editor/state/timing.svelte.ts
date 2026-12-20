import { tempoAdvice, type TempoAdvice } from "../song/tempo.ts";
import type { SongWave } from "../sound/audio.ts";
import { docs, editorClass } from "../wasm.ts";
import { KINDS } from "./model.ts";
import type { EditorState } from "./state.svelte.ts";

// regions start on whole beats counted from the first beat (beat 0 at firstBeat)
export interface TempoRegion {
  beat: number;
  time: number;
  bpm: number;
}

export interface TimingGuess {
  bpm: number;
  confidence: number;
  alternatives: [number, number][];
  firstBeat: number;
  downbeat: number | null;
  steady: boolean;
  regions: TempoRegion[];
  onsets: [number, number, number][];
  ms: number;
}

export interface AppliedTiming {
  bpm: number;
  firstBeat: number;
  regions: TempoRegion[];
}

export type Run = (label: string, task: () => Promise<void>) => Promise<void>;

export const SHIFT_NAMES: Record<number, string> = {
  0.5: "+½",
  0.25: "+¼",
  [-0.25]: "−¼",
};

export function timeToBeat(tempo: TempoRegion[], time: number): number {
  let r = tempo[0];
  for (const region of tempo) if (region.time <= time) r = region;
  return r.beat + ((time - r.time) * r.bpm) / 60;
}

export function beatToTime(tempo: TempoRegion[], beat: number): number {
  let r = tempo[0];
  for (const region of tempo) if (region.beat <= beat) r = region;
  return r.time + ((beat - r.beat) * 60) / r.bpm;
}

export function bpmAt(tempo: TempoRegion[], beat: number): number {
  let r = tempo[0];
  for (const region of tempo) if (region.beat <= beat) r = region;
  return r.bpm;
}

// the game ignores the song offset: a lead-in beat's tempo puts the next beat on the first
export function tempoEvents(
  bpm: number,
  firstBeat: number,
  regions: TempoRegion[],
): { events: { b: number; m: number }[]; lead: number } {
  const first = regions[0]?.bpm ?? bpm;
  const period = 60 / first;
  let lead = firstBeat % period;
  if (lead < 0) lead += period;
  if (period - lead < 0.003) lead = 0;
  const events: { b: number; m: number }[] = [];
  if (lead > 0.003) events.push({ b: 0, m: 60 / lead }, { b: 1, m: first });
  else if (Math.abs(first - bpm) > 1e-6) events.push({ b: 0, m: first });
  const base = (lead > 0.003 ? 1 : 0) + Math.round((firstBeat - lead) / period);
  for (const r of regions.slice(1)) events.push({ b: base + r.beat, m: r.bpm });
  return { events, lead };
}

export function tapBpm(taps: number[]): number | null {
  if (taps.length < 4) return null;
  return (60 * (taps.length - 1)) / (taps[taps.length - 1] - taps[0]);
}

export class Timing {
  guess: TimingGuess | null = $state.raw(null);
  applied: AppliedTiming | null = $state.raw(null);
  #detected: AppliedTiming | null = null;
  taps: number[] = [];
  readonly #s: EditorState;
  readonly #run: Run;

  constructor(s: EditorState, run: Run) {
    this.#s = s;
    this.#run = run;
  }

  reset() {
    this.guess = null;
    this.applied = null;
    this.#detected = null;
  }

  async detect(wave: SongWave | null) {
    if (!wave) {
      this.#s.status = "The song is not decoded yet.";
      return;
    }
    const editor = this.#s.editor;
    await this.#run("Detecting the tempo", async () => {
      await new Promise((r) => setTimeout(r, 30));
      if (this.#s.editor !== editor) return;
      const guess = guessTiming(wave);
      this.guess = guess;
      this.#s.status = `Detected ${+guess.bpm.toFixed(2)} BPM, ${(guess.confidence * 100).toFixed(0)}% sure.`;
    });
  }

  async detectAndApply(wave: SongWave) {
    const editor = this.#s.editor;
    await this.#run("Detecting the tempo", async () => {
      await new Promise((r) => setTimeout(r, 30));
      if (this.#s.editor !== editor) return;
      const guess = guessTiming(wave);
      this.guess = guess;
      this.apply(guess.bpm, guess.firstBeat);
      this.#detected = this.applied;
      this.#s.status = `Detected ${+guess.bpm.toFixed(2)} BPM, ${(guess.confidence * 100).toFixed(0)}% sure: check it in Timing.`;
    });
    this.followBeats();
  }

  get beatsAdvice(): TempoAdvice | null {
    const t = this.applied;
    const analysis = this.#s.song.analysis;
    if (!t || !analysis || t.regions.length > 1) return null;
    const advice = tempoAdvice(analysis.beats, t, this.guess);
    return advice && (advice.bpm !== t.bpm || advice.shift) ? advice : null;
  }

  applyBeatsAdvice() {
    const t = this.applied;
    const advice = this.beatsAdvice;
    if (!t || !advice) return;
    this.apply(
      advice.bpm,
      t.firstBeat + (advice.shift * 60) / advice.bpm,
      t.regions,
    );
  }

  followBeats() {
    const s = this.#s;
    const detected = this.#detected;
    if (!detected || !s.song.analysis) return;
    this.#detected = null;
    if (
      this.applied !== detected ||
      KINDS.some((k) => k !== "bpm" && s.lists[k].length)
    )
      return;
    const advice = this.beatsAdvice;
    if (!advice) return;
    this.applyBeatsAdvice();
    s.status = `The song's beats moved the tempo to ${advice.bpm.toFixed(2)} BPM${advice.shift ? `, its grid moved ${SHIFT_NAMES[advice.shift]} beat` : ""}: undo to keep the first guess.`;
  }

  apply(bpm: number, firstBeat: number, regions: TempoRegion[] = []) {
    const s = this.#s;
    if (!s.editor || !s.info) return;
    const { events, lead } = tempoEvents(bpm, firstBeat, regions);
    s.editor.setInfo(JSON.stringify({ ...s.info, bpm }));
    const old = s.lists.bpm;
    s.edit(
      "Set the tempo",
      (e) => {
        for (const o of old) e.remove("bpm", o.id);
        for (const ev of events) e.add("bpm", JSON.stringify(ev));
      },
      ["bpm"],
    );
    this.applied = { bpm, firstBeat, regions };
    s.refreshAll();
    const changes = Math.max(0, regions.length - 1);
    s.status = `Tempo set: ${bpm.toFixed(2)} BPM${lead > 0.003 ? `, first beat at ${lead.toFixed(3)} s` : ""}${changes ? `, ${changes} tempo change(s)` : ""}.`;
  }

  shift(fraction: number) {
    const t = this.applied;
    if (!t) return;
    const period = 60 / (t.regions[0]?.bpm ?? t.bpm);
    this.apply(t.bpm, t.firstBeat + fraction * period, t.regions);
  }

  get tapBpm(): number | null {
    return tapBpm(this.taps);
  }

  tap() {
    const now = performance.now() / 1000;
    if (this.taps.length && now - this.taps[this.taps.length - 1] > 2)
      this.taps = [];
    this.taps.push(now);
    if (this.taps.length > 32) this.taps.shift();
  }
}

function guessTiming(wave: SongWave): TimingGuess {
  const start = performance.now();
  const guess = docs.guess(
    editorClass().analyzeSong(wave.samples, wave.sampleRate),
  );
  return { ...guess, ms: performance.now() - start };
}
