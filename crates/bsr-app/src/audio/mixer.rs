//! The mixer on the audio thread: the song voice, the hit sounds, their gains, the context clock. Commands apply at the
//! next buffer; every voice starts at its context time to the sample (a late start skips ahead by its lateness, so the
//! song clock's line holds). The context clock counts the frames rendered while running (it stops while suspended, as
//! an AudioContext's currentTime); each buffer publishes where it plays on the app's clock.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use bsr_shell::songclock::{Command, Voice};

use super::dsp::{Kernel, Source, Wsola};

/// Song frames per decoded chunk.
pub const CHUNK: usize = 1 << 16;

/// A hit sound: interleaved stereo.
pub struct Clip {
    pub rate: f64,
    pub pcm: Vec<f32>,
}

impl Clip {
    pub fn frames(&self) -> i64 {
        (self.pcm.len() / 2) as i64
    }

    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.rate
    }
}

impl Source for Clip {
    fn frame(&self, i: i64) -> Option<[f32; 2]> {
        if i < 0 || i >= self.frames() {
            return Some([0.0; 2]);
        }
        let k = i as usize * 2;
        Some([self.pcm[k], self.pcm[k + 1]])
    }
}

/// A planned hit sound (hitsounds.js start).
pub struct Hit {
    pub id: u64,
    pub clip: Arc<Clip>,
    /// Context time (s) it starts, offset (s) into the clip, playback rate.
    pub when: f64,
    pub offset: f64,
    pub rate: f64,
    /// The gain's events (setValueAtTime: context time, value), in order; the initial value first at -inf.
    pub gains: Vec<(f64, f32)>,
    /// setValueCurveAtTime: (start, duration, values).
    pub curve: Option<(f64, f64, Vec<f32>)>,
    pub stop_at: Option<f64>,
}

pub enum Cmd {
    /// A new song at this rate; its chunks follow.
    Song(f64),
    Chunk(Arc<[f32]>),
    SongComplete,
    Clock(Command),
    SongGain(f32),
    HitGain(f32),
    /// The recorded mix is taken before the master gain.
    Master(f32),
    Hit(Box<Hit>),
    /// Stops planned hits that have not started (hitsounds.js cancel).
    Cancel(Vec<u64>),
    /// The pitch compensation threshold (the stretched voice plays at max(speed, threshold)).
    Threshold(f64),
}

/// What the audio thread publishes after each buffer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Record {
    /// The context frame count at the buffer's first frame, the buffer's frames, the device rate.
    pub start: u64,
    pub frames: u64,
    pub rate: f64,
    /// Where the buffer's first frame plays on the app's clock (s).
    pub playback: f64,
    pub running: bool,
    /// The song voice's stall position (s), and the last resume (position s, context s) with its count.
    pub stalled_at: Option<f64>,
    pub resumed: Option<(f64, f64)>,
    pub resumes: u64,
    /// Buffers rendered; frames skipped by late voice starts.
    pub buffers: u64,
    pub late_frames: u64,
    /// The recording's frame count at this buffer's first frame (suspended buffers are recorded too).
    pub tap: u64,
}

struct Song {
    rate: f64,
    chunks: Vec<Arc<[f32]>>,
    frames: i64,
    complete: bool,
}

impl Source for Song {
    fn frame(&self, i: i64) -> Option<[f32; 2]> {
        if i < 0 {
            return Some([0.0; 2]);
        }
        if i >= self.frames {
            return if self.complete { Some([0.0; 2]) } else { None };
        }
        let c = &self.chunks[i as usize / CHUNK];
        let k = (i as usize % CHUNK) * 2;
        Some([c[k], c[k + 1]])
    }
}

struct SongVoice {
    kind: Voice,
    when: f64,
    offset: f64,
    rate: f64,
    started: bool,
    /// Resampled: the song frame read next. Stretched: the stretched stream's frame read next.
    pos: f64,
    stretch: Option<Wsola>,
    stalled: bool,
}

struct HitVoice {
    hit: Box<Hit>,
    started: bool,
    pos: f64,
    gain_at: usize,
    gain: f32,
}

pub struct Mixer {
    rx: Receiver<Cmd>,
    shared: Arc<Mutex<Record>>,
    rate: f64,
    kernel: Kernel,
    song: Option<Song>,
    voice: Option<SongVoice>,
    hits: Vec<HitVoice>,
    song_gain: f32,
    hit_gain: f32,
    master: f32,
    threshold: f64,
    suspended: bool,
    ctx: u64,
    tapped: u64,
    record: Record,
}

