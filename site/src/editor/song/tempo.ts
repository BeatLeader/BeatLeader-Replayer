// the guess's octave stays: it follows mappers' convention, the beat model's does not

export interface Tempo {
  bpm: number;
  firstBeat: number;
}

export interface TempoGuess {
  confidence: number;
  alternatives: [number, number][];
}

export interface TempoAdvice {
  heard: number;
  bpm: number;
  shift: number;
}

// below it the guess is right about half the time
const UNSURE = 0.7;
const OCTAVES = [1, 2, 0.5];

export function beatsBpm(beats: Float32Array): number | null {
  if (beats.length < 16) return null;
  const gaps: number[] = [];
  for (let i = 1; i < beats.length; i++) gaps.push(beats[i] - beats[i - 1]);
  gaps.sort((a, b) => a - b);
  const median = gaps[gaps.length >> 1];
  return median > 0 ? 60 / median : null;
}

export function octaveOf(bpm: number, heard: number): number | null {
  return OCTAVES.find((k) => Math.abs((heard * k) / bpm - 1) < 0.03) ?? null;
}

export function beatPhase(
  beats: Float32Array,
  tempo: Tempo,
): { at: number; steady: number } {
  let x = 0;
  let y = 0;
  for (const t of beats) {
    const a = (2 * Math.PI * (t - tempo.firstBeat) * tempo.bpm) / 60;
    x += Math.cos(a);
    y += Math.sin(a);
  }
  const n = Math.max(1, beats.length);
  const at = (Math.atan2(y, x) / (2 * Math.PI) + 1) % 1;
  return { at, steady: Math.hypot(x, y) / n };
}

const SHIFTS: [number, number][] = [
  [0.5, 0.5],
  [0.25, 0.25],
  [0.75, -0.25],
];

export function tempoAdvice(
  beats: Float32Array,
  tempo: Tempo,
  guess: TempoGuess | null,
): TempoAdvice | null {
  const heard = beatsBpm(beats);
  if (!heard) return null;
  let bpm = tempo.bpm;
  if (octaveOf(bpm, heard) === null && guess && guess.confidence < UNSURE)
    bpm =
      guess.alternatives
        .map(([alternative]) => alternative)
        .find((alternative) => octaveOf(alternative, heard) !== null) ?? bpm;
  if (octaveOf(bpm, heard) === null) return { heard, bpm, shift: 0 };
  const { at, steady } = beatPhase(beats, { bpm, firstBeat: tempo.firstBeat });
  const shift =
    steady < 0.6
      ? 0
      : (SHIFTS.find(([mark]) => Math.abs(at - mark) < 0.06)?.[1] ?? 0);
  return { heard, bpm, shift };
}
