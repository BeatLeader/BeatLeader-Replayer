use crate::camera::{first_person_on_track, CameraMode};
use crate::hooks::Clock;
use crate::lights::{
    advance_lights, LIGHT_LEAD, LIVE_LIGHT_BEGIN, LIVE_LIGHT_LEAD, LIVE_LIGHT_SLICE_MS,
    RELIGHT_SLICE_MS,
};
use crate::session::{add_step, eye_tracking, Session};
use crate::{viewer, Error, Player};
use serde_json::json;

impl Player {
    pub fn prepare(&mut self, time: f64, width: u32, height: u32) -> Result<bool, Error> {
        self.frame_pending = None;
        let clock = Clock::new();
        let mut split = [0.0f64; 7];
        self.vivify_time = time as f32;
        self.flush_frames();
        self.extend_streamed_lights(time);
        split[0] = clock.lap();
        if self.env_loaded && (!self.renderer.env_ready() || self.env_stats.is_some()) {
            return Ok(false);
        }
        self.relight_step()?;
        self.vivify_captures(time, width, height);
        if let Some(mut session) = self.session.take() {
            self.prepare_session(&mut session, time, &clock, &mut split);
            self.session = Some(session);
        } else {
            self.renderer.song_view.set_frame(None);
        }
        self.apply_editor();
        for v in self.renderer.custom.iter_mut().flatten() {
            if let Some(session) = &self.session {
                v.set_tracks(
                    session.game.level(),
                    session.game.track_frame(),
                    time as f32,
                );
            }
            if v.hold(&self.gpu.device, time as f32) {
                return Ok(false);
            }
        }
        if self
            .renderer
            .vivify
            .as_mut()
            .is_some_and(|v| v.hold(&self.gpu.device, time as f32))
        {
            return Ok(false);
        }
        self.frame_pending = Some((clock, split));
        Ok(true)
    }

    fn extend_streamed_lights(&mut self, time: f64) {
        let live = self.incoming.live;
        let Some(session) = &mut self.session else {
            return;
        };
        let times = &session.game.level().replay.times;
        let (false, Some((show, _))) = (session.lights_complete, &mut session.lights) else {
            return;
        };
        let horizon = session
            .lights_frames
            .checked_sub(1)
            .and_then(|k| times.get(k))
            .copied();
        if live {
            if session.light_job.is_none()
                && session.lights_frames < times.len()
                && horizon.is_some_and(|h| time as f32 + LIVE_LIGHT_BEGIN > h)
            {
                session.light_job = show.extend_begin(times).map(|job| (job, times.len()));
            }
            let must = horizon.is_some_and(|h| time as f32 + LIVE_LIGHT_LEAD > h);
            if let Some((job, _)) = &mut session.light_job {
                let slice = Clock::new();
                let built =
                    show.extend_step(job, &mut || must || slice.elapsed() < LIVE_LIGHT_SLICE_MS);
                add_step(&mut self.load_steps, "lights.extendSlices", 1.0);
                if built || must {
                    let (job, n) = session.light_job.take().expect("light job");
                    show.extend_finish(job);
                    show.set_level(session.game.level());
                    session.lights_frames = n;
                    add_step(&mut self.load_steps, "lights.extends", 1.0);
                }
            }
        } else if session.lights_frames < times.len()
            && horizon.is_some_and(|h| time as f32 + LIGHT_LEAD > h)
        {
            show.extend_frames(times);
            show.set_level(session.game.level());
            session.lights_frames = times.len();
            add_step(&mut self.load_steps, "lights.extends", 1.0);
        }
    }

    fn relight_step(&mut self) -> Result<(), Error> {
        if !self.relight {
            return Ok(());
        }
        if let Some(session) = self
            .session
            .as_mut()
            .filter(|session| session.lights.is_some())
        {
            if advance_lights(
                &mut self.renderer,
                &self.gpu,
                session,
                &mut self.light_setup,
                &mut self.load_steps,
                RELIGHT_SLICE_MS,
                &self.colors,
                self.quality,
            )? {
                self.relight = false;
            }
        } else if self.session.is_none() {
            self.relight = false;
        }
        Ok(())
    }

