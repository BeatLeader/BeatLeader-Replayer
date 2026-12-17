// A video's size, frame rate, codec and bitrate (crates/bsr-app's render options), and the codec level they need.

export type Quality = "standard" | "high" | "best" | "custom";
type Preset = Exclude<Quality, "custom">;
export type VideoCodec = "h264" | "hevc" | "vp9" | "av1";

export const HEIGHTS = [720, 1080, 1440, 2160] as const;
export const FRAME_RATES = [30, 60, 120] as const;
export const QUALITIES: Quality[] = ["standard", "high", "best", "custom"];
export const QUALITY_LABELS: Record<Quality, string> = {
  standard: "Standard",
  high: "High",
  best: "Best",
  custom: "Custom",
};
export const VIDEO_CODECS: VideoCodec[] = ["h264", "hevc", "vp9", "av1"];
export const CODEC_LABELS: Record<VideoCodec, string> = {
  h264: "H.264",
  hevc: "HEVC",
  vp9: "VP9",
  av1: "AV1",
};

const BITS_PER_PIXEL: Record<Preset, number> = {
  standard: 0.07,
  high: 0.12,
  best: 0.2,
};

// The Bitrate slider: logarithmic over these.
export const BITRATE_MIN_KBPS = 1000;
export const BITRATE_MAX_KBPS = 200000;
export const BITRATE_STEPS = 1000;

// a song mastered to full scale has hit sounds over it at 1, and clips
export const RENDER_VOLUME = 0.5;
export const AUDIO_RATE = 48000;
export const AUDIO_BITRATE = 192000;

// 16:9, even (4:2:0 chroma)
export function sizeOfHeight(height: number): [number, number] {
  return [Math.floor((height * 16) / 9) & ~1, height & ~1];
}

export function bitrate(
  width: number,
  height: number,
  fps: number,
  quality: Preset,
): number {
  return Math.floor(
    Math.min(2 ** 32 - 1, width * height * fps * BITS_PER_PIXEL[quality]),
  );
}

// bits per second: Custom's own (in kbps; the High preset's until one is set), else the preset's
export function videoBitrate(
  height: number,
  fps: number,
  quality: Quality,
  customKbps: number | null,
): number {
  if (quality === "custom" && customKbps !== null) return customKbps * 1000;
  const [width, h] = sizeOfHeight(height);
  return bitrate(width, h, fps, quality === "custom" ? "high" : quality);
}

export function kbpsAt(position: number): number {
  const t = Math.min(1, Math.max(0, position / BITRATE_STEPS));
  const kbps = BITRATE_MIN_KBPS * (BITRATE_MAX_KBPS / BITRATE_MIN_KBPS) ** t;
  return kbps < 10000
    ? Math.round(kbps / 100) * 100
    : Math.round(kbps / 1000) * 1000;
}

export function positionOf(kbps: number): number {
  const t =
    Math.log(kbps / BITRATE_MIN_KBPS) /
    Math.log(BITRATE_MAX_KBPS / BITRATE_MIN_KBPS);
  return Math.round(Math.min(1, Math.max(0, t)) * BITRATE_STEPS);
}

export function bitrateText(kbps: number): string {
  return kbps < 10000
    ? `${(kbps / 1000).toFixed(1)} Mbps`
    : `${Math.round(kbps / 1000)} Mbps`;
}

// the video's and the sound's bytes over `seconds`
export function sizeText(bitsPerSecond: number, seconds: number): string {
  const bytes = ((bitsPerSecond + AUDIO_BITRATE) * seconds) / 8;
  const mb = bytes / 1e6;
  if (mb < 10) return `${mb.toFixed(1)} MB`;
  if (mb < 1000) return `${Math.round(mb)} MB`;
  return `${(bytes / 1e9).toFixed(1)} GB`;
}

// [level, max frame size, max rate]: the first that takes `size` at `rate`, else the highest
function levelOf(
  levels: [number, number, number][],
  size: number,
  rate: number,
): number {
  return (levels.find(
    ([, maxSize, maxRate]) => size <= maxSize && rate <= maxRate,
  ) || levels[levels.length - 1])[0];
}

