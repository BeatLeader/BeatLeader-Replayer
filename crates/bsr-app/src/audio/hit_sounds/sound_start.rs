use std::sync::Arc;

use bsr_shell_play::hitplan::{
    self, Choice, ClipSet, PlannedSound, BAD_GAIN, GAME_GAIN, RESULT_BAD, RESULT_GOOD, RESULT_MISS,
    SWAP_LATENCY,
};

use super::{HitSounds, Inputs, Pending};
use crate::audio::mixer::{Clip, GainCurve, GainEvent, Hit, MixerCommand};
use crate::audio::Audio;

/// Shorter miss tails get no fade.
const MIN_MISS_FADE: f64 = 0.01;
const LOG_LIMIT: usize = 100_000;

/// A sound to start: song and context times in s.
pub(super) struct SoundStart {
    pub(super) index: usize,
    pub(super) song_start: f64,
    pub(super) context_start: f64,
    pub(super) context_now: f64,
    /// How late in song time a due sound starts (0: on time).
    pub(super) late: f64,
}

/// A static-mode sound's gain, its pitch and when it stops.
struct Shaping {
    gains: Vec<GainEvent>,
    curve: Option<GainCurve>,
    stop_at: Option<f64>,
    rate: f64,
}

impl HitSounds {
    fn clip_for(&self, i: usize) -> Option<Arc<Clip>> {
        if self.choice != Choice::Game {
            return self.clip.clone();
        }
        let game = self.game.as_ref()?;
        if self.real {
            return game.long.get(self.real_clips.as_ref()?[i]).cloned();
        }
        let sound = &self.sounds.as_ref()?[i];
        let set = if sound.set == ClipSet::Short {
            &game.short
        } else {
            &game.long
        };
        set.get(sound.clip?).cloned()
    }

    fn next_hit_id(&mut self) -> u64 {
        self.last_hit_id += 1;
        self.last_hit_id
    }

    pub(super) fn start(&mut self, audio: &mut Audio, start: SoundStart, inputs: &Inputs) {
        let Some(clip) = self.clip_for(start.index) else {
            return;
        };
        let id = self.next_hit_id();
        let mut hit_ids = vec![id];
        let sound = if self.real {
            None
        } else {
            self.sounds.as_ref().map(|s| s[start.index].clone())
        };
        let mut shaping = match &sound {
            Some(sound) => self.shape(audio, &start, sound, &clip, inputs, &mut hit_ids),
            None => Shaping {
                gains: vec![GainEvent {
                    at: f64::NEG_INFINITY,
                    value: self.choice.level() as f32,
                }],
                curve: None,
                stop_at: None,
                rate: 1.0,
            },
        };
        // setValueAtTime events in time order, the initial value first
        shaping.gains.sort_by(|a, b| a.at.total_cmp(&b.at));
        // realHitsounds: the hit point lands REAL_LEAD after the start (a hit point nearer the file's start starts later)
        let (mut when, mut offset) = (start.context_start, 0.0);
        if self.real {
            let (delay, file_offset) = hitplan::real_offset(self.choice.hit_point());
            when += delay;
            offset = file_offset;
        }
        audio.send(MixerCommand::PlanHit(Box::new(Hit {
            id,
            clip,
            when,
            offset,
            rate: shaping.rate,
            gains: shaping.gains,
            curve: shaping.curve,
            stop_at: shaping.stop_at,
        })));
        let note_time = self.times.as_ref().unwrap()[start.index] as f64;
        if start.context_start > start.context_now + super::MIN_AHEAD {
            self.pending.push(Pending {
                index: start.index,
                note_time,
                song_start: start.song_start,
                context_start: start.context_start,
                hit_ids,
            });
        } else {
            self.done = self.done.max(note_time);
        }
        self.log.push([
            start.index as f64,
            start.song_start,
            start.context_start,
            start.context_now,
            start.late,
        ]);
        if self.log.len() > LOG_LIMIT {
            self.log.drain(..LOG_LIMIT / 2);
        }
    }

