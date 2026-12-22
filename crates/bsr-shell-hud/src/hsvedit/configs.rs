use bsr_shell_core::json::{obj_remove, Json};
use bsr_shell_core::number::js_trim;

use super::choice::EntryKind;
use super::js::white_region;
use crate::hit_scores::BuiltinLook;
use crate::hsv::{self, ConfigState};

#[derive(Debug, PartialEq)]
pub struct Builtin {
    pub look: BuiltinLook,
    pub name: &'static str,
    pub note: &'static str,
}

impl Builtin {
    pub fn id(&self) -> &'static str {
        self.look.id()
    }

    pub fn kind(&self) -> &'static str {
        self.entry_kind().as_str()
    }

    pub(super) fn entry_kind(&self) -> EntryKind {
        match self.look {
            BuiltinLook::Game => EntryKind::Game,
            BuiltinLook::Master => EntryKind::Master,
            BuiltinLook::HsvDefault | BuiltinLook::HsvVanilla => EntryKind::Hsv,
        }
    }
}

pub const BUILTINS: [Builtin; 4] = [
    Builtin {
        look: BuiltinLook::Game,
        name: "Game default",
        note: "Beat Saber's own flying scores, MISS and X",
    },
    Builtin {
        look: BuiltinLook::Master,
        name: "Classic",
        note: "The classic replay viewer: the final score in its judgment color",
    },
    Builtin {
        look: BuiltinLook::HsvDefault,
        name: "HitScoreVisualizer default",
        note: "HitScoreVisualizer 3.7.4's default config",
    },
    Builtin {
        look: BuiltinLook::HsvVanilla,
        name: "HitScoreVisualizer vanilla",
        note: "HitScoreVisualizer's imitation of the game",
    },
];

const CLASSIC_OMITS: [&str; 4] = [
    "timeDependenceDecimalPrecision",
    "timeDependenceDecimalOffset",
    "randomizeBadCutDisplays",
    "randomizeMissDisplays",
];

fn look_json(look: BuiltinLook) -> Option<Json> {
    let mut json = hsv::write_config(&look.config()?);
    if let Json::Obj(entries) = &mut json {
        if look == BuiltinLook::Master {
            for key in CLASSIC_OMITS {
                obj_remove(entries, key);
            }
        }
        for (key, value) in entries.iter_mut() {
            let Json::Arr(judgments) = value else {
                continue;
            };
            if key != "judgments" && key != "chainHeadJudgments" {
                continue;
            }
            for judgment in judgments {
                if let Json::Obj(fields) = judgment {
                    if fields
                        .iter()
                        .any(|(key, value)| key == "fade" && *value == Json::Bool(false))
                    {
                        obj_remove(fields, "fade");
                    }
                }
            }
        }
    }
    Some(json)
}

pub fn builtin_json(id: &str) -> Option<Json> {
    look_json(id.parse().ok()?)
}

#[derive(Clone, Debug)]
pub struct StartPoint {
    pub id: &'static str,
    pub name: String,
    pub note: &'static str,
    pub json: Json,
}

fn as_saved(json: Json) -> Json {
    hsv::load_config(&json)
        .config
        .map_or(json, |config| hsv::write_config(&config))
}

pub fn start_points(current: Option<(&str, &Json)>) -> Vec<StartPoint> {
    let blank = Json::Obj(vec![
        ("majorVersion".into(), Json::Num(3.0)),
        ("minorVersion".into(), Json::Num(7.0)),
        ("patchVersion".into(), Json::Num(4.0)),
        ("displayMode".into(), Json::str("Format")),
        ("judgments".into(), Json::Arr(vec![white_region()])),
        ("chainHeadJudgments".into(), Json::Arr(vec![white_region()])),
    ]);
    let blank = hsv::load_config(&blank)
        .config
        .map_or(Json::Null, |config| hsv::write_config(&config));
    let builtin = |look: BuiltinLook, name: &str, note: &'static str| StartPoint {
        id: look.id(),
        name: name.into(),
        note,
        json: as_saved(look_json(look).unwrap_or(Json::Null)),
    };
    let mut out = vec![
        builtin(
            BuiltinLook::HsvDefault,
            "HitScoreVisualizer's default",
            "Colored score regions, + / − marks for the swing parts",
        ),
        builtin(
            BuiltinLook::HsvVanilla,
            "Like the game",
            "HitScoreVisualizer's imitation of the game's grey scores",
        ),
        builtin(
            BuiltinLook::Master,
            "Classic",
            "The score in the classic viewer’s judgment colors",
        ),
        StartPoint {
            id: "blank",
            name: "Blank".into(),
            note: "One white region showing the score",
            json: blank,
        },
    ];
    if let Some((name, json)) = current {
        let copy = StartPoint {
            id: "current",
            name: format!("A copy of “{name}”"),
            note: "The config selected now",
            json: json.clone(),
        };
        out.insert(0, copy);
    }
    out
}

