//! site/src/app/viewer.ts's rules: bsr-shell-play's settings_apply (the settings as the player's calls: the view and the
//! note jump, the colors, the switches, the environment's parts, the side views, the note style) and camera (the free
//! camera and first person), over a copy of the page's effective settings (site/src/app/settings.js keeps them).
//! Calls cross as [[method, [args]]]: the player's methods, `fetch` (the headset model's URL) and `apply_map`.

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::query::Params;
use bsr_shell_core::settings::Settings;
use bsr_shell_play::camera::{CameraParams, CameraPreset, Cameras};
use bsr_shell_play::environment::environment_label;
use bsr_shell_play::settings_apply::{
    brighten, colors_changed, colors_reset_values, gradient_css_stops, gradient_name,
    has_profile_role, parse_stops, preset_of, profile_note, profile_unset_shows, query_jd, Applier,
    Call, JumpKind, GRADIENT_PRESETS, MAX_GRADIENT_STOPS, MIN_GRADIENT_STOPS, PROFILE_KEYS,
    SCHEME_KEYS, SIDE_VIEWS,
};
use wasm_bindgen::prelude::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn texts(items: impl IntoIterator<Item = String>) -> Json {
    Json::Arr(items.into_iter().map(Json::Str).collect())
}

/// What a step did: the calls to make, the settings the camera wrote and the camera's notice ([text, icon]).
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
    /// `effective`: the page's settings (JSON); `game_view`: the game's view (no profile colors); `search`: the page's
    /// query (the camera's ?forceFpv, ?rawHead, ?cpx.., the first replay's ?jd), none for a page without the camera,
    /// the note jump and the view switches (the compositor's).
    #[wasm_bindgen(constructor)]
    pub fn new(effective: &str, game_view: bool, search: Option<String>) -> ViewerSettings {
        let mut settings = Settings::new(None, Vec::new(), true);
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

    /// The start's calls and the settings the camera wrote.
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

    /// A setting changed (`key` none: any of them); `effective`: the page's settings now.
    pub fn changed(&mut self, effective: &str, key: Option<String>) -> String {
        mirror(&mut self.settings, effective);
        let mut calls = self.applier.changed(&self.settings, key.as_deref());
        if let (Some(cameras), Some(key)) = (self.cameras.as_mut(), key.as_deref()) {
            calls.extend(cameras.setting_changed(&mut self.settings, key));
        }
        self.camera_done(calls, None)
    }

    // ---- loads

    /// A load starts (`first`: the page's first, which takes ?jd): its note jump.
    pub fn new_load(&mut self, first: bool) -> String {
        let calls = self.applier.new_load(&self.settings, first);
        self.done(Done::calls(calls))
    }

    /// The load's session started (its jump can change) or ended.
    pub fn set_session(&mut self, on: bool) {
        self.applier.session = on;
    }

    /// The JD slider shows `jd` (the Distance jump's).
    pub fn set_slider(&mut self, jd: f64) {
        self.applier.slider_jd = jd;
    }

    /// The JD slider moved: the jump at that distance.
    pub fn slider_jump(&mut self, jd: f64) -> String {
        self.applier.slider_jd = jd;
        self.done(Done::calls(vec![Call::SetJump {
            kind: JumpKind::Distance.code(),
            value: jd,
        }]))
    }

    /// A map preview plays (its misses and cuts are synthetic: no highlights).
    pub fn set_preview(&mut self, on: bool) -> String {
        let calls = self.applier.set_preview(&self.settings, on);
        self.done(Done::calls(calls))
    }

    /// An environment pack was loaded (hidePlatform names its part).
    pub fn environment(&mut self, pack: &str) -> String {
        let calls = self
            .applier
            .environment(&self.settings, pack)
            .into_iter()
            .collect();
        self.done(Done::calls(calls))
    }

    /// A side view (Back, Right, Top; none: Main) fills the canvas, or gives it back.
    pub fn toggle_fullscreen(&mut self, view: Option<u32>) -> String {
        let call = self
            .applier
            .toggle_fullscreen(&self.settings, view.map(|view| view as usize));
        self.done(Done::calls(vec![call]))
    }

    /// The side view filling the canvas (Back 0, Right 1, Top 2), none: Main.
    pub fn fullscreen(&self) -> Option<u32> {
        self.applier.fullscreen.map(|view| view as u32)
    }

    // ---- colors

    /// The colors applied again.
    pub fn colors(&self) -> String {
        let call = self.applier.colors(&self.settings);
        self.done(Done::calls(vec![call]))
    }

    /// The replay header's colors (JSON {saberA: {r, g, b}, ...}; none: no replay).
    pub fn recorded_colors(&mut self, colors: Option<String>) -> String {
        let colors = colors.map(|colors| parse(&colors));
        let calls = self
            .applier
            .recorded_colors(&self.settings, colors.as_ref());
        self.done(Done::calls(calls))
    }

    /// The replay player's profileSettings (JSON; none: no player).
    pub fn replay_player(&mut self, profile: Option<String>) -> String {
        let profile = profile.map(|profile| parse(&profile));
        let calls = self.applier.replay_player(&self.settings, profile.as_ref());
        self.done(Done::calls(calls))
    }

    /// The profile colors by PROFILE_KEYS (JSON, null: not set).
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

    /// A profile color edited (none: not set).
    pub fn set_profile_color(&mut self, index: usize, color: Option<String>) -> String {
        if let Some(slot) = self.applier.profile.get_mut(index) {
            *slot = color;
        }
        let call = self.applier.colors(&self.settings);
        self.done(Done::calls(vec![call]))
    }

    /// The profile colors apply ("Apply player's settings", not in the game's view).
    pub fn profile_applies(&self) -> bool {
        self.applier.profile_applies(&self.settings)
    }

    /// The Colors tab's note under the profile colors (`own`: the viewer's own replay).
    pub fn profile_note(&self, own: bool) -> String {
        profile_note(&self.settings, self.applier.game_view, own)
    }

    /// Any color differs from its default (Reset colors shows).
    pub fn colors_changed(&self) -> bool {
        colors_changed(&self.settings, &self.applier.profile)
    }

    // ---- the camera

    pub fn camera_active(&self) -> bool {
        self.cameras.as_ref().is_some_and(Cameras::active)
    }

    pub fn camera_preview(&self) -> bool {
        self.cameras.as_ref().is_some_and(Cameras::preview)
    }

    /// First person on or off; the replays' choice is saved unless `keep_value`.
    pub fn camera_set_pov(&mut self, on: bool, keep_value: bool) -> String {
        self.camera(|c, s| c.set_pov(s, on, keep_value))
    }

    pub fn camera_toggle_pov(&mut self) -> String {
        self.camera(|c, s| c.toggle_pov(s))
    }

    /// A map preview's camera ("Player") or the replays'.
    pub fn camera_set_preview(&mut self, on: bool) -> String {
        self.camera(|c, s| c.set_preview(s, on))
    }

    /// "left", "center" or "right".
    pub fn camera_preset(&mut self, name: &str) -> String {
        let Some(preset) = CameraPreset::from_name(name) else {
            return self.done(Done::calls(Vec::new()));
        };
        self.camera(|c, s| c.preset(s, preset))
    }

    /// The free camera saved as the setting camera.
    pub fn camera_save(&mut self) -> String {
        self.camera(|c, s| {
            c.save(s);
            Vec::new()
        })
    }

    /// The free camera back to the saved one.
    pub fn camera_restore(&mut self) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.restore_from_settings(&self.settings);
        }
    }

    /// The free camera at the stand-in player's head, looking down the track.
    pub fn camera_to_head(&mut self) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.to_head();
        }
    }

    /// The recorded head pose as it is (no offset, smoothing or fov change).
    pub fn camera_set_raw_head(&mut self, on: bool) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.set_raw_head(on);
        }
    }

    /// The free camera's pose [x, y, z, pitch, yaw] (three.js space).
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

    /// The first person view's settings applied again.
    pub fn camera_fpv(&mut self) -> String {
        let call = bsr_shell_play::camera::fpv_call(&self.settings);
        self.done(Done::calls(vec![call]))
    }

    /// The pose as the cpx.. query.
    pub fn camera_query(&self) -> String {
        self.cameras
            .as_ref()
            .map_or_else(String::new, Cameras::position_query)
    }

    /// A key went down (`focus_free`: nothing else has the focus): Shift+F, Q, R, E and the movement keys.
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

    /// `points`: [x, y] per touch (page px).
    pub fn camera_touch_start(&mut self, points: &[f64]) {
        if let Some(cameras) = self.cameras.as_mut() {
            cameras.touch_start(&pairs(points));
        }
    }

    /// `width`, `height`: the canvas's CSS size.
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

    /// Per frame before Player.frame: the free camera moved `dt` s on; its set_free_camera arguments while it shows.
    pub fn camera_update(&mut self, dt: f64) -> Option<Vec<f64>> {
        let calls = self.cameras.as_mut()?.update(dt);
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

    /// {calls: [[method, [args]]], writes: {key: value}, notice: [text, icon] | null}. A page without the camera
    /// applies no first person, view or note jump settings.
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

/// The page's effective settings over the defaults.
fn mirror(settings: &mut Settings, effective: &str) {
    if let Json::Obj(values) = parse(effective) {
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

/// The Environment setting's "map" option and its row's title for the scene loaded (none before a map): {option,
/// title}.
#[wasm_bindgen]
pub fn environment_names(scene: Option<String>) -> String {
    let label = environment_label(scene.as_deref().filter(|scene| !scene.is_empty()));
    Json::Obj(vec![
        ("option".into(), Json::Str(label.option)),
        ("title".into(), Json::Str(label.title)),
    ])
    .stringify()
}

/// The side views' names (Back, Right, Top) as the settings orthographic<Name>... and the fullscreen buttons name them.
#[wasm_bindgen]
pub fn side_views() -> String {
    texts(SIDE_VIEWS.iter().map(|view| (*view).to_owned())).stringify()
}

// ---- the Colors tab

/// The profile colors' keys (the inputs' ids and the PATCH /user parameters).
#[wasm_bindgen]
pub fn profile_keys() -> String {
    texts(PROFILE_KEYS.iter().map(|key| (*key).to_owned())).stringify()
}

/// The color a profile key shows while not set.
#[wasm_bindgen]
pub fn profile_unset_color(index: usize) -> String {
    profile_unset_shows(index).to_owned()
}

/// Whether a BeatLeader role shows profile colors.
#[wasm_bindgen]
pub fn profile_role(role: &str) -> bool {
    has_profile_role(role)
}

/// The scheme editor's keys.
#[wasm_bindgen]
pub fn scheme_keys() -> String {
    texts(SCHEME_KEYS.iter().map(|key| (*key).to_owned())).stringify()
}

/// Reset colors' values: {key: value}.
#[wasm_bindgen]
pub fn colors_reset() -> String {
    Json::Obj(
        colors_reset_values()
            .into_iter()
            .map(|(key, value)| (key.to_owned(), Json::str(value)))
            .collect(),
    )
    .stringify()
}

/// The JS player's "bright" variant of a color (kept for export / import).
#[wasm_bindgen]
pub fn bright_color(hex: &str) -> String {
    brighten(hex)
}

// ---- the Notes tab's gradients

/// The gradient presets: [[id, name, stops]].
#[wasm_bindgen]
pub fn gradient_presets() -> String {
    Json::Arr(
        GRADIENT_PRESETS
            .iter()
            .map(|(id, name, stops)| {
                Json::Arr(vec![Json::str(id), Json::str(name), Json::str(stops)])
            })
            .collect(),
    )
    .stringify()
}

/// [fewest, most] stops of a gradient.
#[wasm_bindgen]
pub fn gradient_stop_limits() -> Vec<u32> {
    vec![MIN_GRADIENT_STOPS as u32, MAX_GRADIENT_STOPS as u32]
}

/// A gradient setting's stops ('#rrggbb,...'; too few: the rainbow's) as a JSON array.
#[wasm_bindgen]
pub fn gradient_stops(text: Option<String>) -> String {
    texts(parse_stops(text.map(Json::Str).as_ref())).stringify()
}

/// The preset (its id) the stops are, else "custom"; `stops`: a JSON array.
#[wasm_bindgen]
pub fn gradient_preset(stops: &str) -> String {
    preset_of(&stop_list(stops)).to_owned()
}

/// A gradient setting's preset name, else "Custom".
#[wasm_bindgen]
pub fn gradient_label(text: Option<String>) -> String {
    gradient_name(text.map(Json::Str).as_ref()).to_owned()
}

/// The stops as a cyclic CSS gradient (the last runs back into the first, as drawn).
#[wasm_bindgen]
pub fn gradient_css(stops: &str) -> String {
    let parts: Vec<String> = gradient_css_stops(&stop_list(stops))
        .into_iter()
        .map(|(color, percent)| format!("{color} {percent}%"))
        .collect();
    format!("linear-gradient(90deg, {})", parts.join(", "))
}

fn stop_list(stops: &str) -> Vec<String> {
    parse(stops)
        .as_array()
        .map(|stops| stops.iter().map(Json::to_js_string).collect())
        .unwrap_or_default()
}
