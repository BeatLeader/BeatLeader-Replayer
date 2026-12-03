//! A map's Ogg Vorbis song as a WAV test file, decoded with lewton as the app decodes it.
//! usage: cargo run --release -p bsr-app --example ogg2wav -- <in.egg> <out.wav> [u8|i16|i24|i32|f32] [mono] [every=<n>]
//!   i24 / i32 / f32 keep the decoded values exactly; `mono` keeps channel 0; `every=<n>` keeps every n-th frame at
//!   rate / n (no filter).

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: ogg2wav <in.egg> <out.wav> [u8|i16|i24|i32|f32] [mono] [every=<n>]");
        std::process::exit(2);
    }
    let kind = args.get(2).map_or("i16", String::as_str);
    let mono = args.iter().any(|a| a == "mono");
    let every: usize = args
        .iter()
        .find_map(|a| a.strip_prefix("every="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let bytes = std::fs::read(&args[0]).expect("read the song");
    let mut r =
        lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes)).expect("Ogg Vorbis");
    let channels = r.ident_hdr.audio_channels.max(1) as usize;
    let rate = r.ident_hdr.audio_sample_rate / every as u32;
    let mut frames: Vec<[i16; 2]> = Vec::new();
    while let Some(p) = r.read_dec_packet_itl().expect("decode") {
        for f in p.chunks_exact(channels) {
            frames.push([f[0], if channels > 1 { f[1] } else { f[0] }]);
        }
    }
    let frames: Vec<[i16; 2]> = frames.into_iter().step_by(every).collect();
    let out_ch: u16 = if mono { 1 } else { 2 };
    let (tag, bits): (u16, u16) = match kind {
        "u8" => (1, 8),
        "i16" => (1, 16),
        "i24" => (1, 24),
        "i32" => (1, 32),
        "f32" => (3, 32),
        k => panic!("sample type {k}"),
    };
    let mut data = Vec::with_capacity(frames.len() * usize::from(out_ch) * usize::from(bits / 8));
    for f in &frames {
        for &v in &f[..usize::from(out_ch)] {
            match kind {
                "u8" => data.push(((i32::from(v) >> 8) + 128) as u8),
                "i16" => data.extend_from_slice(&v.to_le_bytes()),
                "i24" => data.extend_from_slice(&(i32::from(v) << 8).to_le_bytes()[..3]),
                "i32" => data.extend_from_slice(&(i32::from(v) << 16).to_le_bytes()),
                _ => data.extend_from_slice(&(f32::from(v) / 32768.0).to_le_bytes()),
            }
        }
    }
    let align = out_ch * bits / 8;
    let mut out = Vec::with_capacity(data.len() + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&out_ch.to_le_bytes());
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
        "{} frames, {} Hz, {} ch, {kind}: {} bytes -> {}",
        frames.len(),
        rate,
        out_ch,
        out.len(),
        args[1]
    );
}
