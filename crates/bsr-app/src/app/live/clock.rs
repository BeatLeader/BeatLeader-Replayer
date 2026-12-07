//! The live clock, every frame before the player draws: the received events into the session, the hold at the newest
//! frame, the catch-up, a map's end and the next phase; the viewer's seeks, play / pause and Go live.

use bsr_shell_live::clock::{live_step, LiveClock, StepAction};
use bsr_shell_live::view::{hold_text, loading_text, HoldInput};
use serde_json::json;

use super::{From, LiveKind};
use crate::app::App;

/// The received events go into the session when the song time is this near the earliest of them (s): each apply sets
/// the level up again, so a small lead applies less often.
const APPLY_LEAD: f32 = 0.35;
/// s: a seek within this of the delay behind the edge follows it.
const FOLLOW_SLACK: f64 = 0.75;
/// ms after its turn a staged next phase not made loads unstaged instead.
const STAGE_GIVE_UP_MS: f64 = 6000.0;
/// s: a map's end is reached this near its last frame.
const END_REACHED: f64 = 0.02;

impl App {
    /// Every frame, before the scene draws `t`.
    pub(in crate::app) fn live_frame(&mut self, t: f64) {
        let now = self.live_now();
        let Some(load) = &self.load else { return };
        let Some(l) = &load.live else { return };
        let session = load.loader.session.is_some();
        let menu = l.kind == LiveKind::Menu;
        if !menu && session && self.player.live_apply(t, APPLY_LEAD) {
            if let Some(live) = &mut self.live {
                live.applies += 1;
            }
            self.refresh_hit_times();
        }
        let Some(load) = &self.load else { return };
        let Some(l) = &load.live else { return };
        if session {
            if let (Some(live), Some(scene)) = (&mut self.live, &load.loader.environment) {
                live.last_scene = Some(scene.clone());
            }
        }
        if !load.started || (l.feed.is_none() && l.menu.is_none()) {
            return;
        }
        let edge = l.edge();
        let ended = !menu && l.ended();
        let finished = load.finished;
        let end_type = l.end_type.clone().or_else(|| {
            l.feed
                .as_ref()
                .and_then(|f| f.end.as_ref())
                .map(|e| e.end_type.to_owned())
        });
        let Some(live) = &mut self.live else { return };
        let step = live_step(LiveClock {
            song_time: t,
            edge,
            finished: ended,
            following: live.following,
            holding: live.holding,
            delay: live.delay,
            ..LiveClock::default()
        });
        match step {
            Some(StepAction::Hold) if !live.holding => {
                live.holding = true;
                live.holds += 1;
                if self.audio.clock.playing {
                    self.audio.pause();
                }
            }
            Some(StepAction::Resume) if live.holding => {
                live.holding = false;
                if !live.user_paused && !finished {
                    self.audio.resume();
                    self.hit_sounds.resync();
                }
            }
            Some(StepAction::Seek(to)) => {
                live.catch_ups += 1;
                self.seek(to);
            }
            _ => {}
        }
        if ended && edge.is_some_and(|e| t >= e - END_REACHED) && !finished {
            if let Some(load) = &mut self.load {
                load.finished = true;
            }
            self.audio.pause();
            if let Some(live) = &mut self.live {
                live.ended_at = Some(now);
                live.end_type = Some(end_type.unwrap_or_else(|| "Unknown".to_owned()));
            }
            self.event("liveSwitch", json!({"event": "mapEnd"}));
            self.live_plan();
        }
        // The phase ended: a staged switch is made (try_commit); else the next phase loads now. A staged switch still
        // not made STAGE_GIVE_UP_MS after its turn is dropped and loaded unstaged.
        if !self.live.as_ref().is_some_and(|l| l.following) || !self.live_phase_ended() {
            return;
        }
        let Some(pending) = self.pending.as_mut() else {
            return self.live_next_phase();
        };
        let Some(p) = pending.live.as_mut() else {
            return;
        };
        let since = *p.due_since.get_or_insert(now);
        if now - since > STAGE_GIVE_UP_MS {
            let (kind, id) = (p.kind, p.recording_id.clone());
            if let Some(live) = &mut self.live {
                if kind == LiveKind::Map {
                    live.unstaged = Some(id);
                }
            }
            self.event("liveSwitch", json!({"event": "gaveUp"}));
            self.drop_pending();
            self.live_next_phase();
        }
    }

