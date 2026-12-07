//! The mixer on the audio thread: the song voice, the hit sounds, their gains, the context clock. Commands apply at the
//! next buffer; every voice starts at its context time to the sample (a late start skips ahead by its lateness, so the
//! song clock's line holds). The context clock counts the frames rendered while running (it stops while suspended, as
//! an AudioContext's currentTime); each buffer publishes where it plays on the app's clock.

mod hit_voice;
mod song_voice;

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use bsr_shell_play::songclock::{Command, Voice};

use self::hit_voice::HitVoice;
pub(super) use self::hit_voice::{Clip, GainCurve, GainEvent, Hit};
use self::song_voice::{Song, SongVoice};
use super::dsp::{Kernel, Wsola};
use super::DEFAULT_SONG_RATE;

/// Song frames per decoded chunk.
pub(super) const CHUNK: usize = 1 << 16;

pub(super) enum MixerCommand {
    /// A new song at this rate; its chunks follow.
    NewSong(f64),
    Chunk(Arc<[f32]>),
    SongComplete,
    Clock(Command),
    SongGain(f32),
    HitGain(f32),
    /// The recorded mix is taken before the master gain.
    MasterGain(f32),
    PlanHit(Box<Hit>),
    /// Stops planned hits that have not started (hitsounds.js cancel).
    CancelHits(Vec<u64>),
    /// The stretched voice plays at max(speed, threshold).
    PitchThreshold(f64),
}

/// What the audio thread publishes after each buffer.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Record {
    /// The context frame count at the buffer's first frame, the buffer's frames, the device rate.
    pub(crate) start: u64,
    pub(crate) frames: u64,
    pub(crate) rate: f64,
    /// Where the buffer's first frame plays on the app's clock (s).
    pub(crate) playback: f64,
    pub(crate) running: bool,
    /// The song voice's stall position (s), and the last resume (position s, context s) with its count.
    pub(crate) stalled_at: Option<f64>,
    pub(crate) resumed: Option<(f64, f64)>,
    pub(crate) resumes: u64,
    /// Buffers rendered; frames skipped by late voice starts.
    pub(crate) buffers: u64,
    pub(crate) late_frames: u64,
    /// The recording's frame count at this buffer's first frame (suspended buffers are recorded too).
    pub(crate) tap: u64,
}

pub(super) struct Mixer {
    commands: Receiver<MixerCommand>,
    shared: Arc<Mutex<Record>>,
    rate: f64,
    kernel: Kernel,
    song: Option<Song>,
    voice: Option<SongVoice>,
    hits: Vec<HitVoice>,
    song_gain: f32,
    hit_gain: f32,
    master_gain: f32,
    pitch_threshold: f64,
    suspended: bool,
    context_frames: u64,
    recorded_frames: u64,
    record: Record,
}

impl Mixer {
    pub(super) fn new(
        commands: Receiver<MixerCommand>,
        shared: Arc<Mutex<Record>>,
        rate: f64,
    ) -> Mixer {
        Mixer {
            commands,
            shared,
            rate,
            kernel: Kernel::new(),
            song: None,
            voice: None,
            hits: Vec::with_capacity(512),
            song_gain: 0.3,
            hit_gain: 0.09,
            master_gain: 1.0,
            pitch_threshold: 0.1,
            suspended: false,
            context_frames: 0,
            recorded_frames: 0,
            record: Record {
                rate,
                running: true,
                ..Record::default()
            },
        }
    }

    fn song_rate(&self) -> f64 {
        self.song.as_ref().map_or(DEFAULT_SONG_RATE, |s| s.rate)
    }

