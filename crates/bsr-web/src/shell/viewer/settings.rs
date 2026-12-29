//! Calls cross as [[method, [args]]]: the player's methods, `fetch` (the headset model's URL) and `apply_map`.

use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_core::query::Params;
use bsr_shell_core::settings::{Device, Settings};
use bsr_shell_play::camera::{CameraParams, CameraPreset, Cameras};
use bsr_shell_play::settings_apply::{
    colors_changed, profile_note, query_jd, Applier, Call, JumpKind,
};
use wasm_bindgen::prelude::*;

struct Done {
    calls: Vec<Call>,
    writes: Vec<&'static str>,
    notice: Option<(&'static str, &'static str)>,
}

impl Done {
    fn calls(calls: Vec<Call>) -> Done {
        Done {
            calls,
            writes: Vec::new(),
            notice: None,
        }
    }
}

#[wasm_bindgen]
pub struct ViewerSettings {
    settings: Settings,
    applier: Applier,
    cameras: Option<Cameras>,
    start: Vec<Call>,
}

#[wasm_bindgen]
impl ViewerSettings {
    /// `search`: the page's query; none for a page without the camera, the note jump and the view switches (the compositor).
    #[wasm_bindgen(constructor)]
    pub fn new(effective: &str, game_view: bool, search: Option<String>) -> ViewerSettings {
        let mut settings = Settings::new(None, Vec::new(), Device::DESKTOP);
        mirror(&mut settings, effective);
        let mut applier = Applier::new(game_view);
        let (cameras, start) = match search {
            Some(search) => {
                let params = Params::parse(&search);
                applier.query_jd = query_jd(params.get("jd"));
                let (cameras, calls) =
                    Cameras::new(&mut settings, &CameraParams::from_query(&params));
                (Some(cameras), calls)
            }
            None => (None, Vec::new()),
        };
        ViewerSettings {
            settings,
            applier,
            cameras,
            start,
        }
    }

    pub fn init(&mut self) -> String {
        let mut calls = std::mem::take(&mut self.start);
        calls.extend(self.applier.init(&self.settings));
        let writes = self
            .cameras
            .as_mut()
            .map_or_else(Vec::new, Cameras::take_changed);
        self.done(Done {
            calls,
            writes,
            notice: None,
        })
    }

    pub fn changed(&mut self, effective: &str, key: Option<String>) -> String {
        mirror(&mut self.settings, effective);
        let mut calls = self.applier.changed(&self.settings, key.as_deref());
        if let (Some(cameras), Some(key)) = (self.cameras.as_mut(), key.as_deref()) {
            calls.extend(cameras.setting_changed(&mut self.settings, key));
        }
        self.camera_done(calls, None)
    }

    pub fn new_load(&mut self, first: bool) -> String {
        let calls = self.applier.new_load(&self.settings, first);
        self.done(Done::calls(calls))
    }

    pub fn set_session(&mut self, on: bool) {
        self.applier.session = on;
    }

    pub fn set_slider(&mut self, jd: f64) {
        self.applier.slider_jd = jd;
    }

    pub fn slider_jump(&mut self, jd: f64) -> String {
        self.applier.slider_jd = jd;
        self.done(Done::calls(vec![Call::SetJump {
            kind: JumpKind::Distance.code(),
            value: jd,
        }]))
    }

    pub fn set_preview(&mut self, on: bool) -> String {
        let calls = self.applier.set_preview(&self.settings, on);
        self.done(Done::calls(calls))
    }

    pub fn environment(&mut self, pack: &str) -> String {
        let calls = self
            .applier
            .environment(&self.settings, pack)
            .into_iter()
            .collect();
        self.done(Done::calls(calls))
    }

    pub fn toggle_fullscreen(&mut self, view: Option<u32>) -> String {
        let call = self
            .applier
            .toggle_fullscreen(&self.settings, view.map(|view| view as usize));
        self.done(Done::calls(vec![call]))
    }

    pub fn fullscreen(&self) -> Option<u32> {
        self.applier.fullscreen.map(|view| view as u32)
    }

