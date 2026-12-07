//! Sound decoding: the song on its own thread (Ogg Vorbis as its pages arrive, WAV once all of it is in), chunks
//! published as they decode; hit sound clips decoded whole.

use std::sync::mpsc::Sender;
use std::sync::Arc;

use super::format::{sniff, Format};
use super::mixer::{Clip, CHUNK};
use super::song_input::{SongInput, SongReader};
use super::wav::Wav;

pub(super) enum Decoded {
    /// The song's own rate, sent before its first chunk.
    Rate(f64),
    Chunk(Arc<[f32]>),
    Done,
    Failed(String),
}

/// i16 / 32768 as bsr-shot converts; a mono sound plays on both channels.
fn stereo_frame(frame: &[i16], channels: usize) -> [f32; 2] {
    let left = frame[0] as f32 / 32768.0;
    let right = if channels > 1 {
        frame[1] as f32 / 32768.0
    } else {
        left
    };
    [left, right]
}

/// A sound file (Ogg Vorbis or WAV) decoded whole to interleaved stereo.
pub(super) fn decode_clip(bytes: &[u8]) -> Result<Clip, String> {
    match sniff(bytes) {
        Format::Ogg => {}
        Format::Wav => {
            let wav = Wav::parse(bytes)?;
            let mut pcm = Vec::with_capacity(wav.frames() * 2);
            for i in 0..wav.frames() {
                pcm.extend_from_slice(&wav.frame(bytes, i));
            }
            return Ok(Clip {
                rate: f64::from(wav.rate),
                pcm,
            });
        }
        format => {
            return Err(format!(
                "the sound is {format}, which the app does not play yet (Ogg Vorbis and WAV only)"
            ))
        }
    }
    let mut reader = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes))
        .map_err(|e| e.to_string())?;
    let channels = reader.ident_hdr.audio_channels.max(1) as usize;
    let rate = reader.ident_hdr.audio_sample_rate as f64;
    let mut pcm = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl().map_err(|e| e.to_string())? {
        for frame in packet.chunks_exact(channels) {
            pcm.extend_from_slice(&stereo_frame(frame, channels));
        }
    }
    Ok(Clip { rate, pcm })
}

/// The song by its sniffed format (song.ts audioMimeType). MP3 / FLAC / MP4 have no decoder here: the replay plays
/// without sound.
pub(super) fn decode_song(input: SongInput, out: Sender<Decoded>) {
    let mut reader = SongReader::new(input);
    reader.wait_for(16);
    match sniff(&reader.bytes) {
        Format::Ogg => decode_ogg(reader, ChunkSender::new(out)),
        Format::Wav => decode_wav(&reader.into_all_bytes(), ChunkSender::new(out)),
        format => {
            let _ = out.send(Decoded::Failed(format!(
                "the song is {format}, which the app does not play yet (Ogg Vorbis and WAV only)"
            )));
        }
    }
}

/// Interleaved stereo frames sent in chunks of CHUNK frames.
struct ChunkSender {
    out: Sender<Decoded>,
    chunk: Vec<f32>,
    sent_any: bool,
}

impl ChunkSender {
    fn new(out: Sender<Decoded>) -> ChunkSender {
        ChunkSender {
            out,
            chunk: Vec::with_capacity(CHUNK * 2),
            sent_any: false,
        }
    }

    fn send(&self, decoded: Decoded) {
        let _ = self.out.send(decoded);
    }

    /// False: the receiver is gone.
    fn push(&mut self, frame: [f32; 2]) -> bool {
        self.chunk.extend_from_slice(&frame);
        if self.chunk.len() < CHUNK * 2 {
            return true;
        }
        self.sent_any = true;
        let full = std::mem::replace(&mut self.chunk, Vec::with_capacity(CHUNK * 2));
        self.out.send(Decoded::Chunk(Arc::from(full))).is_ok()
    }

    fn has_frames(&self) -> bool {
        self.sent_any || !self.chunk.is_empty()
    }

    /// The last partial chunk, then Done.
    fn finish(self) {
        if !self.chunk.is_empty() {
            let _ = self.out.send(Decoded::Chunk(Arc::from(self.chunk)));
        }
        let _ = self.out.send(Decoded::Done);
    }
}

fn decode_wav(bytes: &[u8], mut chunks: ChunkSender) {
    let wav = match Wav::parse(bytes) {
        Ok(wav) => wav,
        Err(e) => {
            chunks.send(Decoded::Failed(format!(
                "the song's WAV can't be read ({e})"
            )));
            return;
        }
    };
    chunks.send(Decoded::Rate(f64::from(wav.rate)));
    for i in 0..wav.frames() {
        if !chunks.push(wav.frame(bytes, i)) {
            return;
        }
    }
    chunks.finish();
}