    fn prepare_session(
        &mut self,
        session: &mut Session,
        time: f64,
        clock: &Clock,
        split: &mut [f64; 7],
    ) {
        session.game.frame(time, &mut session.frame);
        // arcVisibility: SliderIntensityEffect's sliderColorIntensity
        if self.arc_intensity != 1.0 {
            session
                .frame
                .arcs
                .iter_mut()
                .for_each(|a| a.intensity *= self.arc_intensity);
        }
        session.score = session.scoring.at(time as f32);
        split[1] = clock.lap();
        let crossing = self.capture_freeze.map(|_| {
            let times = &session.game.level().replay.times;
            times
                .get(times.partition_point(|&f| f < time as f32))
                .copied()
                .unwrap_or(time as f32)
        });
        // _SpectrogramData on the replay's frame cadence; a capture's crossing frame reads the
        // paused source
        if self.spectrogram.has_pcm() {
            let replay = &session.game.level().replay;
            let bands = match crossing {
                Some(c) => self
                    .spectrogram
                    .at_paused(c, &replay.times, replay.time_scale, Some(c)),
                None => self
                    .spectrogram
                    .at(time as f32, &replay.times, replay.time_scale),
            };
            self.renderer.set_spectrum(&self.gpu.queue, bands);
        }
        if let Some((show, lf)) = &mut session.lights {
            show.set_spectrum(self.spectrogram.bands());
            show.frame(time, lf);
            split[2] = clock.lap();
            if let Some(heck) = session.game.level().heck.as_deref() {
                show.frame_tracks(heck, session.game.track_frame(), lf);
            }
            crate::editor::hold_geometry(&self.editor, lf);
            split[3] = clock.lap();
            self.renderer
                .apply_light_frame(&self.gpu.queue, show.rig(), lf);
            split[4] = clock.lap();
        }
        if let Some((_, lf)) = &session.lights {
            session.spawn_rotation = lf.spawn_rotation;
        }
        let head_camera = self.camera_mode != CameraMode::Free;
        self.renderer.objects.headset =
            viewer::headset_pose(&self.debug, &session.frame, head_camera)
                .filter(|_| self.headset.is_some() && self.preview.is_none());
        self.renderer.ext_eye = if head_camera {
            bsr_ext::Eye::Hmd
        } else {
            bsr_ext::Eye::Desktop
        };
        self.renderer.objects.editor.ghost = self.editor_ghost(session);
        self.renderer.objects.update(
            &self.gpu.device,
            &self.gpu.queue,
            session.game.level(),
            &session.frame,
        );
        if self.renderer.ext.is_some() {
            self.renderer.ext_game =
                bsr_engine::ext::game_state(&session.score, &session.replay.walls);
        }
        if let Some(vivify) = self.renderer.vivify.as_mut() {
            vivify.set_tracks(
                session.game.level(),
                session.game.track_frame(),
                time as f32,
            );
            let pcm = match (self.spectrogram.whole_pcm(), self.song_right.as_deref()) {
                (Some((left, rate)), Some(right)) if vivify.reads_audio_link() => {
                    Some(bsr_game::audio::audio_link::Pcm {
                        left,
                        right: if right.is_empty() { left } else { right },
                        rate,
                    })
                }
                _ => None,
            };
            self.audio_link.frame(
                vivify,
                &self.gpu.queue,
                pcm,
                session,
                time,
                crossing,
                self.capture_freeze,
                clock,
            );
        }
        self.song_view_frame(session, time as f32);
        if self.debug.any()
            || !self.renderer.overlay.lines.is_empty()
            || !self.renderer.overlay.tris.is_empty()
        {
            self.debug_views(session);
        }
        self.draw_editor_grid(session);
        self.styled_trails(session);
        split[5] = clock.lap();
        if self.camera_mode != CameraMode::Free {
            self.place_head_camera(session);
        } else if self.follow_360
            && self.editor.camera.is_none()
            && (session.game.level().rotation_mode
                || session.game.level().notes.iter().any(|n| n.rotation != 0))
        {
            let has_lane = session
                .lights
                .as_ref()
                .is_some_and(|(show, _)| show.has_lane());
            let target_deg = if has_lane {
                session.spawn_rotation
            } else {
                let t = time as f32 + 1e-4;
                let level = session.game.level();
                let mut best_t = f32::NEG_INFINITY;
                let mut deg = 0.0f32;
                for n in &level.notes {
                    if n.time <= t && n.time >= best_t {
                        best_t = n.time;
                        deg = n.rotation as f32;
                    }
                }
                for o in &level.obstacles {
                    if o.time <= t && o.time >= best_t {
                        best_t = o.time;
                        deg = o.rotation as f32;
                    }
                }
                for a in &level.arcs {
                    if a.time <= t && a.time >= best_t {
                        best_t = a.time;
                        deg = a.rotation as f32;
                    }
                }
                deg
            };
            let now = self.frame_now();
            let yaw_deg = match self.follow_360_state {
                Some((cur, last_ms, last_t)) if (time - last_t).abs() <= 0.5 => {
                    let dt = ((now - last_ms) / 1000.0).clamp(0.0, 0.25) as f32;
                    let delta = (target_deg - cur + 180.0).rem_euclid(360.0) - 180.0;
                    cur + delta * (1.0 - (-dt * 6.0).exp())
                }
                _ => target_deg,
            };
            self.follow_360_state = Some((yaw_deg, now, time));
            let rot = glam::Quat::from_rotation_y(yaw_deg.to_radians());
            self.renderer.camera.position = rot * glam::Vec3::new(0.0, 1.75, -2.0);
            self.renderer.camera.rotation = rot;
            self.renderer.camera.fov_y = 80.0;
        }
    }

