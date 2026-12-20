// PCM 8/16/24/32-bit or float 32/64, mixed to mono
export function decodeWav(bytes: ArrayBuffer | Uint8Array): {
  samples: Float32Array;
  rate: number;
} {
  const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  const v = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  const tag = (o: number) => String.fromCharCode(...u8.subarray(o, o + 4));
  if (tag(0) !== "RIFF" || tag(8) !== "WAVE") throw new Error("not a WAV");
  let fmt: {
    format: number;
    channels: number;
    rate: number;
    bits: number;
  } | null = null;
  for (let o = 12; o + 8 <= u8.length;) {
    const id = tag(o);
    const size = v.getUint32(o + 4, true);
    const body = o + 8;
    if (id === "fmt ") {
      let format = v.getUint16(body, true);
      // WAVE_FORMAT_EXTENSIBLE: the subformat's first two bytes
      if (format === 0xfffe) format = v.getUint16(body + 24, true);
      fmt = {
        format,
        channels: v.getUint16(body + 2, true),
        rate: v.getUint32(body + 4, true),
        bits: v.getUint16(body + 14, true),
      };
    } else if (id === "data") {
      if (!fmt) throw new Error("WAV: data before fmt");
      const { format, channels, rate, bits } = fmt;
      const width = bits / 8;
      const frames = Math.floor(
        Math.min(size, u8.length - body) / (width * channels),
      );
      const read = (at: number): number => {
        if (format === 3)
          return bits === 64 ? v.getFloat64(at, true) : v.getFloat32(at, true);
        if (bits === 16) return v.getInt16(at, true) / 32768;
        if (bits === 24)
          return (
            (v.getUint8(at) |
              (v.getUint8(at + 1) << 8) |
              (v.getInt8(at + 2) << 16)) /
            8388608
          );
        if (bits === 32) return v.getInt32(at, true) / 2147483648;
        if (bits === 8) return (v.getUint8(at) - 128) / 128;
        throw new Error(`WAV: ${bits}-bit PCM`);
      };
      if (format !== 1 && format !== 3)
        throw new Error(`WAV: format ${format}`);
      const samples = new Float32Array(frames);
      for (let i = 0; i < frames; i++) {
        let sum = 0;
        for (let c = 0; c < channels; c++)
          sum += read(body + (i * channels + c) * width);
        samples[i] = sum / channels;
      }
      return { samples, rate };
    }
    o = body + size + (size & 1);
  }
  throw new Error("WAV: no data chunk");
}
