use super::page::is_whole;
use super::{
    truthy, Command, PageCommand, SongClock, Voice, BUFFER_START_AHEAD, DEFAULT_THRESHOLD,
    MIN_SPEED,
};

impl SongClock {
    /// Re-picks the voice at once; while paused the new voice starts at the resume (the pending seek).
    pub fn set_pitch_compensation(
        &mut self,
        enabled: bool,
        threshold: f64,
        context_time: f64,
        now: f64,
    ) {
        self.pitch_enabled = enabled;
        self.threshold = if threshold.is_finite() && threshold > 0.0 {
            threshold
        } else {
            DEFAULT_THRESHOLD
        };
        let speed = self.speed;
        self.set_speed(speed, context_time, now);
    }

    pub fn set_speed(&mut self, rate: f64, context_time: f64, now: f64) {
        if self
            .page
            .as_ref()
            .is_some_and(|page| page.quirks.zero_rate_suspends)
        {
            if rate == 0.0 {
                self.zeroed = true;
                self.suspend_context();
            } else if self.zeroed {
                self.zeroed = false;
                self.suspended = false;
                if self.playing {
                    self.resume_context();
                }
            }
        }
        if !self.playing {
            // Paused: the pending seek makes resume start the newly picked voice (a copy not decoded yet is awaited).
            let time = self.current_time(context_time, now);
            let previous = self.speed;
            self.speed = rate;
            if self.source.is_some() {
                if self.picks_media() != self.is_media_source() {
                    if self.pending_seek.is_none() {
                        self.pending_seek = Some(time);
                    }
                } else {
                    self.commands.push(Command::Rate(rate));
                    if !self.is_media_source() {
                        // back at a whole rate: a new voice from the resume (PageCommand::Renew)
                        if self.renews(rate, previous) && self.pending_seek.is_none() {
                            self.pending_seek = Some(time);
                        }
                    } else if self.page.is_some() && self.wants_buffer_source() && !self.copy_ready
                    {
                        self.await_copy();
                    }
                }
                if self.page.is_some() {
                    self.page_command(PageCommand::Rate(self.element_rate()));
                    self.hold_media_sync(now);
                }
            }
            return;
        }
        if self.source.is_none() {
            let time = self.current_time(context_time, now);
            self.speed = rate;
            self.silent_start = now - time / rate.max(MIN_SPEED);
            return;
        }
        // Called for its side effect: brings the clock state to now.
        self.current_time(context_time, now);
        self.set_playback_rate(rate, context_time, now);
    }

    fn set_playback_rate(&mut self, rate: f64, context_time: f64, now: f64) {
        let rate_changed = rate != self.speed;
        let previous = self.speed;
        if let Some(previous_context_time) = truthy(self.last_context_time) {
            if context_time > previous_context_time {
                // JS null + x = x.
                self.last_current_time = Some(
                    self.last_current_time.unwrap_or(0.0)
                        + (context_time - previous_context_time) * self.speed,
                );
                self.last_context_time = Some(context_time);
                self.last_frame_now = Some(now);
            }
        }
        self.speed = rate;
        let new_source = self.activate_source();
        if let Some(voice) = new_source.filter(|voice| Some(*voice) != self.source) {
            self.stop_voice();
            self.source = Some(voice);
            let start_at = voice.start_at(context_time);
            let at =
                truthy(self.last_current_time).unwrap_or(0.0) + (start_at - context_time) * rate;
            let position = at.max(0.0);
            // before the song's start (the element's start lag held it back) the copy starts as the song does
            let when = if voice == Voice::Resampled && at < 0.0 {
                start_at - at / self.speed_floor()
            } else {
                start_at
            };
            self.start_voice(voice, when, position);
            // the new voice starts on the context's reading: a carried clock ahead of it moves back to it
            if self
                .last_context_time
                .is_some_and(|carried| carried > context_time)
            {
                self.last_context_time = Some(context_time);
            }
            self.carried_ahead = f64::INFINITY;
            self.carry_window_end = 0.0;
            if self.page.is_some() {
                if self.media_voice() {
                    self.hold_seek(position, now);
                }
                self.set_element_time(position);
                self.reset_media_sync(now);
            }
        } else if rate_changed {
            self.commands.push(Command::Rate(rate));
            self.hold_media_sync(now);
            if self.source == Some(Voice::Resampled) && self.renews(rate, previous) {
                let start_at = context_time + BUFFER_START_AHEAD;
                let offset = (truthy(self.last_current_time).unwrap_or(0.0)
                    + (start_at - context_time) * rate)
                    .max(0.0);
                self.page_command(PageCommand::Renew {
                    when: start_at,
                    offset,
                    rate,
                });
            }
        }
        self.page_command(PageCommand::Rate(self.element_rate()));
    }

    /// The copy's voice is an AudioBufferSourceNode coming back to a whole rate.
    fn renews(&self, rate: f64, previous: f64) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| page.observed.copy_renews)
            && is_whole(rate)
            && !is_whole(previous)
    }
}