// H.264 Table A-1: [level_idc, max frame size, max macroblocks per second]
const AVC_LEVELS: [number, number, number][] = [
  [31, 3600, 108000],
  [32, 5120, 216000],
  [40, 8192, 245760],
  [42, 8704, 522240],
  [50, 22080, 589824],
  [51, 36864, 983040],
  [52, 36864, 2073600],
  [60, 139264, 4177920],
  [61, 139264, 8355840],
  [62, 139264, 16711680],
];

// H.265 Table A.8: [general_level_idc, MaxLumaPs, MaxLumaSr]
const HEVC_LEVELS: [number, number, number][] = [
  [93, 983040, 33177600],
  [120, 2228224, 66846720],
  [123, 2228224, 133693440],
  [150, 8912896, 267386880],
  [153, 8912896, 534773760],
  [156, 8912896, 1069547520],
  [180, 35651584, 1069547520],
  [183, 35651584, 2139095040],
  [186, 35651584, 4278190080],
];

// VP9 levels: [level × 10, max picture size, max luma sample rate]
const VP9_LEVELS: [number, number, number][] = [
  [31, 983040, 36864000],
  [40, 2228224, 83558400],
  [41, 2228224, 160432128],
  [50, 8912896, 311951360],
  [51, 8912896, 588251136],
  [52, 8912896, 1176502272],
  [60, 35651584, 1176502272],
  [61, 35651584, 2353004544],
  [62, 35651584, 4706009088],
];

// AV1 Annex A.3: [seq_level_idx, MaxPicSize, MaxDisplayRate]
const AV1_LEVELS: [number, number, number][] = [
  [5, 1065024, 31950720],
  [8, 2359296, 70778880],
  [9, 2359296, 141557760],
  [12, 8912896, 267386880],
  [13, 8912896, 534773760],
  [14, 8912896, 1069547520],
  [16, 35651584, 1069547520],
  [17, 35651584, 2139095040],
  [18, 35651584, 4278190080],
];

// The codec strings to try, in order: H.264 High, then Main, then Constrained Baseline; the others' Main 8-bit 4:2:0.
export function codecStrings(
  codec: VideoCodec,
  width: number,
  height: number,
  fps: number,
): string[] {
  const pixels = width * height;
  const two = (level: number) => level.toString().padStart(2, "0");
  switch (codec) {
    case "h264": {
      const frame = Math.ceil(width / 16) * Math.ceil(height / 16);
      const level = levelOf(AVC_LEVELS, frame, frame * fps);
      const hex = level.toString(16).padStart(2, "0");
      return [`avc1.6400${hex}`, `avc1.4d00${hex}`, `avc1.42e0${hex}`];
    }
    case "hevc":
      return [`hvc1.1.6.L${levelOf(HEVC_LEVELS, pixels, pixels * fps)}.B0`];
    case "vp9":
      return [`vp09.00.${two(levelOf(VP9_LEVELS, pixels, pixels * fps))}.08`];
    case "av1":
      return [`av01.0.${two(levelOf(AV1_LEVELS, pixels, pixels * fps))}M.08`];
  }
}

// A clip's file: an animated WebP (the default) or a GIF.
export const CLIP_FORMATS = ["webp", "gif"] as const;
export type ClipFormat = (typeof CLIP_FORMATS)[number];
export const CLIP_FILES: Record<ClipFormat, { label: string; type: string }> = {
  webp: { label: "WebP", type: "image/webp" },
  gif: { label: "GIF", type: "image/gif" },
};

// A clip's longer side, and its frame rate (a GIF's frames are whole hundredths of a second apart, ../pkg-gif).
export const CLIP_SIZES = [320, 480, 640] as const;
export const CLIP_RATES = [15, 25, 30] as const;

// Fractions of the view's width and height.
export interface ClipRect {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

// The clip of `rect` of a view `aspect` (width / height) wide, `size` on its longer side.
export function clipSize(
  rect: ClipRect,
  aspect: number,
  size: number,
): [number, number] {
  const w = (rect.x1 - rect.x0) * aspect;
  const h = rect.y1 - rect.y0;
  return w >= h
    ? [size, Math.max(1, Math.round((size * h) / w))]
    : [Math.max(1, Math.round((size * w) / h)), size];
}
