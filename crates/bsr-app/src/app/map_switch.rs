//! Switches between a score's replay and the preview on the map the player keeps (its environment, song and Vivify
//! content stay). While a session plays, a switch is staged beside it and swapped in on one frame.

use serde_json::{json, Value};

use super::player_state::{self, ReplayStatus};
use super::{App, Load, SETUP_SLICE_MS};
use crate::load::{Loader, Source};
use crate::net::Reply;

/// A staged replay's frames reach this far past the song's time (s) before the switch.
const SWAP_LEAD: f64 = 2.0;

impl App {
    /// The current load's map session can be kept: its map files and song in, a map hash.
    fn swaps_from(&self) -> bool {
        !self.opts.no_swap
            && self.load.as_ref().is_some_and(|l| {
                l.map_view.is_some()
                    && l.loader.map_ready
                    && l.song_ready
                    && l.loader.map_hash.is_some()
            })
    }

    /// A score's replay in the map view, from the song's time now.
    pub(super) fn open_map_score(&mut self, id: String) {
        let Some(map_view) = self.load.as_ref().and_then(|l| l.map_view.clone()) else {
            return;
        };
        if self.load.as_ref().and_then(|l| l.score_id.as_deref()) == Some(id.as_str()) {
            // The playing score picked again gives up a staged switch.
            self.drop_pending();
            return;
        }
        let t = self.current_time();
        self.had_gesture = true;
        if self.swaps_from() {
            self.open_swap(Source::Score(id.clone()), t);
        } else {
            self.open(Source::Score(id.clone()));
            if let Some(l) = &mut self.load {
                l.map_view = Some(map_view);
                l.start_time = t;
                l.gesture = true;
            }
        }
        // The leaderboard marks a staged switch's row while it loads.
        if let Some(l) = self.pending.as_mut().or(self.load.as_mut()) {
            l.score_id = Some(id);
        }
    }

    /// The preview at the replay's time, with its difficulty. A replay staged from the preview stages the preview again
    /// instead.
    pub(super) fn back_to_preview(&mut self) {
        let staged = self.pending.is_some();
        let Some(l) = self
            .load
            .as_ref()
            .filter(|l| !l.loader.is_preview() || staged)
        else {
            return;
        };
        let Some(map_view) = l.map_view.clone() else {
            return;
        };
        let source = Source::Preview {
            map: map_view.map,
            mode: Some(l.loader.mode.clone()),
            difficulty: Some(l.loader.difficulty.clone()),
            pass_through: self.pass_through,
        };
        let t = self.current_time();
        self.had_gesture = true;
        if self.swaps_from() {
            self.open_swap(source, t);
        } else {
            self.open(source);
            if let Some(l) = &mut self.load {
                l.start_time = t;
                l.gesture = true;
            }
        }
    }

    /// A map-view switch: only the replay is fetched and its session set up. While the playing load has a session
    /// the switch is staged beside it and swapped in on one frame ([`App::try_commit`]); else the song holds at its
    /// time until the new session plays from there.
    pub(super) fn open_swap(&mut self, mut source: Source, t: f64) {
        self.drop_pending();
        let Some(previous) = self.load.as_mut() else {
            return;
        };
        let staged = previous.loader.session.is_some();
        // A switch made while the previous one still held the song carries its resume over.
        let resume = !staged
            && self.opts.held.is_none()
            && (self.audio.clock.playing
                || (previous.swap && previous.resume && !previous.started));
        if !staged && self.audio.clock.playing {
            self.audio.pause();
        }
        let kept = previous.loader.take_map();
        let map_view = previous.map_view.clone();
        let held_pcm = previous.held_pcm;
        if let Source::Preview { pass_through, .. } = &mut source {
            *pass_through |= self.pass_through;
            self.pass_through = *pass_through;
        }
        let preview = source.is_preview();
        // A staged switch resets at its commit.
        if !staged {
            self.swap_resets(preview);
        }
        let zen_walls = (preview && self.zen).then(|| self.zen_walls_code());
        let mut loader = Loader::swap(
            source,
            kept,
            &mut self.player,
            &mut self.net,
            staged,
            zen_walls,
        );
        // A staged preview's constructor ends focused on the staged switch.
        self.player.stage_focus(false);
        loader.count_watch = self.counts_watch();
        loader.mark("open");
        // Ready with frames past the switch's time.
        self.configure_loader(&mut loader, t);
        if staged {
            loader.now = Some(t);
        }
        // The player could not keep the map for a staged preview: a fresh load replaces the playing one.
        let promoted = staged && loader.unswapped;
        if promoted {
            if self.audio.clock.playing {
                self.audio.pause();
            }
            self.swap_resets(preview);
        }
        let pending = staged && !promoted;
        let load = Load {
            song_ready: true,
            song_handled: true,
            held_pcm,
            gesture: true,
            keep_song: true,
            map_view,
            swap: true,
            resume,
            ..Load::new(loader, t)
        };
        if pending {
            self.pending = Some(load);
        } else {
            self.load = Some(load);
            if promoted {
                self.check_unswap();
            }
        }
        self.event("open", json!({"preview": preview, "swap": true, "staged": pending, "promoted": promoted, "t": t}));
    }

