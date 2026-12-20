// a dense channel has an onset near almost any time: every match is weighed against chance
import type { Channel, ChannelId, SongAnalysis } from "../analysis/types.ts";

export const SOUND_COLORS: Record<ChannelId, string> = {
  kick: "#ff8a3d",
  snare: "#ffd84a",
  hihat: "#6fe3ff",
  toms: "#ff6fb5",
  cymbals: "#b9a6ff",
  drums: "#ffb347",
  bass: "#7ee08a",
  vocals: "#f0a6ff",
  other: "#a0a8b8",
};

export const SOUND_ICONS: Record<ChannelId, string> = {
  kick: "drum-kick",
  snare: "drum-snare",
  hihat: "hihat",
  toms: "drum-toms",
  cymbals: "cymbal",
  drums: "drums",
  bass: "guitar",
  vocals: "microphone",
  other: "waveform",
};

export const DEFAULT_SOUNDS: ChannelId[] = [
  "kick",
  "snare",
  "hihat",
  "bass",
  "vocals",
];

// s, either side of a note
export const LINK_WINDOW = 0.03;
export const STRONG = 0.2;

export interface SoundLink {
  channel: ChannelId;
  index: number;
  // note time - onset time, s
  dt: number;
}

export function lowerBound(times: ArrayLike<number>, t: number): number {
  let lo = 0;
  let hi = times.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (times[mid] < t) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

export function nearestOnset(
  channel: Channel,
  t: number,
  window = LINK_WINDOW,
): number {
  const { times, strengths } = channel;
  let best = -1;
  let bestDt = window;
  for (
    let i = Math.max(0, lowerBound(times, t - window));
    i < times.length && times[i] <= t + window;
    i++
  ) {
    const dt = Math.abs(times[i] - t);
    if (strengths[i] >= STRONG && dt <= bestDt) {
      best = i;
      bestDt = dt;
    }
  }
  return best;
}

export function chance(
  channel: Channel,
  duration: number,
  window = LINK_WINDOW,
): number {
  let strong = 0;
  for (const s of channel.strengths) if (s >= STRONG) strong++;
  return 1 - Math.exp(-(strong / Math.max(1, duration)) * 2 * window);
}

export function chances(analysis: SongAnalysis): Map<ChannelId, number> {
  return new Map(
    analysis.channels.map((c) => [c.id, chance(c, analysis.duration)]),
  );
}

export function linkNote(
  t: number,
  channels: Channel[],
  chanceOf: Map<ChannelId, number>,
): SoundLink | null {
  let best: SoundLink | null = null;
  let bestScore = 0;
  for (const channel of channels) {
    const i = nearestOnset(channel, t);
    if (i < 0) continue;
    const dt = t - channel.times[i];
    const score =
      channel.strengths[i] *
      (1 - Math.abs(dt) / LINK_WINDOW) *
      (1 - (chanceOf.get(channel.id) ?? 0));
    if (score > bestScore) {
      bestScore = score;
      best = { channel: channel.id, index: i, dt };
    }
  }
  return best;
}

export interface Follow {
  channel: ChannelId;
  lift: number;
  offset: number;
  hits: number;
}

export function follows(
  times: number[],
  channels: Channel[],
  minLift = 0.35,
  minNotes = 8,
): Follow[] {
  if (times.length < minNotes) return [];
  const t0 = times[0] - 0.5;
  const t1 = times[times.length - 1] + 0.5;
  const out: Follow[] = [];
  for (const channel of channels) {
    let strong = 0;
    for (
      let i = lowerBound(channel.times, t0);
      i < channel.times.length && channel.times[i] <= t1;
      i++
    )
      if (channel.strengths[i] >= STRONG) strong++;
    const c = 1 - Math.exp(-(strong / (t1 - t0)) * 2 * LINK_WINDOW);
    const offsets: number[] = [];
    for (const t of times) {
      const i = nearestOnset(channel, t);
      if (i >= 0) offsets.push(t - channel.times[i]);
    }
    const lift = (offsets.length / times.length - c) / Math.max(1e-6, 1 - c);
    if (lift < minLift) continue;
    offsets.sort((a, b) => a - b);
    out.push({
      channel: channel.id,
      lift,
      offset: offsets[offsets.length >> 1],
      hits: offsets.length,
    });
  }
  return out.sort((a, b) => b.lift - a.lift);
}