fn decode_ogg(reader: SongReader, mut chunks: ChunkSender) {
    let streamed = reader.streamed;
    let mut reader = match lewton::inside_ogg::OggStreamReader::new(reader) {
        Ok(reader) => reader,
        Err(e) => {
            chunks.send(Decoded::Failed(format!("the song is not Ogg Vorbis ({e})")));
            return;
        }
    };
    let channels = reader.ident_hdr.audio_channels.max(1) as usize;
    chunks.send(Decoded::Rate(reader.ident_hdr.audio_sample_rate as f64));
    loop {
        match reader.read_dec_packet_itl() {
            Ok(Some(packet)) => {
                for frame in packet.chunks_exact(channels) {
                    if !chunks.push(stereo_frame(frame, channels)) {
                        return;
                    }
                }
            }
            Ok(None) => break,
            // a streamed song whose download stopped plays as far as it came
            Err(e) if streamed && chunks.has_frames() => {
                eprintln!("The song's decode stopped ({e}): it plays as far as it is decoded");
                break;
            }
            Err(e) => {
                chunks.send(Decoded::Failed(e.to_string()));
                return;
            }
        }
    }
    chunks.finish();
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::super::song_input::SongPiece;
    use super::super::wav::tests::wav_bytes;
    use super::*;

    fn run(bytes: Vec<u8>) -> (Option<f64>, Vec<f32>, Option<String>) {
        run_input(SongInput::Bytes(bytes))
    }

    fn run_input(input: SongInput) -> (Option<f64>, Vec<f32>, Option<String>) {
        let (out, decoded) = channel();
        decode_song(input, out);
        let mut pcm = Vec::new();
        let (mut failed, mut rate) = (None, None);
        for message in decoded.try_iter() {
            match message {
                Decoded::Rate(r) => rate = Some(r),
                Decoded::Chunk(chunk) => pcm.extend_from_slice(&chunk),
                Decoded::Done => {}
                Decoded::Failed(e) => failed = Some(e),
            }
        }
        (rate, pcm, failed)
    }

    /// Streamed in pieces of any size, a song decodes to exactly the whole file's samples; a download cut short plays
    /// what arrived; a WAV waits for its end.
    #[test]
    fn a_streamed_song_decodes_as_the_whole() {
        // an Ogg Vorbis file with two audio pages
        let ogg = include_bytes!("../../../../web/assets/sounds/quiet-hihat.ogg").to_vec();
        let (rate, whole, failed) = run(ogg.clone());
        assert_eq!(failed, None);
        assert!(!whole.is_empty());
        for size in [1usize, 7, 4096, 65536] {
            let (pieces, received) = channel();
            let feed = ogg.clone();
            let feeder = std::thread::spawn(move || {
                for piece in feed.chunks(size) {
                    pieces.send(SongPiece::Data(piece.to_vec())).unwrap();
                }
                pieces.send(SongPiece::End).unwrap();
            });
            let (r, pcm, f) = run_input(SongInput::Stream(received));
            feeder.join().unwrap();
            assert_eq!((r, f), (rate, None), "pieces of {size}");
            assert_eq!(pcm, whole, "pieces of {size}");
        }
        // cut short in the last page: the samples so far, no failure
        let last_page = ogg.windows(4).rposition(|w| w == b"OggS").unwrap();
        let (pieces, received) = channel();
        pieces
            .send(SongPiece::Data(ogg[..last_page + 100].to_vec()))
            .unwrap();
        pieces.send(SongPiece::Failed("cut".into())).unwrap();
        let (_, pcm, f) = run_input(SongInput::Stream(received));
        assert_eq!(f, None);
        assert!(!pcm.is_empty() && pcm.len() < whole.len() && pcm[..] == whole[..pcm.len()]);
        // a WAV streamed: decoded once it is all in
        let n = CHUNK + 3;
        let data: Vec<u8> = (0..n)
            .flat_map(|i| (i as i16).wrapping_mul(3).to_le_bytes())
            .collect();
        let wav = wav_bytes(1, 0, 1, 22050, 16, &data, true);
        let (pieces, received) = channel();
        for piece in wav.chunks(100) {
            pieces.send(SongPiece::Data(piece.to_vec())).unwrap();
        }
        pieces.send(SongPiece::End).unwrap();
        let (r, pcm, f) = run_input(SongInput::Stream(received));
        assert_eq!((r, f, pcm.len()), (Some(22050.0), None, n * 2));
    }

    /// A mono WAV over a chunk's length: its rate, every frame on both channels.
    #[test]
    fn decodes_a_wav_song() {
        let n = CHUNK + 7;
        let data: Vec<u8> = (0..n)
            .flat_map(|i| (((i % 200) as i16 - 100) * 100).to_le_bytes())
            .collect();
        let (rate, pcm, failed) = run(wav_bytes(1, 0, 1, 22050, 16, &data, true));
        assert_eq!((rate, failed), (Some(22050.0), None));
        assert_eq!(pcm.len(), n * 2);
        for i in [0, 1, CHUNK - 1, CHUNK, n - 1] {
            let v = f32::from(((i % 200) as i16 - 100) * 100) / 32768.0;
            assert_eq!((pcm[2 * i], pcm[2 * i + 1]), (v, v), "frame {i}");
        }
    }

    /// No decoder: a message that names the format, no rate.
    #[test]
    fn names_an_unsupported_song() {
        let (rate, pcm, failed) = run(b"ID3\x04\0\0\0\0\0\0junk".to_vec());
        assert_eq!((rate, pcm.len()), (None, 0));
        assert!(failed.unwrap().contains("MP3"));
        let (_, _, failed) = run(b"fLaC\0\0\0\x22".to_vec());
        assert!(failed.unwrap().contains("FLAC"));
    }
}
