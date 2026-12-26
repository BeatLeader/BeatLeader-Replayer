use std::sync::OnceLock;

use super::Tab;
use crate::ui::icons::Icon;
use panel::{ControlDef, HintDef, ItemDef, PartDef, RowDef, SpecialDef, TextDef};

mod colour_cells;
mod panel;
#[cfg(test)]
mod tests;

pub(in crate::ui) use colour_cells::{profile_cells, scheme_cells, ColourCell};

const NATIVE_LATER: [(&str, &str); 3] = [
    (
        "firefoxCanvas",
        "the page's Firefox canvas choice (not native)",
    ),
    ("uiGlass", "placed in Graphics in native"),
    (
        "showHeartrate",
        "replay custom data: HeartBeatQuest heart rate",
    ),
];

#[derive(Clone, Debug)]
pub(in crate::ui) enum Control {
    Check(&'static str),
    Range {
        key: &'static str,
        min: f64,
        max: f64,
        step: f64,
    },
    Select {
        key: &'static str,
        options: Vec<(&'static str, &'static str)>,
    },
    Color(&'static str),
    JumpDistance,
    HighlightPaint {
        key: &'static str,
        options: Vec<(&'static str, &'static str)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) enum When {
    Switch(&'static str, bool),
    Value {
        key: &'static str,
        values: &'static [&'static str],
        among: bool,
    },
    All(&'static [When]),
}

impl When {
    pub(in crate::ui) fn shows(
        &self,
        truthy: &dyn Fn(&str) -> bool,
        is: &dyn Fn(&str, &str) -> bool,
    ) -> bool {
        match *self {
            When::Switch(key, on) => truthy(key) == on,
            When::Value { key, values, among } => values.iter().any(|v| is(key, v)) == among,
            When::All(all) => all.iter().all(|when| when.shows(truthy, is)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) enum Only {
    Preview,
    Zen,
    Replay,
}

impl Only {
    fn of_class(class: &str) -> Option<Only> {
        let has = |c: &str| class.split(' ').any(|x| x == c);
        if has("mapViewZenOnly") {
            Some(Only::Zen)
        } else if has("mapViewPreviewOnly") {
            Some(Only::Preview)
        } else if has("mapViewReplayOnly") {
            Some(Only::Replay)
        } else {
            None
        }
    }

    pub(in crate::ui) fn shows(&self, preview: bool, zen_notes: bool) -> bool {
        match self {
            Only::Preview => preview,
            Only::Zen => preview && zen_notes,
            Only::Replay => !preview,
        }
    }
}

/// The trail types whose "Trail length" is trailLength (the game trail's is gameTrailLength).
const TRAIL_STYLES: [&str; 3] = ["dim", "timeDependence", "slim"];

const PREVIEW_STATIC: When = When::Value {
    key: "timelinePreviewLane",
    values: &["animated"],
    among: false,
};

fn when_of_class(class: &str) -> Option<When> {
    let has = |c: &str| class.split(' ').any(|x| x == c);
    if has("uprightOn") {
        Some(When::Switch("forceForwardLookDirection", true))
    } else if has("uprightOff") {
        Some(When::Switch("forceForwardLookDirection", false))
    } else if has("previewStatic") {
        Some(PREVIEW_STATIC)
    } else if has("previewSpeed") {
        Some(When::All(&[
            PREVIEW_STATIC,
            When::Switch("timelinePreviewAccurate", false),
        ]))
    } else if has("trailGame") {
        Some(When::Value {
            key: "trailType",
            values: &["bright"],
            among: true,
        })
    } else if has("trailStyled") {
        Some(When::Value {
            key: "trailType",
            values: &TRAIL_STYLES,
            among: true,
        })
    } else if has("trailAny") {
        Some(When::Value {
            key: "trailType",
            values: &["none"],
            among: false,
        })
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Special {
    MapViewNotes,
    MapViewFolder,
    CameraModes,
    AudioVolume,
    AudioCustomSound,
    EnvironmentParts,
    ColorsScheme,
    ColorsProfile,
    ColorsReset,
}

impl Special {
    pub(in crate::ui) fn keys(self) -> &'static [&'static str] {
        match self {
            Special::AudioVolume => &[
                "volumeMixed",
                "volume",
                "musicMix",
                "hitSoundMix",
                "soundDelay",
            ],
            _ => &[],
        }
    }
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Item {
    Header(&'static str),
    Row {
        label: &'static str,
        tip: &'static str,
        jump: Option<&'static str>,
        when: Option<When>,
        only: Option<Only>,
        controls: Vec<Control>,
    },
    Special(Special),
    /// A hint without an id (those with one are filled by the page's scripts).
    Hint {
        segs: Vec<HintSeg>,
        mod_tab: Option<Tab>,
        only: Option<Only>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::ui) struct HintSeg {
    pub(in crate::ui) text: &'static str,
    pub(in crate::ui) bold: bool,
    pub(in crate::ui) goto: Option<Tab>,
}

#[derive(Clone, Debug)]
pub(in crate::ui) struct Pane {
    pub(in crate::ui) tab: Tab,
    pub(in crate::ui) label: &'static str,
    pub(in crate::ui) icon: Option<Icon>,
    pub(in crate::ui) items: Vec<Item>,
}

pub(in crate::ui) fn panes() -> &'static [Pane] {
    static PANES: OnceLock<Vec<Pane>> = OnceLock::new();
    PANES.get_or_init(|| {
        let mut panes: Vec<Pane> = panel::panel()
            .tabs
            .iter()
            .map(|tab| Pane {
                tab: tab.id.0,
                label: &tab.label,
                icon: Some(tab.icon.0),
                items: items(
                    &tab.items,
                    matches!(tab.id.0, Tab::Colors | Tab::Environment),
                ),
            })
            .collect();
        // The app's own: the page has the website's login.
        panes.push(Pane {
            tab: Tab::Account,
            label: "Account",
            icon: Some(Icon::User),
            items: Vec::new(),
        });
        panes.push(Pane {
            tab: Tab::Rendering,
            label: "Rendering",
            icon: Some(Icon::Clapperboard),
            items: Vec::new(),
        });
        panes
    })
}

pub(in crate::ui) fn hand_built(tab: Tab) -> &'static [Item] {
    static MAP_VIEW: OnceLock<Vec<Item>> = OnceLock::new();
    static CAMERA: OnceLock<Vec<Item>> = OnceLock::new();
    static AUDIO: OnceLock<Vec<Item>> = OnceLock::new();
    let cell = match tab {
        Tab::MapView => &MAP_VIEW,
        Tab::Camera => &CAMERA,
        Tab::Audio => &AUDIO,
        _ => return &[],
    };
    cell.get_or_init(|| {
        panel::panel()
            .tabs
            .iter()
            .find(|t| t.id.0 == tab)
            .map_or_else(Vec::new, |t| items(&t.items, true))
    })
}

/// A tab's items with the app's own widgets at their blocks, or without them and without the sections that have
/// neither a row nor a map mod's hint.
fn items(defs: &'static [ItemDef], with_specials: bool) -> Vec<Item> {
    let mut out = Vec::new();
    push_items(defs, with_specials, &mut out);
    if with_specials {
        return out;
    }
    let mut keep = true;
    let kept: Vec<bool> = (0..out.len())
        .map(|k| {
            if let Item::Header(_) = out[k] {
                keep = out[k + 1..]
                    .iter()
                    .take_while(|i| !matches!(i, Item::Header(_)))
                    .any(|i| {
                        matches!(
                            i,
                            Item::Row { .. }
                                | Item::Hint {
                                    mod_tab: Some(_),
                                    ..
                                }
                        )
                    });
            }
            keep
        })
        .collect();
    out.into_iter()
        .zip(kept)
        .filter_map(|(item, keep)| keep.then_some(item))
        .collect()
}

fn push_items(defs: &'static [ItemDef], with_specials: bool, out: &mut Vec<Item>) {
    for def in defs {
        match def {
            ItemDef::Special(special) => push_special(special, with_specials, out),
            ItemDef::Header { header } => out.push(Item::Header(header)),
            ItemDef::Hint(hint) => out.extend(hint_item(hint)),
            ItemDef::Row(row) => {
                let item = row_item(row);
                let after_fps = item.as_ref().is_some_and(|i| {
                    matches!(i, Item::Row { controls, .. } if matches!(controls.as_slice(), [Control::Range { key: "fpsLimit", .. }]))
                });
                let after_aa = item.as_ref().is_some_and(|i| {
                    matches!(i, Item::Row { controls, .. } if matches!(controls.as_slice(), [Control::Select { key: "antiAliasing", .. }]))
                });
                out.extend(item);
                if after_fps {
                    out.push(Item::Row {
                        label: "UI frame rate limit",
                        tip: "0 matches the game frame rate. Limits UI and glass blur updates without capping 3D rendering.",
                        jump: None,
                        when: None,
                        only: None,
                        controls: vec![Control::Range {
                            key: "uiFpsLimit",
                            min: 0.0,
                            max: 240.0,
                            step: 1.0,
                        }],
                    });
                }
                if after_aa {
                    out.push(Item::Row {
                        label: "Glass look",
                        tip: "Blur the scene behind the bar and the panels; off: plain see-through panels.",
                        jump: None,
                        when: None,
                        only: None,
                        controls: vec![Control::Check("uiGlass")],
                    });
                }
            }
            ItemDef::Group { items, .. } => push_items(items, with_specials, out),
        }
    }
}

fn push_special(def: &'static SpecialDef, with_specials: bool, out: &mut Vec<Item>) {
    let special = match def {
        SpecialDef::JumpDistance { label, title, jump } => {
            out.push(Item::Row {
                label,
                tip: title,
                jump: Some(jump.as_str()),
                when: None,
                only: None,
                controls: vec![Control::JumpDistance],
            });
            return;
        }
        // The page's block starts with the section's heading.
        SpecialDef::EnvironmentParts { label } => {
            out.push(Item::Header(label));
            Special::EnvironmentParts
        }
        SpecialDef::MapViewNotes => Special::MapViewNotes,
        SpecialDef::MapViewFolder => Special::MapViewFolder,
        SpecialDef::CameraModes => Special::CameraModes,
        SpecialDef::AudioVolume => Special::AudioVolume,
        SpecialDef::CustomHitSound => Special::AudioCustomSound,
        SpecialDef::SchemeColors { .. } => Special::ColorsScheme,
        SpecialDef::ProfileColors { .. } => Special::ColorsProfile,
        SpecialDef::ResetColors => Special::ColorsReset,
        SpecialDef::SubTabs
        | SpecialDef::CustomModel
        | SpecialDef::CinemaOffset
        | SpecialDef::AnalyzeSong
        | SpecialDef::HsvConfigs
        | SpecialDef::CameraButtons
        | SpecialDef::PhoneSpeed
        | SpecialDef::AutoplayWarning
        | SpecialDef::OpenReplayFiles
        | SpecialDef::OpenInApp
        | SpecialDef::CustomLevelsFolder
        | SpecialDef::OpenPlaylist
        | SpecialDef::SettingsFile => return,
    };
    if with_specials {
        out.push(Item::Special(special));
    }
}

fn hint_item(def: &'static HintDef) -> Option<Item> {
    if def.id.is_some() {
        return None;
    }
    let segs = hint_segs(&def.hint);
    (!segs.is_empty()).then(|| Item::Hint {
        segs,
        mod_tab: def.mod_tab.map(|tab| tab.0),
        only: Only::of_class(&def.class),
    })
}

fn hint_segs(text: &'static TextDef) -> Vec<HintSeg> {
    let plain = |text: &'static str| HintSeg {
        text,
        bold: false,
        goto: None,
    };
    let segs = match text {
        TextDef::Plain(text) => vec![plain(text)],
        TextDef::Parts(parts) => parts
            .iter()
            .map(|part| match part {
                PartDef::Plain(text) => plain(text),
                PartDef::Bold { b } => HintSeg {
                    text: b,
                    bold: true,
                    goto: None,
                },
                PartDef::TabLink { goto, text } => HintSeg {
                    text,
                    bold: false,
                    goto: Some(goto.0),
                },
            })
            .collect(),
    };
    segs.into_iter().filter(|s| !s.text.is_empty()).collect()
}

/// A key the app has a setting for (the page's panel values included), but not one it leaves for later.
fn is_native_setting(key: &str) -> bool {
    static DEFAULTS: OnceLock<bsr_shell_core::json::Object> = OnceLock::new();
    let defaults = DEFAULTS.get_or_init(|| {
        bsr_shell_core::settings::panel_defaults(bsr_shell_core::settings::Device::DESKTOP)
    });
    bsr_shell_core::json::obj_get(defaults, key).is_some()
        && !NATIVE_LATER.iter().any(|(k, _)| *k == key)
}

fn native_setting(key: &'static str) -> Option<&'static str> {
    is_native_setting(key).then_some(key)
}

fn options(options: &'static [(String, String)]) -> Vec<(&'static str, &'static str)> {
    options
        .iter()
        .map(|(value, text)| (value.as_str(), text.as_str()))
        .collect()
}

fn row_item(def: &'static RowDef) -> Option<Item> {
    let when = when_of_class(&def.class);
    let only = Only::of_class(&def.class);
    if def.hidden && when.is_none() && only.is_none() {
        return None;
    }
    let control = match &def.control {
        ControlDef::Switch { switch } => native_setting(switch).map(Control::Check),
        ControlDef::Range {
            range,
            min,
            max,
            step,
        } => native_setting(range).map(|key| Control::Range {
            key,
            min: *min,
            max: *max,
            step: *step,
        }),
        ControlDef::Select { select, options: o } => {
            native_setting(select).map(|key| Control::Select {
                key,
                options: options(o),
            })
        }
        ControlDef::Color { color } => native_setting(color).map(Control::Color),
        ControlDef::Highlight {
            highlight,
            options: o,
        } => native_setting(highlight)
            .filter(|key| is_native_setting(&format!("{key}Color")))
            .map(|key| Control::HighlightPaint {
                key,
                options: options(o),
            }),
    }?;
    // The time dependence trail's colours only with that trail type (by the keys: their rows have no class).
    let when = when.or_else(|| {
        matches!(control, Control::Color("goodTdColor" | "badTdColor")).then_some(When::Value {
            key: "trailType",
            values: &["timeDependence"],
            among: true,
        })
    });
    Some(Item::Row {
        label: &def.label,
        tip: &def.title,
        jump: def.jump.as_deref(),
        when,
        only,
        controls: vec![control],
    })
}