    /// The game's envelope (before the cut, then a good cut's level) or a miss's fade; a bad cut's stop, with the
    /// game's BadCut clip sent first.
    fn shape(
        &mut self,
        audio: &mut Audio,
        start: &SoundStart,
        sound: &PlannedSound,
        clip: &Clip,
        inputs: &Inputs,
        hit_ids: &mut Vec<u64>,
    ) -> Shaping {
        let SoundStart {
            index,
            context_start: when,
            context_now,
            ..
        } = *start;
        let game_clips = self.choice == Choice::Game;
        let base = sound.mult as f64 * self.choice.level();
        let mut gains = vec![GainEvent {
            at: f64::NEG_INFINITY,
            value: base as f32,
        }];
        let mut curve = None;
        let mut stop_at = None;
        let note_at = when + self.choice.hit_point() / sound.pitch;
        let envelope = if game_clips {
            self.envelopes.get(index).and_then(Option::as_ref)
        } else {
            None
        };
        if let Some(envelope) = envelope {
            // the game's before-cut volume per replay frame (one mixer update late), then a good cut's level
            let mut first = true;
            for (time, volume) in envelope.times.iter().zip(&envelope.volumes) {
                let Some(at) = audio.clock.context_time_at(*time as f64) else {
                    continue;
                };
                let value = (base * *volume as f64) as f32;
                if first || at + SWAP_LATENCY <= when {
                    gains.push(GainEvent {
                        at: context_now.max(when),
                        value,
                    });
                    first = false;
                } else {
                    gains.push(GainEvent {
                        at: at + SWAP_LATENCY,
                        value,
                    });
                }
            }
            if (sound.result == RESULT_GOOD || sound.result == RESULT_BAD)
                && sound.delivered.is_finite()
            {
                if let Some(at) = audio.clock.context_time_at(sound.delivered as f64) {
                    gains.push(GainEvent {
                        at: context_now.max(at + SWAP_LATENCY),
                        value: base as f32,
                    });
                }
            }
        } else if sound.result == RESULT_MISS {
            let length = (clip.duration() - self.choice.hit_point()) / sound.pitch;
            if length > MIN_MISS_FADE {
                let values = hitplan::miss_curve(length)
                    .into_iter()
                    .map(|v| v * base as f32)
                    .collect();
                curve = Some(GainCurve {
                    start: note_at.max(context_now),
                    duration: length,
                    values,
                });
            }
        }
        if sound.result == RESULT_BAD && sound.delivered.is_finite() {
            if let Some(at) = audio.clock.context_time_at(sound.delivered as f64) {
                if inputs.bad_game {
                    // the hit stops and a BadCut clip starts at the sound's pitch
                    let swap = (at + SWAP_LATENCY).max(context_now);
                    stop_at = Some(swap.max(when));
                    let bad_clip = sound
                        .bad
                        .zip(self.game.as_ref())
                        .and_then(|(bad, game)| game.bad.get(bad).cloned());
                    if let Some(bad_clip) = bad_clip {
                        let bad_id = self.next_hit_id();
                        hit_ids.push(bad_id);
                        audio.send(MixerCommand::PlanHit(Box::new(Hit {
                            id: bad_id,
                            clip: bad_clip,
                            when: swap,
                            offset: 0.0,
                            rate: sound.pitch,
                            gains: vec![GainEvent {
                                at: f64::NEG_INFINITY,
                                value: (BAD_GAIN * GAME_GAIN) as f32,
                            }],
                            curve: None,
                            stop_at: None,
                        })));
                    }
                } else {
                    // 'none': the hit stops at the delivery
                    stop_at = Some(at.max(when));
                }
            }
        }
        Shaping {
            gains,
            curve,
            stop_at,
            rate: sound.pitch,
        }
    }
}
