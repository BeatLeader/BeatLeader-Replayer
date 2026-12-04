//! Hit sound scheduling (web/hitsounds.js) with the mixer as its AudioContext: each sound starts at the context time
//! the song clock maps its song time to, planned LOOKAHEAD ahead. The page polls every 10 ms; the app plans once per
//! frame (the lookahead covers a frame).

mod game_clips;
mod sound_start;

use std::sync::Arc;

use bsr_shell_play::hitplan::{self, Choice, PlannedSound, REAL_WINDOW, STATIC_WINDOW, STRIDE};

pub(crate) use self::game_clips::{parse_game_clips, GameClips};
use self::sound_start::SoundStart;
use super::decode::decode_clip;
use super::mixer::{Clip, MixerCommand};
use super::Audio;

const LOOKAHEAD: f64 = 0.3;
/// A planned sound the clock moved by more is planned again.
const MOVE_TOLERANCE: f64 = 0.0002;
/// A sound starting sooner is left to play: not cancelled, not moved.
const MIN_AHEAD: f64 = 0.015;

/// In hitplan::SOUNDS's order.
const SOUND_FILES: [&[u8]; 7] = [
    include_bytes!("../../../../../web/assets/sounds/defaulthitsound.ogg"),
    include_bytes!("../../../../../web/assets/sounds/attack-snap.ogg"),
    include_bytes!("../../../../../web/assets/sounds/ios-keyboard-click.ogg"),
    include_bytes!("../../../../../web/assets/sounds/phonk-cowbell.ogg"),
    include_bytes!("../../../../../web/assets/sounds/quiet-hihat.ogg"),
    include_bytes!("../../../../../web/assets/sounds/tick.ogg"),
    include_bytes!("../../../../../web/assets/sounds/tongue-click.ogg"),
];

/// A sound sent to the mixer that has not started yet.
struct Pending {
    index: usize,
    note_time: f64,
    song_start: f64,
    context_start: f64,
    /// Its own and its bad-cut clip's.
    hit_ids: Vec<u64>,
}

/// The game's before-cut volume per replay frame (song times).
#[derive(Clone)]
struct Envelope {
    times: Vec<f32>,
    volumes: Vec<f32>,
}

/// What the plan was made for: the speed and the sound delay (realHitsounds), as bits.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PlanBasis {
    speed: u64,
    sound_delay: u64,
}

pub(crate) struct Inputs<'a> {
    pub(crate) sound_delay: f64,
    /// realHitsounds
    pub(crate) real: bool,
    /// badCutSound 'game'
    pub(crate) bad_game: bool,
    /// Called only when the times are refreshed.
    pub(crate) cut_sounds: &'a dyn Fn() -> Vec<f32>,
    pub(crate) hit_times: &'a dyn Fn() -> Vec<f32>,
    pub(crate) envelopes: &'a dyn Fn() -> Vec<f32>,
}

pub(crate) struct HitSounds {
    choice: Choice,
    /// The chosen sound's clip (none for the game's clips).
    clip: Option<Arc<Clip>>,
    pub(crate) game: Option<GameClips>,
    /// Note times, or the deliveries with realHitsounds.
    times: Option<Vec<f32>>,
    sounds: Option<Vec<PlannedSound>>,
    envelopes: Vec<Option<Envelope>>,
    real_clips: Option<Vec<usize>>,
    real: bool,
    next: usize,
    pending: Vec<Pending>,
    /// The latest note time whose sound is left to play.
    done: f64,
    planned_for: Option<PlanBasis>,
    voice: Option<u64>,
    seek_reset: bool,
    last_hit_id: u64,
    /// [i, h, when, ctxNow, late] per started sound.
    pub(crate) log: Vec<[f64; 5]>,
}

impl Default for HitSounds {
    fn default() -> HitSounds {
        HitSounds::new()
    }
}

impl HitSounds {
    pub(crate) fn new() -> HitSounds {
        HitSounds {
            choice: Choice::Bundled(0),
            clip: None,
            game: None,
            times: None,
            sounds: None,
            envelopes: Vec::new(),
            real_clips: None,
            real: false,
            next: 0,
            pending: Vec::new(),
            done: f64::NEG_INFINITY,
            planned_for: None,
            voice: None,
            seek_reset: true,
            last_hit_id: 1,
            log: Vec::new(),
        }
    }

