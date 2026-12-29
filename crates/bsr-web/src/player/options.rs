use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::js_error;

#[wasm_bindgen]
impl Player {
    /// True fixes the game's per-run and per-frame randoms, so one URL draws the same frame twice.
    pub fn set_comparison(&mut self, on: bool) {
        self.core.set_comparison(on)
    }

    /// BeatLeader pauses the song at a pcref capture: the frame crossing the held time reads zero samples, then `frozen`
    /// frames run at timeScale 0 before the shot.
    pub fn set_capture_freeze(&mut self, frozen: Option<u32>) {
        self.core.set_capture_freeze(frozen)
    }

    pub fn set_draw_bundles(&mut self, on: bool) {
        self.core.set_draw_bundles(on)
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
        self.core.set_view(
            no_jumps,
            modifier_visuals,
            smoothing_ms,
            saber_offset,
            tricks,
            highlight_errors,
            highlight_perfect,
        )
    }

    /// The map editor's selection: per object [kind (0 note, 1 bomb, 2 chain, 3 wall, 4 arc), beat, x, y, color or
    /// wall width, arc tail beat].
    pub fn set_editor_marks(&mut self, items: &[f32]) {
        self.core.set_editor_marks(items)
    }

    /// JSON {saberA, saberB, light0, light1, back0, back1, walls, bombs} of `#rrggbb`, or null for the map's.
    pub fn set_colors(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_colors(json).map_err(js_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_switches(
        &mut self,
        debris: bool,
        saber_width: f32,
        saber_length: f32,
        saber_rotation: f32,
        cut_sparks: bool,
        custom_trail_saber_colors: bool,
        custom_trail_flip: bool,
        custom_trail_clamp: bool,
    ) {
        self.core.set_switches(bsr_player::Switches {
            debris,
            saber_width,
            saber_length,
            saber_rotation,
            cut_sparks,
            custom_trail_saber_colors,
            custom_trail_flip,
            custom_trail_clamp,
        })
    }

    /// `paints`: per category (miss, bad cut, 115) its outline, arrow / dot and tint paint as [stop count (0 = off),
    /// 8 x rgb (C# gamma)].
    pub fn set_note_style(
        &mut self,
        scale: f32,
        outline_width: f32,
        gradient_speed: f32,
        outline_glow: bool,
        paints: &[f32],
    ) {
        self.core
            .set_note_style(scale, outline_width, gradient_speed, outline_glow, paints)
    }

    /// `length`: frames at 60 FPS (24 = the game's 0.4 s); `cover`: the part of the blade from the tip (1 = the game's).
    pub fn set_game_trail(&mut self, length: f32, cover: f32) {
        self.core.set_game_trail(length, cover)
    }

    /// `arc_intensity`: None 0, Low 0.5, Standard 1, High 1.5; `mirror`: 0 Off, 1 Medium, 2 High; `bloom` false:
    /// NoPostProcessMainEffectSO; `precise_particles` false: the fast particle noise.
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
        self.core.set_game_options(
            hide_spawn_effect,
            arc_intensity,
            trail_intensity,
            smoke,
            screen_displacement,
            shockwaves,
            mirror,
            bloom,
            precise_particles,
        )
    }

    pub fn set_environment_only(&mut self, on: bool) {
        self.core.set_environment_only(on)
    }

    /// QualitySettings.antiAliasing: 0 or 4.
    pub fn set_anti_aliasing(&mut self, level: u32) {
        self.core.set_anti_aliasing(level)
    }

    /// 0 All effects, 1 Strobe filter, 2 No effects.
    pub fn set_effects_filter(&mut self, preset: u32) {
        self.core.set_effects_filter(preset)
    }

    pub fn set_chroma(
        &mut self,
        events_disabled: bool,
        environment_disabled: bool,
        note_colors_disabled: bool,
    ) {
        self.core
            .set_chroma(events_disabled, environment_disabled, note_colors_disabled)
    }

    /// JSON {"<pack name>": [part keys]}.
    pub fn set_env_parts(&mut self, hidden: &str) {
        self.core.set_env_parts(hidden)
    }

    /// JSON [{key, name, group: "lights" | "objects" | "atmosphere", count}].
    pub fn env_parts(&self) -> String {
        self.core.env_parts()
    }

    /// `index`: 0 Back, 1 Right, 2 Top; the pan in metres along the view's right and up.
    pub fn set_side_view(
        &mut self,
        index: u32,
        enabled: bool,
        frustum: f32,
        far: f32,
        pan_x: f32,
        pan_y: f32,
    ) {
        self.core
            .set_side_view(index, enabled, frustum, far, pan_x, pan_y)
    }

    /// 0 Back, 1 Right, 2 Top, -1 the main view.
    pub fn set_side_view_fullscreen(&mut self, index: i32) {
        self.core.set_side_view_fullscreen(index)
    }

    pub fn set_side_view_scale(&mut self, index: u32, scale: f32) {
        self.core.set_side_view_scale(index, scale)
    }

    /// Per hand `kind`: 0 bright, 1 dim, 2 time dependence, 3 slim, 4 none, and `length` in frames;
    /// `good` / `bad`: rgb 0..1.
    #[allow(clippy::too_many_arguments)]
    pub fn set_trail_style(
        &mut self,
        left_kind: u32,
        right_kind: u32,
        left_length: f32,
        right_length: f32,
        good: &[f32],
        bad: &[f32],
        cover: f32,
        tip: bool,
    ) {
        self.core.set_trail_style(
            [left_kind, right_kind].map(bsr_player::HandTrail::from_code),
            [left_length, right_length],
            good,
            bad,
            cover,
            tip,
        )
    }

    pub fn set_debug_views(
        &mut self,
        hitboxes: bool,
        axes: bool,
        headset: f32,
        gaze: bool,
        gaze_smoothing_ms: f32,
    ) {
        self.core
            .set_debug_views(hitboxes, axes, headset, gaze, gaze_smoothing_ms)
    }

    pub fn set_headset_model(&mut self, obj: &str) {
        self.core.set_headset_model(obj)
    }

    /// Bits: 1 notes, 2 bombs, 4 chains, 8 arcs, 16 walls in the grid, 32 sabers, 64 the headset, 128 decorative walls.
    pub fn set_hidden_objects(&mut self, hidden: u32) {
        self.core.set_hidden_objects(hidden)
    }

    pub fn hidden_objects(&self) -> u32 {
        self.core.hidden_objects()
    }
}
