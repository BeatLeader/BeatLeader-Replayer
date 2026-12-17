// A video's size, frame rate and bitrate (crates/bsr-app's render spec), and the H.264 level they need.

export type Quality = "standard" | "high" | "best";

export const HEIGHTS = [720, 1080, 1440, 2160] as const;
export const FRAME_RATES = [30, 60, 120] as const;
export const QUALITIES: Quality[] = ["standard", "high", "best"];
export const QUALITY_LABELS: Record<Quality, string> = {
  standard: "Standard",
  high: "High",
  best: "Best",
};

const BITS_PER_PIXEL: Record<Quality, number> = {
  standard: 0.07,
  high: 0.12,
  best: 0.2,
};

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
  quality: Quality,
): number {
  return Math.min(2 ** 32 - 1, width * height * fps * BITS_PER_PIXEL[quality]);
}

// H.264 Table A-1: [level_idc, max frame size, max macroblocks per second]
const LEVELS: [number, number, number][] = [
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

// High, then Main, then Constrained Baseline
export function avcCodecs(
  width: number,
  height: number,
  fps: number,
): string[] {
  const frame = Math.ceil(width / 16) * Math.ceil(height / 16);
  const level = (LEVELS.find(
    ([, size, rate]) => frame <= size && frame * fps <= rate,
  ) || LEVELS[LEVELS.length - 1])[0];
  const hex = level.toString(16).padStart(2, "0");
  return [`avc1.6400${hex}`, `avc1.4d00${hex}`, `avc1.42e0${hex}`];
}

// A clip's GIF: its longer side, and its frame rate (whole hundredths of a second between frames, ../pkg-gif).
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