    /// `custom`: the uploaded sound (a custom choice without one plays nothing).
    pub(crate) fn set_choice(
        &mut self,
        choice: Choice,
        custom: Option<&[u8]>,
    ) -> Result<(), String> {
        let clip = match choice {
            Choice::Bundled(i) => Some(Arc::new(decode_clip(SOUND_FILES[i])?)),
            Choice::Game => None,
            Choice::Custom => custom.map(decode_clip).transpose()?.map(Arc::new),
        };
        self.choice = choice;
        self.clip = clip;
        Ok(())
    }

    /// Note times, or the deliveries with realHitsounds.
    pub(crate) fn times(&self) -> &[f32] {
        self.times.as_deref().unwrap_or(&[])
    }

    /// Empty with realHitsounds.
    pub(crate) fn pitches(&self) -> Vec<f64> {
        self.sounds
            .as_ref()
            .map_or_else(Vec::new, |s| s.iter().map(|x| x.pitch).collect())
    }

    pub(crate) fn reset(&mut self, audio: &mut Audio) {
        self.cancel(audio);
        self.times = None;
        self.sounds = None;
        self.real_clips = None;
        self.next = 0;
        self.done = f64::NEG_INFINITY;
        self.seek_reset = true;
    }

    /// After a seek or restart: the notes passed before it stay silent.
    pub(crate) fn resync(&mut self) {
        self.seek_reset = true;
    }

    fn ready(&self, bad_game: bool) -> bool {
        if (self.choice == Choice::Game || bad_game) && self.game.is_none() {
            return false;
        }
        self.choice == Choice::Game || self.clip.is_some()
    }

    pub(crate) fn refresh_times(&mut self, audio: &mut Audio, inputs: &Inputs) {
        let changed = inputs.real != self.real || self.times.is_none();
        self.real = inputs.real;
        let game = self.choice == Choice::Game;
        if self.real {
            let times = (inputs.hit_times)();
            self.real_clips = Some(hitplan::plan_real_clips(&times));
            self.times = Some(times);
            self.sounds = None;
        } else {
            let cut_sounds = (inputs.cut_sounds)();
            let sounds = hitplan::plan_static(&cut_sounds, game, inputs.bad_game);
            let count = cut_sounds.len() / STRIDE;
            self.envelopes = if game {
                read_envelopes(&(inputs.envelopes)(), count)
            } else {
                vec![None; count]
            };
            self.times = Some(sounds.iter().map(|s| s.time).collect());
            self.sounds = Some(sounds);
            self.real_clips = None;
        }
        self.replan(audio);
        if changed {
            self.resync();
        }
    }

    /// The song time sound `i` starts at.
    fn song_start(&self, i: usize, speed: f64, sound_delay: f64) -> f64 {
        let time = self.times.as_ref().unwrap()[i];
        if self.real {
            hitplan::real_start(time, sound_delay)
        } else {
            let pitch = self.sounds.as_ref().unwrap()[i].pitch;
            hitplan::static_start(time, pitch, self.choice.hit_point(), speed)
        }
    }

    /// The first sound whose time is after `t`.
    fn first_after(&self, t: f64) -> usize {
        let times = self.times.as_ref().unwrap();
        times.partition_point(|&x| x as f64 <= t)
    }

    /// The first sound whose time is `t` or later.
    fn first_from(&self, t: f64) -> usize {
        let times = self.times.as_ref().unwrap();
        times.partition_point(|&x| (x as f64) < t)
    }

    fn cancel(&mut self, audio: &mut Audio) {
        let now = audio.context_time();
        let mut from: Option<usize> = None;
        let mut cancelled = Vec::new();
        for pending in self.pending.drain(..) {
            if pending.context_start > now + MIN_AHEAD {
                cancelled.extend(pending.hit_ids);
                from = Some(from.map_or(pending.index, |f| f.min(pending.index)));
            } else {
                self.done = self.done.max(pending.note_time);
            }
        }
        if !cancelled.is_empty() {
            audio.send(MixerCommand::CancelHits(cancelled));
        }
        if let Some(from) = from {
            self.next = self.next.min(from);
        }
    }

    fn replan(&mut self, audio: &mut Audio) {
        self.cancel(audio);
        if self.times.is_none() {
            return;
        }
        if self.done.is_finite() {
            self.next = self.first_after(self.done);
        } else {
            self.seek_reset = true;
        }
    }

