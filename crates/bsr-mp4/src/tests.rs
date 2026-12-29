use shiguredo_mp4::{
    boxes::{AvccBox, MoovBox},
    demux::{Input, Mp4FileDemuxer},
    Decode,
};

use super::*;

// 64x64 Constrained Baseline: SPS and PPS from an x264 stream.
const SPS: [u8; 22] = [
    0x67, 0x42, 0xc0, 0x0a, 0xd9, 0x07, 0x3c, 0x04, 0x40, 0x00, 0x00, 0x03, 0x00, 0x40, 0x00, 0x00,
    0x0c, 0x83, 0xc4, 0x89, 0x92, 0x00,
];
const PPS: [u8; 4] = [0x68, 0xcb, 0x83, 0xcb];

fn record(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut record = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    record.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    record.extend_from_slice(sps);
    record.push(1);
    record.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    record.extend_from_slice(pps);
    record
}

fn avc_config() -> Vec<u8> {
    record(&SPS, &PPS)
}

fn video(config: &[u8]) -> Video<'_> {
    Video {
        codec: "avc1.42c00a",
        config,
        keyframe: &[],
        width: 64,
        height: 64,
        timescale: 60,
        colour: Colour::BT709,
    }
}

fn put(file: &mut Vec<u8>, offset: u64, bytes: &[u8]) {
    let end = offset as usize + bytes.len();
    if file.len() < end {
        file.resize(end, 0);
    }
    file[offset as usize..end].copy_from_slice(bytes);
}

fn finished(mut writer: Mp4Writer, mut file: Vec<u8>) -> Vec<u8> {
    let writes = writer.finish().unwrap();
    let end = writes
        .iter()
        .map(|(offset, bytes)| offset + bytes.len() as u64)
        .fold(writer.position, u64::max);
    for (offset, bytes) in writes {
        put(&mut file, offset, &bytes);
    }
    assert_eq!(end, file.len() as u64);
    file
}

fn write(audio: &Audio) -> Vec<u8> {
    let config = avc_config();
    let mut writer =
        Mp4Writer::new(&video(&config), Some(audio), &[60, 47], Duration::ZERO).unwrap();
    let mut file = writer.head().to_vec();
    for frame in 0..60 {
        let sample = [0, 0, 0, 3, 0x65, frame as u8, 0x80];
        let offset = writer.video(sample.len(), 1, frame % 30 == 0, 0).unwrap();
        put(&mut file, offset, &sample);
        if frame % 4 == 0 {
            for _ in 0..3 {
                let offset = writer.audio(5, 1024).unwrap();
                put(&mut file, offset, &[0x21, 0x10, 0x04, 0x60, 0x8c]);
            }
        }
    }
    finished(writer, file)
}

fn moov(file: &[u8]) -> MoovBox {
    let moov_at = file.windows(4).position(|w| w == b"moov").unwrap();
    MoovBox::decode(&file[moov_at - 4..]).unwrap().0
}

#[test]
fn aac_file_is_fast_start_and_demuxes() {
    let file = write(&Audio::Aac {
        config: &[0x11, 0x90],
        bitrate: 192_000,
    });
    assert_eq!(&file[4..8], b"ftyp");
    let moov_at = file.windows(4).position(|w| w == b"moov").unwrap();
    let mdat_at = file.windows(4).position(|w| w == b"mdat").unwrap();
    assert!(moov_at < mdat_at, "the index goes first");
    assert_eq!(moov(&file).trak_boxes.len(), 2);
    let colr_at = file.windows(4).position(|w| w == b"colr").unwrap();
    assert_eq!(
        &file[colr_at + 4..colr_at + 15],
        b"nclx\0\x01\0\x01\0\x01\0"
    );
    assert!(!file.windows(4).any(|w| w == b"ctts"));

    let mut demuxer = Mp4FileDemuxer::new();
    let mut counts = [0usize; 2];
    while let Some(request) = demuxer.required_input() {
        demuxer.handle_input(Input {
            position: request.position,
            data: &file[request.position as usize..],
        });
    }
    while let Some(sample) = demuxer.next_sample().unwrap() {
        counts[(sample.track.kind == TrackKind::Audio) as usize] += 1;
        let at = sample.data_offset as usize;
        if sample.track.kind == TrackKind::Video {
            assert_eq!(file[at + 4], 0x65);
        } else {
            assert_eq!(file[at], 0x21);
        }
    }
    assert_eq!(counts, [60, 45]);
}

