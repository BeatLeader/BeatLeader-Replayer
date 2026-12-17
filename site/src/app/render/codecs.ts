// The encoders' configurations: the first one the browser takes.
import {
  AUDIO_BITRATE,
  AUDIO_RATE,
  CODEC_LABELS,
  VIDEO_CODECS,
  codecStrings,
  type VideoCodec,
} from "./spec.ts";

export type AudioCodec = "aac" | "opus";

// length-prefixed NAL units and a decoder configuration record, as the MP4 takes them
type EncoderConfig = VideoEncoderConfig & { hevc?: { format: "hevc" } };

export interface CodecChoice {
  codec: VideoCodec;
  hardware: boolean;
}

async function supported(
  codec: VideoCodec,
  width: number,
  height: number,
  fps: number,
  bits: number,
  hardwareAcceleration: HardwareAcceleration,
): Promise<EncoderConfig | null> {
  for (const name of codecStrings(codec, width, height, fps)) {
    const config: EncoderConfig = {
      codec: name,
      width,
      height,
      bitrate: bits,
      framerate: fps,
      latencyMode: "quality",
      bitrateMode: "variable",
      hardwareAcceleration,
    };
    if (codec === "h264") config.avc = { format: "avc" };
    if (codec === "hevc") config.hevc = { format: "hevc" };
    try {
      const support = await VideoEncoder.isConfigSupported(config);
      if (support.supported) return config;
    } catch {}
  }
  return null;
}

export async function videoConfig(
  codec: VideoCodec,
  width: number,
  height: number,
  fps: number,
  bits: number,
): Promise<VideoEncoderConfig> {
  if (typeof VideoEncoder === "undefined")
    throw new Error("This browser has no video encoder (WebCodecs).");
  for (const acceleration of ["prefer-hardware", "no-preference"] as const) {
    const config = await supported(
      codec,
      width,
      height,
      fps,
      bits,
      acceleration,
    );
    if (config) return config;
  }
  throw new Error(
    `This browser cannot encode ${CODEC_LABELS[codec]} at ${width}x${height}.`,
  );
}

// The codecs this browser encodes at that size and rate, the GPU's or else its own.
export async function videoCodecs(
  width: number,
  height: number,
  fps: number,
  bits: number,
): Promise<CodecChoice[]> {
  if (typeof VideoEncoder === "undefined") return [];
  const choices = await Promise.all(
    VIDEO_CODECS.map(async (codec): Promise<CodecChoice | null> => {
      if (await supported(codec, width, height, fps, bits, "prefer-hardware"))
        return { codec, hardware: true };
      if (await supported(codec, width, height, fps, bits, "no-preference"))
        return { codec, hardware: false };
      return null;
    }),
  );
  return choices.filter((choice) => choice !== null);
}

export async function audioConfig(): Promise<{
  codec: AudioCodec;
  config: AudioEncoderConfig;
} | null> {
  if (typeof AudioEncoder === "undefined") return null;
  const base = {
    sampleRate: AUDIO_RATE,
    numberOfChannels: 2,
    bitrate: AUDIO_BITRATE,
  };
  for (const [codec, config] of [
    ["aac", { ...base, codec: "mp4a.40.2", aac: { format: "aac" } }],
    ["opus", { ...base, codec: "opus" }],
  ] as const) {
    try {
      const support = await AudioEncoder.isConfigSupported(config);
      if (support.supported) return { codec, config };
    } catch {}
  }
  return null;
}

export function bytesOf(source: AllowSharedBufferSource): Uint8Array {
  return ArrayBuffer.isView(source)
    ? new Uint8Array(
        source.buffer,
        source.byteOffset,
        source.byteLength,
      ).slice()
    : new Uint8Array(source as ArrayBuffer).slice();
}