    /// Starts the sounds due within the lookahead.
    pub(crate) fn plan(&mut self, audio: &mut Audio, playing: bool, inputs: &Inputs) {
        if self.times.is_none() || !self.ready(inputs.bad_game) {
            return;
        }
        if !playing || !audio.clock.playing {
            if !self.pending.is_empty() {
                self.cancel(audio);
            }
            self.planned_for = None;
            return;
        }
        let now = audio.current_time();
        let speed = audio.clock.speed;
        let context_now = audio.context_time();
        let window = if self.real {
            REAL_WINDOW
        } else {
            STATIC_WINDOW * speed
        };
        let mut skip_passed = false;
        if self.seek_reset {
            self.seek_reset = false;
            self.cancel(audio);
            let from = if self.real {
                now + inputs.sound_delay
            } else {
                now - window + (self.choice.hit_point() / hitplan::PITCH_MAX) * speed
            };
            self.next = self.first_from(from);
            self.done = f64::NEG_INFINITY;
            skip_passed = true;
        }
        let basis = PlanBasis {
            speed: speed.to_bits(),
            sound_delay: (if self.real { inputs.sound_delay } else { 0.0 }).to_bits(),
        };
        let voice = audio.clock.voice().map(|_| audio.clock.voice_serial);
        if self.planned_for != Some(basis) || voice != self.voice {
            self.planned_for = Some(basis);
            self.voice = voice;
            self.replan(audio);
        }
        self.move_pending(audio, context_now);
        let horizon = context_now + LOOKAHEAD;
        let count = self.times.as_ref().unwrap().len();
        let mut i = self.next;
        while i < count {
            if self.pending.iter().any(|p| p.index == i) {
                self.next = i + 1;
                i += 1;
                continue;
            }
            let song_start = self.song_start(i, speed, inputs.sound_delay);
            let Some(context_start) = audio.clock.context_time_at(song_start) else {
                break;
            };
            if context_start > horizon {
                break;
            }
            self.next = i + 1;
            let sound_start = |context_start: f64, late: f64| SoundStart {
                index: i,
                song_start,
                context_start,
                context_now,
                late,
            };
            if context_start >= context_now {
                self.start(audio, sound_start(context_start, 0.0), inputs);
            } else {
                // already due (a late plan, a resume, a seek)
                let late = now - song_start;
                if late < window {
                    self.start(audio, sound_start(context_now, late), inputs);
                } else if !self.real && !skip_passed {
                    skip_passed = true;
                    self.start(audio, sound_start(context_now, late), inputs);
                } else {
                    self.done = self.done.max(self.times.as_ref().unwrap()[i] as f64);
                }
            }
            i += 1;
        }
    }

    /// The pending sounds the clock moved are cancelled and planned again; those starting now are left to play.
    fn move_pending(&mut self, audio: &mut Audio, context_now: f64) {
        let mut kept = Vec::new();
        let mut cancelled = Vec::new();
        for pending in std::mem::take(&mut self.pending) {
            if pending.context_start <= context_now + MIN_AHEAD {
                self.done = self.done.max(pending.note_time);
                continue;
            }
            match audio.clock.context_time_at(pending.song_start) {
                Some(moved) if (moved - pending.context_start).abs() <= MOVE_TOLERANCE => {
                    kept.push(pending)
                }
                _ => {
                    self.next = self.next.min(pending.index);
                    cancelled.extend(pending.hit_ids);
                }
            }
        }
        if !cancelled.is_empty() {
            audio.send(MixerCommand::CancelHits(cancelled));
        }
        self.pending = kept;
    }
}

/// Per sound: the count of frames, then (time, volume) per frame.
fn read_envelopes(flat: &[f32], sounds: usize) -> Vec<Option<Envelope>> {
    let mut envelopes = vec![None; sounds];
    let mut at = 0usize;
    for envelope in envelopes.iter_mut() {
        if at >= flat.len() {
            break;
        }
        let frames = flat[at] as usize;
        at += 1;
        if frames > 0 && at + 2 * frames <= flat.len() {
            *envelope = Some(Envelope {
                times: (0..frames).map(|k| flat[at + 2 * k]).collect(),
                volumes: (0..frames).map(|k| flat[at + 2 * k + 1]).collect(),
            });
        }
        at += 2 * frames;
    }
    envelopes
}
