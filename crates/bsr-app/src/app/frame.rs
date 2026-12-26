use std::io::Write;
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;

use super::hit_sounds::with_hit_inputs;
use super::App;
use crate::app::setting_keys as keys;
use crate::gpu::Scene;

const MAIN_GAP_MS: f64 = 50.0;
const MAX_MAIN_GAPS: u32 = 50;
const MAX_FRAME_SAMPLES: usize = 200_000;
const FPS_TEXT_EVERY_MS: f64 = 100.0;
/// How long past --exit-after a run may take to start playing.
const MAX_START_SECONDS: f64 = 120.0;

impl App {
    /// False when the engine held: the scene keeps its frame.
    pub fn frame(&mut self, width: u32, height: u32) -> bool {
        if !self.hidden && (self.scene.width != width.max(1) || self.scene.height != height.max(1))
        {
            self.scene = Arc::new(Scene::new(self.player.gpu(), width, height));
            self.back_scene = None;
        }
        self.pump();
        self.custom_models_tick();
        self.reesabers_tick();
        self.check_reload();
        self.run_script();
        // A staged switch is made before the frame it draws.
        self.try_commit();
        let now = self.audio.now();
        let dt = self.last_frame.map_or(0.0, |last| (now - last).min(1.0));
        self.last_frame = Some(now);
        if self.opts.diag {
            self.log_main_gap();
        }
        let mut t = self.current_time();
        // the live clock and the live events into the session before this frame draws them
        if self.live.is_some() {
            self.live_frame(t);
            t = self.current_time();
        }
        // The bench sweep waits for a ReeSabers setup and the custom models.
        let started = self.load.as_ref().is_some_and(|l| l.started)
            && self.reesabers_settled()
            && self.custom_models_settled();
        if started && !self.bench_done {
            if let (Some(fps), Some(held)) = (self.opts.bench, self.opts.held) {
                t = self.bench_step(fps, held);
            }
        }
        self.write_clock_log(now);
        self.ui_time = t;
        self.poll_file_dialog();
        self.pump_my_maps();
        self.update_cameras(dt);
        self.plan_hit_sounds();
        self.tick_playback(t);
        self.check_end(t);
        self.tick_random();
        if let Some(at) = self.opts.panic_at.filter(|at| self.ms() / 1000.0 >= *at) {
            panic!("a test panic (--panic-at {at})");
        }
        if self.load.as_ref().is_some_and(|l| l.finished) {
            t = t.min(self.duration());
        }
        let scene_t = self.scene_time(t);
        let session = self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some());
        let preview = self.load.as_ref().is_some_and(|l| l.loader.is_preview());
        self.draw_hit_scores(scene_t, session && !preview);
        let video_playing = self.load.as_ref().is_some_and(|l| l.started)
            && self.audio.clock.playing
            && self.opts.held.is_none();
        let cinema_started = Instant::now();
        self.cinema_tick(t, video_playing);
        self.cinema.tick_ms += cinema_started.elapsed().as_secs_f64() * 1000.0;
        self.vivify_videos_tick(video_playing);
        let render_started = Instant::now();
        let drew = self.render_scene(scene_t);
        let cpu = render_started.elapsed().as_secs_f64() * 1000.0;
        if self.opts.bench.is_some() && started && drew {
            self.bench.push([t, cpu]);
        }
        self.update_hud(t, session, preview);
        if drew {
            if session {
                self.reesabers_frame_drawn(cpu);
            }
            self.frames += 1;
            if self.frame_ms.len() < MAX_FRAME_SAMPLES {
                self.frame_ms.push(cpu as f32);
            }
        }
        self.mark_first_frame(drew);
        self.take_shots();
        self.save_settings(now, false);
        self.exit_when_due();
        drew
    }

    /// Hands off the just-rendered scene to the presenter and swaps in the spare buffer so the next frame can render
    /// while this one is being copied and presented.
    pub fn swap_scene(&mut self) -> Arc<Scene> {
        let current = Arc::clone(&self.scene);
        let (w, h) = (current.width, current.height);
        let next = match self.back_scene.take() {
            Some(back) if back.width == w && back.height == h => back,
            _ => Arc::new(Scene::new(self.player.gpu(), w, h)),
        };
        self.back_scene = Some(std::mem::replace(&mut self.scene, next));
        current
    }

    /// A replay or a map is in (not the start screen, nor a load before its first frame).
    pub fn has_session(&self) -> bool {
        self.load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some())
    }

    /// The last rendered scene (used when the engine held and did not draw this frame).
    pub fn last_drawn_scene(&self) -> Arc<Scene> {
        Arc::clone(self.back_scene.as_ref().unwrap_or(&self.scene))
    }

    /// --exit-after: so long after the playback's start; a run that never starts ends too.
    fn exit_when_due(&mut self) {
        let Some(limit) = self.opts.exit_after else {
            return;
        };
        match self.playing_since {
            Some(since) => self.exit |= self.audio.now() - since >= limit,
            None if !self.exit && self.ms() / 1000.0 >= limit + MAX_START_SECONDS => {
                eprintln!("--exit-after: playback did not start in {MAX_START_SECONDS} s (--play starts it by itself)");
                self.exit = true;
            }
            None => {}
        }
    }

    fn log_main_gap(&mut self) {
        let at = Instant::now();
        if let Some(previous) = self.diag_beat.replace(at) {
            let gap = at.duration_since(previous).as_secs_f64() * 1000.0;
            if gap > MAIN_GAP_MS && self.diag_gaps < MAX_MAIN_GAPS {
                self.diag_gaps += 1;
                self.event("mainGap", json!({"main": gap.round()}));
            }
        }
    }

    /// The held time swept at `fps` to --bench-end, else the replay's end.
    fn bench_step(&mut self, fps: f64, held: f64) -> f64 {
        let replay_end = self
            .load
            .as_ref()
            .and_then(|l| l.loader.session.as_ref())
            .and_then(|s| s["replayEnd"].as_f64())
            .filter(|e| *e > 0.0);
        let end = self
            .opts
            .bench_end
            .or(replay_end)
            .unwrap_or_else(|| self.duration());
        let mut t = held + self.bench_frame as f64 / fps;
        if self.bench_frame == 0 {
            self.bench_cpu.0 = crate::platform::process_cpu_seconds();
            self.bench_threads.0 = crate::platform::thread_cpu();
        }
        if t > end {
            self.bench_done = true;
            self.exit = true;
            t = end;
            self.bench_cpu.1 = crate::platform::process_cpu_seconds();
            self.bench_threads.1 = crate::platform::thread_cpu();
        }
        self.bench_frame += 1;
        self.player.set_profile(true);
        t
    }

    fn write_clock_log(&mut self, now: f64) {
        let Some(log) = &mut self.clock_log else {
            return;
        };
        let record = self.audio.record();
        let ctx = self.audio.context_time();
        let _ = writeln!(
            log,
            "[{now:.6},{ctx:.6},{:.6},{},{},{},{:.6},{},{}]",
            self.music_time,
            self.audio.clock.playing as u8,
            record.start,
            record.tap,
            record.playback,
            record.running as u8,
            self.audio.clock.speed
        );
    }

    fn poll_file_dialog(&mut self) {
        let Some((kind, rx)) = &self.pending_file else {
            return;
        };
        let kind = *kind;
        match rx.try_recv() {
            Ok(paths) => {
                self.pending_file = None;
                self.files_chosen(kind, paths);
            }
            Err(TryRecvError::Disconnected) => self.pending_file = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    fn update_cameras(&mut self, dt: f64) {
        let calls = if self.shot.is_some() {
            Vec::new()
        } else {
            self.cameras.update(dt)
        };
        self.dispatch(calls);
        if let Some(index) = self.shot.map(|s| s.0) {
            let pose = self.opts.poses[index];
            let fov = self.opts.fov;
            self.player.set_free_camera(
                pose[0] as f32,
                pose[1] as f32,
                pose[2] as f32,
                pose[3] as f32,
                pose[4] as f32,
                fov as f32,
            );
        }
    }

    fn plan_hit_sounds(&mut self) {
        let playing = self.load.as_ref().is_some_and(|l| l.started) && self.opts.held.is_none();
        if !playing {
            return;
        }
        let settings = self.hit_inputs();
        with_hit_inputs(&self.player, settings, |inputs| {
            self.hit_sounds.plan(&mut self.audio, playing, inputs)
        });
    }

    fn tick_playback(&mut self, t: f64) {
        let has_session = self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some());
        if self.opts.held.is_none() && has_session {
            if !self.load.as_ref().is_some_and(|l| l.loader.is_preview()) {
                self.tick_speed(t);
            }
            let duration = self.known_song_duration();
            self.tick_skip(t, duration);
            self.jump_tick(t);
        }
        let length = self.audio.clock.duration;
        if length > 0.0 && length != self.song_length && has_session && self.opts.held.is_none() {
            self.song_length = length;
            self.player.set_song_length(length as f32);
        }
    }

    /// A streamed song's duration is the map's songDuration, else its decoded part so far.
    fn known_song_duration(&self) -> f64 {
        if self.audio.clock.duration > 0.0 {
            return self.audio.clock.duration;
        }
        let known = self
            .load
            .as_ref()
            .and_then(|l| l.loader.session.as_ref())
            .and_then(|s| s["songDuration"].as_f64())
            .unwrap_or(0.0);
        known.max(if self.audio.decoding() {
            self.audio.decoded_seconds()
        } else {
            0.0
        })
    }

    fn scene_time(&mut self, t: f64) -> f64 {
        let interpolate = self.settings.truthy(keys::INTERPOLATE_FRAMES);
        match &self.load {
            Some(l) if l.loader.session.is_some() && !l.loader.is_preview() && !interpolate => {
                self.player.frame_time(t)
            }
            _ => t,
        }
    }

    /// Before Player.frame; none in a map preview.
    fn draw_hit_scores(&mut self, scene_t: f64, shown: bool) {
        let context = self
            .load
            .as_ref()
            .and_then(|l| l.loader.score.as_ref())
            .and_then(|s| s["validContexts"].as_f64());
        if let Some(overlay) = &mut self.overlay {
            overlay.upload(&mut self.player);
            overlay.hit_scores(&mut self.player, scene_t, shown, &self.settings, context);
        }
    }

    fn preview_lane(&self) -> bsr_player::PreviewLane {
        let s = &self.settings;
        let is = |key: &str, value: &str| s.get(key).and_then(|v| v.as_str()) == Some(value);
        let animated = is(keys::TIMELINE_PREVIEW_LANE, "animated");
        let speed = if s.truthy(keys::TIMELINE_PREVIEW_ACCURATE) {
            0.0
        } else {
            s.num(keys::TIMELINE_PREVIEW_SPEED) as f32
        };
        let per_second = is(keys::TIMELINE_PREVIEW_UNIT, "second");
        bsr_player::PreviewLane::new(animated, speed, per_second)
    }

    pub fn set_timeline_preview(&mut self, req: Option<(f64, egui::Rect, egui::Rect)>) {
        if let Some((time, rect, vp)) = req {
            if vp.width() > 0.0 && vp.height() > 0.0 {
                let sx = self.scene.width as f32 / vp.width();
                let sy = self.scene.height as f32 / vp.height();
                let x = ((rect.left() - vp.left()) * sx).round().max(0.0) as u32;
                let y = ((rect.top() - vp.top()) * sy).round().max(0.0) as u32;
                let w = (rect.width() * sx).round().max(0.0) as u32;
                let h = (rect.height() * sy).round().max(0.0) as u32;
                let lane = self.preview_lane();
                let resolution = self.settings.num(keys::TIMELINE_PREVIEW_RESOLUTION) as f32;
                self.player
                    .set_timeline_preview(time as f32, [x, y, w, h], lane, resolution);
                return;
            }
        }
        self.player.clear_timeline_preview();
    }

    fn render_scene(&mut self, scene_t: f64) -> bool {
        // A map-view switch (or a live phase after another) holds the last frame until its session is in.
        let hold = self.hidden
            || self
                .load
                .as_ref()
                .is_some_and(|l| (l.swap || l.keep_canvas) && l.loader.session.is_none());
        if hold {
            return false;
        }
        match self
            .player
            .prepare(scene_t, self.scene.width, self.scene.height)
        {
            Ok(true) => {
                self.player.render(
                    &self.scene.view,
                    self.scene.width,
                    self.scene.height,
                    scene_t,
                );
                self.player.finish_frame();
                true
            }
            Ok(false) => false,
            Err(e) => {
                eprintln!("frame: {}", e.0);
                false
            }
        }
    }

    /// The FPS texts count the last second's frames, every 100 ms.
    fn update_hud(&mut self, t: f64, session: bool, preview: bool) {
        let ms = self.ms();
        self.frame_times.push_back(ms);
        while self.frame_times.front().is_some_and(|&f| f <= ms - 1000.0) {
            self.frame_times.pop_front();
        }
        if ms - self.fps_text.2 >= FPS_TEXT_EVERY_MS {
            let replay_fps = if session {
                self.player.replay_fps(t as f32) as f64
            } else {
                0.0
            };
            self.fps_text = (self.frame_times.len() as f64, replay_fps, ms);
        }
        let playing = self.playing() || self.scrub_held();
        let held = self.opts.held.is_some();
        let (finished, waiting, live, menu) =
            self.load
                .as_ref()
                .map_or((false, false, false, false), |l| {
                    let menu = l
                        .live
                        .as_ref()
                        .is_some_and(|x| x.kind == super::live::LiveKind::Menu);
                    (
                        l.finished,
                        l.ready && !l.started && !l.gesture,
                        l.live.is_some(),
                        menu,
                    )
                });
        // the live clock holding the song is not PAUSED; a live map's end has no restart panel
        let live_hold = live && self.live_hold_text().is_some();
        let hud = bsr_shell_hud::hud::HudUi {
            session,
            preview: preview || menu,
            paused: session && !held && !playing && !finished && !waiting && !live_hold,
            finished: finished && !live,
            fps: self.fps_text.0,
            replay_fps: self.fps_text.1,
        };
        if let Some(overlay) = &mut self.overlay {
            overlay.hud(&mut self.player, &hud, &self.settings);
        }
    }

    /// The frame after the first session frame with its environment: that frame has been presented.
    fn mark_first_frame(&mut self, drew: bool) {
        let mut first_shown = false;
        if let Some(load) = &mut self.load {
            if load.drawn && !load.shown {
                load.shown = true;
                first_shown = true;
                load.loader.mark("firstFrame");
                if self.first_frame_ms.is_none() {
                    self.first_frame_ms = Some(self.started_at.elapsed().as_secs_f64() * 1000.0);
                }
            }
            if load.loader.session.is_some()
                && load.env_done
                && self.objects_loaded
                && drew
                && !load.drawn
            {
                load.drawn = true;
            }
        }
        if first_shown {
            self.env_load_show(false);
        }
    }
}
