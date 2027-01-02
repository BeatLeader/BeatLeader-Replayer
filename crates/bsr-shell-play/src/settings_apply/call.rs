use bsr_shell_core::json::Json;

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    SetFpv {
        x_offset: f64,
        y_offset: f64,
        z_offset: f64,
        x_rotation: f64,
        y_rotation: f64,
        z_rotation: f64,
        position_smoothing: f64,
        rotation_smoothing: f64,
        force_upright: bool,
        fov: f64,
        upright_tilt: f64,
    },
    SetCameraMode(f64),
    SetFreeCamera {
        x: f64,
        y: f64,
        z: f64,
        yaw: f64,
        pitch: f64,
        fov: f64,
    },
    SnapCamera,
    SetPreviewPlayer {
        fov: f64,
        z_offset: f64,
        x_rotation: f64,
        height: f64,
    },
    SetView {
        no_jumps: bool,
        modifier_visuals: bool,
        smoothing_ms: f64,
        saber_offset: f64,
        tricks: bool,
        highlight_errors: bool,
        highlight_perfect: bool,
    },
    SetStartJump {
        kind: f64,
        value: f64,
    },
    SetJump {
        kind: f64,
        value: f64,
    },
    SetColors(String),
    SetSwitches {
        debris: bool,
        saber_width: f64,
        saber_length: f64,
        saber_rotation: f64,
        cut_sparks: bool,
        custom_trail_saber_colors: bool,
        custom_trail_flip: bool,
        custom_trail_clamp: bool,
    },
    SetGameTrail {
        length: f64,
        cover: f64,
    },
    SetTrailStyle {
        kinds: [f64; 2],
        lengths: [f64; 2],
        good: [f64; 3],
        bad: [f64; 3],
        cover: f64,
        tip: bool,
    },
    LoadHeadsetModel,
    SetDebugViews {
        hitboxes: bool,
        axes: bool,
        headset: f64,
        gaze: bool,
        gaze_smoothing_ms: f64,
    },
    SetSongView {
        grid: bool,
        spectrogram: bool,
        channels: bool,
        relief: bool,
    },
    SetGameOptions {
        hide_spawn_effect: bool,
        arc_intensity: f64,
        trail_intensity: f64,
        smoke: bool,
        screen_displacement: bool,
        shockwaves: bool,
        mirror: f64,
        bloom: bool,
        precise_particles: bool,
    },
    SetAntiAliasing(f64),
    SetEffectsFilter(f64),
    SetEnvParts(String),
    SetSideView {
        index: f64,
        enabled: bool,
        frustum: f64,
        far: f64,
        pan_x: f64,
        pan_y: f64,
    },
    SetSideViewFullscreen(f64),
    SetChroma {
        events_disabled: bool,
        environment_disabled: bool,
        note_colors_disabled: bool,
    },
    SetNoteStyle {
        scale: f64,
        outline_width: f64,
        gradient_speed: f64,
        outline_glow: bool,
        paints: Vec<f32>,
    },
    SetHiddenObjects(f64),
    PitchCompensation {
        enabled: bool,
        threshold: f64,
    },
    Environment,
    ApplyMap(bool),
    HitSoundVolume(f64),
    HitSoundTimes,
    HitSoundBuffer,
    SongVolume(f64),
    MapHotReload,
    HitScoreLook,
    ZenWalls,
}

/// JSON.stringify writes a non-finite number as null.
fn number(value: f64) -> Json {
    if value.is_finite() {
        Json::Num(value)
    } else {
        Json::Null
    }
}

fn numbers(values: &[f64]) -> Json {
    Json::Arr(values.iter().map(|&value| number(value)).collect())
}

impl Call {
    pub fn is_player(&self) -> bool {
        !matches!(
            self,
            Call::PitchCompensation { .. }
                | Call::Environment
                | Call::ApplyMap(_)
                | Call::HitSoundVolume(_)
                | Call::HitSoundTimes
                | Call::HitSoundBuffer
                | Call::SongVolume(_)
                | Call::MapHotReload
                | Call::HitScoreLook
                | Call::ZenWalls
        )
    }

