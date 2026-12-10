use bsr_shell_core::json::{object, Json, Object};

use crate::link::PresetEntry;
use crate::tables::{
    category_of_root, list_index, list_of, SetupList, CATEGORIES, EFFECTS, EFFECT_COUNT, LISTS,
    LIST_COUNT, MAX_GROUPS, NOTES_COLOR, TWEAKS, TWEAK_MAX,
};
use crate::values::{
    bool_or, clamped, enum_value, field, group_id_of, id_of, is_integer, is_local, is_object,
    number_or, strict_id,
};

pub const VERSION: f64 = 1.0;

fn changed(now: Object, identity: Object) -> Object {
    now.into_iter()
        .zip(identity)
        .filter(|((_, value), (_, identity_value))| value != identity_value)
        .map(|(entry, _)| entry)
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorSettings {
    /// [`crate::COLOR_TYPES`] index.
    pub kind: u8,
    pub hue: f64,
    pub saturation: f64,
    pub value: f64,
    pub hue_shift_per_second: f64,
    pub fake_glow_multiplier: f64,
    /// [`crate::COLOR_SOURCES`] index.
    pub color_source: u8,
}

impl ColorSettings {
    pub const IDENTITY: ColorSettings = ColorSettings {
        kind: 0,
        hue: 0.0,
        saturation: 1.0,
        value: 1.0,
        hue_shift_per_second: 0.0,
        fake_glow_multiplier: 1.0,
        color_source: 0,
    };

    pub fn normalize(settings: Option<&Json>) -> ColorSettings {
        let settings = settings.filter(|settings| is_object(settings));
        ColorSettings {
            kind: enum_value(field(settings, "type")),
            hue: clamped(field(settings, "hue"), -1.0, 1.0, 0.0),
            saturation: clamped(field(settings, "saturation"), 0.0, 10.0, 1.0),
            value: clamped(field(settings, "value"), 0.0, 10.0, 1.0),
            hue_shift_per_second: clamped(field(settings, "hueShiftPerSecond"), -10.0, 10.0, 0.0),
            fake_glow_multiplier: clamped(field(settings, "fakeGlowMultiplier"), 0.0, 10.0, 1.0),
            color_source: enum_value(field(settings, "colorSource")),
        }
    }

    fn entries(&self) -> Object {
        object([
            ("type", Json::Num(f64::from(self.kind))),
            ("hue", Json::Num(self.hue)),
            ("saturation", Json::Num(self.saturation)),
            ("value", Json::Num(self.value)),
            ("hueShiftPerSecond", Json::Num(self.hue_shift_per_second)),
            ("fakeGlowMultiplier", Json::Num(self.fake_glow_multiplier)),
            ("colorSource", Json::Num(f64::from(self.color_source))),
        ])
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.entries())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tweaks(pub [f64; 7]);

impl Tweaks {
    pub const IDENTITY: Tweaks = Tweaks([1.0; 7]);

    pub fn normalize(tweaks: Option<&Json>) -> Tweaks {
        let tweaks = tweaks.filter(|tweaks| is_object(tweaks));
        Tweaks(TWEAKS.map(|(key, _)| clamped(field(tweaks, key), 0.0, TWEAK_MAX, 1.0)))
    }

    fn entries(&self) -> Object {
        TWEAKS
            .iter()
            .zip(self.0)
            .map(|((key, _), value)| ((*key).to_owned(), Json::Num(value)))
            .collect()
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.entries())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Visibility {
    /// 0 Simple, 1 Advanced.
    pub mode: u8,
    pub hmd: bool,
    pub desktop: bool,
    pub reflections: bool,
    /// None: the mod's default (Saber).
    pub layer_override: Option<u8>,
    pub in_game: bool,
    pub in_menu: bool,
    pub in_vr: bool,
    pub in_fpfc: bool,
}

impl Visibility {
    pub const EVERYTHING: Visibility = Visibility {
        mode: 0,
        hmd: true,
        desktop: true,
        reflections: true,
        layer_override: None,
        in_game: true,
        in_menu: true,
        in_vr: true,
        in_fpfc: true,
    };

    pub fn normalize(visibility: Option<&Json>) -> Visibility {
        let Some(visibility) = visibility.filter(|visibility| is_object(visibility)) else {
            return Visibility::EVERYTHING;
        };
        let defaults = Visibility::EVERYTHING;
        let visibility = Some(visibility);
        let layer = number_or(field(visibility, "layerOverride"), f64::NAN);
        Visibility {
            mode: u8::from(field(visibility, "mode") == Some(&Json::Num(1.0))),
            hmd: bool_or(field(visibility, "hmd"), defaults.hmd),
            desktop: bool_or(field(visibility, "desktop"), defaults.desktop),
            reflections: bool_or(field(visibility, "reflections"), defaults.reflections),
            layer_override: (is_integer(layer) && (0.0..=31.0).contains(&layer))
                .then_some(layer as u8),
            in_game: bool_or(field(visibility, "inGame"), defaults.in_game),
            in_menu: bool_or(field(visibility, "inMenu"), defaults.in_menu),
            in_vr: bool_or(field(visibility, "inVR"), defaults.in_vr),
            in_fpfc: bool_or(field(visibility, "inFPFC"), defaults.in_fpfc),
        }
    }

    fn entries(&self) -> Object {
        object([
            ("mode", Json::Num(f64::from(self.mode))),
            ("hmd", Json::Bool(self.hmd)),
            ("desktop", Json::Bool(self.desktop)),
            ("reflections", Json::Bool(self.reflections)),
            (
                "layerOverride",
                self.layer_override
                    .map_or(Json::Null, |layer| Json::Num(f64::from(layer))),
            ),
            ("inGame", Json::Bool(self.in_game)),
            ("inMenu", Json::Bool(self.in_menu)),
            ("inVR", Json::Bool(self.in_vr)),
            ("inFPFC", Json::Bool(self.in_fpfc)),
        ])
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.entries())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub preset_id: f64,
    pub file_id: f64,
    pub color: ColorSettings,
    pub tweaks: Tweaks,
    pub ignore_smoothing: bool,
    pub visibility: Visibility,
}

impl Group {
    pub fn normalize(group: &Json) -> Option<Group> {
        if !is_object(group) {
            return None;
        }
        let group = Some(group);
        let preset_id = group_id_of(field(group, "presetId"))?;
        let file_id = group_id_of(field(group, "fileId"))?;
        if is_local(preset_id) != is_local(file_id) {
            return None;
        }
        Some(Group {
            preset_id,
            file_id,
            color: ColorSettings::normalize(field(group, "colorSettings")),
            tweaks: Tweaks::normalize(field(group, "tweaks")),
            ignore_smoothing: field(group, "ignoreSmoothing") == Some(&Json::Bool(true)),
            visibility: Visibility::normalize(field(group, "visibility")),
        })
    }

    pub fn new(preset_id: &Json, file_id: &Json) -> Option<Group> {
        let mut group = Group::normalize(&Json::Obj(object([
            ("presetId", preset_id.clone()),
            ("fileId", file_id.clone()),
        ])))?;
        group.color.kind = NOTES_COLOR;
        Some(group)
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(object([
            ("presetId", Json::Num(self.preset_id)),
            ("fileId", Json::Num(self.file_id)),
            ("colorSettings", self.color.to_json()),
            ("tweaks", self.tweaks.to_json()),
            ("ignoreSmoothing", Json::Bool(self.ignore_smoothing)),
            ("visibility", self.visibility.to_json()),
        ]))
    }

    pub(crate) fn settings_json(&self) -> String {
        Json::Obj(object([
            ("colorSettings", self.color.to_json()),
            ("tweaks", self.tweaks.to_json()),
            ("ignoreSmoothing", Json::Bool(self.ignore_smoothing)),
            ("visibility", self.visibility.to_json()),
        ]))
        .stringify()
    }

    pub(crate) fn compact(&self) -> Json {
        let mut out = object([
            ("presetId", Json::Num(self.preset_id)),
            ("fileId", Json::Num(self.file_id)),
        ]);
        for (key, changes) in [
            (
                "colorSettings",
                changed(self.color.entries(), ColorSettings::IDENTITY.entries()),
            ),
            (
                "tweaks",
                changed(self.tweaks.entries(), Tweaks::IDENTITY.entries()),
            ),
            (
                "visibility",
                changed(self.visibility.entries(), Visibility::EVERYTHING.entries()),
            ),
        ] {
            if !changes.is_empty() {
                out.push((key.to_owned(), Json::Obj(changes)));
            }
        }
        if self.ignore_smoothing {
            out.push(("ignoreSmoothing".to_owned(), Json::Bool(true)));
        }
        Json::Obj(out)
    }
}

/// A base game effect's VanillaVisibilityMode ([`crate::EFFECT_MODES`] index) and Custom's visibility.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectSetting {
    pub mode: u8,
    pub visibility: Visibility,
}

impl EffectSetting {
    pub const AUTO: EffectSetting = EffectSetting {
        mode: 0,
        visibility: Visibility::EVERYTHING,
    };
    pub const HIDE: u8 = 2;
    pub const CUSTOM: u8 = 3;

    /// BeatLeader stores a missing or null effect as Auto with Everything.
    pub fn normalize(setting: Option<&Json>) -> EffectSetting {
        let setting = setting.filter(|setting| is_object(setting));
        EffectSetting {
            mode: enum_value(field(setting, "mode")),
            visibility: Visibility::normalize(field(setting, "visibility")),
        }
    }

    fn entries(&self) -> Object {
        object([
            ("mode", Json::Num(f64::from(self.mode))),
            ("visibility", self.visibility.to_json()),
        ])
    }

    /// The mod's Resolve with nothing replacing the effect: Auto and Show leave it as the game has it.
    pub fn changes_it(&self) -> bool {
        self.mode == EffectSetting::HIDE
            || (self.mode == EffectSetting::CUSTOM && self.visibility != Visibility::EVERYTHING)
    }
}

/// The player's preferences for the base game effects ([`crate::EFFECTS`] order), BeatLeader's
/// `setup.preferences`.
#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    pub effects: [EffectSetting; EFFECT_COUNT],
}

impl Default for Preferences {
    fn default() -> Preferences {
        Preferences {
            effects: [const { EffectSetting::AUTO }; EFFECT_COUNT],
        }
    }
}

impl Preferences {
    pub fn normalize(preferences: &Json) -> Preferences {
        let effects = Some(preferences)
            .filter(|preferences| is_object(preferences))
            .and_then(|preferences| preferences.get("effects"))
            .filter(|effects| is_object(effects));
        Preferences {
            effects: std::array::from_fn(|i| {
                EffectSetting::normalize(field(effects, EFFECTS[i].key))
            }),
        }
    }

    pub fn effect(&self, key: &str) -> Option<&EffectSetting> {
        let i = EFFECTS.iter().position(|effect| effect.key == key)?;
        Some(&self.effects[i])
    }

    pub fn to_json(&self) -> Json {
        let effects = EFFECTS
            .iter()
            .zip(&self.effects)
            .map(|(effect, setting)| (effect.key.to_owned(), Json::Obj(setting.entries())))
            .collect();
        Json::Obj(object([("effects", Json::Obj(effects))]))
    }

    /// The effects that differ from Auto with Everything, with only their changed values; None when none does.
    pub(crate) fn compact(&self) -> Option<Json> {
        let effects: Object = EFFECTS
            .iter()
            .zip(&self.effects)
            .filter(|(_, setting)| **setting != EffectSetting::AUTO)
            .map(|(effect, setting)| {
                let mut out = Object::new();
                if setting.mode != EffectSetting::AUTO.mode {
                    out.push(("mode".to_owned(), Json::Num(f64::from(setting.mode))));
                }
                let visibility = changed(
                    setting.visibility.entries(),
                    Visibility::EVERYTHING.entries(),
                );
                if !visibility.is_empty() {
                    out.push(("visibility".to_owned(), Json::Obj(visibility)));
                }
                (effect.key.to_owned(), Json::Obj(out))
            })
            .collect();
        (!effects.is_empty()).then(|| Json::Obj(object([("effects", Json::Obj(effects))])))
    }

    /// An effect the viewer draws looks other than the game's default: the module has to run for it.
    pub fn change_drawing(&self) -> bool {
        EFFECTS
            .iter()
            .zip(&self.effects)
            .any(|(effect, setting)| effect.drawn && setting.changes_it())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    pub lists: Box<[Vec<Group>; LIST_COUNT]>,
    /// None: never set (the defaults).
    pub preferences: Option<Preferences>,
}

impl Setup {
    pub fn normalize(document: Option<&Json>) -> Setup {
        let mut out = Setup::default();
        let document = document.filter(|document| is_object(document));
        let equipped = document
            .and_then(|document| document.get("equipped"))
            .filter(|equipped| is_object(equipped));
        for (i, list) in LISTS.iter().enumerate() {
            if let Some(Json::Arr(groups)) = field(equipped, list.key) {
                out.lists[i] = groups
                    .iter()
                    .filter_map(Group::normalize)
                    .take(MAX_GROUPS)
                    .collect();
            }
        }
        out.preferences = field(document, "preferences")
            .filter(|preferences| matches!(preferences, Json::Obj(_)))
            .map(Preferences::normalize);
        out
    }

    pub fn list(&self, key: &str) -> &[Group] {
        list_index(key).map_or(&[], |i| &self.lists[i])
    }

    pub fn to_json(&self) -> Json {
        let equipped = LISTS
            .iter()
            .zip(self.lists.iter())
            .map(|(list, groups)| {
                let groups = groups.iter().map(Group::to_json).collect();
                (list.key.to_owned(), Json::Arr(groups))
            })
            .collect();
        let mut out = object([
            ("version", Json::Num(VERSION)),
            ("equipped", Json::Obj(equipped)),
        ]);
        if let Some(preferences) = &self.preferences {
            out.push(("preferences".to_owned(), preferences.to_json()));
        }
        Json::Obj(out)
    }

    /// No group in any list (the preferences don't count).
    pub fn is_empty(&self) -> bool {
        self.lists.iter().all(Vec::is_empty)
    }

    /// Neither a group nor a preference the viewer's drawing follows: the module isn't needed.
    pub fn draws_nothing(&self) -> bool {
        self.is_empty()
            && !self
                .preferences
                .as_ref()
                .is_some_and(Preferences::change_drawing)
    }

    /// The local presets' ids, each once.
    pub fn local_ids(&self) -> Vec<f64> {
        self.preset_ids()
            .into_iter()
            .filter(|&id| is_local(id))
            .collect()
    }

    pub fn without_local(&self) -> Setup {
        self.without_presets(&self.local_ids())
    }

    pub fn group_count(&self) -> usize {
        self.lists.iter().map(Vec::len).sum()
    }

    pub fn shown_group_count(&self) -> usize {
        CATEGORIES
            .iter()
            .filter(|category| category.shown)
            .flat_map(|category| category.lists)
            .map(|key| self.list(key).len())
            .sum()
    }

    pub fn has_sabers(&self) -> bool {
        !self.list("leftSabers").is_empty() || !self.list("rightSabers").is_empty()
    }

    pub fn not_drawn(&self) -> Vec<String> {
        CATEGORIES
            .iter()
            .filter(|category| {
                !category.drawn && category.lists.iter().any(|key| !self.list(key).is_empty())
            })
            .map(|category| category.name.to_lowercase())
            .collect()
    }

    pub fn preset_ids(&self) -> Vec<f64> {
        let mut ids = Vec::new();
        for group in self.lists.iter().flatten() {
            if !ids.contains(&group.preset_id) {
                ids.push(group.preset_id);
            }
        }
        ids
    }

    pub fn without_presets(&self, ids: &[f64]) -> Setup {
        let mut out = self.clone();
        for groups in out.lists.iter_mut() {
            groups.retain(|group| !ids.contains(&group.preset_id));
        }
        out
    }
}

pub fn normalize_record(record: &Json) -> Option<Json> {
    if !is_object(record) {
        return None;
    }
    let preset_id = id_of(record.get("id"))?;
    let copy = |out: &mut Object, from: &Json, key: &str| {
        if let Some(value) = from.get(key) {
            out.push((key.to_owned(), value.clone()));
        }
    };
    let files = record
        .get("files")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter(|file| is_object(file))
        .filter_map(|file| {
            let file_id = id_of(file.get("id"))?;
            let root = number_or(file.get("rootType"), f64::NAN);
            let mut out = object([("id", Json::Num(file_id))]);
            copy(&mut out, file, "name");
            let known_root = category_of_root(Some(&Json::Num(root))).is_some();
            out.push((
                "rootType".to_owned(),
                if known_root {
                    Json::Num(root)
                } else {
                    Json::Null
                },
            ));
            copy(&mut out, file, "link");
            Some(Json::Obj(out))
        })
        .collect();
    let mut out = object([("id", Json::Num(preset_id))]);
    copy(&mut out, record, "name");
    copy(&mut out, record, "author");
    out.push(("files".to_owned(), Json::Arr(files)));
    Some(Json::Obj(out))
}

pub fn files_for<'a>(preset: &'a Json, list_key: &str) -> Vec<&'a Json> {
    let Some(category) = list_of(list_key).map(SetupList::category) else {
        return Vec::new();
    };
    let Some(Json::Arr(files)) = preset.get("files") else {
        return Vec::new();
    };
    files
        .iter()
        .filter(|file| {
            category
                .roots
                .iter()
                .any(|&root| file.get("rootType") == Some(&Json::Num(f64::from(root))))
        })
        .collect()
}

