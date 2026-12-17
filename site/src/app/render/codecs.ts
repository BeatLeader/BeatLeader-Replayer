// The encoders' configurations: the first one the browser takes.
import { AUDIO_BITRATE, AUDIO_RATE, avcCodecs } from "./spec.ts";

export type AudioCodec = "aac" | "opus";

export async function videoConfig(
  width: number,
  height: number,
  fps: number,
  bits: number,
): Promise<VideoEncoderConfig> {
  if (typeof VideoEncoder === "undefined")
    throw new Error("This browser has no video encoder (WebCodecs).");
  for (const codec of avcCodecs(width, height, fps))
    for (const hardwareAcceleration of [
      "prefer-hardware",
      "no-preference",
    ] as const) {
      const config: VideoEncoderConfig = {
        codec,
        width,
        height,
        bitrate: bits,
        framerate: fps,
        avc: { format: "avc" },
        latencyMode: "quality",
        bitrateMode: "variable",
        hardwareAcceleration,
      };
      try {
        const support = await VideoEncoder.isConfigSupported(config);
        if (support.supported) return config;
      } catch {}
    }
  throw new Error(`This browser cannot encode H.264 at ${width}x${height}.`);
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
