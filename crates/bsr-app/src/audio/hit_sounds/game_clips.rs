use std::sync::Arc;

use crate::audio::mixer::Clip;

const MAGIC: &[u8] = b"BSSFX1";
/// The magic padded to 8 bytes, then the header's length.
const HEADER_LENGTH_AT: usize = 8;
const HEADER_AT: usize = 12;
const DEFAULT_RATE: f64 = 44100.0;

/// The game's cut sounds: b"BSSFX1\0\0", u32 header length, the JSON header, int16 samples.
pub(crate) struct GameClips {
    pub(in crate::audio) long: Vec<Arc<Clip>>,
    pub(in crate::audio) short: Vec<Arc<Clip>>,
    pub(in crate::audio) bad: Vec<Arc<Clip>>,
}

pub(crate) fn parse_game_clips(bytes: &[u8]) -> Result<GameClips, String> {
    if bytes.len() < HEADER_AT || !bytes.starts_with(MAGIC) {
        return Err("not a game clips file".into());
    }
    let header_length = u32::from_le_bytes(crate::bytes::array(bytes, HEADER_LENGTH_AT)) as usize;
    let header_bytes = bytes
        .get(HEADER_AT..HEADER_AT + header_length)
        .ok_or("a game clips file cut short")?;
    let header: serde_json::Value =
        serde_json::from_slice(header_bytes).map_err(|e| e.to_string())?;
    let samples_start = HEADER_AT + header_length;
    let rate = header["rate"].as_f64().unwrap_or(DEFAULT_RATE);
    let mut clips = GameClips {
        long: Vec::new(),
        short: Vec::new(),
        bad: Vec::new(),
    };
    for entry in header["clips"].as_array().ok_or("no clips")? {
        let samples = entry["samples"].as_u64().unwrap_or(0) as usize;
        let offset = samples_start + entry["offset"].as_u64().unwrap_or(0) as usize;
        let data = bytes
            .get(offset..offset + 2 * samples)
            .ok_or("a game clip past the file's end")?;
        let mut pcm = Vec::with_capacity(samples * 2);
        for sample in data.as_chunks::<2>().0 {
            let value = i16::from_le_bytes([sample[0], sample[1]]) as f32 / 32768.0;
            pcm.push(value);
            pcm.push(value);
        }
        let clip = Arc::new(Clip { rate, pcm });
        match entry["set"].as_str() {
            Some("long") => clips.long.push(clip),
            Some("short") => clips.short.push(clip),
            _ => clips.bad.push(clip),
        }
    }
    Ok(clips)
}
