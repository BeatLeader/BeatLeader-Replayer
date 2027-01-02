mod preview;
mod staging;
use crate::hooks::Clock;
use crate::lights::{advance_lights, step_lights};
use crate::session::{
    add_step, apply_effects_filter, session_json, take_frame_stats, view_data, Session, Setup,
    SetupStage,
};
use crate::{Error, Player};
use bsr_format::bsor::Replay;
use bsr_game::lights::strobe_filter::EffectsFilter;
use bsr_game::{FrameState, Game, LevelSetup, Options};

use crate::to_err;
pub(crate) use staging::Staged;

pub(crate) const LEVEL_SLICE: usize = 256 << 10;

impl Player {
    pub fn start(&mut self) -> Result<bool, Error> {
        if self.session.is_some() || self.setup.is_some() {
            return Err(Error::new("already started"));
        }
        let incoming = &mut self.incoming;
        let (Some(info), Some(sections)) = (&incoming.info, &incoming.sections) else {
            return Ok(false);
        };
        if incoming.frames.len() < 2 && !incoming.frames_complete {
            return Ok(false);
        }
        if incoming.mode.is_empty()
            || !incoming
                .map
                .ready(&incoming.mode, &incoming.difficulty)
                .map_err(to_err)?
        {
            return Ok(false);
        }
        let replay = Replay {
            info: info.clone(),
            frames: std::mem::take(&mut incoming.frames),
            dropped_frames: incoming.reader.dropped,
            repeated_frames: Vec::new(),
            notes: sections.notes.clone(),
            walls: sections.walls.clone(),
            heights: sections.heights.clone(),
            pauses: sections.pauses.clone(),
            controller_offsets: sections.controller_offsets,
            custom_data: incoming.custom_data.clone(),
        };
        let complete = incoming.frames_complete;
        let replay_end = incoming.replay_end.or_else(|| {
            if complete {
                replay.frames.last().map(|f| f.time)
            } else {
                None
            }
        });
        self.head_euler_sum = (0.0, 0.0, 0);
        let fps = take_frame_stats(&replay.frames, &mut self.head_euler_sum, Vec::new());
        // a live recording's mirror is its info's left-handed flag (no note events to match at its
        // start)
        let mirror = incoming.live.then_some(info.left_handed);
        incoming.live_applied = incoming.live_rev;
        incoming.live_earliest = None;
        let options = Options {
            jump: self.start_jump,
            chroma: self.chroma,
            mirror,
            ..Options::default()
        };
        self.jump = self.start_jump;
        self.setup = Some(Box::new(Setup {
            complete,
            replay_end,
            stage: Some(SetupStage::Map {
                replay,
                fps,
                options,
            }),
        }));
        Ok(true)
    }