    pub fn colors(&self) -> String {
        let call = self.applier.colors(&self.settings);
        self.done(Done::calls(vec![call]))
    }

    pub fn recorded_colors(&mut self, colors: Option<String>) -> String {
        let colors = colors.map(|colors| parse_or_null(&colors));
        let calls = self
            .applier
            .recorded_colors(&self.settings, colors.as_ref());
        self.done(Done::calls(calls))
    }

    /// The replay's own environment effects preset, for environmentEffects `player`; None between replays.
    pub fn recorded_effects(&mut self, preset: Option<i32>) -> String {
        let calls = self
            .applier
            .recorded_effects(&self.settings, preset.map(f64::from));
        self.done(Done::calls(calls))
    }

    pub fn replay_player(&mut self, profile: Option<String>) -> String {
        let profile = profile.map(|profile| parse_or_null(&profile));
        let calls = self.applier.replay_player(&self.settings, profile.as_ref());
        self.done(Done::calls(calls))
    }

    pub fn profile(&self) -> String {
        Json::Arr(
            self.applier
                .profile
                .iter()
                .map(|color| color.as_deref().map_or(Json::Null, Json::str))
                .collect(),
        )
        .stringify()
    }

    pub fn set_profile_color(&mut self, index: usize, color: Option<String>) -> String {
        if let Some(slot) = self.applier.profile.get_mut(index) {
            *slot = color;
        }
        let call = self.applier.colors(&self.settings);
        self.done(Done::calls(vec![call]))
    }

    pub fn profile_applies(&self) -> bool {
        self.applier.profile_applies(&self.settings)
    }

    pub fn profile_note(&self, own: bool) -> String {
        profile_note(&self.settings, self.applier.game_view, own)
    }

    pub fn colors_changed(&self) -> bool {
        colors_changed(&self.settings, &self.applier.profile)
    }

    pub fn camera_active(&self) -> bool {
        self.cameras.as_ref().is_some_and(Cameras::active)
    }

    pub fn camera_preview(&self) -> bool {
        self.cameras.as_ref().is_some_and(Cameras::preview)
    }

    pub fn camera_set_pov(&mut self, on: bool, keep_value: bool) -> String {
        self.camera(|c, s| c.set_pov(s, on, keep_value))
    }

    pub fn camera_toggle_pov(&mut self) -> String {
        self.camera(|c, s| c.toggle_pov(s))
    }

    pub fn camera_set_preview(&mut self, on: bool) -> String {
        self.camera(|c, s| c.set_preview(s, on))
    }

    pub fn camera_preset(&mut self, name: &str) -> String {
        let Some(preset) = CameraPreset::from_name(name) else {
            return self.done(Done::calls(Vec::new()));
        };
        self.camera(|c, s| c.preset(s, preset))
    }

    pub fn camera_save(&mut self) -> String {
        self.camera(|c, s| {
            c.save(s);
            Vec::new()
        })
    }

    pub fn camera_restore(&mut self) -> String {
        self.camera(|c, s| {
            c.restore(s);
            Vec::new()
        })
    }

