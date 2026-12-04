use super::box_types::*;
use super::boxes::{be_u32, be_u64, boxes, child, descendant, find};
use super::writer::{full_box_body, put_box};
use super::*;

fn mp4_box(kind: FourCc, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_box(&mut out, kind, body);
    out
}

/// The same file fed in 7-byte pieces: two fragments (their times by the trex duration at 30000), each a progressive
/// file of its own samples.
#[test]
fn reads_fragments_as_they_arrive() {
    let file = sample_file();
    let mut index = FragmentIndex::default();
    let mut fed = 0;
    while fed < file.len() {
        fed = (fed + 7).min(file.len());
        index.feed(&file[..fed]).unwrap();
    }
    assert!(!index.progressive);
    assert_eq!(index.fragments.len(), 2);
    assert_eq!(
        (index.fragments[0].start, index.fragments[1].start),
        (0.0, 3.0 * 1001.0 / 30000.0)
    );
    let segment = index.progressive_fragment(&file, &file, 1).unwrap();
    let movie = find(&boxes(&segment, 0, segment.len()).unwrap(), MOVIE).unwrap();
    let table = descendant(
        &segment,
        movie,
        &[TRACK, MEDIA, MEDIA_INFORMATION, SAMPLE_TABLE],
    )
    .unwrap();
    let sizes = child(&segment, table, SAMPLE_SIZES).unwrap();
    assert_eq!(be_u32(&segment, sizes.body + 8), Some(2));
    let offsets = child(&segment, table, CHUNK_OFFSETS_64).unwrap();
    let first = be_u64(&segment, offsets.body + 8).unwrap() as usize;
    assert!(segment[first..first + 4].iter().all(|b| *b == 20));
}

/// A fragmented file of two fragments (3 + 2 samples, the 4th not a sync sample, composition offsets in the first),
/// defragmented: its table read back points at each sample's bytes in order, the durations filled in.
#[test]
fn defragments() {
    let file = sample_file();
    let out = defragment(&file).expect("defragmented");
    check_defragmented(&out);
}

/// The samples with their times: each fragment's on its own timeline, the edit list's start (1001 at 30000) taken
/// off the presentation times; the defragmented file's table read back the same way, on one timeline.
#[test]
fn samples_and_their_times() {
    let file = sample_file();
    let mut index = FragmentIndex::default();
    index.feed(&file).unwrap();
    let entry = index.sample_entry(&file).expect("the sample entry");
    assert_eq!(
        (
            &entry.codec,
            entry.width,
            entry.height,
            &entry.config_type,
            entry.config.as_slice()
        ),
        (b"avc1", 64, 48, b"avcC", &[1u8, 0x4d, 0, 0x1f, 0xff][..])
    );
    assert!((entry.media_start - 1001.0 / 30000.0).abs() < 1e-12);
    let tick = 1001.0 / 30000.0;
    let first = index.fragment_samples(0, entry.media_start).unwrap();
    assert_eq!(
        first.iter().map(|s| s.size).collect::<Vec<_>>(),
        vec![5, 7, 3]
    );
    assert_eq!(
        first.iter().map(|s| s.keyframe).collect::<Vec<_>>(),
        vec![true, false, false]
    );
    for (i, s) in first.iter().enumerate() {
        // composition offsets of one tick each, the edit list's tick taken off
        assert!(
            (s.pts - i as f64 * tick).abs() < 1e-9
                && (s.dts - i as f64 * tick).abs() < 1e-9
                && (s.duration - tick).abs() < 1e-9
        );
        assert!(file[s.offset..s.offset + s.size]
            .iter()
            .all(|b| *b == 10 + i as u8));
    }
    let second = index.fragment_samples(1, entry.media_start).unwrap();
    assert_eq!(
        second.iter().map(|s| s.keyframe).collect::<Vec<_>>(),
        vec![false, false]
    );
    assert!((second[0].pts + tick).abs() < 1e-9 && (second[1].pts).abs() < 1e-9);
    let out = defragment(&file).unwrap();
    let track = progressive_track(&out).expect("the progressive table");
    assert_eq!(track.entry, entry);
    assert!((track.duration - 5.0 * tick).abs() < 1e-9);
    assert_eq!(
        track.samples.iter().map(|s| s.size).collect::<Vec<_>>(),
        vec![5, 7, 3, 4, 6]
    );
    assert_eq!(
        track.samples.iter().map(|s| s.keyframe).collect::<Vec<_>>(),
        vec![true, false, false, false, false]
    );
    let fills = [10u8, 11, 12, 20, 21];
    for (i, s) in track.samples.iter().enumerate() {
        assert!(
            out[s.offset..s.offset + s.size]
                .iter()
                .all(|b| *b == fills[i]),
            "sample {i}"
        );
        let composition_offset = if i < 3 { tick } else { 0.0 };
        assert!(
            (s.pts - (i as f64 * tick + composition_offset - tick)).abs() < 1e-9,
            "sample {i} pts {}",
            s.pts
        );
    }
    assert!(progressive_track(&file).is_none());
}

