use crate::environment::COMPARISON_RANDOM;
use crate::session::{apply_effects_filter, object_colors, view_data};
use crate::to_err;
use crate::viewer;
use crate::{Error, Player};
use bsr_game::lights::strobe_filter::EffectsFilter;
use bsr_game::lights::GraphicsQuality;
use bsr_game::ViewOptions;

/// The viewer's switches; a non-finite or negative `saber_width` is 1, `saber_length` (1: the
/// game's) and `saber_rotation` (degrees) are clamped to 0.25..2 and -180..180.
#[derive(Clone, Copy, Debug)]
pub struct Switches {
    pub debris: bool,
    pub saber_width: f32,
    pub saber_length: f32,
    pub saber_rotation: f32,
    pub cut_sparks: bool,
    pub custom_trail_saber_colors: bool,
    pub custom_trail_flip: bool,
    pub custom_trail_clamp: bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct HiddenGroups {
    pub(crate) spawn_effect: bool,
    pub(crate) shockwaves: bool,
    pub(crate) environment_only: bool,
}

impl Player {
    pub fn set_comparison(&mut self, on: bool) {
        self.comparison = on;
        self.renderer.random_value = on.then_some(COMPARISON_RANDOM);
    }

    /// BeatLeader pauses the song's AudioSource at the capture: the crossing frame reads zero
    /// samples, then `frozen` frames at Time.timeScale 0.
    pub fn set_capture_freeze(&mut self, frozen: Option<u32>) {
        self.capture_freeze = frozen;
    }

