use bsr_shell_core::json::{object, Json, Object};

use crate::setup::changed;
use crate::tables::{Effect, EFFECTS, EFFECT_COUNT, EFFECT_MODES};
use crate::values::{enum_value, field, is_object};
use crate::visibility::Visibility;

/// VanillaVisibilityMode, an [`EFFECT_MODES`] entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EffectMode {
    #[default]
    Auto,
    Show,
    Hide,
    Custom,
}

impl EffectMode {
    pub const ALL: [EffectMode; 4] = [
        EffectMode::Auto,
        EffectMode::Show,
        EffectMode::Hide,
        EffectMode::Custom,
    ];

    pub fn from_index(index: usize) -> Option<EffectMode> {
        EffectMode::ALL.get(index).copied()
    }

    pub fn name(self) -> &'static str {
        EFFECT_MODES[self as usize].0
    }

    pub fn description(self) -> &'static str {
        EFFECT_MODES[self as usize].1
    }
}

/// An effect's tooltip: what it is, then what its mode does.
pub fn effect_title(effect: &Effect, mode: EffectMode) -> String {
    match mode.description() {
        "" => format!("{}.", effect.description),
        said => format!("{}. {said}", effect.description),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EffectSetting {
    pub mode: EffectMode,
    pub visibility: Visibility,
}

impl EffectSetting {
    pub const AUTO: EffectSetting = EffectSetting {
        mode: EffectMode::Auto,
        visibility: Visibility::EVERYTHING,
    };

    /// BeatLeader stores a missing or null effect as Auto with Everything.
    pub fn normalize(setting: Option<&Json>) -> EffectSetting {
        let setting = setting.filter(|setting| is_object(setting));
        EffectSetting {
            mode: EffectMode::ALL[usize::from(enum_value(field(setting, "mode")))],
            visibility: Visibility::normalize(field(setting, "visibility")),
        }
    }

    fn entries(&self) -> Object {
        object([
            ("mode", Json::Num(f64::from(self.mode as u8))),
            ("visibility", self.visibility.to_json()),
        ])
    }

    /// The mod's Resolve with nothing replacing the effect: Auto and Show leave it as the game has it.
    pub fn changes_it(&self) -> bool {
        self.mode == EffectMode::Hide
            || (self.mode == EffectMode::Custom && self.visibility != Visibility::EVERYTHING)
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
                    out.push(("mode".to_owned(), Json::Num(f64::from(setting.mode as u8))));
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
