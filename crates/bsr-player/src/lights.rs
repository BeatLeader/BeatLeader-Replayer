use crate::hooks::Clock;
use crate::session::{add_step, object_colors, set_game, Session};
use crate::{viewer, Error, Player};
use bsr_engine::{Gpu, Renderer};
use bsr_game::lights::GraphicsQuality;
use bsr_game::{LightFrame, LightOptions, LightShow, LightShowSetup, Options};

pub(crate) const LIGHT_SLICE_MS: f64 = 10.0;

pub(crate) const RELIGHT_SLICE_MS: f64 = 6.0;

/// Past its last frame a show's laser spins, sin moves and Chroma gradient checks run on closed
/// forms (tests/light_frames.rs).
pub(crate) const LIGHT_LEAD: f32 = 1.5;

pub(crate) const LIVE_LIGHT_LEAD: f32 = 0.25;

pub(crate) const LIVE_LIGHT_SLICE_MS: f64 = 3.0;

pub(crate) const LIVE_LIGHT_BEGIN: f32 = 0.75;

impl Player {
    pub(crate) fn relight_session(&mut self) {
        self.light_epoch += 1;
        if let Some(session) = &self.session {
            if session.lights.is_some() {
                self.light_setup = None;
                self.relight = true;
            } else if self.light_setup.is_some() {
                self.relight = true;
            }
        }
    }

