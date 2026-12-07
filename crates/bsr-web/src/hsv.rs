//! web/hsv-config.js's HitScoreVisualizer configs: bsr-shell-hud's hsv module. A loaded config stays here as an
//! [`HsvConfig`] beside the page's model of it; other values cross as JSON text (a lone surrogate in a text comes back as
//! U+FFFD).

use std::cell::Cell;

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_hud::hit_scores::HitKind;
use bsr_shell_hud::hsv::{
    self, Config, ConfigState, Details, Display, Gameplay, Judgment, Loaded, Segment,
};
use bsr_shell_hud::hsvedit;
use wasm_bindgen::prelude::*;

/// [`HsvConfig::judge`]'s `gameplay` indexes.
const GAMEPLAYS: [Gameplay; 4] = [
    Gameplay::Normal,
    Gameplay::ChainHead,
    Gameplay::ChainLink,
    Gameplay::Bomb,
];

fn object<const N: usize>(entries: [(&str, Json); N]) -> Object {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn text_json(text: &Option<String>) -> Json {
    text.as_deref().map_or(Json::Null, Json::str)
}

fn numbers_json(numbers: &[f64]) -> Json {
    Json::Arr(numbers.iter().copied().map(Json::Num).collect())
}

fn list_json<T>(list: &Option<Vec<T>>, item_json: impl Fn(&T) -> Json) -> Json {
    list.as_ref().map_or(Json::Null, |items| {
        Json::Arr(items.iter().map(item_json).collect())
    })
}

fn judgment_json(judgment: &Judgment) -> Json {
    Json::Obj(object([
        ("threshold", Json::Num(judgment.threshold)),
        ("text", text_json(&judgment.text)),
        ("color", numbers_json(&judgment.color)),
        ("fade", Json::Bool(judgment.fade)),
    ]))
}

fn segment_json(segment: &Segment) -> Json {
    Json::Obj(object([
        ("threshold", Json::Num(segment.threshold)),
        ("text", text_json(&segment.text)),
    ]))
}

fn display_json(display: &Display) -> Json {
    let mut entries = object([
        ("text", text_json(&display.text)),
        ("color", numbers_json(&display.color)),
    ]);
    if let Some(kind) = display.kind {
        entries.push(("type".to_owned(), Json::str(kind.as_str())));
    }
    Json::Obj(entries)
}

/// The page's model: readConfig's object.
fn model_json(config: &Config) -> Json {
    let vector = |vector: Option<[f64; 3]>| vector.map_or(Json::Null, |v| numbers_json(&v));
    Json::Obj(object([
        ("majorVersion", Json::Num(config.major)),
        ("minorVersion", Json::Num(config.minor)),
        ("patchVersion", Json::Num(config.patch)),
        ("displayMode", Json::str(config.display_mode.as_str())),
        ("useFixedPos", Json::Bool(config.use_fixed_pos)),
        ("fixedPosX", Json::Num(config.fixed_pos[0])),
        ("fixedPosY", Json::Num(config.fixed_pos[1])),
        ("fixedPosZ", Json::Num(config.fixed_pos[2])),
        ("fixedPosition", vector(config.fixed_position)),
        (
            "targetPositionOffset",
            vector(config.target_position_offset),
        ),
        (
            "doIntermediateUpdates",
            Json::Bool(config.do_intermediate_updates),
        ),
        (
            "assumeMaxPostSwing",
            Json::Bool(config.assume_max_post_swing),
        ),
        ("judgments", list_json(&config.judgments, judgment_json)),
        (
            "chainHeadJudgments",
            list_json(&config.chain_head_judgments, judgment_json),
        ),
        (
            "chainLinkDisplay",
            config
                .chain_link_display
                .as_ref()
                .map_or(Json::Null, display_json),
        ),
        (
            "beforeCutAngleJudgments",
            list_json(&config.before_cut_angle_judgments, segment_json),
        ),
        (
            "accuracyJudgments",
            list_json(&config.accuracy_judgments, segment_json),
        ),
        (
            "afterCutAngleJudgments",
            list_json(&config.after_cut_angle_judgments, segment_json),
        ),
        (
            "timeDependenceDecimalPrecision",
            Json::Num(config.time_dependence_decimal_precision),
        ),
        (
            "timeDependenceDecimalOffset",
            Json::Num(config.time_dependence_decimal_offset),
        ),
        (
            "timeDependenceJudgments",
            list_json(&config.time_dependence_judgments, segment_json),
        ),
        (
            "randomizeBadCutDisplays",
            Json::Bool(config.randomize_bad_cut_displays),
        ),
        (
            "badCutDisplays",
            list_json(&config.bad_cut_displays, display_json),
        ),
        (
            "randomizeMissDisplays",
            Json::Bool(config.randomize_miss_displays),
        ),
        (
            "missDisplays",
            list_json(&config.miss_displays, display_json),
        ),
    ]))
}

/// A value the page sent: JSON where the values JSON lacks are the texts "\u{0}undefined" (read as null, a property
/// kept), "\u{0}NaN", "\u{0}Infinity", "\u{0}-Infinity" and "\u{0}-0".
fn page_value(text: &str) -> Json {
    fn revive(value: &mut Json) {
        match value {
            Json::Str(text) => {
                *value = match text.strip_prefix('\u{0}') {
                    Some("undefined") => Json::Null,
                    Some("NaN") => Json::Num(f64::NAN),
                    Some("Infinity") => Json::Num(f64::INFINITY),
                    Some("-Infinity") => Json::Num(f64::NEG_INFINITY),
                    Some("-0") => Json::Num(-0.0),
                    _ => return,
                };
            }
            Json::Arr(items) => items.iter_mut().for_each(revive),
            Json::Obj(entries) => entries.iter_mut().for_each(|(_, item)| revive(item)),
            _ => {}
        }
    }
    let mut value = json::parse(text).unwrap_or(Json::Null);
    revive(&mut value);
    value
}

/// JSON text JSON.parse reads back to the same numbers: an infinite color channel (an overflowing number in the config)
/// as 1e999, -0 as -0.
fn page_json(value: &Json) -> String {
    fn write(out: &mut String, value: &Json) {
        match value {
            Json::Num(n) if n.is_infinite() => {
                out.push_str(if *n > 0.0 { "1e999" } else { "-1e999" })
            }
            Json::Num(n) if *n == 0.0 && n.is_sign_negative() => out.push_str("-0"),
            Json::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(out, item);
                }
                out.push(']');
            }
            Json::Obj(entries) => {
                out.push('{');
                for (i, (key, item)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Json::str(key).stringify());
                    out.push(':');
                    write(out, item);
                }
                out.push('}');
            }
            other => out.push_str(&other.stringify()),
        }
    }
    let mut out = String::new();
    write(&mut out, value);
    out
}