fn sample_file() -> Vec<u8> {
    let movie_header = mp4_box(
        MOVIE_HEADER,
        &full_box_body(
            0,
            0,
            &[
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x03, 0xe8, 0, 0, 0, 0, 0, 1, 0, 0,
            ],
        ),
    );
    let track_header = mp4_box(TRACK_HEADER, &full_box_body(0, 3, &[0; 80]));
    let media_header = mp4_box(
        MEDIA_HEADER,
        &full_box_body(
            0,
            0,
            &[
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x75, 0x30, 0, 0, 0, 0, 0x55, 0xc4, 0, 0,
            ],
        ),
    );
    // an avc1 sample entry 64 x 48 with its avcC, and an edit list starting at 1001
    let mut visual = vec![0u8; 78];
    visual[7] = 1;
    visual[24..28].copy_from_slice(&[0, 64, 0, 48]);
    visual.extend_from_slice(&mp4_box(*b"avcC", &[1, 0x4d, 0, 0x1f, 0xff]));
    let description = mp4_box(
        SAMPLE_DESCRIPTION,
        &full_box_body(
            0,
            0,
            &[vec![0, 0, 0, 1], mp4_box(*b"avc1", &visual)].concat(),
        ),
    );
    let edits = mp4_box(
        EDITS,
        &mp4_box(
            EDIT_LIST,
            &full_box_body(
                0,
                0,
                &[0, 0, 0, 1, 0, 0, 0x13, 0x8b, 0, 0, 0x03, 0xe9, 0, 1, 0, 0],
            ),
        ),
    );
    let table = mp4_box(
        SAMPLE_TABLE,
        &[
            description,
            mp4_box(DECODING_TIMES, &full_box_body(0, 0, &[0; 4])),
            mp4_box(SAMPLES_PER_CHUNK, &full_box_body(0, 0, &[0; 4])),
            mp4_box(SAMPLE_SIZES, &full_box_body(0, 0, &[0; 8])),
            mp4_box(CHUNK_OFFSETS, &full_box_body(0, 0, &[0; 4])),
        ]
        .concat(),
    );
    let information = mp4_box(
        MEDIA_INFORMATION,
        &[mp4_box(*b"vmhd", &full_box_body(0, 1, &[0; 8])), table].concat(),
    );
    let track = mp4_box(
        TRACK,
        &[
            track_header,
            edits,
            mp4_box(
                MEDIA,
                &[
                    media_header,
                    mp4_box(HANDLER, &full_box_body(0, 0, b"\0\0\0\0vide")),
                    information,
                ]
                .concat(),
            ),
        ]
        .concat(),
    );
    let track_extends = mp4_box(
        TRACK_EXTENDS,
        &full_box_body(
            0,
            0,
            &[
                0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0x03, 0xe9, 0, 0, 0, 0, 0, 0x01, 0, 0,
            ],
        ),
    );
    let movie = mp4_box(
        MOVIE,
        &[movie_header, track, mp4_box(MOVIE_EXTENDS, &track_extends)].concat(),
    );
    let file_type = mp4_box(FILE_TYPE, b"dash\0\0\0\0iso6mp41");
    // tfhd default-base-is-moof (0x020000); a trun with a data offset, first sample flags, sizes and composition
    // offsets
    let fragment = |sizes: &[u32], first_sync: bool, composition: bool, fill: u8| -> Vec<u8> {
        let mut run = Vec::new();
        let flags = 0x1 | 0x4 | 0x200 | if composition { 0x800 } else { 0 };
        run.extend_from_slice(&(sizes.len() as u32).to_be_bytes());
        // the data offset, patched below
        run.extend_from_slice(&0u32.to_be_bytes());
        let first_flags: u32 = if first_sync { 0x0200_0000 } else { 0x0101_0000 };
        run.extend_from_slice(&first_flags.to_be_bytes());
        for size in sizes {
            run.extend_from_slice(&size.to_be_bytes());
            if composition {
                run.extend_from_slice(&1001u32.to_be_bytes());
            }
        }
        let run = mp4_box(TRACK_RUN, &full_box_body(0, flags, &run));
        let header = mp4_box(
            TRACK_FRAGMENT_HEADER,
            &full_box_body(0, 0x020000, &[0, 0, 0, 1]),
        );
        let mut movie_fragment = mp4_box(
            MOVIE_FRAGMENT,
            &mp4_box(TRACK_FRAGMENT, &[header, run].concat()),
        );
        let data_offset = (movie_fragment.len() + 8) as u32;
        // moof (8), traf (8), tfhd (16), the trun's header (12) and its count (4)
        let at = 8 + 8 + 16 + 12 + 4;
        movie_fragment[at..at + 4].copy_from_slice(&data_offset.to_be_bytes());
        let data: Vec<u8> = sizes
            .iter()
            .enumerate()
            .flat_map(|(i, size)| vec![fill + i as u8; *size as usize])
            .collect();
        [movie_fragment, mp4_box(MEDIA_DATA, &data)].concat()
    };
    [
        file_type,
        movie,
        fragment(&[5, 7, 3], true, true, 10),
        fragment(&[4, 6], false, false, 20),
    ]
    .concat()
}

