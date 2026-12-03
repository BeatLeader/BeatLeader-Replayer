//! Audio (song.js): the output and its mixer, the song's decode on its own thread (Ogg Vorbis or WAV, chunks published
//! as they decode), and bsr-shell's SongClock read on the context clock: the frames the mixer rendered, at the instants
//! the device plays them (output latency included), carried by the app's clock between buffers (at most
//! MAX_CLOCK_LEAD past the last buffer, never backwards).

pub mod dsp;
pub mod mixer;
pub mod output;
pub mod wav;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bsr_shell::songclock::{SongClock, MAX_CLOCK_LEAD};

use mixer::{Clip, Cmd, Mixer, Record, CHUNK};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputKind {
    Device,
    /// No device: a thread paced by the clock (automated runs).
    Null,
}

pub enum SongEvent {
    /// The first frames are decoded: a voice can start.
    Playable,
    /// A mono song repeats channel 0 in `right`.
    Complete {
        left: Vec<f32>,
        right: Vec<f32>,
        rate: f32,
    },
    Failed(String),
}

enum Decoded {
    /// The song's own rate, sent before its first chunk.
    Rate(f64),
    Chunk(Arc<[f32]>),
    Done,
    Failed(String),
}

/// A streamed song's bytes (song.js loadPushed). Failed: the rest won't come, what arrived plays.
pub enum SongPiece {
    Data(Vec<u8>),
    End,
    Failed(String),
}

pub enum SongInput {
    Bytes(Vec<u8>),
    Stream(Receiver<SongPiece>),
}

/// Read + Seek over the bytes so far: a read waits for its bytes until the stream ends. All bytes are kept (Ogg's
/// reader seeks back over a page header it read too far).
struct SongReader {
    data: Vec<u8>,
    pos: usize,
    rx: Option<Receiver<SongPiece>>,
    streamed: bool,
}

impl SongReader {
    fn new(input: SongInput) -> SongReader {
        match input {
            SongInput::Bytes(data) => SongReader {
                data,
                pos: 0,
                rx: None,
                streamed: false,
            },
            SongInput::Stream(rx) => SongReader {
                data: Vec::new(),
                pos: 0,
                rx: Some(rx),
                streamed: true,
            },
        }
    }

    /// Waits until `n` bytes are in or the stream ended (what arrived is then the file).
    fn fill(&mut self, n: usize) {
        while self.data.len() < n {
            let Some(rx) = &self.rx else { return };
            match rx.recv() {
                Ok(SongPiece::Data(d)) => self.data.extend_from_slice(&d),
                Ok(SongPiece::End) | Err(_) => self.rx = None,
                Ok(SongPiece::Failed(e)) => {
                    eprintln!(
                        "The song's download stopped at {} bytes ({e})",
                        self.data.len()
                    );
                    self.rx = None;
                }
            }
        }
    }

    /// Every byte, once the stream ended.
    fn all(mut self) -> Vec<u8> {
        self.fill(usize::MAX);
        self.data
    }
}

impl std::io::Read for SongReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        // short only at the end, as a file's read
        self.fill(self.pos + out.len());
        let n = out.len().min(self.data.len().saturating_sub(self.pos));
        out[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl std::io::Seek for SongReader {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        let p = match to {
            std::io::SeekFrom::Start(p) => p as i64,
            std::io::SeekFrom::Current(d) => self.pos as i64 + d,
            std::io::SeekFrom::End(d) => {
                self.fill(usize::MAX);
                self.data.len() as i64 + d
            }
        };
        if p < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a seek before the start",
            ));
        }
        self.pos = p as usize;
        Ok(self.pos as u64)
    }
}