    /// A live recording: not past `delay` behind its newest frame; once ended: its end.
    pub(in crate::app) fn live_clamp_seek(&self, t: f64) -> f64 {
        let (Some(live), Some(l)) = (&self.live, self.live_load(false)) else {
            return t;
        };
        let Some(edge) = l.edge() else { return t };
        t.min(if l.ended() { edge } else { edge - live.delay })
    }

    pub(in crate::app) fn live_seeked(&mut self, t: f64) {
        let Some(edge) = self.live_load(false).and_then(|l| l.edge()) else {
            return;
        };
        let Some(live) = &mut self.live else { return };
        live.following = t >= edge - live.delay - FOLLOW_SLACK;
        let following = live.following;
        if let Some(load) = &mut self.load {
            if load.finished && t < edge {
                load.finished = false;
            }
        }
        if !following && self.pending.is_some() {
            self.drop_pending();
        }
    }

    /// True when handled here (holding: only the viewer's intent changes).
    pub(in crate::app) fn live_toggle_play(&mut self) -> bool {
        let Some(load) = &self.load else { return false };
        if load.live.is_none() || !load.started || self.live.is_none() {
            return false;
        }
        if load.finished {
            self.go_live();
            return true;
        }
        let playing = self.audio.clock.playing;
        let Some(live) = &mut self.live else {
            return false;
        };
        if live.holding {
            live.user_paused = !live.user_paused;
            if live.user_paused {
                live.following = false;
            }
            return true;
        }
        if playing {
            self.audio.pause();
            live.user_paused = true;
            live.following = false;
            self.drop_pending();
        } else {
            live.user_paused = false;
            self.audio.resume();
            self.hit_sounds.resync();
        }
        true
    }

    /// Back to the stream's edge: the newer recording, the menu, or `delay` behind the newest frame.
    pub(crate) fn go_live(&mut self) {
        let Some(live) = &mut self.live else { return };
        live.following = true;
        live.user_paused = false;
        let activity = live.activity();
        let recording = live.channel_recording().cloned();
        let newer = recording
            .filter(|r| !r.get("finished").is_some_and(|f| f.truthy()))
            .filter(|r| !self.live_is_current(false, r));
        if activity.as_deref() == Some("map") {
            if let Some(rec) = newer {
                return self.live_map_load(rec, false, From::Live);
            }
        }
        let l = self.live_load(false);
        let at_end = self
            .load
            .as_ref()
            .is_none_or(|load| l.is_none() || load.finished || l.is_some_and(|l| l.ended()));
        if activity.as_deref() == Some("menu")
            && !l.is_some_and(|l| l.kind == LiveKind::Menu)
            && at_end
        {
            return self.live_menu_load(false, From::Live);
        }
        if l.and_then(|l| l.edge()).is_none() {
            return;
        }
        if let Some(load) = &mut self.load {
            load.finished = false;
        }
        let to = self.live_clamp_seek(f64::INFINITY);
        self.seek(to);
        let holding = self.live.as_ref().is_some_and(|l| l.holding);
        if !self.audio.clock.playing && !holding {
            self.audio.resume();
            self.hit_sounds.resync();
        }
        self.live_plan();
    }

    /// The HUD's line while the live clock holds the song (instead of PAUSED).
    pub(in crate::app) fn live_hold_text(&self) -> Option<String> {
        let live = self.live.as_ref()?;
        let l = self.live_load(false)?;
        hold_text(&HoldInput {
            holding: live.holding,
            user_paused: live.user_paused,
            reconnecting: live.connection_state == super::ConnectionState::Reconnecting,
            paused_by_streamer: live.channel_text("status").as_deref() == Some("paused"),
            next_map_coming: l.kind == LiveKind::Menu
                && live.inter.as_ref().is_some_and(|i| i.over),
            name: live.name(),
        })
    }

    /// The loading line of a live load without its session.
    pub(in crate::app) fn live_loading_text(&self) -> Option<String> {
        let live = self.live.as_ref()?;
        let load = self.load.as_ref()?;
        let l = load.live.as_ref()?;
        if load.keep_canvas {
            return Some(String::new());
        }
        Some(
            loading_text(
                l.kind == LiveKind::Menu,
                load.loader.replay_ready,
                load.loader.map_ready,
                live.connection_state == super::ConnectionState::Reconnecting,
            )
            .to_owned(),
        )
    }
}
