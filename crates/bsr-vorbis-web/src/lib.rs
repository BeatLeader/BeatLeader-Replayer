//! Ogg Vorbis decoded whole to planar f32 with lewton: the page's decoder on Safari, whose decodeAudioData has no
//! Vorbis (site/src/app/vorbis.ts runs it in vorbis-worker.ts). The samples are libvorbis's, as vorbisfile returns
//! them: lewton's packets cut the same stream at other places (up to the next window's overlap, not to the window's
//! center), so libvorbis's trimming is applied to stream positions (`Blocks`).
//!
//! Build: `wasm-pack build crates/bsr-vorbis-web --target web --out-dir ../../site/src/app/pkg-vorbis --release`.

use std::io::Cursor;
use std::ops::Range;

use lewton::audio::{get_decoded_sample_count, read_audio_packet_generic, PreviousWindowRight};
use lewton::header::{read_header_comment, read_header_ident, read_header_setup};
use lewton::header::{IdentHeader, SetupHeader};
use ogg::{Packet, PacketReader};

/// The decoded sound: one sample list per channel.
pub struct Pcm {
    pub sample_rate: u32,
    pub channels: Vec<Vec<f32>>,
}

/// libvorbis's sample accounting over a logical stream's blocks (vorbis_synthesis_blockin, one packet at a time as
/// vorbisfile feeds it), in stream positions from the first block's center.
pub struct Blocks {
    short: i64,
    long: i64,
    previous: Option<i64>,
    center: i64,
    granule: Option<i64>,
}

impl Blocks {
    pub fn new(short: usize, long: usize) -> Blocks {
        Blocks {
            short: short as i64,
            long: long as i64,
            previous: None,
            center: 0,
            granule: None,
        }
    }

    /// The positions a decoded block hands out: from the previous block's center to its own, the first block none.
    /// `granule`: its page's granule position when it is the last packet completed on the page. The first granule
    /// position below the samples decoded so far trims the start of that block's samples (the end at the stream's
    /// end); a later one trims the end of the stream's last block.
    pub fn push(&mut self, long: bool, granule: Option<i64>, end_of_stream: bool) -> Range<i64> {
        let size = if long { self.long } else { self.short };
        let start = self.center;
        if let Some(previous) = self.previous {
            self.center += previous / 4 + size / 4;
        }
        self.previous = Some(size);
        let count = self.center - start;
        let mut range = start..self.center;
        match &mut self.granule {
            None => {
                if let Some(granule) = granule {
                    self.granule = Some(granule);
                    let extra = (self.center - granule).clamp(0, count);
                    if end_of_stream {
                        range.end -= extra;
                    } else {
                        range.start += extra;
                    }
                }
            }
            Some(at) => {
                *at += count;
                if let Some(granule) = granule {
                    if end_of_stream && *at > granule {
                        range.end -= (*at - granule).min(count);
                    }
                    *at = granule;
                }
            }
        }
        range
    }
}

struct Link {
    serial: u32,
    ident: IdentHeader,
    setup: SetupHeader,
    previous: PreviousWindowRight,
    blocks: Blocks,
    /// The channels' length at the link's first sample.
    base: usize,
    /// Stream positions dropped by trimming, and the end of the last range kept.
    dropped: usize,
    kept: i64,
    /// A long first block's samples from its center to its right overlap when the next window is short: lewton hands
    /// out a stream's samples from its first block's right overlap on, libvorbis from that block's center.
    head: Option<Vec<Vec<f32>>>,
}

impl Link {
    /// The three header packets, `first` the identification header.
    fn read(
        first: Packet,
        reader: &mut PacketReader<Cursor<&[u8]>>,
        base: usize,
    ) -> Result<Link, String> {
        let serial = first.stream_serial();
        let ident =
            read_header_ident(&first.data).map_err(|e| format!("not Ogg Vorbis ({e:?})"))?;
        let mut next = || loop {
            match reader.read_packet() {
                Ok(Some(packet)) if packet.stream_serial() == serial => return Ok(packet),
                Ok(Some(_)) => {}
                Ok(None) => return Err("the Vorbis headers are cut short".to_owned()),
                Err(e) => return Err(format!("the Ogg data can't be read ({e})")),
            }
        };
        read_header_comment(&next()?.data)
            .map_err(|e| format!("bad Vorbis comment header ({e:?})"))?;
        let setup = read_header_setup(
            &next()?.data,
            ident.audio_channels,
            (ident.blocksize_0, ident.blocksize_1),
        )
        .map_err(|e| format!("bad Vorbis setup header ({e:?})"))?;
        let blocks = Blocks::new(1 << ident.blocksize_0, 1 << ident.blocksize_1);
        Ok(Link {
            serial,
            ident,
            setup,
            previous: PreviousWindowRight::new(),
            blocks,
            base,
            dropped: 0,
            kept: 0,
            head: None,
        })
    }

    /// A block's output length tells its size: a short block's is half the short size, a long block's never is.
    fn is_long(&self, samples: usize) -> bool {
        self.ident.blocksize_0 != self.ident.blocksize_1
            && samples != 1 << (self.ident.blocksize_0 - 1)
    }

