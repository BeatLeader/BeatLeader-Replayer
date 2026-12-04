use crate::video::container::mp4::SampleEntry;
use crate::video::container::webm::{self, VideoCodec};

#[derive(Clone, Debug)]
pub(super) enum Codec {
    H264 {
        parameter_sets: Vec<Vec<u8>>,
        nal_length_size: i32,
    },
    Vp9 {
        vpcc: Vec<u8>,
        full_range: bool,
        matrix: u8,
        primaries: u8,
        transfer: u8,
    },
}

impl Codec {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Codec::H264 { .. } => "H.264",
            Codec::Vp9 { .. } => "VP9",
        }
    }

    /// avc1 / avc3 with an avcC (its SPS and PPS), or vp09 with a vpcC.
    pub(super) fn of_mp4_entry(entry: &SampleEntry) -> Result<Codec, String> {
        let fourcc = String::from_utf8_lossy(&entry.codec).into_owned();
        match &entry.codec {
            b"avc1" | b"avc3" if &entry.config_type == b"avcC" => {
                let config = &entry.config;
                let unreadable = || format!("the {fourcc} configuration cannot be read");
                let nal_length_size = i32::from(*config.get(4).ok_or_else(unreadable)? & 3) + 1;
                let mut parameter_sets = Vec::new();
                let mut at = 5;
                for kind in 0..2 {
                    let count_mask = if kind == 0 { 0x1f } else { 0xff };
                    let count = usize::from(*config.get(at).ok_or_else(unreadable)? & count_mask);
                    at += 1;
                    for _ in 0..count {
                        let len = usize::from(u16::from_be_bytes([
                            *config.get(at).ok_or_else(unreadable)?,
                            *config.get(at + 1).ok_or_else(unreadable)?,
                        ]));
                        parameter_sets.push(
                            config
                                .get(at + 2..at + 2 + len)
                                .ok_or_else(unreadable)?
                                .to_vec(),
                        );
                        at += 2 + len;
                    }
                }
                if parameter_sets.len() < 2 {
                    return Err(unreadable());
                }
                Ok(Codec::H264 {
                    parameter_sets,
                    nal_length_size,
                })
            }
            b"vp09" if &entry.config_type == b"vpcC" && entry.config.len() >= 12 => {
                let config = &entry.config;
                Ok(Codec::Vp9 {
                    vpcc: config.clone(),
                    full_range: config[6] & 1 == 1,
                    primaries: config[7],
                    transfer: config[8],
                    matrix: config[9],
                })
            }
            _ => Err(format!(
                "the video is {fourcc}, which the app does not decode on macOS (H.264 and VP9 only)"
            )),
        }
    }

    /// VP9 only, its record made from the first keyframe's header and the track's Colour.
    pub(super) fn of_webm_track(track: &webm::Track, bytes: &[u8]) -> Result<Codec, String> {
        match &track.codec {
            // iOS has no public VP9 decoder (the supplemental decoder's registration is macOS only)
            VideoCodec::Vp9 if cfg!(target_os = "ios") => {
                Err("the clip is VP9 (WebM), which iOS has no decoder for".into())
            }
            VideoCodec::Vp8 if cfg!(target_os = "ios") => {
                Err("the clip is VP8 (WebM), which iOS has no decoder for".into())
            }
            VideoCodec::Vp9 => {
                let key = track
                    .samples
                    .iter()
                    .find(|s| s.keyframe)
                    .ok_or("the VP9 track has no keyframe")?;
                let header =
                    crate::video::vp9::keyframe_header(&bytes[key.offset..key.offset + key.size])
                        .ok_or("the VP9 keyframe's header cannot be read")?;
                // the track's own Colour, else the header's colour space (ISO/IEC 23091-4 codes)
                let (header_primaries, header_transfer, header_matrix) = match header.color_space {
                    2 => (1, 1, 1),
                    1 | 3 => (6, 6, 6),
                    4 => (7, 7, 7),
                    5 => (9, 14, 9),
                    7 => (1, 13, 0),
                    _ => (2, 2, 2),
                };
                let primaries = track.colour.primaries.unwrap_or(header_primaries);
                let transfer = track.colour.transfer.unwrap_or(header_transfer);
                let matrix = track.colour.matrix.unwrap_or(header_matrix);
                let full_range = track.colour.range.map_or(header.full_range, |r| r == 2);
                let subsampling = match (header.subsampling_x, header.subsampling_y) {
                    (true, true) => 1,
                    (true, false) => 2,
                    _ => 3,
                };
                let pixels = header.width * header.height;
                let level = if pixels <= 1280 * 720 {
                    31
                } else if pixels <= 1920 * 1080 {
                    41
                } else {
                    51
                };
                // VPCodecConfigurationRecord version 1 (a full box's payload)
                let vpcc = vec![
                    1,
                    0,
                    0,
                    0,
                    header.profile,
                    level,
                    (header.bit_depth << 4) | (subsampling << 1) | u8::from(full_range),
                    primaries,
                    transfer,
                    matrix,
                    0,
                    0,
                ];
                Ok(Codec::Vp9 {
                    vpcc,
                    full_range,
                    matrix,
                    primaries,
                    transfer,
                })
            }
            VideoCodec::Vp8 => Err("the clip is VP8 (WebM), which macOS has no decoder for".into()),
            VideoCodec::Other(other) => Err(format!(
                "the clip is {other} (WebM), which the app does not decode on macOS (VP9 only)"
            )),
        }
    }
}