    pub(crate) fn apply_chroma(&mut self) {
        let chroma = self.chroma;
        let Some(session) = &mut self.session else {
            return;
        };
        let old = session.game.level().options.chroma;
        if old == chroma {
            return;
        }
        let clock = Clock::new();
        let steps = &mut self.load_steps;
        steps.retain(|(k, _)| !k.starts_with("chroma."));
        let was = session.game.level().mods.chroma;
        let relight = if bsr_game::level::Mods::of(&session.map, &chroma).chroma != was {
            // Chroma's FeaturesModule turning on or off: the level set up as a load does
            session.replay.dropped_frames = self.incoming.reader.dropped;
            session
                .replay
                .custom_data
                .clone_from(&self.incoming.custom_data);
            let options = Options {
                chroma,
                ..session.game.level().options.clone()
            };
            let level = if session.game.level().replay.frames_complete() {
                bsr_game::Level::new(&session.map, &session.replay, &options)
            } else {
                bsr_game::Level::streaming(&session.map, &session.replay, &options)
            };
            steps.push(("chroma.level", clock.lap()));
            session.scoring = bsr_game::scoring::Scoring::new(&level, &session.replay);
            session.hit_scores = None;
            set_game(session, level, &self.view);
            self.renderer
                .objects
                .set_level_for_jump(session.game.level());
            self.renderer
                .objects
                .set_cut_infos(session.game.level(), &session.replay.notes);
            if let Some((show, _)) = &mut session.lights {
                show.set_level(session.game.level());
            }
            steps.push(("chroma.objects", clock.lap()));
            true
        } else {
            if session.game.set_chroma(chroma) {
                self.renderer
                    .objects
                    .set_level_for_jump(session.game.level());
                self.renderer
                    .objects
                    .set_cut_infos(session.game.level(), &session.replay.notes);
                steps.push(("chroma.objects", clock.lap()));
            }
            // Disable Environment Enhancements: DelayedStart's environment data (only where Chroma
            // runs)
            was && old.environment_disabled != chroma.environment_disabled
        };
        if relight {
            self.relight_session();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn advance_lights(
    renderer: &mut Renderer,
    gpu: &Gpu,
    session: &mut Session,
    pending: &mut Option<LightShowSetup>,
    steps: &mut Vec<(&'static str, f64)>,
    ms: f64,
    colors: &viewer::ViewerColors,
    quality: GraphicsQuality,
) -> Result<bool, Error> {
    if !step_lights(renderer, session, pending, steps, ms, colors, quality)? {
        return Ok(false);
    }
    let setup = pending.take().expect("light setup");
    let setup_frames = setup.frame_count();
    let mut show = setup.finish();
    let times = &session.game.level().replay.times;
    let mut on = setup_frames;
    if session.lights_complete && setup_frames != times.len() {
        show.extend_frames(times);
        on = times.len();
    }
    attach_lights(renderer, gpu, session, show, steps, colors)?;
    session.lights_frames = on;
    Ok(true)
}

pub(crate) fn step_lights(
    renderer: &Renderer,
    session: &Session,
    pending: &mut Option<LightShowSetup>,
    steps: &mut Vec<(&'static str, f64)>,
    ms: f64,
    colors: &viewer::ViewerColors,
    quality: GraphicsQuality,
) -> Result<bool, Error> {
    let clock = Clock::new();
    let done = {
        let tables = renderer
            .env_tables()
            .ok_or_else(|| Error::new("no environment loaded"))?;
        let replay = &session.game.level().replay;
        let setup = pending.get_or_insert_with(|| {
            let options = LightOptions {
                time_scale: replay.time_scale,
                scheme_override: colors.scheme(),
                quality,
                cinema: session.cinema_env.clone(),
                chroma: session.game.level().options.chroma,
                ..LightOptions::default()
            };
            LightShowSetup::new(
                session.light_map.as_ref().unwrap_or(&session.map),
                &replay.times,
                &options,
            )
        });
        setup.step(
            session.light_map.as_ref().unwrap_or(&session.map),
            &tables,
            &mut || clock.elapsed() < ms,
        )
    };
    let ms_slice = clock.lap();
    add_step(steps, "lights.show", ms_slice);
    add_step(steps, "lights.slices", 1.0);
    match steps.iter_mut().find(|(k, _)| *k == "lights.longest") {
        Some(step) => step.1 = step.1.max(ms_slice),
        None => steps.push(("lights.longest", ms_slice)),
    }
    Ok(done)
}

pub(crate) fn attach_lights(
    renderer: &mut Renderer,
    gpu: &Gpu,
    session: &mut Session,
    mut show: LightShow,
    steps: &mut Vec<(&'static str, f64)>,
    viewer_colors: &viewer::ViewerColors,
) -> Result<(), Error> {
    let clock = Clock::new();
    let tables = renderer
        .env_tables()
        .ok_or_else(|| Error::new("no environment loaded"))?;
    let replay = &session.game.level().replay;
    let colors = viewer_colors.objects(object_colors(tables.lighting, &session.map));
    // EnvironmentSceneSetup: _TrackLaneYPosition -100 for EnvironmentSizeData.TrackLaneType.None,
    // else 0
    let lane_y = if tables.lighting["environmentSizeData"]["trackLaneType"].as_i64() == Some(0) {
        -100.0
    } else {
        0.0
    };
    // EnvironmentSpawnRotation and the chevron clones, before the rig is bound
    show.set_level(session.game.level());
    steps.push(("lights.level", clock.lap()));
    renderer.set_anim_clock(bsr_engine::env::legacy_anim::AnimClock {
        time_scale: replay.time_scale,
        ..Default::default()
    });
    renderer.bind_light_show(&gpu.device, &gpu.queue, show.rig());
    steps.push(("lights.bind", clock.lap()));
    renderer.set_fire_events(show.fire_color_events(), session.song_length);
    renderer.set_color_scheme(&gpu.device, &gpu.queue, show.scheme());
    // the particle clock runs on real time: song time / timeScale
    renderer.set_particle_events(
        &bsr_engine::bsr_particles::BasicEvents::from_map(
            session.light_map.as_ref().unwrap_or(&session.map),
        ),
        show.scheme(),
    );
    if let Some(p) = renderer.particles_mut() {
        p.set_time_scale(replay.time_scale as f64);
    }
    renderer.objects.set_colors(colors);
    session.object_colors = colors;
    renderer.objects.track_lane_y = lane_y;
    // Heck's base providers read the resolved scheme
    let mirrored = session.game.level().mirrored;
    let provider_colors = colors.provider_colors(show.scheme(), mirrored);
    session.game.set_provider_colors(provider_colors);
    session.provider_colors = Some(provider_colors);
    session.lights = Some((show, LightFrame::default()));
    session.light_job = None;
    steps.push(("lights.rest", clock.lap()));
    Ok(())
}