    fn debug_views(&mut self, session: &mut Session) {
        if self.debug.gaze {
            eye_tracking(session);
        }
        let gaze = session
            .eye_tracking
            .as_ref()
            .and_then(|e| e.as_ref())
            .filter(|_| self.debug.gaze);
        // old dots: OD, an OldDots mode, or a game version x.y.z with y < 20 (none given: '0.0.0')
        let info = &session.replay.info;
        let version = if info.game_version.is_empty() {
            "0.0.0"
        } else {
            info.game_version.as_str()
        };
        let parts: Vec<&str> = version.split('.').collect();
        let old_dots = info.modifiers.contains("OD")
            || info.mode.contains("OldDots")
            || (parts.len() == 3 && parts[1].parse::<i32>().is_ok_and(|m| m < 20));
        viewer::debug_overlay(
            &mut self.renderer.overlay,
            &self.debug,
            &session.frame,
            session.game.level(),
            gaze,
            &info.modifiers,
            old_dots,
            self.renderer.objects.hidden_objects,
        );
    }

    fn styled_trails(&mut self, session: &Session) {
        use bsr_engine::overlay::TrailStyle;
        use bsr_engine::viewer::HandTrail;
        let objects = &self.renderer.objects;
        let vivify_trails = objects.vivify.as_ref().is_some_and(|v| v.sets_trails())
            || self.preview.is_some()
            || objects.hidden_objects & bsr_engine::objects::hidden::SABERS != 0;
        let styled = [0, 1].map(|hand| objects.styled_trail(hand));
        let style = self.trail_style;
        if vivify_trails || (styled == [None, None] && !style.tip) {
            if self.renderer.overlay.trail_style.is_some() {
                self.renderer.overlay.trails.clear();
                self.renderer.overlay.trail_style = None;
            }
            return;
        }
        let now = session.frame.song_time;
        let blades = [0, 1].map(|hand| objects.drawn_saber_length(hand, now));
        let overlay = &mut self.renderer.overlay;
        overlay.trails.clear();
        let level = session.game.level();
        let hands = [
            (bsr_game::Tracked::Left, session.frame.left_saber),
            (bsr_game::Tracked::Right, session.frame.right_saber),
        ];
        for (hand, (which, pose)) in hands.into_iter().enumerate() {
            if styled[hand].is_some() || style.tip {
                viewer::styled_trail(
                    &mut overlay.trails,
                    level,
                    which,
                    now,
                    pose,
                    session.frame.player,
                    style.lengths[hand],
                    blades[hand],
                );
            }
            if hand == 0 {
                overlay.trail_split = overlay.trails.len();
            }
        }
        let scheme = session.object_colors;
        let blade =
            |k: usize, c: [f32; 4]| session.frame.saber_colors[k].map_or(c, |v| v.to_array());
        let (a, b) = (blade(0, scheme.saber_a), blade(1, scheme.saber_b));
        let kind = |styled: Option<HandTrail>| match styled {
            Some(HandTrail::Dim) => 1,
            Some(HandTrail::TimeDependence) => 2,
            Some(HandTrail::Slim) => 3,
            _ => TrailStyle::TIP_ONLY,
        };
        overlay.trail_style = Some((
            TrailStyle {
                kinds: styled.map(kind),
                cover: style.cover,
                tip: style.tip,
                blades,
            },
            [[a[0], a[1], a[2], 1.0], [b[0], b[1], b[2], 1.0]],
            [style.good[0], style.good[1], style.good[2], 1.0],
            [style.bad[0], style.bad[1], style.bad[2], 1.0],
        ));
    }