#[test]
fn takes_the_audio_specific_config_out_of_an_es_descriptor() {
    // Safari 27.2's, 48 kHz stereo 192 kb/s
    let descriptor = [
        0x03, 0x80, 0x80, 0x80, 0x22, 0x00, 0x00, 0x00, 0x04, 0x80, 0x80, 0x80, 0x14, 0x40, 0x14,
        0x00, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x80, 0x80, 0x80,
        0x02, 0x11, 0x90, 0x06, 0x80, 0x80, 0x80, 0x01, 0x02,
    ];
    let aac = |config| {
        write(&Audio::Aac {
            config,
            bitrate: 192_000,
        })
    };
    assert!(aac(&descriptor) == aac(&[0x11, 0x90]));
    assert!(matches!(
        sample_entry::audio(&Audio::Aac {
            config: &descriptor[..20],
            bitrate: 192_000,
        }),
        Err(Error::Box(_))
    ));
}

#[test]
fn opus_keeps_pre_skip() {
    let mut head = b"OpusHead".to_vec();
    head.extend_from_slice(&[1, 2, 0x38, 0x01, 0x80, 0xbb, 0, 0, 0, 0, 0]);
    let file = write(&Audio::Opus { head: &head });
    let dops_at = file.windows(4).position(|w| w == b"dOps").unwrap();
    assert_eq!(&file[dops_at + 6..dops_at + 8], &312u16.to_be_bytes());
}

#[test]
fn completes_a_high_profile_record() {
    let mut config = avc_config();
    config[1] = 100;
    let mut writer = Mp4Writer::new(&video(&config), None, &[1], Duration::ZERO).unwrap();
    writer.video(7, 1, true, 0).unwrap();
    writer.finish().unwrap();
}

fn avc_record(file: &[u8]) -> AvccBox {
    let entry = moov(file).trak_boxes[0]
        .mdia_box
        .minf_box
        .stbl_box
        .stsd_box
        .entries
        .first()
        .cloned();
    let Some(SampleEntry::Avc1(avc1)) = entry else {
        panic!("no avc1 entry");
    };
    avc1.avcc_box
}

#[test]
fn takes_the_parameter_sets_of_the_first_sample() {
    let doubled_sps = [&SPS[..1], &SPS].concat();
    let doubled_pps = [&PPS[..1], &PPS].concat();
    let config = record(&doubled_sps, &doubled_pps);
    let mut keyframe = Vec::new();
    for nal in [&SPS[..], &PPS, &[0x65, 0x88, 0x80]] {
        keyframe.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        keyframe.extend_from_slice(nal);
    }
    let video = Video {
        keyframe: &keyframe,
        ..video(&config)
    };
    let mut writer = Mp4Writer::new(&video, None, &[1], Duration::ZERO).unwrap();
    let mut file = writer.head().to_vec();
    let offset = writer.video(keyframe.len(), 1, true, 0).unwrap();
    put(&mut file, offset, &keyframe);
    let record = avc_record(&finished(writer, file));
    assert_eq!(record.sps_list, [SPS.to_vec()]);
    assert_eq!(record.pps_list, [PPS.to_vec()]);
    assert_eq!(record.avc_profile_indication, SPS[1]);
}

#[test]
fn writes_b_frame_offsets() {
    let config = avc_config();
    let mut writer = Mp4Writer::new(&video(&config), None, &[4], Duration::ZERO).unwrap();
    let mut file = writer.head().to_vec();
    // presented I B B P, decoded I P B B
    for (keyframe, offset) in [(true, 0), (false, 2), (false, -1), (false, -1)] {
        let sample = [0, 0, 0, 3, 0x65, 0, 0x80];
        let at = writer.video(sample.len(), 1, keyframe, offset).unwrap();
        put(&mut file, at, &sample);
    }
    let file = finished(writer, file);
    let moov_at = file.windows(4).position(|w| w == b"moov").unwrap();
    let mdat_at = file.windows(4).position(|w| w == b"mdat").unwrap();
    assert!(moov_at < mdat_at, "the index goes first");
    let trak = moov(&file).trak_boxes.remove(0);
    let ctts = trak
        .mdia_box
        .minf_box
        .stbl_box
        .ctts_box
        .expect("a ctts box");
    assert_eq!(ctts.version, 0);
    let offsets: Vec<_> = ctts
        .entries
        .iter()
        .flat_map(|entry| std::iter::repeat_n(entry.sample_offset, entry.sample_count as usize))
        .collect();
    assert_eq!(offsets, [1, 3, 0, 0]);
    let elst = trak
        .edts_box
        .and_then(|edts| edts.elst_box)
        .expect("an edit list");
    assert_eq!(elst.entries[0].media_time, 1);
    assert_eq!(elst.entries[0].edit_duration, trak.tkhd_box.duration);
}

