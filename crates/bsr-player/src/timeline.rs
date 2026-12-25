use crate::hooks::Clock;
use crate::session::set_game;
use crate::Player;
use bsr_format::bsor;
use bsr_game::JumpSetting;
use serde_json::json;

/// How the timeline preview shows the lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreviewLane {
    /// Objects follow the game's spawn animation.
    Animated,
    /// The static lane at the map's NJS.
    Accurate,
    /// The static lane, in metres per beat.
    PerBeat(f32),
    /// The static lane, in metres per second.
    PerSecond(f32),
}

impl PreviewLane {
    /// From the settings; a speed that is none (0, NaN) is accurate.
    pub fn new(animated: bool, speed: f32, per_second: bool) -> PreviewLane {
        match (animated, speed > 0.0 && speed.is_finite(), per_second) {
            (true, ..) => PreviewLane::Animated,
            (_, false, _) => PreviewLane::Accurate,
            (_, _, false) => PreviewLane::PerBeat(speed),
            (_, _, true) => PreviewLane::PerSecond(speed),
        }
    }

    fn beat_length(self, njs: f32, seconds_per_beat: f32) -> f32 {
        let length = match self {
            PreviewLane::PerBeat(speed) => speed,
            PreviewLane::PerSecond(speed) => speed * seconds_per_beat,
            _ if njs > 0.0 && njs.is_finite() => njs * seconds_per_beat,
            _ => 4.0,
        };
        length.clamp(0.1, 40.0)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct TimelinePreview {
    pub(crate) time: f32,
    pub(crate) rect: [u32; 4],
    pub(crate) lane: PreviewLane,
    /// Rendered pixels per output pixel.
    pub(crate) resolution: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PreviewCache {
    time: f32,
    lane: PreviewLane,
    resolution: f32,
    rw: u32,
    rh: u32,
    level_ptr: usize,
}

pub(crate) fn jump_setting(kind: u32, value: f32) -> JumpSetting {
    match kind {
        1 if value.is_finite() => JumpSetting::BeatOffset(value),
        2 if value > 0.0 && value.is_finite() => JumpSetting::Duration(value),
        3 if value > 0.0 && value.is_finite() => JumpSetting::Distance(value),
        _ => JumpSetting::Replay,
    }
}

impl Player {
    pub fn timeline(&self) -> String {
        let Some(session) = &self.session else {
            return "{}".into();
        };
        if self.preview.is_some() {
            return json!({"accuracy": [], "markers": [], "frames": 0}).to_string();
        }
        let level = session.game.level();
        let sc = &session.scoring;
        let acc_at = |t: f32| sc.at(t).accuracy();
        let mut accuracy = Vec::with_capacity(sc.notes.len());
        let mut markers = Vec::new();
        for n in &sc.notes {
            let note = &level.notes[n.note as usize];
            if note.gameplay == bsr_game::GameplayType::Bomb {
                if level.replay.events[n.event as usize].event_type == bsor::NoteEventType::Bomb {
                    markers
                        .push(json!({"type": "bomb", "time": note.time, "accuracy": n.accuracy}));
                }
                continue;
            }
            accuracy.push([note.time, n.accuracy]);
            let kind = match level.replay.events[n.event as usize].event_type {
                bsor::NoteEventType::Miss => "miss",
                bsor::NoteEventType::Bad => "badCut",
                _ => continue,
            };
            markers.push(json!({"type": kind, "time": note.time, "accuracy": n.accuracy}));
        }
        if let Some(sections) = &self.incoming.sections {
            for w in &sections.walls {
                let duration = sc
                    .dwells()
                    .iter()
                    .find(|d| d.0.to_bits() == w.time.to_bits())
                    .map(|d| d.1 - d.0);
                markers.push(json!({"type": "wall", "time": w.time, "accuracy": acc_at(w.time), "duration": duration}));
            }
            for p in &sections.pauses {
                markers.push(json!({"type": "pause", "time": p.time, "accuracy": acc_at(p.time), "duration": p.duration}));
            }
        }
        if let Some(info) = &self.incoming.info {
            if info.start_time > 0.0 {
                markers.push(json!({"type": "start", "time": info.start_time, "accuracy": acc_at(info.start_time)}));
            }
            let fail = if info.fail_time > 0.0 {
                Some(info.fail_time)
            } else {
                sc.fail_time()
            };
            if let Some(t) = fail {
                markers.push(json!({"type": "fail", "time": t, "accuracy": acc_at(t)}));
            }
        }
        if let Some((count, t)) = sc.max_streak() {
            markers.push(
                json!({"type": "maxStreak", "time": t, "accuracy": acc_at(t), "count": count}),
            );
        }
        json!({"accuracy": accuracy, "markers": markers, "frames": level.replay.times.len()})
            .to_string()
    }

    pub fn set_start_jump(&mut self, kind: u32, value: f32) {
        self.start_jump = jump_setting(kind, value);
    }

    pub fn set_jump(&mut self, kind: u32, value: f32) {
        let jump = jump_setting(kind, value);
        let Some(session) = &mut self.session else {
            return;
        };
        if jump == self.jump {
            return;
        }
        self.jump = jump;
        let clock = Clock::new();
        let steps = &mut self.load_steps;
        steps.retain(|(k, _)| !k.starts_with("jd."));
        session.replay.dropped_frames = self.incoming.reader.dropped;
        session
            .replay
            .custom_data
            .clone_from(&self.incoming.custom_data);
        let level = session
            .game
            .level()
            .with_jump(&session.map, &session.replay, jump);
        steps.push(("jd.level", clock.lap()));
        session.scoring = bsr_game::scoring::Scoring::new(&level, &session.replay);
        session.hit_scores = None;
        set_game(session, level, &self.view);
        steps.push(("jd.game", clock.lap()));
        self.renderer
            .objects
            .set_level_for_jump(session.game.level());
        steps.push(("jd.objects", clock.lap()));
        self.renderer
            .objects
            .set_cut_infos(session.game.level(), &session.replay.notes);
        steps.push(("jd.debris", clock.lap()));
        if let Some((show, _)) = &mut session.lights {
            show.set_level(session.game.level());
        }
        steps.push(("jd.lights", clock.lap()));
    }

    pub fn jump_info(&self, time: f32) -> Vec<f32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let level = session.game.level();
        let diff = &session.map.difficulty;
        let njs = bsr_game::level::movement::note_jump_movement_speed(
            &diff.difficulty,
            diff.note_jump_movement_speed,
        );
        let dynamic = bsr_game::MovementModel::new(
            session.map.info.beats_per_minute,
            njs,
            bsr_game::NoteJumpValue::BeatOffset(diff.note_jump_start_beat_offset),
            Vec::new(),
        );
        let recorded = session.replay.info.jump_distance;
        vec![
            level.movement.at(time).jump_distance,
            dynamic.movement_for_njs(njs).jump_distance,
            if recorded > 5.0 { recorded } else { 0.0 },
            if level.movement.njs_events.is_empty() {
                0.0
            } else {
                1.0
            },
            match self.jump {
                JumpSetting::Distance(jd) => jd,
                _ => 0.0,
            },
        ]
    }

    pub fn object_span(&self) -> Vec<f32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let level = session.game.level();
        let mut span = (f32::INFINITY, f32::NEG_INFINITY);
        let mut add = |t: f32| span = (span.0.min(t), span.1.max(t));
        level
            .notes
            .iter()
            .filter(|n| !n.fake)
            .for_each(|n| add(n.time));
        level
            .obstacles
            .iter()
            .filter(|o| !o.fake && !((o.line_index == 0 || o.line_index == 3) && o.width == 1))
            .for_each(|o| add(o.time));
        if span.0 > span.1 {
            return Vec::new();
        }
        vec![span.0, span.1]
    }

    pub fn time_to_beat(&self, time: f32) -> f32 {
        self.session
            .as_ref()
            .map_or(0.0, |s| s.game.level().timeline.time_to_beat(time))
    }

    pub fn beat_to_time(&self, beat: f32) -> f32 {
        self.session
            .as_ref()
            .map_or(0.0, |s| s.game.level().timeline.beat_to_time(beat))
    }

    pub fn replay_fps(&self, time: f32) -> u32 {
        let Some(session) = &self.session else {
            return 0;
        };
        let i = session.fps.partition_point(|f| f.0 <= time);
        session
            .fps
            .get(i.saturating_sub(1))
            .map_or(0, |f| f.1 as u32)
    }

    pub fn frame_time(&self, time: f64) -> f64 {
        let Some(session) = &self.session else {
            return time;
        };
        let track = &session.game.level().replay;
        match track.times.first() {
            Some(&first) if time as f32 >= first => track.held_time(time as f32) as f64,
            _ => time,
        }
    }

    pub fn map_bookmarks(&self) -> String {
        let Some(session) = &self.session else {
            return "[]".into();
        };
        let list: Vec<serde_json::Value> = bsr_game::level::bookmarks::bookmarks(
            &session.map.beatmap,
            &session.game.level().timeline,
            session.map.info.beats_per_minute,
        )
        .into_iter()
        .map(|b| json!({"beat": b.beat, "time": b.time, "name": b.name, "color": b.color}))
        .collect();
        serde_json::Value::Array(list).to_string()
    }

    pub fn set_timeline_preview(
        &mut self,
        time: f32,
        rect: [u32; 4],
        lane: PreviewLane,
        resolution: f32,
    ) {
        if !time.is_finite() || rect[2] < 2 || rect[3] < 2 {
            self.timeline_preview = None;
            return;
        }
        self.timeline_preview = Some(TimelinePreview {
            time: time.max(0.0),
            rect,
            lane,
            resolution: if resolution.is_finite() && resolution > 0.0 {
                resolution.clamp(0.1, 2.0)
            } else {
                1.0
            },
        });
    }

    pub fn clear_timeline_preview(&mut self) {
        self.timeline_preview = None;
        self.preview_cache = None;
    }

    pub(crate) fn try_queue_cached_timeline_preview(&mut self, width: u32, height: u32) -> bool {
        let (Some(preview), Some(session)) = (self.timeline_preview, self.session.as_ref()) else {
            return true;
        };
        let x0 = preview.rect[0].min(width);
        let y0 = preview.rect[1].min(height);
        let x1 = preview.rect[0].saturating_add(preview.rect[2]).min(width);
        let y1 = preview.rect[1].saturating_add(preview.rect[3]).min(height);
        let w = x1.saturating_sub(x0);
        let h = y1.saturating_sub(y0);
        if w < 2 || h < 2 {
            return true;
        }
        let key = PreviewCache {
            time: preview.time,
            lane: preview.lane,
            resolution: preview.resolution,
            rw: w,
            rh: h,
            level_ptr: std::ptr::from_ref(session.game.level()) as usize,
        };
        if self.preview_cache == Some(key) && self.renderer.side_views.has_preview() {
            self.renderer.cached_preview_rect = Some([x0, y0, w, h]);
            return true;
        }
        false
    }

    pub(crate) fn render_timeline_preview(
        &mut self,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        let Some(preview) = self.timeline_preview else {
            return;
        };
        let Some(mut session) = self.session.take() else {
            return;
        };

        let grid = bsr_game::editor::grid(session.game.level(), preview.time);
        let spb = (session.game.level().timeline.beat_to_time(grid.beat + 1.0)
            - session.game.level().timeline.beat_to_time(grid.beat))
        .max(1e-3);
        let beat_length = preview.lane.beat_length(grid.njs, spb);
        let hjd = if grid.half_jump_duration > 0.0 {
            grid.half_jump_duration
        } else {
            0.75
        };
        let njd_beat = session
            .game
            .level()
            .timeline
            .time_to_beat(preview.time + hjd);
        let njd_z = ((njd_beat - grid.beat) * beat_length).max(6.0);
        let track = bsr_game::editor::TrackLayout {
            beat_length,
            ahead: ((njd_z / beat_length).ceil() + 2.0).max(8.0),
            behind: 0.02,
        };
        session.game.frame_aside(
            preview.time as f64,
            (preview.lane != PreviewLane::Animated).then_some(track),
            &mut self.preview_frame,
        );
        self.preview_frame.cuts.clear();

        let prev_hidden = self.renderer.objects.hidden_objects;
        let prev_headset = self.renderer.objects.headset.take();
        let prev_ghost = self.renderer.objects.editor.ghost.take();
        let prev_dot_tick = self.renderer.objects.editor.dot_angle_tick;
        let prev_transparent = self.renderer.objects.editor.transparent_passed_notes;

        self.renderer.objects.hidden_objects =
            bsr_engine::objects::hidden::SABERS | bsr_engine::objects::hidden::HEADSET;
        self.renderer.objects.editor.dot_angle_tick = false;
        self.renderer.objects.editor.transparent_passed_notes = false;
        self.renderer.objects.preview = true;
        self.renderer.objects.update(
            &self.gpu.device,
            &self.gpu.queue,
            session.game.level(),
            &self.preview_frame,
        );
        self.renderer.objects.preview = false;

        let prev_lines = std::mem::take(&mut self.renderer.overlay.lines);
        let prev_tris = std::mem::take(&mut self.renderer.overlay.tris);
        let prev_hud = std::mem::take(&mut self.renderer.overlay.hud);
        let prev_scores = std::mem::take(&mut self.renderer.overlay.scores);
        let prev_song = std::mem::take(&mut self.renderer.overlay.song);
        let prev_trails = std::mem::take(&mut self.renderer.overlay.trails);
        let prev_trail_style = self.renderer.overlay.trail_style.take();
        let prev_grid = std::mem::take(&mut self.renderer.overlay.editor_grid);

        const LINE: f32 = 0.6;
        const LAYER_Y: [f32; 3] = [0.85, 1.4, 1.9];
        let right = grid.rotation * glam::Vec3::X;
        let forward = grid.rotation * glam::Vec3::Z;
        let c0 = grid.cells[0];
        let cut_z = c0.dot(forward);
        let jump_y = c0.y - LAYER_Y[0];

        // Build the floor lane rails + left-to-right beat/measure lines extending all the way
        // past the bottom edge of the preview camera (no black gap).
        let cam_dist = 1.65;
        let x0 = -2.0 * LINE;
        let x1 = 2.0 * LINE;
        let y0 = LAYER_Y[0] - 0.3 + jump_y;
        let floor_y = y0 + 0.015;
        let z_min = -cam_dist + 0.05;
        let z_max = njd_z + 0.5;
        const LANE_RAIL: [f32; 4] = [1.0, 1.0, 1.0, 0.24];
        const LANE_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.42];
        const HALF_RAIL: f32 = 0.018;

        let on_floor = |fx0: f32, fx1: f32, fz0: f32, fz1: f32| {
            let pt = |x: f32, z: f32| {
                (right * x + glam::Vec3::Y * floor_y + forward * (cut_z + z)).to_array()
            };
            [pt(fx0, fz0), pt(fx1, fz0), pt(fx1, fz1), pt(fx0, fz1)]
        };

        let tris = &mut self.renderer.overlay.editor_grid;
        let mut quad = |[a, b, c, d]: [[f32; 3]; 4], color: [f32; 4], normal: glam::Vec3| {
            let v = |position| bsr_engine::overlay::TriVertex {
                position,
                normal: normal.to_array(),
                color,
            };
            tris.extend_from_slice(&[v(a), v(b), v(c), v(a), v(c), v(d)]);
        };

        // 5 longitudinal lane rails along the floor all the way from camera near to far
        for col in 0..=4 {
            let lx = (col as f32 - 2.0) * LINE;
            let color = if col == 0 || col == 4 {
                LANE_EDGE
            } else {
                LANE_RAIL
            };
            quad(
                on_floor(lx - HALF_RAIL, lx + HALF_RAIL, z_min, z_max),
                color,
                glam::Vec3::Y,
            );
        }

        // Left-to-right beat & measure lines across the lanes
        if track.beat_length > 1e-3 {
            let b_start = (grid.beat + z_min / track.beat_length).floor() as i32;
            let b_end = (grid.beat + z_max / track.beat_length).ceil() as i32;
            let b_start = b_start.max(0);
            let b_end = b_end.min(b_start + 128);
            for b in b_start..=b_end {
                let z = (b as f32 - grid.beat) * track.beat_length;
                if z < z_min || z > z_max {
                    continue;
                }
                let t_fade = ((z - (njd_z * 0.15).max(0.5))
                    / (z_max - (njd_z * 0.15).max(0.5)).max(0.1))
                .clamp(0.0, 1.0);
                let fade_a = (1.0 - t_fade) * (1.0 - t_fade);
                if fade_a <= 0.01 {
                    continue;
                }
                let is_measure = b.rem_euclid(4) == 0;
                let half_w = 0.044;
                let alpha = (if is_measure { 0.56 } else { 0.40 }) * fade_a;
                quad(
                    on_floor(x0, x1, z - half_w, z + half_w),
                    [1.0, 1.0, 1.0, alpha],
                    glam::Vec3::Y,
                );
            }
        }

        let cam_pos = glam::Vec3::new(0.0, 1.38 + jump_y, 0.0) + forward * (cut_z - cam_dist);
        let near = 0.05;
        let far = (cam_dist + njd_z + 0.5).max(near + 1.0);
        let fade = [(cam_dist + 0.4).min(far - 0.5), far];
        let aspect = (preview.rect[2].max(1) as f32) / (preview.rect[3].max(1) as f32);
        let cam = bsr_engine::Camera {
            position: cam_pos,
            rotation: grid.rotation,
            fov_y: 60.0,
            near,
            far,
        };

        self.renderer.render_objects_preview(
            &self.gpu.device,
            &self.gpu.queue,
            target,
            width,
            height,
            bsr_engine::side_views::PreviewCamera {
                view: cam.view(),
                proj: cam.projection(aspect),
                position: cam_pos,
                near,
                far,
                fade,
                rect: preview.rect,
                resolution: preview.resolution,
            },
            preview.time,
        );

        self.renderer.overlay.lines = prev_lines;
        self.renderer.overlay.tris = prev_tris;
        self.renderer.overlay.hud = prev_hud;
        self.renderer.overlay.scores = prev_scores;
        self.renderer.overlay.song = prev_song;
        self.renderer.overlay.trails = prev_trails;
        self.renderer.overlay.trail_style = prev_trail_style;
        self.renderer.overlay.editor_grid = prev_grid;

        self.renderer.objects.hidden_objects = prev_hidden;
        self.renderer.objects.headset = prev_headset;
        self.renderer.objects.editor.ghost = prev_ghost;
        self.renderer.objects.editor.dot_angle_tick = prev_dot_tick;
        self.renderer.objects.editor.transparent_passed_notes = prev_transparent;

        let x0 = preview.rect[0].min(width);
        let y0 = preview.rect[1].min(height);
        let x1 = preview.rect[0].saturating_add(preview.rect[2]).min(width);
        let y1 = preview.rect[1].saturating_add(preview.rect[3]).min(height);
        let w = x1.saturating_sub(x0);
        let h = y1.saturating_sub(y0);
        if w >= 2 && h >= 2 {
            self.preview_cache = Some(PreviewCache {
                time: preview.time,
                lane: preview.lane,
                resolution: preview.resolution,
                rw: w,
                rh: h,
                level_ptr: std::ptr::from_ref(session.game.level()) as usize,
            });
        }

        self.session = Some(session);
    }

    pub fn bpm_regions(&self) -> Vec<f32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let t = &session.game.level().timeline;
        if t.regions.is_empty() {
            return vec![0.0, 0.0, t.start_bpm];
        }
        t.regions
            .iter()
            .flat_map(|r| [r.start_beat, r.start_time, r.bpm])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewLane;

    #[test]
    fn the_static_lane_has_its_speed_or_the_maps() {
        // 16 m/s at 120 bpm
        let length = |animated, speed, per_second| {
            PreviewLane::new(animated, speed, per_second).beat_length(16.0, 0.5)
        };
        assert_eq!(length(false, 0.0, false), 8.0);
        assert_eq!(length(false, f32::NAN, true), 8.0);
        assert_eq!(length(false, 4.0, false), 4.0);
        assert_eq!(length(false, 4.0, true), 2.0);
        assert_eq!(length(false, 400.0, false), 40.0);
        assert_eq!(length(true, 4.0, false), 8.0);
        assert_eq!(PreviewLane::Accurate.beat_length(0.0, 0.5), 4.0);
    }
}