/// A config the page loaded: it judges cuts and picks the miss / bad-cut displays.
#[wasm_bindgen]
pub struct HsvConfig {
    config: Config,
    judged_color: Cell<[f64; 4]>,
}

impl HsvConfig {
    pub(crate) fn new(config: Config) -> HsvConfig {
        HsvConfig {
            config,
            judged_color: Cell::new([0.0; 4]),
        }
    }

    pub(crate) fn config(&self) -> &Config {
        &self.config
    }
}

#[wasm_bindgen]
impl HsvConfig {
    /// The page's model of the config (readConfig's object), JSON.
    pub fn model(&self) -> String {
        page_json(&model_json(&self.config))
    }

    /// HSV's JSON of the config (ConfigLoader.SaveConfig).
    pub fn write(&self) -> String {
        page_json(&hsv::write_config(&self.config))
    }

    /// ScoreJudgment.Judge's text; its color then in [`HsvConfig::judged_color`]. `gameplay`: an index into
    /// ["normal", "chainHead", "chainLink", "bomb"], any other is none of them.
    #[allow(clippy::too_many_arguments)]
    pub fn judge(
        &self,
        gameplay: i32,
        before: f64,
        center: f64,
        after: f64,
        total: f64,
        max: f64,
        cut_normal_x: f64,
        cut_normal_y: f64,
        cut_normal_z: f64,
        note_x: f64,
        note_y: f64,
        note_z: f64,
        cut_point_x: f64,
        cut_point_y: f64,
        cut_point_z: f64,
    ) -> String {
        let details = Details {
            gameplay: usize::try_from(gameplay)
                .ok()
                .and_then(|index| GAMEPLAYS.get(index))
                .copied(),
            before,
            center,
            after,
            total,
            max,
            cut_normal: [cut_normal_x, cut_normal_y, cut_normal_z],
            note_position: [note_x, note_y, note_z],
            cut_point: [cut_point_x, cut_point_y, cut_point_z],
        };
        let (text, color) = hsv::judge(&self.config, &details);
        self.judged_color.set(color);
        text
    }