/// Every video sample of `file` through [`demux::Demuxer`], each read where it says.
fn demuxed(file: &[u8]) -> (Vec<demux::VideoSample>, Vec<Vec<u8>>, f64) {
    let mut demuxer = demux::Demuxer::new();
    let (mut samples, mut bytes) = (Vec::new(), Vec::new());
    loop {
        match demuxer.step().unwrap() {
            demux::Step::Need(position, size) => {
                let end = size.map_or(file.len(), |size| {
                    (position as usize + size).min(file.len())
                });
                demuxer
                    .input(position, &file[position as usize..end])
                    .unwrap();
            }
            demux::Step::Sample(sample) => {
                bytes.push(file[sample.offset as usize..][..sample.size].to_vec());
                samples.push(sample);
            }
            demux::Step::End => return (samples, bytes, demuxer.duration),
        }
    }
}

#[test]
fn demuxes_the_video_track_with_its_edit_list_taken_off() {
    let config = avc_config();
    let audio = Audio::Aac {
        config: &[0x11, 0x90],
        bitrate: 128_000,
    };
    let mut writer =
        Mp4Writer::new(&video(&config), Some(&audio), &[4, 2], Duration::ZERO).unwrap();
    let mut file = writer.head().to_vec();
    // presented I B B P, decoded I P B B
    for (i, (keyframe, offset)) in [(true, 0), (false, 2), (false, -1), (false, -1)]
        .into_iter()
        .enumerate()
    {
        let sample = [0, 0, 0, 3, 0x65, i as u8, 0x80];
        let at = writer.video(sample.len(), 1, keyframe, offset).unwrap();
        put(&mut file, at, &sample);
        if i % 2 == 0 {
            let at = writer.audio(5, 1024).unwrap();
            put(&mut file, at, &[0x21, 0x10, 0x04, 0x60, 0x8c]);
        }
    }
    let file = finished(writer, file);
    let (samples, bytes, duration) = demuxed(&file);
    let ticks: Vec<f64> = samples.iter().map(|s| (s.time * 60.0).round()).collect();
    assert_eq!(ticks, [0.0, 3.0, 1.0, 2.0]);
    assert!((duration - 4.0 / 60.0).abs() < 1e-9, "{duration}");
    let keyframes: Vec<bool> = samples.iter().map(|s| s.keyframe).collect();
    assert_eq!(keyframes, [true, false, false, false]);
    let order: Vec<u8> = bytes.iter().map(|b| b[5]).collect();
    assert_eq!(order, [0, 1, 2, 3]);
    let first = samples[0]
        .config
        .as_ref()
        .expect("the first sample's config");
    assert_eq!(first.codec, "avc1.42c00a");
    assert_eq!((first.width, first.height), (64, 64));
    assert_eq!(first.description.as_deref(), Some(config.as_slice()));
    assert!(samples[1..].iter().all(|s| s.config.is_none()));
}

#[test]
fn keeps_a_high_profile_record_without_its_chroma_format() {
    let mut config = avc_config();
    config[1] = 100;
    let mut boxed = (8 + config.len() as u32).to_be_bytes().to_vec();
    boxed.extend_from_slice(b"avcC");
    boxed.extend_from_slice(&config);
    let (avcc, _) = AvccBox::decode(&boxed).unwrap();
    assert_eq!(avcc.chroma_format, None);
    assert_eq!(demux::avc_record(&avcc), config);
    // the muxer's completed record comes back whole
    let mut writer = Mp4Writer::new(&video(&config), None, &[1], Duration::ZERO).unwrap();
    let mut file = writer.head().to_vec();
    let offset = writer.video(3, 1, true, 0).unwrap();
    put(&mut file, offset, &[0x65, 0x88, 0x80]);
    let completed = avc_record(&finished(writer, file));
    let expected = [&config[..], &[0xfd, 0xf8, 0xf8, 0]].concat();
    assert_eq!(demux::avc_record(&completed), expected);
}

#[test]
fn rejects_a_bad_opus_head() {
    let config = avc_config();
    let audio = Audio::Opus { head: b"OggS" };
    assert!(Mp4Writer::new(&video(&config), Some(&audio), &[1, 1], Duration::ZERO).is_err());
}

#[test]
fn colr_says_the_encoders_colour() {
    let config = avc_config();
    let video = Video {
        colour: Colour {
            primaries: 1,
            transfer: 13,
            matrix: 1,
            full_range: true,
        },
        ..video(&config)
    };
    let mut writer = Mp4Writer::new(&video, None, &[1], Duration::ZERO).unwrap();
    let mut file = writer.head().to_vec();
    let sample = [0, 0, 0, 3, 0x65, 0, 0x80];
    let offset = writer.video(sample.len(), 1, true, 0).unwrap();
    put(&mut file, offset, &sample);
    let file = finished(writer, file);
    let colr_at = file.windows(4).position(|w| w == b"colr").unwrap();
    assert_eq!(
        &file[colr_at + 4..colr_at + 15],
        b"nclx\0\x01\0\x0d\0\x01\x80"
    );
}