    pub fn setup_step(&mut self, ms: f64) -> Result<Option<String>, Error> {
        let clock = Clock::new();
        loop {
            let setup = self.setup.as_mut().ok_or_else(|| Error::new("no setup"))?;
            let complete = setup.complete;
            let lap = Clock::new();
            let (name, next) = match setup.stage.take().expect("setup stage") {
                SetupStage::Map {
                    replay,
                    fps,
                    options,
                } => {
                    let incoming = &self.incoming;
                    let map = match self.kept_map.take() {
                        Some(map) => map,
                        None => incoming
                            .map
                            .load(&incoming.mode, &incoming.difficulty)
                            .map_err(to_err)?
                            .ok_or_else(|| Error::new("the map's files went missing"))?,
                    };
                    let level = if complete {
                        LevelSetup::new(&map, &replay, &options)
                    } else {
                        LevelSetup::streaming(&map, &replay, &options)
                    };
                    (
                        "map",
                        SetupStage::Level {
                            map,
                            replay,
                            fps,
                            level,
                        },
                    )
                }
                SetupStage::Preview { options } => {
                    let incoming = &self.incoming;
                    let map = match self.kept_map.take() {
                        Some(map) => map,
                        None => incoming
                            .map
                            .load(&incoming.mode, &incoming.difficulty)
                            .map_err(to_err)?
                            .ok_or_else(|| Error::new("the map's files went missing"))?,
                    };
                    let replay = bsr_game::replay::preview::replay_at_height(
                        &map,
                        &incoming.mode,
                        self.preview_player.height,
                    );
                    let fps =
                        take_frame_stats(&replay.frames, &mut self.head_euler_sum, Vec::new());
                    let level = LevelSetup::new(&map, &replay, &options);
                    (
                        "map",
                        SetupStage::Level {
                            map,
                            replay,
                            fps,
                            level,
                        },
                    )
                }
                SetupStage::Level {
                    map,
                    mut replay,
                    fps,
                    mut level,
                } => match level.step(&map, &replay, LEVEL_SLICE) {
                    None => (
                        "level",
                        SetupStage::Level {
                            map,
                            replay,
                            fps,
                            level,
                        },
                    ),
                    Some(mut level) => {
                        if let Some(pass_through) = self.preview {
                            replay.notes =
                                bsr_game::replay::preview::cut_events(&level, pass_through);
                            level.rematch(&replay);
                        }
                        let scoring = bsr_game::scoring::Scoring::new(&level, &replay);
                        let song_length = if map.info.song_duration > 0.0 {
                            map.info.song_duration
                        } else {
                            f32::INFINITY
                        };
                        let audio_link = map
                            .difficulty
                            .requirements(map.info.format)
                            .iter()
                            .any(|r| r == "AudioLink");
                        if !audio_link && !self.staging {
                            self.song_right = None;
                        }
                        let mut session = Session {
                            audio_link,
                            game: Game::new(level),
                            frame: FrameState::default(),
                            lights: None,
                            lights_complete: complete,
                            lights_frames: 0,
                            light_job: None,
                            map,
                            scoring,
                            score: Default::default(),
                            fps,
                            spawn_rotation: 0.0,
                            song_length,
                            replay,
                            provider_colors: None,
                            eye_tracking: None,
                            object_colors: Default::default(),
                            hit_scores: None,
                            light_map: None,
                            light_preset: EffectsFilter::AllEffects,
                            cinema_env: self.cinema_env.clone(),
                            song_view: None,
                            cut_report: None,
                        };
                        apply_effects_filter(&mut session, self.effects_filter);
                        if !self.staging {
                            self.fpv_state.snap = true;
                        }
                        view_data(&mut session, &self.view, false);
                        session.game.set_view(self.view);
                        ("level", SetupStage::Objects(session))
                    }
                },
                SetupStage::Objects(session) if self.staging => {
                    if self.env_loaded && self.renderer.env_ready() {
                        let left = (ms - clock.elapsed()).max(0.0);
                        if !step_lights(
                            &self.renderer,
                            &session,
                            &mut self.light_setup,
                            &mut self.load_steps,
                            left,
                            &self.colors,
                            self.quality,
                        )? {
                            setup.stage = Some(SetupStage::Objects(session));
                            add_step(&mut self.load_steps, "slices", 1.0);
                            return Ok(None);
                        }
                    }
                    if self.staged_objects.is_none() {
                        let level = session.game.level();
                        let parts = self.staged_parts.get_or_insert_with(Default::default);
                        loop {
                            let lap = Clock::new();
                            let Some(name) = self.renderer.objects.prepare_level_step(level, parts)
                            else {
                                break;
                            };
                            add_step(&mut self.load_steps, name, lap.lap());
                            if clock.elapsed() >= ms {
                                setup.stage = Some(SetupStage::Objects(session));
                                add_step(&mut self.load_steps, "slices", 1.0);
                                return Ok(None);
                            }
                        }
                        let lap = Clock::new();
                        let parts = self.renderer.objects.finish_level_parts(
                            level,
                            self.staged_parts.take().unwrap_or_default(),
                        );
                        add_step(&mut self.load_steps, "objects.finish", lap.lap());
                        self.staged_objects = Some((parts, self.view));
                    }
                    let out = session_json(&session, setup.replay_end, !complete);
                    setup.stage = Some(SetupStage::Objects(session));
                    return Ok(Some(out));
                }
                SetupStage::Objects(session) => {
                    match self.staged_objects.take() {
                        Some((parts, view)) if view == self.view => self
                            .renderer
                            .objects
                            .install_level(session.game.level(), parts),
                        _ => self.renderer.objects.set_level(session.game.level()),
                    }
                    if !std::mem::take(&mut self.keep_vivify) {
                        self.renderer.set_vivify(None);
                        self.vivify_load = None;
                        self.vivify = bsr_engine::vivify::request(&session.map);
                    }
                    ("objects", SetupStage::Debris(session))
                }
                SetupStage::Debris(session) => {
                    self.renderer
                        .objects
                        .set_cut_infos(session.game.level(), &session.replay.notes);
                    ("debris", SetupStage::Lights(session))
                }
                SetupStage::Lights(mut session) => {
                    if self.env_loaded && self.renderer.env_ready() {
                        let left = (ms - clock.elapsed()).max(0.0);
                        if !advance_lights(
                            &mut self.renderer,
                            &self.gpu,
                            &mut session,
                            &mut self.light_setup,
                            &mut self.load_steps,
                            left,
                            &self.colors,
                            self.quality,
                        )? {
                            setup.stage = Some(SetupStage::Lights(session));
                            add_step(&mut self.load_steps, "slices", 1.0);
                            return Ok(None);
                        }
                    }
                    let out = session_json(&session, setup.replay_end, !complete);
                    self.setup = None;
                    // the viewer's rule: no ReeSabers on Vivify maps
                    self.renderer
                        .set_ext_paused(bsr_engine::vivify::required(&session.map));
                    // the editor's held nodes: the new session's environment shows the edit; its geometry may differ
                    self.editor.held.clear();
                    self.editor.objects = None;
                    session.game.set_editor_track(self.editor.track);
                    self.session = Some(Box::new(session));
                    self.apply_chroma();
                    self.ext_replay();
                    return Ok(Some(out));
                }
            };
            setup.stage = Some(next);
            add_step(&mut self.load_steps, name, lap.lap());
            if clock.elapsed() >= ms {
                add_step(&mut self.load_steps, "slices", 1.0);
                return Ok(None);
            }
        }
    }