    /// A channel (0..4) of the last [`HsvConfig::judge`]'s color: a number each, no array to allocate.
    pub fn judged_color(&self, channel: usize) -> f64 {
        self.judged_color
            .get()
            .get(channel)
            .copied()
            .unwrap_or(f64::NAN)
    }

    /// The display of a miss or a bad cut (`kind` "miss", "bomb", any other a bad cut): its index in the config's miss
    /// displays for a miss, else in its bad-cut displays; none: the game's own sprite.
    pub fn pick_display(
        &self,
        kind: &str,
        saber_type_ok: bool,
        ordinal: f64,
        random: f64,
    ) -> Option<u32> {
        let kind = kind.parse().unwrap_or(HitKind::Bad);
        let picked = hsv::pick_display(&self.config, kind, saber_type_ok, ordinal, random)?;
        let list = if kind == HitKind::Miss {
            &self.config.miss_displays
        } else {
            &self.config.bad_cut_displays
        };
        let index = list
            .iter()
            .flatten()
            .position(|display| std::ptr::eq(display, picked))?;
        u32::try_from(index).ok()
    }
}

/// loadConfig's answer: JSON `{config: null, state, error, warnings, migrated, from, usable}` in the page's shape (no
/// `from` when the config could not be read), and the config.
#[wasm_bindgen]
pub struct HsvLoaded {
    answer: String,
    config: Option<HsvConfig>,
}

#[wasm_bindgen]
impl HsvLoaded {
    pub fn answer(&self) -> String {
        self.answer.clone()
    }

    /// The config, once.
    pub fn take_config(&mut self) -> Option<HsvConfig> {
        self.config.take()
    }
}

fn answer_json(loaded: &Loaded) -> Json {
    let texts = |texts: &[String]| Json::Arr(texts.iter().map(|text| Json::str(text)).collect());
    let mut entries = object([
        ("config", Json::Null),
        ("state", Json::str(loaded.state.as_str())),
        ("error", text_json(&loaded.error)),
        ("warnings", texts(&loaded.warnings)),
        ("migrated", Json::Bool(loaded.migrated)),
    ]);
    if loaded.error.is_none() {
        entries.push(("from".to_owned(), text_json(&loaded.from)));
    }
    entries.push(("usable".to_owned(), Json::Bool(loaded.usable)));
    Json::Obj(entries)
}

/// loadConfig on a value ([`page_value`]); the page parses a config's text itself, after [`hsv_lenient_json`].
#[wasm_bindgen]
pub fn hsv_load(value: &str) -> HsvLoaded {
    let loaded = hsv::load_document(&page_value(value));
    HsvLoaded {
        answer: answer_json(&loaded).stringify(),
        config: loaded.config.map(HsvConfig::new),
    }
}

/// A config's text without Newtonsoft's leniencies (comments, trailing commas), for JSON.parse.
#[wasm_bindgen]
pub fn hsv_lenient_json(text: &str) -> String {
    hsv::lenient_json(text)
}

/// A built-in look's JSON as the Hit scores tab shows it ("master", "hsv-default", "hsv-vanilla"); none for "game".
#[wasm_bindgen]
pub fn hsv_builtin_json(id: &str) -> Option<String> {
    hsvedit::builtin_json(id).map(|json| json.stringify())
}

/// A built-in look's config, loaded from its JSON.
#[wasm_bindgen]
pub fn hsv_builtin_config(id: &str) -> Option<HsvConfig> {
    let json = hsvedit::builtin_json(id)?;
    hsv::load_document(&json).config.map(HsvConfig::new)
}

/// ColorArrayConverter.ReadJson on a value ([`page_value`]).
#[wasm_bindgen]
pub fn hsv_read_color(value: &str) -> Vec<f64> {
    hsv::read_color(Some(&page_value(value))).to_vec()
}

/// stateDescription; `version`: the config's [major, minor, patch], none without a config.
#[wasm_bindgen]
pub fn hsv_state_description(state: &str, version: Option<Vec<f64>>) -> String {
    let state = state.parse().unwrap_or(ConfigState::Broken);
    let version = version.and_then(|version| <[f64; 3]>::try_from(version).ok());
    hsv::version_state_description(state, version)
}