    pub fn camera_to_head(&mut self) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.to_head();
        }
    }

    pub fn camera_set_raw_head(&mut self, on: bool) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.set_raw_head(on);
        }
    }

    pub fn camera_pose(&self) -> Vec<f64> {
        self.cameras.as_ref().map_or_else(Vec::new, |c| {
            vec![c.position[0], c.position[1], c.position[2], c.pitch, c.yaw]
        })
    }

    pub fn camera_set_pose(&mut self, pose: &[f64]) {
        if let (Some(cameras), [x, y, z, pitch, yaw]) = (self.cameras.as_mut(), pose) {
            cameras.position = [*x, *y, *z];
            cameras.pitch = *pitch;
            cameras.yaw = *yaw;
        }
    }

    pub fn camera_fpv(&mut self) -> String {
        let call = bsr_shell_play::camera::fpv_call(&self.settings);
        self.done(Done::calls(vec![call]))
    }

    pub fn camera_query(&self) -> String {
        self.cameras
            .as_ref()
            .map_or_else(String::new, |c| c.position_query(&self.settings))
    }

    pub fn camera_key_down(
        &mut self,
        code: &str,
        key_code: u32,
        shift: bool,
        meta: bool,
        focus_free: bool,
    ) -> String {
        let mut notice = None;
        let calls = match self.cameras.as_mut() {
            Some(cameras) => {
                let (calls, said) =
                    cameras.key_down(&mut self.settings, code, key_code, shift, meta, focus_free);
                notice = said;
                calls
            }
            None => Vec::new(),
        };
        self.camera_done(calls, notice)
    }

    pub fn camera_key_up(&mut self, code: &str) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.key_up(code);
        }
    }

    pub fn camera_blur(&mut self) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.blur();
        }
    }

    pub fn camera_mouse_down(&mut self, button: u32, x: f64, y: f64) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.mouse_down(button, x, y);
        }
    }

    pub fn camera_mouse_move(&mut self, x: f64, y: f64) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.mouse_move(x, y);
        }
    }

    pub fn camera_mouse_up(&mut self) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.mouse_up();
        }
    }

    pub fn camera_touch_start(&mut self, points: &[f64]) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.touch_start(&pairs(points));
        }
    }

    pub fn camera_touch_move(&mut self, points: &[f64], width: f64, height: f64) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.touch_move(&pairs(points), (width, height));
        }
    }

    pub fn camera_touch_end(&mut self) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.touch_end();
        }
    }

    pub fn camera_update(&mut self, dt: f64) -> Option<Vec<f64>> {
        let calls = self.cameras.as_mut()?.update(&self.settings, dt);
        calls.into_iter().find_map(|call| match call {
            Call::SetFreeCamera {
                x,
                y,
                z,
                yaw,
                pitch,
                fov,
            } => Some(vec![x, y, z, yaw, pitch, fov]),
            _ => None,
        })
    }

    fn camera(&mut self, step: impl FnOnce(&mut Cameras, &mut Settings) -> Vec<Call>) -> String {
        let calls = match self.cameras.as_mut() {
            Some(cameras) => step(cameras, &mut self.settings),
            None => Vec::new(),
        };
        self.camera_done(calls, None)
    }

    fn camera_done(
        &mut self,
        calls: Vec<Call>,
        notice: Option<(&'static str, &'static str)>,
    ) -> String {
        let writes = self
            .cameras
            .as_mut()
            .map_or_else(Vec::new, Cameras::take_changed);
        self.done(Done {
            calls,
            writes,
            notice,
        })
    }

    /// {calls: [[method, [args]]], writes: {key: value}, notice: [text, icon] | null}.
    fn done(&self, done: Done) -> String {
        let headless = self.cameras.is_none();
        let calls = done
            .calls
            .iter()
            .filter(|call| {
                call.is_player() || matches!(call, Call::LoadHeadsetModel | Call::ApplyMap(_))
            })
            .filter(|call| {
                !headless
                    || !matches!(
                        call,
                        Call::SetFpv { .. }
                            | Call::SetView { .. }
                            | Call::SetStartJump { .. }
                            | Call::SetJump { .. }
                    )
            })
            .map(Call::to_json)
            .collect();
        let mut writes = Vec::new();
        for key in done.writes {
            if !writes.iter().any(|(k, _): &(String, Json)| k == key) {
                writes.push((
                    key.to_owned(),
                    self.settings.get(key).cloned().unwrap_or(Json::Null),
                ));
            }
        }
        let notice = done.notice.map_or(Json::Null, |(text, icon)| {
            Json::Arr(vec![Json::str(text), Json::str(icon)])
        });
        Json::Obj(vec![
            ("calls".into(), Json::Arr(calls)),
            ("writes".into(), Json::Obj(writes)),
            ("notice".into(), notice),
        ])
        .stringify()
    }
}

fn mirror(settings: &mut Settings, effective: &str) {
    if let Json::Obj(values) = parse_or_null(effective) {
        settings.page = values;
        settings.compose();
    }
}

fn pairs(points: &[f64]) -> Vec<(f64, f64)> {
    points
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[x, y]| (x, y))
        .collect()
}