impl Mixer {
    pub fn new(rx: Receiver<Cmd>, shared: Arc<Mutex<Record>>, rate: f64) -> Mixer {
        Mixer {
            rx,
            shared,
            rate,
            kernel: Kernel::new(),
            song: None,
            voice: None,
            hits: Vec::with_capacity(512),
            song_gain: 0.3,
            hit_gain: 0.09,
            master: 1.0,
            threshold: 0.1,
            suspended: false,
            ctx: 0,
            tapped: 0,
            record: Record {
                rate,
                running: true,
                ..Record::default()
            },
        }
    }

    fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Song(rate) => {
                self.song = Some(Song {
                    rate,
                    chunks: Vec::with_capacity(4096),
                    frames: 0,
                    complete: false,
                });
                self.voice = None;
            }
            Cmd::Chunk(c) => {
                if let Some(s) = &mut self.song {
                    s.frames += (c.len() / 2) as i64;
                    s.chunks.push(c);
                }
            }
            Cmd::SongComplete => {
                if let Some(s) = &mut self.song {
                    s.complete = true;
                }
            }
            Cmd::Clock(c) => match c {
                Command::Start {
                    voice,
                    when,
                    offset,
                    rate,
                } => {
                    let song_rate = self.song.as_ref().map_or(44100.0, |s| s.rate);
                    let stretch = (voice == Voice::Stretched && rate.max(self.threshold) != 1.0)
                        .then(|| {
                            Wsola::new(song_rate, rate.max(self.threshold), offset * song_rate)
                        });
                    self.voice = Some(SongVoice {
                        kind: voice,
                        when,
                        offset,
                        rate,
                        started: false,
                        pos: 0.0,
                        stretch,
                        stalled: false,
                    });
                    self.record.stalled_at = None;
                }
                Command::Stop => self.voice = None,
                Command::Rate(rate) => {
                    if let Some(v) = &mut self.voice {
                        if v.started && v.kind == Voice::Stretched {
                            // the stretch restarts at the voice's nominal position at the new tempo
                            let song_rate = self.song.as_ref().map_or(44100.0, |s| s.rate);
                            let nominal = v.stretch.as_ref().map_or(v.pos, |w| w.nominal(v.pos));
                            let tempo = rate.max(self.threshold);
                            v.stretch =
                                (tempo != 1.0).then(|| Wsola::new(song_rate, tempo, nominal));
                            v.pos = if tempo != 1.0 { 0.0 } else { nominal };
                        }
                        v.rate = rate;
                    }
                }
                Command::Suspend => self.suspended = true,
                Command::Resume => self.suspended = false,
            },
            Cmd::SongGain(g) => self.song_gain = g,
            Cmd::HitGain(g) => self.hit_gain = g,
            Cmd::Master(g) => self.master = g,
            Cmd::Hit(h) => {
                let gain = h.gains.first().map_or(1.0, |g| g.1);
                self.hits.push(HitVoice {
                    hit: h,
                    started: false,
                    pos: 0.0,
                    gain_at: 0,
                    gain,
                });
            }
            Cmd::Cancel(ids) => self.hits.retain(|h| h.started || !ids.contains(&h.hit.id)),
            Cmd::Threshold(t) => self.threshold = t,
        }
    }

    /// The song voice's sample at context time `t` (s).
    fn song_sample(&mut self, t: f64) -> [f32; 2] {
        let (Some(v), Some(song)) = (&mut self.voice, &self.song) else {
            return [0.0; 2];
        };
        if !v.started {
            if t < v.when {
                return [0.0; 2];
            }
            v.started = true;
            // a late start: the voice joins its line where it is now
            let late = t - v.when;
            if late * self.rate > 1.0 {
                self.record.late_frames += (late * self.rate) as u64;
            }
            let at = (v.offset + late * v.rate) * song.rate;
            match &mut v.stretch {
                Some(w) => {
                    *w = Wsola::new(song.rate, v.rate.max(self.threshold), at);
                    v.pos = 0.0;
                }
                None => v.pos = at,
            }
        }
        let step_song = song.rate / self.rate;
        let out = match &mut v.stretch {
            // resampled at the speed (the copy), or the stretched voice at 1x
            None => {
                let step = if v.kind == Voice::Resampled {
                    v.rate * step_song
                } else {
                    step_song
                };
                let need = v.pos.floor() as i64 + Kernel::reach(step);
                if song.frame(need).is_none() {
                    None
                } else {
                    let s = self.kernel.read(song, v.pos, step);
                    if s.is_some() {
                        v.pos += step;
                    }
                    s
                }
            }
            // the stretched stream (the song's rate), read at the device's rate
            Some(w) => {
                let need = v.pos.floor() as i64 + Kernel::reach(step_song);
                if w.frame(song, need).is_none() {
                    None
                } else {
                    struct Stretched<'a>(&'a Wsola);
                    impl Source for Stretched<'_> {
                        fn frame(&self, i: i64) -> Option<[f32; 2]> {
                            if i < self.0.out_start {
                                return Some([0.0; 2]);
                            }
                            self.0
                                .out
                                .get((i - self.0.out_start) as usize)
                                .copied()
                                .or(Some([0.0; 2]))
                        }
                    }
                    let s = self.kernel.read(&Stretched(w), v.pos, step_song);
                    v.pos += step_song;
                    s
                }
            }
        };
        match out {
            Some(s) => {
                if v.stalled {
                    v.stalled = false;
                    let position = match &v.stretch {
                        Some(w) => w.nominal(v.pos) / song.rate,
                        None => v.pos / song.rate,
                    };
                    self.record.stalled_at = None;
                    self.record.resumed = Some((position, t));
                    self.record.resumes += 1;
                }
                s
            }
            None => {
                if !v.stalled {
                    v.stalled = true;
                    let position = match &v.stretch {
                        Some(w) => w.nominal(v.pos) / song.rate,
                        None => v.pos / song.rate,
                    };
                    self.record.stalled_at = Some(position);
                }
                [0.0; 2]
            }
        }
    }

    fn hit_sample(&mut self, t: f64) -> [f32; 2] {
        let (mut l, mut r) = (0f32, 0f32);
        let rate = self.rate;
        for h in &mut self.hits {
            let hit = &h.hit;
            if !h.started {
                if t < hit.when {
                    continue;
                }
                h.started = true;
                h.pos = hit.offset * hit.clip.rate + (t - hit.when) * hit.rate * hit.clip.rate;
            }
            if hit.stop_at.is_some_and(|s| t >= s) || h.pos >= hit.clip.frames() as f64 {
                h.pos = f64::INFINITY;
                continue;
            }
            while h.gain_at < hit.gains.len() && hit.gains[h.gain_at].0 <= t {
                h.gain = hit.gains[h.gain_at].1;
                h.gain_at += 1;
            }
            let mut g = h.gain;
            if let Some((start, duration, values)) = &hit.curve {
                if t >= *start && !values.is_empty() {
                    // setValueCurveAtTime: linear between the values, the last held after the end
                    let x = ((t - start) / duration).min(1.0) * (values.len() - 1) as f64;
                    let k = (x as usize).min(values.len() - 1);
                    let f = (x - k as f64) as f32;
                    g = if k + 1 < values.len() {
                        values[k] + (values[k + 1] - values[k]) * f
                    } else {
                        values[k]
                    };
                }
            }
            let step = hit.rate * hit.clip.rate / rate;
            if let Some([a, b]) = self.kernel.read(hit.clip.as_ref(), h.pos, step) {
                l += a * g;
                r += b * g;
            }
            h.pos += step;
        }
        [l, r]
    }

    /// Renders `out` (interleaved, `channels` per frame) whose first frame plays at `playback` (s, the app's clock);
    /// `tap`: the mix before the master gain (stereo), for the recording.
    pub fn render(
        &mut self,
        out: &mut [f32],
        channels: usize,
        playback: f64,
        mut tap: Option<&mut Vec<f32>>,
    ) {
        while let Ok(cmd) = self.rx.try_recv() {
            self.command(cmd);
        }
        let frames = out.len() / channels.max(1);
        let start = self.ctx;
        if self.suspended {
            out.fill(0.0);
            if let Some(t) = tap.as_deref_mut() {
                t.extend(std::iter::repeat_n(0.0, frames * 2));
            }
        } else {
            for f in 0..frames {
                let t = (self.ctx + f as u64) as f64 / self.rate;
                let s = self.song_sample(t);
                let h = if self.hits.is_empty() {
                    [0.0; 2]
                } else {
                    self.hit_sample(t)
                };
                let l = s[0] * self.song_gain + h[0] * self.hit_gain;
                let r = s[1] * self.song_gain + h[1] * self.hit_gain;
                if let Some(t) = tap.as_deref_mut() {
                    t.push(l);
                    t.push(r);
                }
                let frame = &mut out[f * channels..(f + 1) * channels];
                match channels {
                    1 => frame[0] = (l + r) * 0.5 * self.master,
                    _ => {
                        frame[0] = l * self.master;
                        frame[1] = r * self.master;
                        for x in &mut frame[2..] {
                            *x = 0.0;
                        }
                    }
                }
            }
            self.ctx += frames as u64;
            self.hits.retain(|h| !h.started || h.pos.is_finite());
        }
        self.record.start = start;
        self.record.tap = self.tapped;
        self.tapped += frames as u64;
        self.record.frames = if self.suspended { 0 } else { frames as u64 };
        self.record.playback = playback;
        self.record.running = !self.suspended;
        self.record.buffers += 1;
        if let Ok(mut r) = self.shared.try_lock() {
            *r = self.record;
        }
    }
}