fn check_defragmented(out: &[u8]) {
    let top = boxes(out, 0, out.len()).unwrap();
    assert_eq!(
        top.iter().map(|x| x.kind).collect::<Vec<_>>(),
        vec![FILE_TYPE, MOVIE, MEDIA_DATA]
    );
    let movie = find(&top, MOVIE).unwrap();
    assert!(child(out, movie, MOVIE_EXTENDS).is_none());
    let table = descendant(out, movie, &[TRACK, MEDIA, MEDIA_INFORMATION, SAMPLE_TABLE]).unwrap();
    let sizes_box = child(out, table, SAMPLE_SIZES).unwrap();
    let offsets = child(out, table, CHUNK_OFFSETS_64).unwrap();
    let sync_samples = child(out, table, SYNC_SAMPLES).unwrap();
    let sizes: Vec<u32> = (0..5)
        .map(|i| be_u32(out, sizes_box.body + 12 + 4 * i).unwrap())
        .collect();
    assert_eq!(sizes, vec![5, 7, 3, 4, 6]);
    let fills = [10u8, 11, 12, 20, 21];
    for i in 0..5 {
        let at = be_u64(out, offsets.body + 8 + 8 * i).unwrap() as usize;
        assert!(
            out[at..at + sizes[i] as usize]
                .iter()
                .all(|b| *b == fills[i]),
            "sample {i}"
        );
    }
    // sample 1 only: the first fragment's first-sample flags (trex's default 0x10000 is not sync, nor is fragment
    // two's first)
    assert_eq!(be_u32(out, sync_samples.body + 4), Some(1));
    assert_eq!(be_u32(out, sync_samples.body + 8), Some(1));
    // trex's default 1001 x 5: mdhd's in the track's timescale, mvhd's in the movie's (1000 / 30000)
    let media_header = descendant(out, movie, &[TRACK, MEDIA, MEDIA_HEADER]).unwrap();
    assert_eq!(be_u32(out, media_header.body + 16), Some(5005));
    let movie_header = child(out, movie, MOVIE_HEADER).unwrap();
    assert_eq!(be_u32(out, movie_header.body + 16), Some(166));
    assert!(child(out, table, COMPOSITION_OFFSETS).is_some());
    assert!(defragment(out).is_none());
}