    /// The per-load resets of a switch: the song, the spectrogram and the map's settings request (with the user's
    /// Revert / Apply) stay.
    pub(super) fn swap_resets(&mut self, preview: bool) {
        self.loads += 1;
        self.serial += 1;
        self.skip = Default::default();
        self.jump_new_load();
        let calls = self.applier.new_load(&self.settings, false);
        self.dispatch(calls);
        self.hit_sounds.reset(&mut self.audio);
        self.on_player(None);
        let calls = self.applier.set_preview(&self.settings, preview);
        self.dispatch(calls);
        let calls = self.cameras.set_preview(&mut self.settings, preview);
        self.dispatch(calls);
        if let Some(spectrogram) = &mut self.spectrogram {
            spectrogram.serial = self.serial;
        }
    }

    /// The playing load stays and gets the map zip back.
    pub(super) fn drop_pending(&mut self) {
        let Some(mut pending) = self.pending.take() else {
            return;
        };
        self.player.stage_cancel();
        if let (Some(zip), Some(l)) = (pending.loader.take_zip(), self.load.as_mut()) {
            l.loader.give_zip(zip);
        }
        self.event(
            "stageCancelled",
            json!({"preview": pending.loader.is_preview(), "score": pending.score_id}),
        );
    }

    /// Once per frame, every player call inside Player::stage_focus. A switch the player can't keep, or a failed one,
    /// becomes the load at once.
    pub(super) fn pending_tick(&mut self) {
        if self.pending.is_none() {
            return;
        }
        let t = self.current_time();
        let walls = self.zen_walls_code();
        let env_override = self.env_override();
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        pending.loader.now = Some(t);
        if !pending.loader.started && pending.loader.zen_walls.is_some() {
            pending.loader.zen_walls = Some(walls);
        }
        self.player.stage_focus(true);
        pending.loader.poll_replay(&mut self.player, &mut self.net);
        pending
            .loader
            .poll_downloads(&mut self.player, &mut self.net);
        pending.loader.step_setup(&mut self.player, SETUP_SLICE_MS);
        self.player.stage_focus(false);
        if pending.env.is_none() {
            if let Some(scene) = pending.loader.environment.clone() {
                let pack = pending
                    .loader
                    .env_override
                    .clone()
                    .or(env_override)
                    .unwrap_or_else(|| self.data.pack_of(&scene));
                // a staged live switch plays in the environment loaded; another one loads unstaged at its turn
                if pending.live.is_some() && self.loaded_env.as_ref() != Some(&pack) {
                    pending.loader.mark("stageEnvMismatch");
                    self.live_restage();
                    return;
                }
                pending.env = Some(pack.clone());
                pending.loader.mark("environment");
                self.start_env(&pack);
            }
        }
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        if !pending.env_done
            && pending.env.is_some()
            && self.env_loading.is_none()
            && self.loaded_env == pending.env
        {
            pending.env_done = true;
            pending.loader.mark("envLoaded");
        }
        self.check_pending();
    }

    /// A staged switch's reply, its player calls focused on it; returns replies that aren't its.
    pub(super) fn pending_reply(&mut self, reply: Reply) -> Option<Reply> {
        let Some(pending) = self.pending.as_mut().filter(|p| p.loader.wants(reply.id)) else {
            return Some(reply);
        };
        self.player.stage_focus(true);
        pending
            .loader
            .on_reply(&mut self.player, &mut self.net, reply);
        self.player.stage_focus(false);
        self.check_pending();
        None
    }