    pub fn set_draw_bundles(&mut self, on: bool) {
        self.renderer.set_direct_draws(&self.gpu.device, !on);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_view(
        &mut self,
        no_jumps: bool,
        modifier_visuals: bool,
        smoothing_ms: f32,
        saber_offset: f32,
        tricks: bool,
        highlight_errors: bool,
        highlight_perfect: bool,
    ) {
        let view = ViewOptions {
            no_jumps,
            no_note_look: self.song_view.editor.is_some(),
            no_arc_miss_fade: self.editor.camera.is_some(),
            modifier_visuals,
            smoothing: if smoothing_ms > 0.0 {
                smoothing_ms / 1000.0
            } else {
                0.0
            },
            saber_offset: if saber_offset.is_finite() {
                saber_offset
            } else {
                0.0
            },
            tricks,
            highlight_errors,
            highlight_perfect,
        };
        if view == self.view {
            return;
        }
        let old = self.view;
        let drawn_sabers = view.smoothing != old.smoothing
            || view.saber_offset != old.saber_offset
            || view.tricks != old.tricks;
        self.view = view;
        if let Some(session) = &mut self.session {
            view_data(session, &view, false);
            session.game.set_view(view);
            if drawn_sabers {
                self.renderer.objects.frames_appended(session.game.level());
            }
        }
    }

    /// The map editor's selection, outlined like a replay's mistakes: see
    /// [`bsr_game::editor::Marks::new`].
    pub fn set_editor_marks(&mut self, items: &[f32]) {
        let Some(session) = &mut self.session else {
            return;
        };
        let marks = (!items.is_empty()).then(|| {
            std::sync::Arc::new(bsr_game::editor::Marks::new(session.game.level(), items))
        });
        session.game.set_marks(marks);
    }

    pub fn set_colors(&mut self, json: &str) -> Result<(), Error> {
        let colors = viewer::ViewerColors::parse(json).map_err(to_err)?;
        if colors == self.colors {
            return Ok(());
        }
        let lights_changed = colors.lights != self.colors.lights;
        self.colors = colors;
        self.renderer.objects.viewer.bomb_color = colors.bomb;
        if lights_changed {
            self.light_epoch += 1;
        }
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        if lights_changed && session.lights.is_none() && self.light_setup.is_some() {
            self.relight = true;
        }
        if session.lights.is_some() {
            if lights_changed {
                self.light_setup = None;
                self.relight = true;
            } else if let Some(tables) = self.renderer.env_tables() {
                let objects = colors.objects(object_colors(tables.lighting, &session.map));
                let scheme = *session.lights.as_ref().unwrap().0.scheme();
                self.renderer.objects.set_colors(objects);
                session.object_colors = objects;
                let provider = objects.provider_colors(&scheme, session.game.level().mirrored);
                session.game.set_provider_colors(provider);
                session.provider_colors = Some(provider);
            }
        }
        Ok(())
    }

    pub fn set_switches(&mut self, switches: Switches) {
        let Switches {
            debris,
            saber_width,
            saber_length,
            saber_rotation,
            cut_sparks,
            custom_trail_saber_colors,
            custom_trail_flip,
            custom_trail_clamp,
        } = switches;
        let finite = |v: f32, default: f32| if v.is_finite() { v } else { default };
        let viewer = &mut self.renderer.objects.viewer;
        viewer.debris = debris;
        viewer.cut_sparks = cut_sparks;
        viewer.custom_trail_saber_colors = custom_trail_saber_colors;
        viewer.saber_width = if saber_width.is_finite() && saber_width >= 0.0 {
            saber_width
        } else {
            1.0
        };
        viewer.saber_length = finite(saber_length, 1.0).clamp(0.25, 2.0);
        viewer.saber_rotation = finite(saber_rotation, 0.0).clamp(-180.0, 180.0);
        viewer.custom_trail_flip = custom_trail_flip;
        viewer.custom_trail_clamp = custom_trail_clamp;
    }

    pub fn set_note_style(
        &mut self,
        scale: f32,
        outline_width: f32,
        gradient_speed: f32,
        outline_glow: bool,
        paints: &[f32],
    ) {
        use bsr_engine::viewer::{HighlightPaint, MAX_STOPS};
        let viewer = &mut self.renderer.objects.viewer;
        viewer.note_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let highlight = &mut viewer.highlight;
        highlight.outline_width = if outline_width.is_finite() {
            outline_width.clamp(0.0, 64.0)
        } else {
            3.0
        };
        highlight.gradient_speed = if gradient_speed.is_finite() {
            gradient_speed
        } else {
            0.0
        };
        highlight.outline_glow = outline_glow;
        const PAINT: usize = 1 + 3 * MAX_STOPS;
        let rows = &mut highlight.paints[..bsr_engine::viewer::HL_SETTINGS_ROWS];
        for (k, slot) in rows.iter_mut().flatten().enumerate() {
            *slot = HighlightPaint::default();
            let Some(paint) = paints.get(k * PAINT..(k + 1) * PAINT) else {
                continue;
            };
            let count = if paint[0].is_finite() {
                (paint[0].max(0.0) as usize).min(MAX_STOPS)
            } else {
                0
            };
            slot.count = count as u32;
            for (i, stop) in slot.stops.iter_mut().take(count).enumerate() {
                *stop = [paint[1 + 3 * i], paint[2 + 3 * i], paint[3 + 3 * i]].map(|c| {
                    if c.is_finite() {
                        c.clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                });
            }
        }
    }

    pub fn set_game_trail(&mut self, length: f32, cover: f32) {
        let viewer = &mut self.renderer.objects.viewer;
        (viewer.trail_duration, viewer.custom_trail_length) = game_trail_lengths(length);
        viewer.trail_cover = if cover.is_finite() {
            cover.clamp(0.01, 1.0)
        } else {
            1.0
        };
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_game_options(
        &mut self,
        hide_spawn_effect: bool,
        arc_intensity: f32,
        trail_intensity: f32,
        smoke: bool,
        screen_displacement: bool,
        shockwaves: bool,
        mirror: u32,
        bloom: bool,
        precise_particles: bool,
    ) {
        self.renderer.set_precise_particles(precise_particles);
        self.arc_intensity = if arc_intensity.is_finite() {
            arc_intensity.max(0.0)
        } else {
            1.0
        };
        let objects = &mut self.renderer.objects;
        objects.viewer.trail_alpha = if trail_intensity.is_finite() {
            trail_intensity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        // ObstacleMaterialSetter: the wall cores' ObstacleCoreHD (displacement) only with the
        // screen displacement effects
        objects.screen_displacement = screen_displacement;
        self.hidden_groups.spawn_effect = hide_spawn_effect;
        self.hidden_groups.shockwaves = !(shockwaves && screen_displacement);
        self.apply_hidden();
        let mirror = bsr_engine::graphics::MirrorQuality::from_index(mirror);
        let quality = GraphicsQuality {
            smoke,
            screen_displacement,
            post_process: bloom,
        };
        if quality == self.quality && self.renderer.mirror_quality == mirror {
            return;
        }
        self.quality = quality;
        self.renderer.mirror_quality = mirror;
        self.renderer.set_post_process(bloom);
        self.relight_session();
    }

    pub(crate) fn apply_hidden(&mut self) {
        let objects = &mut self.renderer.objects;
        objects.unhide_all();
        if self.hidden_groups.spawn_effect {
            objects.hide_group("beateffect");
        }
        if self.hidden_groups.shockwaves || self.editor.camera.is_some() {
            objects.hide_group("shockwave");
        }
        if self.preview.is_some() {
            objects.hide_group("sabers");
            objects.hide_group("trails");
        }
        if self.hidden_groups.environment_only {
            for g in [
                "cubes",
                "arrows",
                "glows",
                "bombs",
                "outlines",
                "walls",
                "arcs",
                "sabers",
                "debris",
                "beateffect",
                "trails",
                "shockwave",
            ] {
                objects.hide_group(g);
            }
        }
    }

    pub fn set_environment_only(&mut self, on: bool) {
        self.hidden_groups.environment_only = on;
        self.apply_hidden();
        if on {
            self.renderer.overlay.hud.clear();
            self.renderer.overlay.scores.clear();
            self.renderer.overlay.trails.clear();
            self.renderer.overlay.trail_style = None;
        }
    }

    pub fn set_anti_aliasing(&mut self, level: u32) {
        self.renderer
            .set_samples(&self.gpu.device, bsr_engine::graphics::main_samples(level));
    }

    /// The game keeps one EnvironmentEffectsFilterPreset for Expert+ and one for the rest; here one
    /// for all.
    pub fn set_effects_filter(&mut self, preset: u32) {
        let preset = match preset {
            1 => EffectsFilter::StrobeFilter,
            2 => EffectsFilter::NoEffects,
            3 => EffectsFilter::Off,
            _ => EffectsFilter::AllEffects,
        };
        if preset == self.effects_filter {
            return;
        }
        self.effects_filter = preset;
        let Some(session) = &mut self.session else {
            return;
        };
        if apply_effects_filter(session, preset) {
            self.relight_session();
        }
    }

    pub fn set_chroma(
        &mut self,
        events_disabled: bool,
        environment_disabled: bool,
        note_colors_disabled: bool,
    ) {
        let chroma = bsr_game::ChromaSettings {
            events_disabled,
            environment_disabled,
            note_colors_disabled,
        };
        if chroma == self.chroma {
            return;
        }
        self.chroma = chroma;
        self.apply_chroma();
    }

    pub fn set_env_parts(&mut self, hidden: &str) {
        let map: std::collections::HashMap<String, Vec<String>> =
            serde_json::from_str(hidden).unwrap_or_default();
        let name = self.renderer.env_name().unwrap_or("").to_string();
        let changed = self.renderer.hidden_env_parts.get(&name) != map.get(&name);
        self.renderer.hidden_env_parts = map;
        if changed {
            self.relight_session();
        }
    }

    pub fn env_parts(&self) -> String {
        self.renderer.env_parts_json()
    }

    pub fn set_hidden_objects(&mut self, hidden: u32) {
        let hidden = hidden & bsr_engine::objects::hidden::ALL;
        self.renderer.objects.hidden_objects = hidden;
        if hidden & bsr_engine::objects::hidden::SABERS != 0 {
            self.renderer.overlay.trails.clear();
            self.renderer.overlay.trail_style = None;
        }
    }

    pub fn hidden_objects(&self) -> u32 {
        self.renderer.objects.hidden_objects
    }
}

fn game_trail_lengths(frames: f32) -> (f32, f32) {
    use bsr_game::objects::saber_trail::{MAX_DURATION, TRAIL_DURATION};
    // the game's _trailDuration 0.4 s
    const GAME_FRAMES: f32 = 24.0;
    if !frames.is_finite() {
        return (TRAIL_DURATION, 1.0);
    }
    let duration = if frames == GAME_FRAMES {
        TRAIL_DURATION
    } else {
        (frames / 60.0).clamp(1.0 / 60.0, MAX_DURATION)
    };
    (
        duration,
        frames.clamp(1.0, MAX_DURATION * 60.0) / GAME_FRAMES,
    )
}

#[cfg(test)]
mod tests {
    use super::game_trail_lengths;
    use bsr_game::objects::saber_trail::{MAX_DURATION, TRAIL_DURATION};

    #[test]
    fn custom_trails_scale_with_the_game_trail_frames() {
        assert_eq!(game_trail_lengths(24.0), (TRAIL_DURATION, 1.0));
        assert_eq!(game_trail_lengths(f32::NAN), (TRAIL_DURATION, 1.0));
        assert_eq!(game_trail_lengths(48.0), (0.8, 2.0));
        assert_eq!(game_trail_lengths(12.0), (0.2, 0.5));
        assert_eq!(game_trail_lengths(0.0), (1.0 / 60.0, 1.0 / 24.0));
        assert_eq!(game_trail_lengths(500.0), (MAX_DURATION, 5.0));
    }
}
