export type StemId = "drums" | "bass" | "vocals" | "other";
export type DrumId = "kick" | "snare" | "hihat" | "toms" | "cymbals";
export type ChannelId = StemId | DrumId;

export interface Channel {
  id: ChannelId;
  label: string;
  parent?: StemId;
  // song seconds, ascending
  times: Float32Array;
  // 0..1 within the channel
  strengths: Float32Array;
}

export interface Stem {
  id: StemId;
  samples: Float32Array;
  rate: number;
}

export interface SongAnalysis {
  version: 1;
  duration: number;
  models: Record<string, string>;
  channels: Channel[];
  stems: Stem[];
  beats: Float32Array;
  downbeats: Float32Array;
}

export interface AnalysisProgress {
  stage: string;
  done: number;
}