    fn check_pending(&mut self) {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.loader.unswapped || p.loader.failed.is_some())
        {
            self.promote();
        }
    }

    /// A staged switch that can't be made beside the playing load replaces it, as a fresh load.
    fn promote(&mut self) {
        let t = self.current_time();
        let Some(mut pending) = self.pending.take() else {
            return;
        };
        self.player.stage_cancel();
        pending.loader.staged = false;
        pending.loader.now = None;
        pending.start_time = t;
        pending.loader.start_time = t;
        if self.audio.clock.playing {
            self.audio.pause();
        }
        let preview = pending.loader.is_preview();
        let (unswapped, failed) = (pending.loader.unswapped, pending.loader.failed.clone());
        self.load = Some(pending);
        self.swap_resets(preview);
        self.event(
            "promoted",
            json!({"t": t, "unswapped": unswapped, "failed": failed}),
        );
        self.check_unswap();
    }

    /// Before the frame it draws: once the staged session, the environment and the objects are in and the replay's
    /// frames reach the song's time + SWAP_LEAD, the session is swapped in and plays on at the song's time.
    pub(super) fn try_commit(&mut self) {
        let Some(pending) = &self.pending else { return };
        if pending.loader.session.is_none() || !pending.env_done || !self.objects_loaded {
            return;
        }
        let live = pending.live.is_some();
        let t = self.current_time();
        // a live switch needs no frames past the song's time (the next phase starts from its own first frame): the live
        // view says when it is due
        if live {
            if !self.live_phase_ended() {
                return;
            }
        } else {
            self.player.stage_focus(true);
            let status: ReplayStatus = player_state::parse(&self.player.replay_status());
            self.player.stage_focus(false);
            let covered = status.frames_complete == Some(true)
                || status.last_frame_time.is_some_and(|l| l >= t + SWAP_LEAD);
            if !covered {
                return;
            }
        }
        let at = std::time::Instant::now();
        let session = match self.player.stage_commit() {
            Ok(Some(session)) => session,
            Ok(None) => return,
            Err(e) => {
                // The switch fails as a load does.
                if let Some(pending) = self.pending.as_mut() {
                    pending.loader.failed = Some(format!("This map does not play: {}", e.0));
                }
                self.promote();
                return;
            }
        };
        let commit_ms = (at.elapsed().as_secs_f64() * 10000.0).round() / 10.0;
        let Some(mut pending) = self.pending.take() else {
            return;
        };
        let (previous_started, previous_gesture) = self
            .load
            .as_ref()
            .map_or((false, false), |l| (l.started, l.gesture));
        pending.loader.staged = false;
        pending.loader.now = None;
        pending.loader.session = Some(serde_json::from_str(&session).unwrap_or(Value::Null));
        pending.loader.mark("committed");
        pending.start_time = t;
        pending.resume = false;
        let held = self.opts.held.is_some();
        if previous_started && !held {
            pending.started = true;
            pending.ready = true;
        } else if !previous_started {
            // The load before it waited for a click: this one waits too.
            pending.keep_song = false;
            pending.gesture = previous_gesture;
        }
        let preview = pending.loader.is_preview();
        let zen = pending.loader.zen_walls.is_some();
        let started = pending.started;
        let marks = pending.loader.marks.clone();
        let fresh_live = live && !pending.keep_song;
        if live && started {
            // a live switch's clock from the new phase's start, silent until its song (loaded now) can play
            let delay = self.live.as_ref().map_or(0.0, |l| l.delay);
            pending.start_time = pending.live.as_ref().map_or(t, |l| l.start_at(delay));
            if fresh_live {
                pending.song_ready = false;
                pending.song_handled = false;
                self.audio.no_song();
            }
            self.audio.start(pending.start_time);
        }
        self.load = Some(pending);
        self.swap_resets(preview);
        if fresh_live {
            self.vivify_content = None;
            self.map_settings_new_load();
        }
        // The Notes choice changed while it was staged (Auto-cut <-> Pass-through stays in a session).
        if preview && !zen && self.player.preview_mode() != Some(self.pass_through) {
            self.player.set_preview_pass_through(self.pass_through);
        }
        self.event("committed", json!({"t": t, "commitMs": commit_ms, "started": started, "preview": preview, "marks": marks}));
        self.session_hooks();
        if started {
            self.hit_sounds.resync();
            self.event("playback", json!({"marks": self.load.as_ref().map(|l| l.loader.marks.clone()), "swap": true, "staged": true}));
        }
    }

    /// The staged switch: "preview", the score's id, or "" while its score is not known yet.
    pub(super) fn switching(&self) -> Option<String> {
        let pending = self.pending.as_ref()?;
        Some(if pending.loader.is_preview() {
            "preview".to_owned()
        } else {
            pending.score_id.clone().unwrap_or_default()
        })
    }

    /// The player could not keep the map, so the load goes on as a fresh one.
    pub(super) fn check_unswap(&mut self) {
        let Some(l) = &mut self.load else { return };
        if !l.swap || !l.loader.unswapped {
            return;
        }
        l.swap = false;
        l.keep_song = false;
        l.song_ready = false;
        l.song_handled = false;
        l.resume = false;
        self.vivify_content = None;
        self.map_settings_new_load();
        self.event("unswap", json!({}));
        if self.opts.held.is_none() && self.opts.bench.is_none() {
            self.env_load_show(true);
        }
    }
}
