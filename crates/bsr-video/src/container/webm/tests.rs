use super::element_ids::*;
use super::{demux, VideoCodec};

fn element(id: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let id_bytes = id.to_be_bytes();
    let skip = id_bytes.iter().position(|x| *x != 0).unwrap_or(3);
    out.extend_from_slice(&id_bytes[skip..]);
    // an 8-byte size (0x01 marker), as muxers write sizes they patch later
    out.push(0x01);
    out.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
    out.extend_from_slice(body);
    out
}

fn unknown_sized(id: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let id_bytes = id.to_be_bytes();
    let skip = id_bytes.iter().position(|x| *x != 0).unwrap_or(3);
    out.extend_from_slice(&id_bytes[skip..]);
    out.push(0xff);
    out.extend_from_slice(body);
    out
}

fn simple_block(track: u8, relative_time: i16, keyframe: bool, fill: u8, size: usize) -> Vec<u8> {
    let mut body = vec![0x80 | track];
    body.extend_from_slice(&relative_time.to_be_bytes());
    body.push(if keyframe { 0x80 } else { 0 });
    body.extend(std::iter::repeat_n(fill, size));
    element(SIMPLE_BLOCK, &body)
}

/// A file of two tracks (audio first), a Cluster of known size with two SimpleBlocks and a BlockGroup, then one of
/// unknown size before the Cues: the video track's frames, their times by TimecodeScale (1 ms), their keyframes.
#[test]
fn reads_the_video_frames() {
    let ebml = element(EBML, &element(DOC_TYPE, b"webm"));
    let info = element(
        INFO,
        &[
            element(TIMECODE_SCALE, &[0x0f, 0x42, 0x40]),
            element(DURATION, &1000.0f64.to_be_bytes()),
        ]
        .concat(),
    );
    let audio = element(
        TRACK_ENTRY,
        &[
            element(TRACK_NUMBER, &[1]),
            element(TRACK_TYPE, &[2]),
            element(CODEC_ID, b"A_OPUS"),
        ]
        .concat(),
    );
    let colour = element(
        COLOUR,
        &[element(MATRIX_COEFFICIENTS, &[1]), element(RANGE, &[1])].concat(),
    );
    let video = element(
        TRACK_ENTRY,
        &[
            element(TRACK_NUMBER, &[2]),
            element(TRACK_TYPE, &[1]),
            element(CODEC_ID, b"V_VP9"),
            element(
                VIDEO,
                &[
                    element(PIXEL_WIDTH, &[0x05, 0x00]),
                    element(PIXEL_HEIGHT, &[0x02, 0xd0]),
                    colour,
                ]
                .concat(),
            ),
        ]
        .concat(),
    );
    let tracks = element(TRACKS, &[audio, video].concat());
    let group = element(
        BLOCK_GROUP,
        &[
            element(BLOCK, &[&[0x82u8, 0, 66, 0][..], &[30u8; 4][..]].concat()),
            element(REFERENCE_BLOCK, &[0xdf]),
        ]
        .concat(),
    );
    let first_cluster = element(
        CLUSTER,
        &[
            element(TIMECODE, &[0]),
            simple_block(2, 0, true, 10, 5),
            simple_block(1, 0, true, 99, 3),
            simple_block(2, 33, false, 20, 6),
            group,
        ]
        .concat(),
    );
    let second_cluster = unknown_sized(
        CLUSTER,
        &[
            element(TIMECODE, &[0x03, 0xe8]),
            simple_block(2, 0, true, 40, 2),
            simple_block(2, 33, false, 50, 3),
        ]
        .concat(),
    );
    let cues = element(CUES, &[0u8; 4]);
    let segment = element(
        SEGMENT,
        &[info, tracks, first_cluster, second_cluster, cues].concat(),
    );
    let file = [ebml, segment].concat();
    let track = demux(&file).unwrap();
    assert_eq!(
        (&track.codec, track.width, track.height),
        (&VideoCodec::Vp9, 1280, 720)
    );
    assert_eq!(
        (
            track.colour.matrix,
            track.colour.range,
            track.colour.primaries
        ),
        (Some(1), Some(1), None)
    );
    assert!((track.duration - 1.0).abs() < 1e-9);
    let got: Vec<(f64, bool, usize)> = track
        .samples
        .iter()
        .map(|s| (s.pts, s.keyframe, s.size))
        .collect();
    assert_eq!(
        got,
        vec![
            (0.0, true, 5),
            (0.033, false, 6),
            (0.066, false, 4),
            (1.0, true, 2),
            (1.033, false, 3)
        ]
    );
    let fills = [10u8, 20, 30, 40, 50];
    for (sample, fill) in track.samples.iter().zip(fills) {
        assert!(file[sample.offset..sample.offset + sample.size]
            .iter()
            .all(|x| *x == fill));
    }
    // each lasts until the next (the last: 1/30 s, nothing else stated)
    assert!(
        (track.samples[2].duration - 0.934).abs() < 1e-9
            && (track.samples[4].duration - 1.0 / 30.0).abs() < 1e-9
    );
    assert!(demux(b"not a webm").is_err());
}

/// Unity's VP8 clips without DefaultDuration (Vivify's saferlong_ntsc: 126 frames, 40 ms apart, Duration 5040): the
/// last frame lasts until the file's Duration.
#[test]
fn the_last_frame_lasts_to_the_duration() {
    let ebml = element(EBML, &element(DOC_TYPE, b"webm"));
    let info = element(
        INFO,
        &[
            element(TIMECODE_SCALE, &[0x0f, 0x42, 0x40]),
            element(DURATION, &120.0f64.to_be_bytes()),
        ]
        .concat(),
    );
    let video = element(
        TRACK_ENTRY,
        &[
            element(TRACK_NUMBER, &[1]),
            element(TRACK_TYPE, &[1]),
            element(CODEC_ID, b"V_VP8"),
        ]
        .concat(),
    );
    let cluster = element(
        CLUSTER,
        &[
            element(TIMECODE, &[0]),
            simple_block(1, 0, true, 1, 4),
            simple_block(1, 40, false, 2, 4),
            simple_block(1, 80, false, 3, 4),
        ]
        .concat(),
    );
    let segment = element(SEGMENT, &[info, element(TRACKS, &video), cluster].concat());
    let track = demux(&[ebml, segment].concat()).unwrap();
    assert_eq!(track.codec, VideoCodec::Vp8);
    let got: Vec<(f64, f64)> = track.samples.iter().map(|s| (s.pts, s.duration)).collect();
    for ((pts, duration), want) in got.iter().zip([0.0, 0.04, 0.08]) {
        assert!(
            (pts - want).abs() < 1e-9 && (duration - 0.04).abs() < 1e-9,
            "{got:?}"
        );
    }
    assert!((track.duration - 0.12).abs() < 1e-9);
}