pub struct Audio {
    tx: Sender<Cmd>,
    shared: Arc<Mutex<Record>>,
    epoch: Instant,
    /// The output device's rate and channels.
    pub rate: f64,
    pub channels: u16,
    pub clock: SongClock,
    last_ctx: f64,
    output: Option<output::Output>,
    decode: Option<(u64, Receiver<Decoded>)>,
    serial: u64,
    left: Vec<f32>,
    right: Vec<f32>,
    song_rate: f64,
    resumes: u64,
    /// Ms from the decode's start to its first chunk and to its end.
    pub decode_ms: (Option<f64>, Option<f64>),
    decode_started: Option<Instant>,
}

/// A sound file (Ogg Vorbis or WAV) decoded whole to interleaved stereo.
pub fn decode_clip(bytes: &[u8]) -> Result<Clip, String> {
    match wav::sniff(bytes) {
        wav::Format::Ogg => {}
        wav::Format::Wav => {
            let w = wav::Wav::parse(bytes)?;
            let mut pcm = Vec::with_capacity(w.frames() * 2);
            for i in 0..w.frames() {
                let (l, r) = w.frame(bytes, i);
                pcm.push(l);
                pcm.push(r);
            }
            return Ok(Clip {
                rate: f64::from(w.rate),
                pcm,
            });
        }
        f => {
            return Err(format!(
                "the sound is {}, which the app does not play yet (Ogg Vorbis and WAV only)",
                f.name()
            ))
        }
    }
    let mut r = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes))
        .map_err(|e| e.to_string())?;
    let channels = r.ident_hdr.audio_channels.max(1) as usize;
    let rate = r.ident_hdr.audio_sample_rate as f64;
    let mut pcm = Vec::new();
    while let Some(p) = r.read_dec_packet_itl().map_err(|e| e.to_string())? {
        for f in p.chunks_exact(channels) {
            let l = f[0] as f32 / 32768.0;
            let rr = if channels > 1 {
                f[1] as f32 / 32768.0
            } else {
                l
            };
            pcm.push(l);
            pcm.push(rr);
        }
    }
    Ok(Clip { rate, pcm })
}

/// The song by its sniffed format (song.js audioMimeType): Ogg decodes as its pages arrive, WAV once all of it is in.
/// MP3 / FLAC / MP4 have no decoder here: the replay plays without sound.
fn decode_song(input: SongInput, out: Sender<Decoded>) {
    let mut r = SongReader::new(input);
    r.fill(16);
    match wav::sniff(&r.data) {
        wav::Format::Ogg => decode_ogg(r, out),
        wav::Format::Wav => decode_wav(&r.all(), out),
        f => {
            let _ = out.send(Decoded::Failed(format!(
                "the song is {}, which the app does not play yet (Ogg Vorbis and WAV only)",
                f.name()
            )));
        }
    }
}

fn decode_wav(bytes: &[u8], out: Sender<Decoded>) {
    let w = match wav::Wav::parse(bytes) {
        Ok(w) => w,
        Err(e) => {
            let _ = out.send(Decoded::Failed(format!(
                "the song's WAV can't be read ({e})"
            )));
            return;
        }
    };
    let _ = out.send(Decoded::Rate(f64::from(w.rate)));
    let mut chunk: Vec<f32> = Vec::with_capacity(CHUNK * 2);
    for i in 0..w.frames() {
        let (l, r) = w.frame(bytes, i);
        chunk.push(l);
        chunk.push(r);
        if chunk.len() == CHUNK * 2
            && out
                .send(Decoded::Chunk(Arc::from(std::mem::replace(
                    &mut chunk,
                    Vec::with_capacity(CHUNK * 2),
                ))))
                .is_err()
        {
            return;
        }
    }
    if !chunk.is_empty() {
        let _ = out.send(Decoded::Chunk(Arc::from(chunk)));
    }
    let _ = out.send(Decoded::Done);
}