    /// Noodle's player track draws the room-space HMD pose at player × room; a Unity camera ignores
    /// its transform's scale.
    fn place_head_camera(&mut self, session: &Session) {
        let head = session.frame.head;
        if self.camera_mode == CameraMode::Head {
            let (mut position, mut rotation) = match session.frame.player {
                Some(p) => (
                    p.transform_point3(head.position),
                    bsr_game::heck::noodle::matrix_rotation(&p) * head.rotation,
                ),
                None => (head.position, head.rotation),
            };
            if self.preview.is_some() {
                let p = &self.preview_player;
                position -= rotation * glam::Vec3::Z * p.z_offset;
                rotation *= glam::Quat::from_rotation_x(-p.x_rotation.to_radians());
                self.renderer.camera.fov_y = p.fov;
            }
            self.renderer.camera.position = position;
            self.renderer.camera.rotation = rotation;
        } else {
            // as BeatLeader's replayer camera: smoothed in room space (ReplayerCore's local pose
            // under Noodle's player track)
            let now = self.frame_now();
            let level = session.game.level();
            let upright = (!level.rotation_mode && self.head_euler_sum.2 > 0).then(|| {
                let n = self.head_euler_sum.2 as f64;
                (
                    (self.head_euler_sum.0 / n) as f32,
                    (self.head_euler_sum.1 / n) as f32,
                )
            });
            first_person_on_track(
                &mut self.fpv_state,
                &self.fpv,
                &mut self.renderer.camera,
                head,
                session.frame.player,
                level.rotation_mode,
                upright,
                now,
            );
        }
    }

    pub fn render(&mut self, target: &wgpu::TextureView, width: u32, height: u32, time: f64) {
        if let (Some(fps), Some(ext)) = (
            self.target_fps.frame(self.frame_now() / 1000.0),
            self.renderer.ext.as_mut(),
        ) {
            ext.target_fps = fps;
        }
        let preview_cached = self.try_queue_cached_timeline_preview(width, height);
        self.renderer.render(
            &self.gpu.device,
            &self.gpu.queue,
            target,
            width,
            height,
            time as f32,
        );
        if !preview_cached {
            self.render_timeline_preview(target, width, height);
        }
    }

    pub fn finish_frame(&mut self) {
        let Some((clock, mut split)) = self.frame_pending.take() else {
            return;
        };
        split[6] = clock.lap();
        if self.profile {
            self.profile_sum
                .iter_mut()
                .zip(split)
                .for_each(|(a, b)| *a += b);
            self.profile_frames += 1;
        }
    }

    pub fn set_profile(&mut self, on: bool) {
        self.profile = on;
        self.profile_sum = [0.0; 7];
        self.profile_frames = 0;
    }

    pub fn frame_profile(&self) -> String {
        let n = self.profile_frames.max(1) as f64;
        let m = self.profile_sum.map(|v| (v / n * 1000.0).round() / 1000.0);
        json!({
            "frames": self.profile_frames, "flush": m[0], "game": m[1], "lights": m[2], "tracks": m[3], "applyLights": m[4],
            "objects": m[5], "render": m[6],
        })
        .to_string()
    }
}
