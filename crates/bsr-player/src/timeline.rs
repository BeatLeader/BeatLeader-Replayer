use crate::hooks::Clock;
use crate::session::set_game;
use crate::Player;
use bsr_format::bsor;
use bsr_game::JumpSetting;
use serde_json::json;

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
