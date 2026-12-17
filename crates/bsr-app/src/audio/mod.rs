//! Audio (song.ts): the output and its mixer, the song's decode on its own thread, and bsr-shell's SongClock read on
//! the context clock: the frames the mixer rendered, at the instants the device plays them (output latency included),
//! carried by the app's clock between buffers (at most MAX_CLOCK_LEAD past the last buffer, never backwards).

mod decode;
mod dsp;
mod format;
pub(crate) mod hit_sounds;
mod mixer;
mod output;
mod song_input;
pub(crate) mod spectrogram;
mod wav;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bsr_shell_play::songclock::{SongClock, MAX_CLOCK_LEAD};

use self::decode::{decode_song, Decoded};
use self::mixer::{Mixer, MixerCommand, Record};
use self::output::{open_device, start_null, Output, RenderOutput, NULL_RATE, RENDER_RATE};
pub(crate) use self::song_input::{SongInput, SongPiece};
use self::wav::WavWriter;

/// The song's rate until its decode tells it.
const DEFAULT_SONG_RATE: f64 = 44100.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OutputKind {
    Device,
    /// No device: a thread paced by the clock (automated runs).
    Null,
    /// A video render: the app's clock is the video's, and the mix is rendered as the render loop moves it.
    Render,
}

pub(crate) enum SongEvent {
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

pub(crate) struct Audio {
    commands: Sender<MixerCommand>,
    shared: Arc<Mutex<Record>>,
    epoch: Instant,
    /// A video render's clock (s).
    render_clock: Option<f64>,
    /// The output device's rate and channels.
    pub(crate) rate: f64,
    pub(crate) channels: u16,
    pub(crate) clock: SongClock,
    last_context_time: f64,
    output: Option<Output>,
    song_decode: Option<Receiver<Decoded>>,
    song_left: Vec<f32>,
    song_right: Vec<f32>,
    song_rate: f64,
    resumes_seen: u64,
    /// Ms from the decode's start to its first chunk and to its end.
    pub(crate) decode_ms: (Option<f64>, Option<f64>),
    decode_started: Option<Instant>,
}

impl Audio {
    /// `mix_out` records the mix; `master` 0 keeps the device silent.
    pub(crate) fn new(
        kind: OutputKind,
        mix_out: Option<PathBuf>,
        master: f32,
    ) -> Result<Audio, String> {
        let epoch = Instant::now();
        let (commands, mixer_commands) = channel();
        let shared = Arc::new(Mutex::new(Record::default()));
        let (output, rate, channels) = match kind {
            OutputKind::Null => {
                let recording = match mix_out {
                    Some(path) => {
                        Some(WavWriter::create(path, NULL_RATE).map_err(|e| e.to_string())?)
                    }
                    None => None,
                };
                let mixer = Mixer::new(mixer_commands, shared.clone(), NULL_RATE as f64);
                (start_null(mixer, epoch, recording), NULL_RATE, 2)
            }
            OutputKind::Render => {
                let mixer = Mixer::new(mixer_commands, shared.clone(), RENDER_RATE as f64);
                let output = Output::Render(Box::new(RenderOutput::new(mixer)));
                (output, RENDER_RATE, 2)
            }
            OutputKind::Device => {
                crate::platform::prepare_audio_output();
                let mixer_shared = shared.clone();
                open_device(
                    move |rate| Mixer::new(mixer_commands, mixer_shared, rate),
                    epoch,
                    mix_out,
                )?
            }
        };
        let _ = commands.send(MixerCommand::MasterGain(master));
        Ok(Audio {
            render_clock: (kind == OutputKind::Render).then_some(0.0),
            commands,
            shared,
            epoch,
            rate: rate as f64,
            channels,
            clock: SongClock::new(),
            last_context_time: 0.0,
            output: Some(output),
            song_decode: None,
            song_left: Vec::new(),
            song_right: Vec::new(),
            song_rate: DEFAULT_SONG_RATE,
            resumes_seen: 0,
            decode_ms: (None, None),
            decode_started: None,
        })
    }

    /// The app's clock in s (the page's performance.now() / 1000); a video render's own clock.
    pub(crate) fn now(&self) -> f64 {
        self.render_clock
            .unwrap_or_else(|| self.epoch.elapsed().as_secs_f64())
    }

    /// A video render: the app's clock moves to `now` (s), the mix up to it appended to `out` (stereo at
    /// `self.rate`, before the master gain).
    pub(crate) fn render_until(&mut self, now: f64, out: &mut Vec<f32>) {
        if let Some(Output::Render(output)) = &mut self.output {
            output.render_until(now, out);
            self.render_clock = Some(now);
        }
    }

    fn send(&self, command: MixerCommand) {
        let _ = self.commands.send(command);
    }

    pub(crate) fn record(&self) -> Record {
        *self.shared.lock().unwrap()
    }

    /// The context clock (s): where the device plays now on the mixer's timeline; monotonic.
    pub(crate) fn context_time(&mut self) -> f64 {
        let record = self.record();
        if record.rate <= 0.0 || record.buffers == 0 {
            return self.last_context_time;
        }
        let start = record.start as f64 / record.rate;
        let end = (record.start + record.frames) as f64 / record.rate;
        let at = start + (self.now() - record.playback);
        let cap = if record.running {
            end + MAX_CLOCK_LEAD
        } else {
            start
        };
        let context_time = at.min(cap).max(self.last_context_time);
        self.last_context_time = context_time;
        context_time
    }

    fn send_clock_commands(&mut self) {
        for command in self.clock.take_commands() {
            let _ = self.commands.send(MixerCommand::Clock(command));
        }
    }

