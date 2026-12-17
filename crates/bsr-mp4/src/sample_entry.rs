use shiguredo_mp4::{
    bitstream::{aac, opus},
    boxes::{Avc1Box, AvccBox, SampleEntry, UnknownBox, VisualSampleEntryFields},
    BoxSize, BoxType, Decode, Uint,
};

use crate::{Audio, Error, Result, Video};

/// 8-bit 4:2:0 (as WebCodecs encodes): some encoders' High profile records lack the chroma format and bit depths the
/// box needs.
pub(crate) fn avc1(video: &Video) -> Result<Avc1Box> {
    let mut boxed = (8 + video.avc_config.len() as u32).to_be_bytes().to_vec();
    boxed.extend_from_slice(b"avcC");
    boxed.extend_from_slice(video.avc_config);
    let (mut avcc_box, _) = AvccBox::decode(&boxed)?;
    let (sps_list, pps_list) = parameter_sets(
        video.keyframe,
        avcc_box.length_size_minus_one.get() as usize + 1,
    );
    if let Some(sps) = sps_list.first() {
        avcc_box.avc_profile_indication = sps[1];
        avcc_box.profile_compatibility = sps[2];
        avcc_box.avc_level_indication = sps[3];
        avcc_box.sps_list = sps_list;
        if !pps_list.is_empty() {
            avcc_box.pps_list = pps_list;
        }
    }
    if !matches!(avcc_box.avc_profile_indication, 66 | 77 | 88) {
        avcc_box.chroma_format.get_or_insert(Uint::new(1));
        avcc_box.bit_depth_luma_minus8.get_or_insert(Uint::new(0));
        avcc_box.bit_depth_chroma_minus8.get_or_insert(Uint::new(0));
    }
    Ok(Avc1Box {
        visual: VisualSampleEntryFields {
            data_reference_index: VisualSampleEntryFields::DEFAULT_DATA_REFERENCE_INDEX,
            width: video.width,
            height: video.height,
            horizresolution: VisualSampleEntryFields::DEFAULT_HORIZRESOLUTION,
            vertresolution: VisualSampleEntryFields::DEFAULT_VERTRESOLUTION,
            frame_count: VisualSampleEntryFields::DEFAULT_FRAME_COUNT,
            compressorname: VisualSampleEntryFields::NULL_COMPRESSORNAME,
            depth: VisualSampleEntryFields::DEFAULT_DEPTH,
        },
        avcc_box,
        unknown_boxes: vec![bt709_colr()],
    })
}

/// The SPS (type 7, at least 4 bytes) and PPS (type 8) NAL units of a length-prefixed sample.
fn parameter_sets(sample: &[u8], length_size: usize) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let (mut sps_list, mut pps_list) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at + length_size <= sample.len() {
        let size = sample[at..at + length_size]
            .iter()
            .fold(0usize, |size, &byte| size << 8 | byte as usize);
        at += length_size;
        let Some(nal) = sample.get(at..at + size) else {
            break;
        };
        match nal.first().map(|header| header & 0x1f) {
            Some(7) if nal.len() >= 4 => sps_list.push(nal.to_vec()),
            Some(8) => pps_list.push(nal.to_vec()),
            _ => {}
        }
        at += size;
    }
    (sps_list, pps_list)
}

/// nclx: primaries, transfer and matrix 1 (BT.709), limited range.
fn bt709_colr() -> UnknownBox {
    let payload = [b'n', b'c', b'l', b'x', 0, 1, 0, 1, 0, 1, 0];
    let box_type = BoxType::Normal(*b"colr");
    UnknownBox {
        box_type,
        box_size: BoxSize::with_payload_size(box_type, payload.len() as u64),
        payload: payload.to_vec(),
    }
}

pub(crate) fn audio(audio: &Audio) -> Result<SampleEntry> {
    Ok(match audio {
        Audio::Aac { config, bitrate } => {
            let config = aac::parse_audio_specific_config(config)?;
            SampleEntry::Mp4a(aac::build_mp4a_box(
                &config,
                &aac::Mp4aSampleEntryConfig {
                    es_id: 1,
                    buffer_size_db: 0,
                    max_bitrate: *bitrate,
                    avg_bitrate: *bitrate,
                },
            )?)
        }
        Audio::Opus { head } => SampleEntry::Opus(opus::build_opus_box(&opus_config(head)?)),
    })
}

/// OpusHead: magic 8, version 1, channels 1, pre-skip u16, input rate u32, gain i16, all LE.
fn opus_config(head: &[u8]) -> Result<opus::OpusSampleEntryConfig> {
    if head.len() < 19 || &head[..8] != b"OpusHead" {
        return Err(Error::Config("not an Opus identification header"));
    }
    let channel_count = match head[9] {
        1 => opus::ChannelCount::Mono,
        2 => opus::ChannelCount::Stereo,
        _ => return Err(Error::Config("Opus with more than two channels")),
    };
    Ok(opus::OpusSampleEntryConfig {
        channel_count,
        pre_skip: u16::from_le_bytes([head[10], head[11]]),
        input_sample_rate: u32::from_le_bytes([head[12], head[13], head[14], head[15]]),
        output_gain: i16::from_le_bytes([head[16], head[17]]),
    })
}