fn decode_ogg(reader: SongReader, out: Sender<Decoded>) {
    let streamed = reader.streamed;
    let mut r = match lewton::inside_ogg::OggStreamReader::new(reader) {
        Ok(r) => r,
        Err(e) => {
            let _ = out.send(Decoded::Failed(format!("the song is not Ogg Vorbis ({e})")));
            return;
        }
    };
    let channels = r.ident_hdr.audio_channels.max(1) as usize;
    let _ = out.send(Decoded::Rate(r.ident_hdr.audio_sample_rate as f64));
    let mut chunk: Vec<f32> = Vec::with_capacity(CHUNK * 2);
    let mut any = false;
    loop {
        match r.read_dec_packet_itl() {
            Ok(Some(p)) => {
                for f in p.chunks_exact(channels) {
                    // i16 / 32768 as bsr-shot converts; a mono song plays on both channels
                    let l = f[0] as f32 / 32768.0;
                    chunk.push(l);
                    chunk.push(if channels > 1 {
                        f[1] as f32 / 32768.0
                    } else {
                        l
                    });
                    if chunk.len() == CHUNK * 2 {
                        any = true;
                        if out
                            .send(Decoded::Chunk(Arc::from(std::mem::replace(
                                &mut chunk,
                                Vec::with_capacity(CHUNK * 2),
                            ))))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
            Ok(None) => break,
            // a streamed song whose download stopped plays as far as it came
            Err(e) if streamed && (any || !chunk.is_empty()) => {
                eprintln!("The song's decode stopped ({e}): it plays as far as it is decoded");
                break;
            }
            Err(e) => {
                let _ = out.send(Decoded::Failed(e.to_string()));
                return;
            }
        }
    }
    if !chunk.is_empty() {
        let _ = out.send(Decoded::Chunk(Arc::from(chunk)));
    }
    let _ = out.send(Decoded::Done);
}

impl Audio {
    /// `mix_out` records the mix; `master` 0 keeps the device silent.
    pub fn new(kind: OutputKind, mix_out: Option<PathBuf>, master: f32) -> Result<Audio, String> {
        let epoch = Instant::now();
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Record::default()));
        let (output, rate, channels) = match kind {
            OutputKind::Null => {
                let wav = match mix_out {
                    Some(p) => Some(
                        output::WavWriter::create(p, output::NULL_RATE)
                            .map_err(|e| e.to_string())?,
                    ),
                    None => None,
                };
                (
                    output::null(
                        Mixer::new(rx, shared.clone(), output::NULL_RATE as f64),
                        epoch,
                        wav,
                    ),
                    output::NULL_RATE,
                    2,
                )
            }
            OutputKind::Device => {
                // iOS: the playback audio session first (cpal sets none)
                #[cfg(target_os = "ios")]
                crate::platform::ios::audio_session_start();
                let s = shared.clone();
                output::device(move |rate| Mixer::new(rx, s, rate), epoch, mix_out)?
            }
        };
        let _ = tx.send(Cmd::Master(master));
        Ok(Audio {
            tx,
            shared,
            epoch,
            rate: rate as f64,
            channels,
            clock: SongClock::new(),
            last_ctx: 0.0,
            output: Some(output),
            decode: None,
            serial: 0,
            left: Vec::new(),
            right: Vec::new(),
            song_rate: 44100.0,
            resumes: 0,
            decode_ms: (None, None),
            decode_started: None,
        })
    }

    /// The app's clock in s (the page's performance.now() / 1000).
    pub fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn record(&self) -> Record {
        *self.shared.lock().unwrap()
    }

    /// The context clock (s): where the device plays now on the mixer's timeline; monotonic.
    pub fn ctx(&mut self) -> f64 {
        let r = self.record();
        if r.rate <= 0.0 || r.buffers == 0 {
            return self.last_ctx;
        }
        let start = r.start as f64 / r.rate;
        let end = (r.start + r.frames) as f64 / r.rate;
        let at = start + (self.now() - r.playback);
        let cap = if r.running {
            end + MAX_CLOCK_LEAD
        } else {
            start
        };
        let ctx = at.min(cap).max(self.last_ctx);
        self.last_ctx = ctx;
        ctx
    }

    /// Sends the clock's commands to the mixer.
    fn flush(&mut self) {
        for c in self.clock.take_commands() {
            let _ = self.tx.send(Cmd::Clock(c));
        }
    }

    /// song.js loadBytes / loadPushed. `Playable` comes with the first frames; the mixer's voice stalls (and the clock
    /// holds) where the decoded part ends until more comes.
    pub fn load_song(&mut self, input: SongInput) {
        self.clock.release(false);
        self.flush();
        self.serial += 1;
        let (out, rx) = channel();
        self.left.clear();
        self.right.clear();
        self.decode_started = Some(Instant::now());
        self.decode_ms = (None, None);
        std::thread::Builder::new()
            .name("song decode".into())
            .spawn(move || decode_song(input, out))
            .expect("the decode thread");
        // the mixer gets the song's rate with Decoded::Rate in poll
        self.song_rate = 44100.0;
        self.decode = Some((self.serial, rx));
    }

    /// song.js noSong: the clock runs on the app's clock.
    pub fn no_song(&mut self) {
        self.clock.release(true);
        self.flush();
        self.decode = None;
    }

    /// Once per frame: the decode's news and the mixer's stalls.
    pub fn poll(&mut self) -> Vec<SongEvent> {
        let mut events = Vec::new();
        if let Some((_, rx)) = &self.decode {
            let mut done = false;
            for d in rx.try_iter() {
                match d {
                    Decoded::Rate(rate) => {
                        self.song_rate = rate;
                        let _ = self.tx.send(Cmd::Song(rate));
                    }
                    Decoded::Chunk(c) => {
                        for f in c.chunks_exact(2) {
                            self.left.push(f[0]);
                            self.right.push(f[1]);
                        }
                        let _ = self.tx.send(Cmd::Chunk(c));
                        if !self.clock.copy_ready {
                            self.clock.copy_ready = true;
                            self.decode_ms.0 = self
                                .decode_started
                                .map(|t| t.elapsed().as_secs_f64() * 1000.0);
                            events.push(SongEvent::Playable);
                        }
                    }
                    Decoded::Done => {
                        let _ = self.tx.send(Cmd::SongComplete);
                        self.clock.duration = self.left.len() as f64 / self.song_rate;
                        self.decode_ms.1 = self
                            .decode_started
                            .map(|t| t.elapsed().as_secs_f64() * 1000.0);
                        events.push(SongEvent::Complete {
                            left: std::mem::take(&mut self.left),
                            right: std::mem::take(&mut self.right),
                            rate: self.song_rate as f32,
                        });
                        done = true;
                    }
                    Decoded::Failed(e) => {
                        events.push(SongEvent::Failed(e));
                        done = true;
                    }
                }
            }
            if done {
                self.decode = None;
            }
        }
        let r = self.record();
        let resumed = (r.resumes != self.resumes).then_some(r.resumed).flatten();
        self.resumes = r.resumes;
        self.clock.set_stall(r.stalled_at, resumed);
        events
    }

    pub fn decoding(&self) -> bool {
        self.decode.is_some()
    }

    pub fn song_rate(&self) -> f64 {
        self.song_rate
    }

    /// Meaningful while the song decodes.
    pub fn decoded_seconds(&self) -> f64 {
        self.left.len() as f64 / self.song_rate
    }

    pub fn current_time(&mut self) -> f64 {
        let (ctx, now) = (self.ctx(), self.now());
        let t = self.clock.current_time(ctx, now);
        self.flush();
        t
    }

    pub fn start(&mut self, time: f64) {
        let (ctx, now) = (self.ctx(), self.now());
        self.clock.start(time, ctx, now);
        self.flush();
    }

    pub fn pause(&mut self) {
        let (ctx, now) = (self.ctx(), self.now());
        self.clock.pause(ctx, now);
        self.flush();
    }

    pub fn resume(&mut self) {
        let (ctx, now) = (self.ctx(), self.now());
        self.clock.resume(ctx, now);
        self.flush();
    }

    pub fn seek(&mut self, time: f64) {
        let (ctx, now) = (self.ctx(), self.now());
        self.clock.seek(time, ctx, now);
        self.flush();
    }

    pub fn set_speed(&mut self, rate: f64) {
        let (ctx, now) = (self.ctx(), self.now());
        self.clock.set_speed(rate, ctx, now);
        self.flush();
    }

    pub fn set_pitch_compensation(&mut self, enabled: bool, threshold: f64) {
        let (ctx, now) = (self.ctx(), self.now());
        self.clock
            .set_pitch_compensation(enabled, threshold, ctx, now);
        let _ = self.tx.send(Cmd::Threshold(self.clock.threshold));
        self.flush();
    }

    /// song.js setVolume.
    pub fn set_song_volume(&self, v: f64) {
        let _ = self.tx.send(Cmd::SongGain(v as f32));
    }

    /// hitsounds.js setVolume.
    pub fn set_hit_volume(&self, v: f64) {
        let _ = self
            .tx
            .send(Cmd::HitGain((v * bsr_shell::hitplan::GAIN) as f32));
    }

    /// Stops the output; returns the recorded mix's file.
    pub fn finish(&mut self) -> Option<PathBuf> {
        self.output.take()?.finish()
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        if let Some(o) = self.output.take() {
            o.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(bytes: Vec<u8>) -> (Option<f64>, Vec<f32>, Option<String>) {
        run_input(SongInput::Bytes(bytes))
    }

    fn run_input(input: SongInput) -> (Option<f64>, Vec<f32>, Option<String>) {
        let (out, rx) = channel();
        decode_song(input, out);
        let mut pcm = Vec::new();
        let (mut failed, mut rate) = (None, None);
        for d in rx.try_iter() {
            match d {
                Decoded::Rate(r) => rate = Some(r),
                Decoded::Chunk(c) => pcm.extend_from_slice(&c),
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
            let (tx, rx) = channel();
            let feed = ogg.clone();
            let t = std::thread::spawn(move || {
                for c in feed.chunks(size) {
                    tx.send(SongPiece::Data(c.to_vec())).unwrap();
                }
                tx.send(SongPiece::End).unwrap();
            });
            let (r, pcm, f) = run_input(SongInput::Stream(rx));
            t.join().unwrap();
            assert_eq!((r, f), (rate, None), "pieces of {size}");
            assert_eq!(pcm, whole, "pieces of {size}");
        }
        // cut short in the last page: the samples so far, no failure
        let last_page = ogg.windows(4).rposition(|w| w == b"OggS").unwrap();
        let (tx, rx) = channel();
        tx.send(SongPiece::Data(ogg[..last_page + 100].to_vec()))
            .unwrap();
        tx.send(SongPiece::Failed("cut".into())).unwrap();
        let (_, pcm, f) = run_input(SongInput::Stream(rx));
        assert_eq!(f, None);
        assert!(!pcm.is_empty() && pcm.len() < whole.len() && pcm[..] == whole[..pcm.len()]);
        // a WAV streamed: decoded once it is all in
        let n = CHUNK + 3;
        let data: Vec<u8> = (0..n)
            .flat_map(|i| (i as i16).wrapping_mul(3).to_le_bytes())
            .collect();
        let wav = wav::tests::make(1, 0, 1, 22050, 16, &data, true);
        let (tx, rx) = channel();
        for c in wav.chunks(100) {
            tx.send(SongPiece::Data(c.to_vec())).unwrap();
        }
        tx.send(SongPiece::End).unwrap();
        let (r, pcm, f) = run_input(SongInput::Stream(rx));
        assert_eq!((r, f, pcm.len()), (Some(22050.0), None, n * 2));
    }

    /// A mono WAV over a chunk's length: its rate, every frame on both channels.
    #[test]
    fn decodes_a_wav_song() {
        let n = CHUNK + 7;
        let data: Vec<u8> = (0..n)
            .flat_map(|i| (((i % 200) as i16 - 100) * 100).to_le_bytes())
            .collect();
        let (rate, pcm, failed) = run(wav::tests::make(1, 0, 1, 22050, 16, &data, true));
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