    pub fn load_replay(&mut self, map_zip: &[u8], bsor: &[u8]) -> Result<String, Error> {
        self.reset("", "");
        self.replay_whole(bsor)?;
        self.map_zip_push(map_zip)?;
        self.map_zip_end()?;
        if !self.start()? {
            return Err(Error::new("the map zip lacks the played difficulty"));
        }
        loop {
            if let Some(out) = self.setup_step(f64::INFINITY)? {
                return Ok(out);
            }
        }
    }

    pub(crate) fn flush_frames(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        let incoming = &mut self.incoming;
        let mut appended = false;
        if !incoming.frames.is_empty() {
            session.fps = take_frame_stats(
                &incoming.frames,
                &mut self.head_euler_sum,
                std::mem::take(&mut session.fps),
            );
            session.replay.frames.extend_from_slice(&incoming.frames);
            session.game.append_frames(&incoming.frames);
            incoming.frames.clear();
            appended = true;
        }
        if incoming.frames_complete && !session.game.level().replay.frames_complete() {
            session.game.finish_frames();
            appended = true;
        }
        if appended {
            self.renderer.objects.frames_appended(session.game.level());
            session
                .scoring
                .extend(session.game.level(), &session.game.level().replay.times);
            if let Some(hit_scores) = &mut session.hit_scores {
                hit_scores.frames_appended(session.game.level(), &session.replay);
            }
        }
        if incoming.frames_complete && !session.lights_complete {
            session.lights_complete = true;
            session.light_job = None;
            if let Some((show, _)) = &mut session.lights {
                show.extend_frames(&session.game.level().replay.times);
                show.set_level(session.game.level());
                session.lights_frames = session.game.level().replay.times.len();
            }
            view_data(session, &self.view, true);
            if self.view.tricks {
                self.renderer.objects.frames_appended(session.game.level());
            }
        }
    }
}
