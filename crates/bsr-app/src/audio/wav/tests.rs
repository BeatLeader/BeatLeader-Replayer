use super::{Wav, FORMAT_EXTENSIBLE, FORMAT_IEEE_FLOAT, FORMAT_PCM};

/// A WAV file's bytes: `format` (with `sub_format` when extensible), the frames' raw sample bytes, and an optional
/// odd-sized chunk before the data (the padding rule).
pub(in crate::audio) fn wav_bytes(
    format: u16,
    sub_format: u16,
    channels: u16,
    rate: u32,
    bits: u16,
    data: &[u8],
    odd_chunk: bool,
) -> Vec<u8> {
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&format.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&rate.to_le_bytes());
    let align = channels * bits / 8;
    fmt.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    fmt.extend_from_slice(&align.to_le_bytes());
    fmt.extend_from_slice(&bits.to_le_bytes());
    if format == FORMAT_EXTENSIBLE {
        fmt.extend_from_slice(&22u16.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        fmt.extend_from_slice(&3u32.to_le_bytes());
        fmt.extend_from_slice(&sub_format.to_le_bytes());
        fmt.extend_from_slice(&[0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
    }
    let mut body = b"WAVE".to_vec();
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    body.extend_from_slice(&fmt);
    if odd_chunk {
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&3u32.to_le_bytes());
        body.extend_from_slice(&[1, 2, 3, 0]);
    }
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(data.len() as u32).to_le_bytes());
    body.extend_from_slice(data);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn all_frames(bytes: &[u8]) -> (Wav, Vec<[f32; 2]>) {
    let wav = Wav::parse(bytes).unwrap();
    let frames = (0..wav.frames()).map(|i| wav.frame(bytes, i)).collect();
    (wav, frames)
}

#[test]
fn reads_each_sample_type() {
    // 8-bit unsigned, mono
    let (wav, frames) = all_frames(&wav_bytes(
        FORMAT_PCM,
        0,
        1,
        22050,
        8,
        &[0, 128, 255, 64],
        false,
    ));
    assert_eq!((wav.rate, wav.channels), (22050, 1));
    assert_eq!(
        frames,
        vec![
            [-1.0, -1.0],
            [0.0, 0.0],
            [127.0 / 128.0, 127.0 / 128.0],
            [-0.5, -0.5]
        ]
    );
    // 16-bit stereo
    let data: Vec<u8> = [i16::MIN, i16::MAX, 0, -16384]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let (_, frames) = all_frames(&wav_bytes(FORMAT_PCM, 0, 2, 44100, 16, &data, false));
    assert_eq!(frames, vec![[-1.0, 32767.0 / 32768.0], [0.0, -0.5]]);
    // 24-bit stereo, with an odd chunk before the data
    let data: Vec<u8> = [-8_388_608i32, 8_388_607, 4_194_304, -1]
        .iter()
        .flat_map(|v| v.to_le_bytes()[..3].to_vec())
        .collect();
    let (_, frames) = all_frames(&wav_bytes(FORMAT_PCM, 0, 2, 48000, 24, &data, true));
    assert_eq!(
        frames,
        vec![
            [-1.0, (8_388_607.0 / 8_388_608.0f64) as f32],
            [0.5, (-1.0 / 8_388_608.0f64) as f32]
        ]
    );
    // 32-bit integers
    let data: Vec<u8> = [i32::MIN, 1 << 30]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let (_, frames) = all_frames(&wav_bytes(FORMAT_PCM, 0, 2, 96000, 32, &data, false));
    assert_eq!(frames, vec![[-1.0, 0.5]]);
    // 32-bit floats, extensible, 4 channels (channels 0 and 1 play)
    let data: Vec<u8> = [0.25f32, -0.75, 9.0, 9.0, 1.5, 0.0, 9.0, 9.0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let (wav, frames) = all_frames(&wav_bytes(
        FORMAT_EXTENSIBLE,
        FORMAT_IEEE_FLOAT,
        4,
        32000,
        32,
        &data,
        false,
    ));
    assert_eq!(wav.channels, 4);
    assert_eq!(frames, vec![[0.25, -0.75], [1.5, 0.0]]);
    // 64-bit floats
    let data: Vec<u8> = [0.125f64, -0.5]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let (_, frames) = all_frames(&wav_bytes(FORMAT_IEEE_FLOAT, 0, 1, 8000, 64, &data, false));
    assert_eq!(frames, vec![[0.125, 0.125], [-0.5, -0.5]]);
    // PCM in an extensible header
    let data: Vec<u8> = [16384i16, -16384]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let (_, frames) = all_frames(&wav_bytes(
        FORMAT_EXTENSIBLE,
        FORMAT_PCM,
        2,
        44100,
        16,
        &data,
        false,
    ));
    assert_eq!(frames, vec![[0.5, -0.5]]);
}

#[test]
fn refuses_and_trims() {
    assert!(Wav::parse(b"RIFF\0\0\0\0WAVEdata\0\0\0\0").is_err());
    assert!(Wav::parse(&wav_bytes(2, 0, 2, 44100, 4, &[0; 8], false))
        .unwrap_err()
        .contains("compressed"));
    assert!(Wav::parse(&wav_bytes(FORMAT_PCM, 0, 2, 44100, 12, &[0; 6], false)).is_err());
    // a data size past the file's end (a recording's header) and a partial last frame: the whole frames there
    let data: Vec<u8> = [1000i16, 2000, 3000]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let mut bytes = wav_bytes(FORMAT_PCM, 0, 2, 44100, 16, &data, false);
    let n = bytes.len();
    bytes[n - 6 - 4..n - 6].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
    let (wav, frames) = all_frames(&bytes);
    assert_eq!(wav.frames(), 1);
    assert_eq!(frames, vec![[1000.0 / 32768.0, 2000.0 / 32768.0]]);
}

#[test]
fn recording_reads_back() {
    // Beside the test binary, in the target folder.
    let path = std::env::current_exe()
        .unwrap()
        .with_file_name(format!("bsr-recording-test-{}.wav", std::process::id()));
    let mut writer = super::WavWriter::create(path, 48000).unwrap();
    writer.write(&[0.25, -0.5, 1.5, 0.0]);
    writer.write(&[-1.0, 0.125]);
    let path = writer.finish().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let (wav, frames) = all_frames(&bytes);
    assert_eq!((wav.rate, wav.channels), (48000, 2));
    assert_eq!(frames, vec![[0.25, -0.5], [1.5, 0.0], [-1.0, 0.125]]);
}
