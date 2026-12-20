import type { DrumHits } from "./pipeline-worker.ts";
import type { Channel, DrumId } from "./types.ts";

const DRUM_CHANNELS: { id: DrumId; label: string }[] = [
  { id: "kick", label: "Kick" },
  { id: "snare", label: "Snare" },
  { id: "hihat", label: "Hi-hat" },
  { id: "toms", label: "Toms" },
  { id: "cymbals", label: "Cymbals" },
];

// the activation at the hit over the channel's strongest
export function normalized(values: Float32Array): Float32Array {
  let max = 0;
  for (const v of values) max = Math.max(max, v);
  return max > 0 ? values.map((v) => v / max) : values.slice();
}

export function drumChannels(hits: DrumHits): Channel[] {
  return DRUM_CHANNELS.map(({ id, label }) => ({
    id,
    label,
    parent: "drums",
    times: hits.times[id],
    strengths: normalized(hits.activations[id]),
  }));
}