pub fn setup_from_presets(picks: &[PresetEntry], records: &[(f64, Json)]) -> Setup {
    let mut setup = Setup::default();
    for entry in picks {
        let Some(record) = records
            .iter()
            .find(|(id, _)| *id == entry.preset_id)
            .map(|(_, record)| record)
        else {
            continue;
        };
        let (Some(preset_id), Some(Json::Arr(files))) =
            (strict_id(record.get("id")), record.get("files"))
        else {
            continue;
        };
        for file in files {
            let Some(file_id) = strict_id(file.get("id"))
                .filter(|&id| entry.file_id.is_none_or(|wanted| wanted == id))
            else {
                continue;
            };
            let Some(category) = category_of_root(file.get("rootType")) else {
                continue;
            };
            for key in category.lists {
                let i = list_index(key).unwrap();
                if setup.lists[i].is_empty() {
                    setup.lists[i].extend(Group::new(&Json::Num(preset_id), &Json::Num(file_id)));
                }
            }
        }
    }
    setup
}

const SAVE_HINTS: [(&[&str], &str); 6] = [
    (
        &["version"],
        "The page sent a setup version the server does not take: reload the page.",
    ),
    (&["group"], "Each list takes at most 4 groups."),
    (
        &["not published", "removed", "taken down", "mismatch", "not found"],
        "A preset or file in the setup is not on the portal any more, or the file belongs to another preset: pick it again.",
    ),
    (
        &["tab", "root", "category", "list"],
        "A file is in a list of another kind (a note preset in a saber list, say): move it to its own list.",
    ),
    (&["support"], "Saving a setup to the profile is for BeatLeader supporters."),
    (&["ban"], "This account can not save setups."),
];

pub fn save_hint(message: &str) -> &'static str {
    let message = message.to_ascii_lowercase();
    SAVE_HINTS
        .iter()
        .find(|(words, _)| words.iter().any(|word| message.contains(word)))
        .map_or("", |(_, hint)| hint)
}
