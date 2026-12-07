//! libvorbis's trimming and stream start, on the bundled hit sounds re-paged to reach each path. The frame counts are
//! libvorbis's (vorbis-tools' oggdec, the page's former Safari decoder) on the same re-paged files.

use std::io::Cursor;

use bsr_vorbis_web::{decode, Blocks};
use lewton::audio::{get_decoded_sample_count, read_audio_packet_generic, PreviousWindowRight};
use lewton::inside_ogg::read_headers;
use ogg::{PacketReader, PacketWriteEndInfo, PacketWriter};

fn sound(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../web/assets/sounds/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

struct Stream {
    serial: u32,
    headers: Vec<Vec<u8>>,
    packets: Vec<Vec<u8>>,
}

fn packets(bytes: &[u8]) -> Stream {
    let mut reader = PacketReader::new(Cursor::new(bytes));
    let mut all = Vec::new();
    let mut serial = 0;
    while let Some(packet) = reader.read_packet().unwrap() {
        serial = packet.stream_serial();
        all.push(packet.data);
    }
    let packets = all.split_off(3);
    Stream {
        serial,
        headers: all,
        packets,
    }
}

/// libvorbis's stream position at each block's center, the stream starting at `packets[0]`.
fn centers(bytes: &[u8], packets: &[Vec<u8>]) -> Vec<i64> {
    let mut reader = PacketReader::new(Cursor::new(bytes));
    let ((ident, _, setup), _) = read_headers(&mut reader).unwrap();
    let short = 1usize << ident.blocksize_0;
    let mut previous = PreviousWindowRight::new();
    let mut blocks = Blocks::new(short, 1 << ident.blocksize_1);
    packets
        .iter()
        .enumerate()
        .map(|(i, data)| {
            let samples: Vec<Vec<f32>> =
                read_audio_packet_generic(&ident, &setup, data, &mut previous).unwrap();
            let count = if i == 0 {
                get_decoded_sample_count(&ident, &setup, data).unwrap()
            } else {
                samples[0].len()
            };
            blocks.push(count != short / 2, None, false).end
        })
        .collect()
}

/// The stream's packets from `first` on, `page(index, last index)` saying whether each ends a page and the granule
/// position it gives the page.
fn repage(
    stream: &Stream,
    first: usize,
    page: impl Fn(usize, usize) -> (PacketWriteEndInfo, i64),
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer = PacketWriter::new(&mut out);
    let header = |data: &Vec<u8>| data.clone().into_boxed_slice();
    let serial = stream.serial;
    writer
        .write_packet(
            header(&stream.headers[0]),
            serial,
            PacketWriteEndInfo::EndPage,
            0,
        )
        .unwrap();
    writer
        .write_packet(
            header(&stream.headers[1]),
            serial,
            PacketWriteEndInfo::NormalPacket,
            0,
        )
        .unwrap();
    writer
        .write_packet(
            header(&stream.headers[2]),
            serial,
            PacketWriteEndInfo::EndPage,
            0,
        )
        .unwrap();
    let audio = &stream.packets[first..];
    for (i, data) in audio.iter().enumerate() {
        let (end, granule) = page(i, audio.len() - 1);
        writer
            .write_packet(data.clone().into_boxed_slice(), serial, end, granule as u64)
            .unwrap();
    }
    out
}

fn one_per_page(
    centers: Vec<i64>,
    end_trim: i64,
) -> impl Fn(usize, usize) -> (PacketWriteEndInfo, i64) {
    move |i, last| {
        if i == last {
            (PacketWriteEndInfo::EndStream, centers[i] - end_trim)
        } else {
            (PacketWriteEndInfo::EndPage, centers[i])
        }
    }
}

fn assert_same(got: &[Vec<f32>], want: &[Vec<f32>], from: usize, frames: usize) {
    assert_eq!(got[0].len(), frames);
    for (got, want) in got.iter().zip(want) {
        assert!(got[..] == want[from..from + frames]);
    }
}

#[test]
fn whole_sounds_end_at_the_last_granule_position() {
    for (name, frames) in [
        ("quiet-hihat.ogg", 13031),
        ("tick.ogg", 12602),
        ("phonk-cowbell.ogg", 39488),
    ] {
        assert_eq!(
            decode(&sound(name)).unwrap().channels[0].len(),
            frames,
            "{name}"
        );
    }
}

/// Every sample lewton hands out, untrimmed: the stream from the first block's center when that block is short.
fn untrimmed(bytes: &[u8]) -> Vec<Vec<f32>> {
    let mut reader = PacketReader::new(Cursor::new(bytes));
    let ((ident, _, setup), _) = read_headers(&mut reader).unwrap();
    let mut previous = PreviousWindowRight::new();
    let mut stream = vec![Vec::new(); ident.audio_channels as usize];
    while let Some(packet) = reader.read_packet().unwrap() {
        let samples: Vec<Vec<f32>> =
            read_audio_packet_generic(&ident, &setup, &packet.data, &mut previous).unwrap();
        for (channel, samples) in stream.iter_mut().zip(samples) {
            channel.extend(samples);
        }
    }
    stream
}

/// quiet-hihat's first page ends with packet 20, a long block before a short one: lewton hands its samples out up to
/// the short window's overlap, 448 past its center, where the page's granule position (11072) is.
#[test]
fn a_page_ending_before_a_short_window_trims_nothing() {
    let bytes = sound("quiet-hihat.ogg");
    assert_same(
        &decode(&bytes).unwrap().channels,
        &untrimmed(&bytes),
        0,
        13031,
    );
}

/// A stream starting with that long block: libvorbis hands out its samples from its center.
#[test]
fn a_long_first_block_plays_from_its_center() {
    let bytes = sound("quiet-hihat.ogg");
    let whole = untrimmed(&bytes);
    let stream = packets(&bytes);
    for (first, from, frames, end_trim) in [
        (20, 11072, 2716, 100),
        (19, 10048, 3840, 0),
        (21, 11648, 2240, 0),
    ] {
        let centers = centers(&bytes, &stream.packets[first..]);
        let repaged = repage(&stream, first, one_per_page(centers, end_trim));
        assert_same(&decode(&repaged).unwrap().channels, &whole, from, frames);
    }
}

/// The first page's granule position 300 below its samples drops 300 from the start of its last packet's.
#[test]
fn a_short_first_page_trims_its_last_packet_start() {
    let bytes = sound("quiet-hihat.ogg");
    let whole = untrimmed(&bytes);
    let stream = packets(&bytes);
    let centers = centers(&bytes, &stream.packets);
    let total = *centers.last().unwrap();
    let start = centers[4];
    let repaged = repage(&stream, 0, |i, last| match i {
        _ if i == last => (PacketWriteEndInfo::EndStream, total),
        0..5 => (PacketWriteEndInfo::NormalPacket, 0),
        5 => (PacketWriteEndInfo::EndPage, centers[5] - 300),
        _ => (PacketWriteEndInfo::EndPage, centers[i]),
    });
    let got = decode(&repaged).unwrap();
    assert_eq!(got.channels[0].len(), 13588);
    for (got, whole) in got.channels.iter().zip(&whole) {
        let start = start as usize;
        assert!(got[..start] == whole[..start]);
        assert!(got[start..] == whole[start + 300..start + 300 + got.len() - start]);
    }
}

/// One end-of-stream page: its granule position cuts the end.
#[test]
fn a_single_page_stream_trims_its_end() {
    let bytes = sound("tick.ogg");
    let stream = packets(&bytes);
    let total = *centers(&bytes, &stream.packets).last().unwrap();
    let repaged = repage(&stream, 0, |i, last| {
        if i == last {
            (PacketWriteEndInfo::EndStream, total - 500)
        } else {
            (PacketWriteEndInfo::NormalPacket, 0)
        }
    });
    assert_same(
        &decode(&repaged).unwrap().channels,
        &untrimmed(&bytes),
        0,
        12364,
    );
}

#[test]
fn blocks_count_center_to_center() {
    let mut blocks = Blocks::new(256, 2048);
    assert_eq!(blocks.push(false, None, false), 0..0);
    assert_eq!(blocks.push(true, None, false), 0..576);
    assert_eq!(blocks.push(true, Some(1600), false), 576..1600);
    assert_eq!(blocks.push(false, None, false), 1600..2176);
    // the end of stream past the last granule position
    assert_eq!(blocks.push(false, Some(2200), true), 2176..2200);
}

#[test]
fn blocks_trim_the_first_granule_page() {
    let mut blocks = Blocks::new(256, 2048);
    blocks.push(false, None, false);
    assert_eq!(blocks.push(true, Some(400), false), 176..576);
    // later pages count on from the granule position: 400 + 1024 = 1424 > 1000 trims only at the end of stream
    assert_eq!(blocks.push(true, Some(1000), false), 576..1600);
    assert_eq!(blocks.push(true, Some(1500), true), 1600..2100);
}

#[test]
fn blocks_trim_a_single_page_stream_at_its_end() {
    let mut blocks = Blocks::new(256, 2048);
    blocks.push(true, None, false);
    blocks.push(true, None, false);
    assert_eq!(blocks.push(true, Some(1500), true), 1024..1500);
}