pub struct ModeCard {
    pub name: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub const MODES: [ModeCard; 6] = [
    ModeCard {
        name: "Format",
        label: "Your format",
        description: "Your text with its parts (score, points, judgments) filled in",
    },
    ModeCard {
        name: "None",
        label: "Text, then score",
        description: "Your text as written, the score under it",
    },
    ModeCard {
        name: "ScoreOnTop",
        label: "Score, then text",
        description: "The score, your text as written under it",
    },
    ModeCard {
        name: "TextOnly",
        label: "Text only",
        description: "Your text as written, no score",
    },
    ModeCard {
        name: "Numeric",
        label: "Score only",
        description: "Only the score, in the region’s color",
    },
    ModeCard {
        name: "Directions",
        label: "Text and arrow",
        description: "Your text and an arrow toward the note’s center",
    },
];

pub fn config_id_of(text: &str) -> Option<String> {
    let trimmed = js_trim(text);
    if !trimmed.is_empty() && trimmed.bytes().all(|c| c.is_ascii_digit()) {
        return Some(trimmed.to_owned());
    }
    // A non-unicode /i regex folds only ASCII against this pattern; the byte offsets stay the text's.
    let lower = trimmed.to_ascii_lowercase();
    let digits = |from: usize| -> String {
        trimmed[from..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect()
    };
    // /[?&]hsvConfig=(\d+)/i
    const PARAMETER: &str = "hsvconfig=";
    let mut at = 0;
    while let Some(found) = lower[at..].find(PARAMETER) {
        let start = at + found;
        if start > 0 && matches!(lower.as_bytes()[start - 1], b'?' | b'&') {
            let id = digits(start + PARAMETER.len());
            if !id.is_empty() {
                return Some(id);
            }
        }
        at = start + 1;
    }
    // /\/hsvconfig\/(\d+)(?:[/?#]|$)/i
    const PATH: &str = "/hsvconfig/";
    at = 0;
    while let Some(found) = lower[at..].find(PATH) {
        let start = at + found + PATH.len();
        let id = digits(start);
        if !id.is_empty() {
            let after = trimmed[start + id.len()..].chars().next();
            if after.is_none_or(|c| matches!(c, '/' | '?' | '#')) {
                return Some(id);
            }
        }
        at = at + found + 1;
    }
    None
}

pub fn export_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .collect();
    if safe.is_empty() {
        "HitScoreVisualizerConfig.json".into()
    } else {
        format!("{safe}.json")
    }
}

pub fn import_name(file: &str) -> String {
    let lower = file.to_lowercase();
    for extension in [".json", ".hsv", ".hsvconfig"] {
        if lower.ends_with(extension) {
            return file[..file.len() - extension.len()].to_owned();
        }
    }
    file.to_owned()
}

#[derive(Clone, Debug)]
pub struct Imported {
    pub config: Json,
    pub message: String,
    pub warns: bool,
}

pub fn import_text(text: &str, name: &str) -> Result<Imported, String> {
    let loaded = hsv::load_config(&Json::str(text));
    let Some(config) = loaded.config.as_ref() else {
        return Err(format!(
            "Not imported: {} {}",
            hsv::state_description(loaded.state, None),
            loaded.error.clone().unwrap_or_default()
        ));
    };
    if matches!(
        loaded.state,
        ConfigState::NewerVersion | ConfigState::Incompatible
    ) {
        return Err(format!(
            "Not imported: {}",
            hsv::state_description(loaded.state, Some(config))
        ));
    }
    let shown = if name.is_empty() {
        "Imported config"
    } else {
        name
    };
    let mut notes = Vec::new();
    if loaded.migrated {
        let from = loaded.from.clone().unwrap_or_else(|| "null".into());
        notes.push(format!("migrated from HSV {from}"));
    }
    if !loaded.warnings.is_empty() {
        notes.push(format!(
            "validation failed: {} (fix it in the editor)",
            loaded.warnings.join("; ")
        ));
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(": {}", notes.join(", "))
    };
    Ok(Imported {
        config: hsv::write_config(config),
        message: format!("Imported \"{shown}\"{notes}."),
        warns: !loaded.warnings.is_empty(),
    })
}