    pub fn to_json(&self) -> Json {
        use Json::{Bool, Str};
        let (method, arguments): (&str, Vec<Json>) = match self {
            Call::SetFpv {
                x_offset,
                y_offset,
                z_offset,
                x_rotation,
                y_rotation,
                z_rotation,
                position_smoothing,
                rotation_smoothing,
                force_upright,
                fov,
                upright_tilt,
            } => (
                "set_fpv",
                vec![
                    number(*x_offset),
                    number(*y_offset),
                    number(*z_offset),
                    number(*x_rotation),
                    number(*y_rotation),
                    number(*z_rotation),
                    number(*position_smoothing),
                    number(*rotation_smoothing),
                    Bool(*force_upright),
                    number(*fov),
                    number(*upright_tilt),
                ],
            ),
            Call::SetCameraMode(mode) => ("set_camera_mode", vec![number(*mode)]),
            Call::SetFreeCamera {
                x,
                y,
                z,
                yaw,
                pitch,
                fov,
            } => (
                "set_free_camera",
                vec![
                    number(*x),
                    number(*y),
                    number(*z),
                    number(*yaw),
                    number(*pitch),
                    number(*fov),
                ],
            ),
            Call::SnapCamera => ("snap_camera", vec![]),
            Call::SetPreviewPlayer {
                fov,
                z_offset,
                x_rotation,
                height,
            } => (
                "set_preview_player",
                vec![
                    number(*fov),
                    number(*z_offset),
                    number(*x_rotation),
                    number(*height),
                ],
            ),
            Call::SetView {
                no_jumps,
                modifier_visuals,
                smoothing_ms,
                saber_offset,
                tricks,
                highlight_errors,
                highlight_perfect,
            } => (
                "set_view",
                vec![
                    Bool(*no_jumps),
                    Bool(*modifier_visuals),
                    number(*smoothing_ms),
                    number(*saber_offset),
                    Bool(*tricks),
                    Bool(*highlight_errors),
                    Bool(*highlight_perfect),
                ],
            ),
            Call::SetStartJump { kind, value } => {
                ("set_start_jump", vec![number(*kind), number(*value)])
            }
            Call::SetJump { kind, value } => ("set_jump", vec![number(*kind), number(*value)]),
            Call::SetColors(json) => ("set_colors", vec![Str(json.clone())]),
            Call::SetSwitches {
                debris,
                saber_width,
                saber_length,
                saber_rotation,
                cut_sparks,
                custom_trail_saber_colors,
                custom_trail_flip,
                custom_trail_clamp,
            } => (
                "set_switches",
                vec![
                    Bool(*debris),
                    number(*saber_width),
                    number(*saber_length),
                    number(*saber_rotation),
                    Bool(*cut_sparks),
                    Bool(*custom_trail_saber_colors),
                    Bool(*custom_trail_flip),
                    Bool(*custom_trail_clamp),
                ],
            ),
            Call::SetGameTrail { length, cover } => {
                ("set_game_trail", vec![number(*length), number(*cover)])
            }
            Call::SetTrailStyle {
                kinds,
                lengths,
                good,
                bad,
                cover,
                tip,
            } => (
                "set_trail_style",
                vec![
                    number(kinds[0]),
                    number(kinds[1]),
                    number(lengths[0]),
                    number(lengths[1]),
                    numbers(good),
                    numbers(bad),
                    number(*cover),
                    Bool(*tip),
                ],
            ),
            Call::LoadHeadsetModel => ("fetch", vec![Json::str("assets/models/quest.obj")]),
            Call::SetDebugViews {
                hitboxes,
                axes,
                headset,
                gaze,
                gaze_smoothing_ms,
            } => (
                "set_debug_views",
                vec![
                    Bool(*hitboxes),
                    Bool(*axes),
                    number(*headset),
                    Bool(*gaze),
                    number(*gaze_smoothing_ms),
                ],
            ),
            Call::SetSongView {
                grid,
                spectrogram,
                channels,
                relief,
            } => (
                "set_song_view",
                vec![
                    Bool(*grid),
                    Bool(*spectrogram),
                    Bool(*channels),
                    Bool(*relief),
                ],
            ),
            Call::SetGameOptions {
                hide_spawn_effect,
                arc_intensity,
                trail_intensity,
                smoke,
                screen_displacement,
                shockwaves,
                mirror,
                bloom,
                precise_particles,
            } => (
                "set_game_options",
                vec![
                    Bool(*hide_spawn_effect),
                    number(*arc_intensity),
                    number(*trail_intensity),
                    Bool(*smoke),
                    Bool(*screen_displacement),
                    Bool(*shockwaves),
                    number(*mirror),
                    Bool(*bloom),
                    Bool(*precise_particles),
                ],
            ),
            Call::SetAntiAliasing(level) => ("set_anti_aliasing", vec![number(*level)]),
            Call::SetEffectsFilter(preset) => ("set_effects_filter", vec![number(*preset)]),
            Call::SetEnvParts(json) => ("set_env_parts", vec![Str(json.clone())]),
            Call::SetSideView {
                index,
                enabled,
                frustum,
                far,
                pan_x,
                pan_y,
            } => (
                "set_side_view",
                vec![
                    number(*index),
                    Bool(*enabled),
                    number(*frustum),
                    number(*far),
                    number(*pan_x),
                    number(*pan_y),
                ],
            ),
            Call::SetSideViewFullscreen(index) => {
                ("set_side_view_fullscreen", vec![number(*index)])
            }
            Call::SetChroma {
                events_disabled,
                environment_disabled,
                note_colors_disabled,
            } => (
                "set_chroma",
                vec![
                    Bool(*events_disabled),
                    Bool(*environment_disabled),
                    Bool(*note_colors_disabled),
                ],
            ),
            Call::SetNoteStyle {
                scale,
                outline_width,
                gradient_speed,
                outline_glow,
                paints,
            } => (
                "set_note_style",
                vec![
                    number(*scale),
                    number(*outline_width),
                    number(*gradient_speed),
                    Bool(*outline_glow),
                    Json::Arr(paints.iter().map(|&paint| number(paint as f64)).collect()),
                ],
            ),
            Call::SetHiddenObjects(mask) => ("set_hidden_objects", vec![number(*mask)]),
            Call::PitchCompensation { enabled, threshold } => {
                ("pitch", vec![Bool(*enabled), number(*threshold)])
            }
            Call::Environment => ("environment", vec![]),
            Call::ApplyMap(on) => ("apply_map", vec![Bool(*on)]),
            Call::HitSoundVolume(level) => ("hit_sound_volume", vec![number(*level)]),
            Call::HitSoundTimes => ("hit_sound_times", vec![]),
            Call::HitSoundBuffer => ("hit_sound_buffer", vec![]),
            Call::SongVolume(level) => ("song_volume", vec![number(*level)]),
            Call::MapHotReload => ("map_hot_reload", vec![]),
            Call::HitScoreLook => ("hit_score_look", vec![]),
            Call::ZenWalls => ("zen_walls", vec![]),
        };
        Json::Arr(vec![Json::str(method), Json::Arr(arguments)])
    }
}
