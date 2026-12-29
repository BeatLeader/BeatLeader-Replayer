use shiguredo_mp4::{
    bitstream::{
        aac, av1,
        h265::{self, H265ConstantFrameRate, H265NalUnitType, H265SampleEntryConfig, LengthSize},
        opus,
        vp9::{self, Vp9SampleEntryConfig},
    },
    boxes::{
        Av01Box, Avc1Box, AvccBox, Hvc1Box, HvccBox, SampleEntry, UnknownBox,
        VisualSampleEntryFields, Vp09Box,
    },
    descriptors::DecoderConfigDescriptor,
    BoxSize, BoxType, Decode, Uint,
};

use crate::{Audio, Colour, Error, Result, Video};

pub(crate) fn video(video: &Video) -> Result<SampleEntry> {
    let fourcc = video.codec.split('.').next().unwrap_or_default();
    Ok(match fourcc {
        "avc1" | "avc3" => SampleEntry::Avc1(avc1(video)?),
        "hvc1" | "hev1" => SampleEntry::Hvc1(hvc1(video)?),
        "vp09" => SampleEntry::Vp09(vp09(video)?),
        "av01" => SampleEntry::Av01(av01(video)?),
        _ => return Err(Error::Config("video codec: avc1, hvc1, vp09 or av01")),
    })
}

fn visual(video: &Video) -> VisualSampleEntryFields {
    VisualSampleEntryFields {
        data_reference_index: VisualSampleEntryFields::DEFAULT_DATA_REFERENCE_INDEX,
        width: video.width,
        height: video.height,
        horizresolution: VisualSampleEntryFields::DEFAULT_HORIZRESOLUTION,
        vertresolution: VisualSampleEntryFields::DEFAULT_VERTRESOLUTION,
        frame_count: VisualSampleEntryFields::DEFAULT_FRAME_COUNT,
        compressorname: VisualSampleEntryFields::NULL_COMPRESSORNAME,
        depth: VisualSampleEntryFields::DEFAULT_DEPTH,
    }
}

/// `config` as the payload of a box `box_type`.
fn boxed(box_type: &[u8; 4], config: &[u8]) -> Vec<u8> {
    let mut boxed = (8 + config.len() as u32).to_be_bytes().to_vec();
    boxed.extend_from_slice(box_type);
    boxed.extend_from_slice(config);
    boxed
}

/// 8-bit 4:2:0 (as WebCodecs encodes): some encoders' High profile records lack the chroma format and bit depths the
/// box needs.
fn avc1(video: &Video) -> Result<Avc1Box> {
    let (mut avcc_box, _) = AvccBox::decode(&boxed(b"avcC", video.config))?;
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
        visual: visual(video),
        avcc_box,
        unknown_boxes: vec![colr(video.colour)],
    })
}

/// The encoder's record, else one of the first sample's parameter sets.
fn hvc1(video: &Video) -> Result<Hvc1Box> {
    let recorded = HvccBox::decode(&boxed(b"hvcC", video.config))
        .ok()
        .filter(|(hvcc_box, _)| hvcc_box.nalu_arrays.len() >= 3);
    let mut entry = match recorded {
        Some((hvcc_box, _)) => Hvc1Box {
            visual: visual(video),
            hvcc_box,
            unknown_boxes: Vec::new(),
        },
        None => {
            let length_size = LengthSize::FourBytes;
            let nals = h265::parse_length_prefixed_nal_units(video.keyframe, length_size)?;
            let of_type = |kind: H265NalUnitType| -> Vec<Vec<u8>> {
                nals.iter()
                    .filter(|nal| nal.nal_unit_type == kind)
                    .map(|nal| nal.data.to_vec())
                    .collect()
            };
            h265::build_hvc1_box(
                &of_type(H265NalUnitType::Vps),
                &of_type(H265NalUnitType::Sps),
                &of_type(H265NalUnitType::Pps),
                &H265SampleEntryConfig {
                    length_size,
                    avg_frame_rate: H265SampleEntryConfig::AVG_FRAME_RATE_UNSPECIFIED,
                    constant_frame_rate: H265ConstantFrameRate::Unknown,
                },
            )?
        }
    };
    entry.unknown_boxes.push(colr(video.colour));
    Ok(entry)
}

/// vp09.PP.LL.DD: the level from the codec string, primaries, transfer and matrix from `video.colour`, the rest (the
/// range too) from the key frame's header.
fn vp09(video: &Video) -> Result<Vp09Box> {
    let level = video
        .codec
        .split('.')
        .nth(2)
        .and_then(|level| level.parse().ok())
        .unwrap_or(Vp9SampleEntryConfig::LEVEL_UNDEFINED);
    let header = vp9::parse_frame_header(video.keyframe)?;
    Ok(vp9::build_vp09_box(
        &header,
        &Vp9SampleEntryConfig {
            level,
            colour_primaries: video.colour.primaries,
            transfer_characteristics: video.colour.transfer,
            matrix_coefficients: video.colour.matrix,
            width: video.width,
            height: video.height,
        },
    )?)
}

/// The key frame's sequence header as the record's one config OBU.
fn av01(video: &Video) -> Result<Av01Box> {
    let obus = av1::parse_obus(video.keyframe, av1::Av1ObuParseContext::Sample)?;
    let sequence_header = obus
        .iter()
        .find(|obu| obu.obu_type == av1::Av1ObuType::SequenceHeader)
        .ok_or(Error::Config("the first AV1 sample has no sequence header"))?;
    let mut entry = av1::build_av01_box_from_config_obus(
        sequence_header.obu,
        &av1::Av1SampleEntryConfig {
            initial_presentation_delay_minus_one: None,
        },
    )?;
    entry.unknown_boxes.push(colr(video.colour));
    Ok(entry)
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

/// nclx: primaries, transfer and matrix as u16, the full range flag in the top bit of the last byte.
fn colr(colour: Colour) -> UnknownBox {
    let payload = [
        b'n',
        b'c',
        b'l',
        b'x',
        0,
        colour.primaries,
        0,
        colour.transfer,
        0,
        colour.matrix,
        (colour.full_range as u8) << 7,
    ];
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
            let config = aac::parse_audio_specific_config(&audio_specific_config(config)?)?;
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

/// Safari before WebKit 324436@main gives the AAC encoder's whole ES_Descriptor (ISO/IEC 14496-1), not its
/// AudioSpecificConfig, whose first byte is never the descriptor's tag 3.
fn audio_specific_config(config: &[u8]) -> Result<Vec<u8>> {
    const ES_DESCR_TAG: u8 = 3;
    const TRUNCATED: Error = Error::Config("a truncated AAC ES descriptor");
    if config.first() != Some(&ES_DESCR_TAG) {
        return Ok(config.to_vec());
    }
    let byte = |at: usize| config.get(at).copied().ok_or(TRUNCATED);
    let mut at = 1;
    while byte(at)? & 0x80 != 0 {
        at += 1;
    }
    let flags = byte(at + 3)?;
    at += 4;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + byte(at)? as usize;
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let (descriptor, _) = DecoderConfigDescriptor::decode(config.get(at..).ok_or(TRUNCATED)?)?;
    descriptor
        .dec_specific_info
        .map(|info| info.payload)
        .ok_or(Error::Config(
            "an AAC ES descriptor without an AudioSpecificConfig",
        ))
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