    /// The clock moved by `drive` (given the context time and the app's time), its commands sent to the mixer.
    fn drive_clock<T>(&mut self, drive: impl FnOnce(&mut SongClock, f64, f64) -> T) -> T {
        let (context_time, now) = (self.context_time(), self.now());
        let result = drive(&mut self.clock, context_time, now);
        self.send_clock_commands();
        result
    }

    /// song.ts loadBytes / loadPushed. `Playable` comes with the first frames; the mixer's voice stalls (and the clock
    /// holds) where the decoded part ends until more comes.
    pub(crate) fn load_song(&mut self, input: SongInput) {
        let now = self.now();
        self.clock.release(false, now);
        self.send_clock_commands();
        let (out, decoded) = channel();
        self.song_left.clear();
        self.song_right.clear();
        self.decode_started = Some(Instant::now());
        self.decode_ms = (None, None);
        std::thread::Builder::new()
            .name("song decode".into())
            .spawn(move || decode_song(input, out))
            .expect("the decode thread");
        // the mixer gets the song's rate with Decoded::Rate in poll
        self.song_rate = DEFAULT_SONG_RATE;
        self.song_decode = Some(decoded);
    }

    /// song.ts noSong: the clock runs on the app's clock.
    pub(crate) fn no_song(&mut self) {
        let now = self.now();
        self.clock.release(true, now);
        self.send_clock_commands();
        self.song_decode = None;
    }

    fn decode_elapsed_ms(&self) -> Option<f64> {
        self.decode_started
            .map(|t| t.elapsed().as_secs_f64() * 1000.0)
    }

    /// Once per frame: the decode's news and the mixer's stalls.
    pub(crate) fn poll(&mut self) -> Vec<SongEvent> {
        let mut events = Vec::new();
        if let Some(decoded) = &self.song_decode {
            let mut done = false;
            for message in decoded.try_iter() {
                match message {
                    Decoded::Rate(rate) => {
                        self.song_rate = rate;
                        let _ = self.commands.send(MixerCommand::NewSong(rate));
                    }
                    Decoded::Chunk(chunk) => {
                        for frame in chunk.as_chunks::<2>().0 {
                            self.song_left.push(frame[0]);
                            self.song_right.push(frame[1]);
                        }
                        let _ = self.commands.send(MixerCommand::Chunk(chunk));
                        if !self.clock.copy_ready {
                            // both voices play the decoded song
                            self.clock.copy_ready = true;
                            self.clock.media_ready = true;
                            self.decode_ms.0 = self.decode_elapsed_ms();
                            events.push(SongEvent::Playable);
                        }
                    }
                    Decoded::Done => {
                        let _ = self.commands.send(MixerCommand::SongComplete);
                        self.clock.duration = self.song_left.len() as f64 / self.song_rate;
                        self.decode_ms.1 = self.decode_elapsed_ms();
                        events.push(SongEvent::Complete {
                            left: std::mem::take(&mut self.song_left),
                            right: std::mem::take(&mut self.song_right),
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
                self.song_decode = None;
            }
        }
        let record = self.record();
        let resumed = (record.resumes != self.resumes_seen)
            .then_some(record.resumed)
            .flatten();
        self.resumes_seen = record.resumes;
        self.clock.set_stall(record.stalled_at, resumed);
        events
    }

    pub(crate) fn decoding(&self) -> bool {
        self.song_decode.is_some()
    }

    pub(crate) fn song_rate(&self) -> f64 {
        self.song_rate
    }

    /// Meaningful while the song decodes.
    pub(crate) fn decoded_seconds(&self) -> f64 {
        self.song_left.len() as f64 / self.song_rate
    }

    pub(crate) fn current_time(&mut self) -> f64 {
        self.drive_clock(|clock, context_time, now| clock.current_time(context_time, now))
    }

    pub(crate) fn start(&mut self, time: f64) {
        self.drive_clock(|clock, context_time, now| clock.start(time, context_time, now));
    }

    pub(crate) fn pause(&mut self) {
        self.drive_clock(|clock, context_time, now| clock.pause(context_time, now));
    }

    pub(crate) fn resume(&mut self) {
        self.drive_clock(|clock, context_time, now| clock.resume(context_time, now));
    }

    pub(crate) fn seek(&mut self, time: f64) {
        self.drive_clock(|clock, context_time, now| clock.seek(time, context_time, now));
    }

    pub(crate) fn set_speed(&mut self, rate: f64) {
        self.drive_clock(|clock, context_time, now| clock.set_speed(rate, context_time, now));
    }

    /// The threshold reaches the mixer before the clock's commands it applies to.
    pub(crate) fn set_pitch_compensation(&mut self, enabled: bool, threshold: f64) {
        let (context_time, now) = (self.context_time(), self.now());
        self.clock
            .set_pitch_compensation(enabled, threshold, context_time, now);
        self.send(MixerCommand::PitchThreshold(self.clock.threshold));
        self.send_clock_commands();
    }

    /// song.ts setVolume.
    pub(crate) fn set_song_volume(&self, volume: f64) {
        self.send(MixerCommand::SongGain(volume as f32));
    }

    /// hitsounds.js setVolume.
    pub(crate) fn set_hit_volume(&self, volume: f64) {
        self.send(MixerCommand::HitGain(
            (volume * bsr_shell_play::hitplan::GAIN) as f32,
        ));
    }

    /// Stops the output; returns the recorded mix's file.
    pub(crate) fn finish(&mut self) -> Option<PathBuf> {
        self.output.take()?.finish()
    }
}