    fn apply(&mut self, command: MixerCommand) {
        match command {
            MixerCommand::NewSong(rate) => {
                self.song = Some(Song::new(rate));
                self.voice = None;
            }
            MixerCommand::Chunk(chunk) => {
                if let Some(song) = &mut self.song {
                    song.frames += (chunk.len() / 2) as i64;
                    song.chunks.push(chunk);
                }
            }
            MixerCommand::SongComplete => {
                if let Some(song) = &mut self.song {
                    song.complete = true;
                }
            }
            MixerCommand::Clock(command) => self.apply_clock(command),
            MixerCommand::SongGain(gain) => self.song_gain = gain,
            MixerCommand::HitGain(gain) => self.hit_gain = gain,
            MixerCommand::MasterGain(gain) => self.master_gain = gain,
            MixerCommand::PlanHit(hit) => self.hits.push(HitVoice::new(hit)),
            MixerCommand::CancelHits(ids) => {
                self.hits.retain(|h| h.started || !ids.contains(&h.hit.id))
            }
            MixerCommand::PitchThreshold(threshold) => self.pitch_threshold = threshold,
        }
    }

    fn apply_clock(&mut self, command: Command) {
        match command {
            Command::Start {
                voice,
                when,
                offset,
                rate,
            } => {
                let song_rate = self.song_rate();
                let tempo = rate.max(self.pitch_threshold);
                let stretch = (voice == Voice::Stretched && tempo != 1.0)
                    .then(|| Wsola::new(song_rate, tempo, offset * song_rate));
                self.voice = Some(SongVoice::new(voice, when, offset, rate, stretch));
                self.record.stalled_at = None;
            }
            Command::Stop => self.voice = None,
            Command::Rate(rate) => {
                let song_rate = self.song_rate();
                let pitch_threshold = self.pitch_threshold;
                if let Some(voice) = &mut self.voice {
                    if voice.started && voice.kind == Voice::Stretched {
                        // the stretch restarts at the voice's nominal position at the new tempo
                        let nominal = voice.nominal_position();
                        let tempo = rate.max(pitch_threshold);
                        voice.stretch =
                            (tempo != 1.0).then(|| Wsola::new(song_rate, tempo, nominal));
                        voice.position = if tempo != 1.0 { 0.0 } else { nominal };
                    }
                    voice.rate = rate;
                }
            }
            Command::Suspend => self.suspended = true,
            Command::Resume => self.suspended = false,
            // the page's clock's alone
            Command::Page(_) => {}
        }
    }

    /// Renders `out` (interleaved, `channels` per frame) whose first frame plays at `playback` (s, the app's clock);
    /// `tap`: the mix before the master gain (stereo), for the recording.
    pub(super) fn render(
        &mut self,
        out: &mut [f32],
        channels: usize,
        playback: f64,
        mut tap: Option<&mut Vec<f32>>,
    ) {
        while let Ok(command) = self.commands.try_recv() {
            self.apply(command);
        }
        let frames = out.len() / channels.max(1);
        let start = self.context_frames;
        if self.suspended {
            out.fill(0.0);
            if let Some(tap) = tap.as_deref_mut() {
                tap.extend(std::iter::repeat_n(0.0, frames * 2));
            }
        } else {
            for f in 0..frames {
                let t = (self.context_frames + f as u64) as f64 / self.rate;
                let song = self.song_sample(t);
                let hits = if self.hits.is_empty() {
                    [0.0; 2]
                } else {
                    self.hit_sample(t)
                };
                let left = song[0] * self.song_gain + hits[0] * self.hit_gain;
                let right = song[1] * self.song_gain + hits[1] * self.hit_gain;
                if let Some(tap) = tap.as_deref_mut() {
                    tap.push(left);
                    tap.push(right);
                }
                let frame = &mut out[f * channels..(f + 1) * channels];
                match channels {
                    1 => frame[0] = (left + right) * 0.5 * self.master_gain,
                    _ => {
                        frame[0] = left * self.master_gain;
                        frame[1] = right * self.master_gain;
                        for x in &mut frame[2..] {
                            *x = 0.0;
                        }
                    }
                }
            }
            self.context_frames += frames as u64;
            self.hits.retain(|h| !h.started || h.position.is_finite());
        }
        self.record.start = start;
        self.record.tap = self.recorded_frames;
        self.recorded_frames += frames as u64;
        self.record.frames = if self.suspended { 0 } else { frames as u64 };
        self.record.playback = playback;
        self.record.running = !self.suspended;
        self.record.buffers += 1;
        if let Ok(mut shared) = self.shared.try_lock() {
            *shared = self.record;
        }
    }
}
