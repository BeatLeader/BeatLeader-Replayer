//! A map's Ogg Vorbis song as a WAV test file, decoded with lewton as the app decodes it.
//! usage: cargo run --release -p bsr-app --example ogg2wav -- <in.egg> <out.wav> [u8|i16|i24|i32|f32] [mono] [every=<n>]
//!   i24 / i32 / f32 keep the decoded values exactly; `mono` keeps channel 0; `every=<n>` keeps every n-th frame at
//!   rate / n (no filter).

use std::io::Write;

const FORMAT_PCM: u16 = 1;
const FORMAT_IEEE_FLOAT: u16 = 3;

#[derive(Clone, Copy)]
enum SampleType {
    U8,
    I16,
    I24,
    I32,
    F32,
}

impl SampleType {
    fn parse(name: &str) -> SampleType {
        match name {
            "u8" => SampleType::U8,
            "i16" => SampleType::I16,
            "i24" => SampleType::I24,
            "i32" => SampleType::I32,
            "f32" => SampleType::F32,
            other => panic!("sample type {other}"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            SampleType::U8 => "u8",
            SampleType::I16 => "i16",
            SampleType::I24 => "i24",
            SampleType::I32 => "i32",
            SampleType::F32 => "f32",
        }
    }

    /// The WAV format tag and the bits per sample.
    fn format(self) -> (u16, u16) {
        match self {
            SampleType::U8 => (FORMAT_PCM, 8),
            SampleType::I16 => (FORMAT_PCM, 16),
            SampleType::I24 => (FORMAT_PCM, 24),
            SampleType::I32 => (FORMAT_PCM, 32),
            SampleType::F32 => (FORMAT_IEEE_FLOAT, 32),
        }
    }

    fn put(self, value: i16, data: &mut Vec<u8>) {
        match self {
            SampleType::U8 => data.push(((i32::from(value) >> 8) + 128) as u8),
            SampleType::I16 => data.extend_from_slice(&value.to_le_bytes()),
            SampleType::I24 => data.extend_from_slice(&(i32::from(value) << 8).to_le_bytes()[..3]),
            SampleType::I32 => data.extend_from_slice(&(i32::from(value) << 16).to_le_bytes()),
            SampleType::F32 => data.extend_from_slice(&(f32::from(value) / 32768.0).to_le_bytes()),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: ogg2wav <in.egg> <out.wav> [u8|i16|i24|i32|f32] [mono] [every=<n>]");
        std::process::exit(2);
    }
    let sample_type = SampleType::parse(args.get(2).map_or("i16", String::as_str));
    let mono = args.iter().any(|a| a == "mono");
    let every: usize = args
        .iter()
        .find_map(|a| a.strip_prefix("every="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let bytes = std::fs::read(&args[0]).expect("read the song");
    let mut reader =
        lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes)).expect("Ogg Vorbis");
    let channels = reader.ident_hdr.audio_channels.max(1) as usize;
    let rate = reader.ident_hdr.audio_sample_rate / every as u32;
    let mut frames: Vec<[i16; 2]> = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl().expect("decode") {
        for frame in packet.chunks_exact(channels) {
            frames.push([frame[0], if channels > 1 { frame[1] } else { frame[0] }]);
        }
    }
    let frames: Vec<[i16; 2]> = frames.into_iter().step_by(every).collect();
    let out_channels: u16 = if mono { 1 } else { 2 };
    let (format, bits) = sample_type.format();
    let mut data =
        Vec::with_capacity(frames.len() * usize::from(out_channels) * usize::from(bits / 8));
    for frame in &frames {
        for &value in &frame[..usize::from(out_channels)] {
            sample_type.put(value, &mut data);
        }
    }
    let align = out_channels * bits / 8;
    let mut out = Vec::with_capacity(data.len() + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format.to_le_bytes());
    out.extend_from_slice(&out_channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    out.extend_from_slice(&align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    std::fs::File::create(&args[1])
        .and_then(|mut f| f.write_all(&out))
        .expect("write the WAV");
    println!(
        "{} frames, {} Hz, {} ch, {}: {} bytes -> {}",
        frames.len(),
        rate,
        out_channels,
        sample_type.name(),
        out.len(),
        args[1]
    );
}