    /// A packet libvorbis can't decode is skipped, as vorbisfile does.
    fn decode(&mut self, packet: &Packet, channels: &mut [Vec<f32>]) {
        let first = self.previous.is_empty();
        let Some(samples) = decode_packet(&self.ident, &self.setup, packet, &mut self.previous)
        else {
            return;
        };
        let long = if first {
            let count = get_decoded_sample_count(&self.ident, &self.setup, &packet.data);
            let long = count.is_ok_and(|count| self.is_long(count));
            if long {
                // decoded again over its own right part: its left overlap is garbage, its center on is the block's
                let tail = ((1 << self.ident.blocksize_1) - (1 << self.ident.blocksize_0)) / 4;
                let mut primed = PreviousWindowRight::new();
                decode_packet(&self.ident, &self.setup, packet, &mut primed);
                let again = decode_packet(&self.ident, &self.setup, packet, &mut primed);
                self.head = again.map(|again| {
                    again
                        .into_iter()
                        .map(|channel| channel[channel.len().saturating_sub(tail)..].to_vec())
                        .collect()
                });
            }
            long
        } else {
            let long = self.is_long(samples.first().map_or(0, Vec::len));
            if let Some(head) = self.head.take().filter(|_| !long) {
                for (channel, head) in channels.iter_mut().zip(head) {
                    channel.extend_from_slice(&head);
                }
            }
            long
        };
        for (channel, samples) in channels.iter_mut().zip(samples) {
            channel.extend_from_slice(&samples);
        }
        let granule = (packet.last_in_page() && packet.absgp_page() != u64::MAX)
            .then(|| packet.absgp_page() as i64);
        let range = self.blocks.push(long, granule, packet.last_in_stream());
        if range.start > self.kept {
            let from = self.index(self.kept);
            let to = self.index(range.start);
            for channel in channels.iter_mut() {
                let to = to.min(channel.len());
                channel.drain(from.min(to)..to);
            }
            self.dropped += (range.start - self.kept) as usize;
        }
        self.kept = self.kept.max(range.end);
    }

    fn index(&self, position: i64) -> usize {
        self.base + position as usize - self.dropped
    }

    /// The samples past the last position handed out go.
    fn finish(&self, channels: &mut [Vec<f32>]) {
        let end = self.index(self.kept);
        for channel in channels.iter_mut() {
            channel.truncate(end);
        }
    }
}

fn decode_packet(
    ident: &IdentHeader,
    setup: &SetupHeader,
    packet: &Packet,
    previous: &mut PreviousWindowRight,
) -> Option<Vec<Vec<f32>>> {
    read_audio_packet_generic(ident, setup, &packet.data, previous).ok()
}

/// The last page's granule position: the stream's length in frames, as a capacity hint.
fn length_hint(bytes: &[u8]) -> usize {
    let at = bytes.windows(4).rposition(|w| w == b"OggS");
    let granule = at
        .and_then(|at| bytes.get(at + 6..at + 14))
        .map(|b| i64::from_le_bytes(b.try_into().unwrap_or_default()));
    granule
        .and_then(|g| usize::try_from(g).ok())
        .unwrap_or(0)
        .min(bytes.len() * 16)
}

/// Every link of a chained file plays while its channel count and rate stay those of the first.
pub fn decode(bytes: &[u8]) -> Result<Pcm, String> {
    let mut reader = PacketReader::new(Cursor::new(bytes));
    let first = reader
        .read_packet()
        .map_err(|e| format!("not Ogg ({e})"))?
        .ok_or("no Ogg data")?;
    let mut link = Link::read(first, &mut reader, 0)?;
    let sample_rate = link.ident.audio_sample_rate;
    let channel_count = link.ident.audio_channels;
    let hint = length_hint(bytes);
    let mut channels: Vec<Vec<f32>> = (0..channel_count)
        .map(|_| Vec::with_capacity(hint))
        .collect();
    loop {
        let packet = match reader.read_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(e) if channels[0].is_empty() => {
                return Err(format!("the Ogg data can't be read ({e})"))
            }
            Err(_) => break,
        };
        if packet.stream_serial() == link.serial {
            link.decode(&packet, &mut channels);
        } else if packet.first_in_stream() {
            link.finish(&mut channels);
            match Link::read(packet, &mut reader, channels[0].len()) {
                Ok(next)
                    if next.ident.audio_sample_rate == sample_rate
                        && next.ident.audio_channels == channel_count =>
                {
                    link = next
                }
                _ => break,
            }
        }
    }
    link.finish(&mut channels);
    if channels[0].is_empty() {
        return Err("no audio in the Ogg Vorbis stream".to_owned());
    }
    Ok(Pcm {
        sample_rate,
        channels,
    })
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub struct Decoded(super::Pcm);

    #[wasm_bindgen]
    impl Decoded {
        #[wasm_bindgen(getter, js_name = sampleRate)]
        pub fn sample_rate(&self) -> u32 {
            self.0.sample_rate
        }

        #[wasm_bindgen(getter, js_name = channelCount)]
        pub fn channel_count(&self) -> usize {
            self.0.channels.len()
        }

        /// A channel's samples, moved out: empty when taken before.
        #[wasm_bindgen(js_name = takeChannel)]
        pub fn take_channel(&mut self, channel: usize) -> Vec<f32> {
            self.0
                .channels
                .get_mut(channel)
                .map(std::mem::take)
                .unwrap_or_default()
        }
    }

    #[wasm_bindgen]
    pub fn decode(bytes: &[u8]) -> Result<Decoded, JsError> {
        super::decode(bytes)
            .map(Decoded)
            .map_err(|e| JsError::new(&e))
    }
}
