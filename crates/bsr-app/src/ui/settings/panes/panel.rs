//! shared/settings-panel.json, the settings panel the page renders (site/src/lib/settings/panel.ts has the whole
//! schema): the fields the app reads. The page's own (ids, styles, initial values, the specials' markup data) are
//! skipped.

use std::str::FromStr;
use std::sync::OnceLock;

use serde::de::Error;
use serde::{Deserialize, Deserializer};

use crate::ui::icons::Icon;
use crate::ui::settings::Tab;

const SOURCE: &str = include_str!("../../../../../../shared/settings-panel.json");

pub(super) fn panel() -> &'static Panel {
    static PANEL: OnceLock<Panel> = OnceLock::new();
    PANEL.get_or_init(|| serde_json::from_str(SOURCE).expect("shared/settings-panel.json"))
}

/// A tab id or an icon name, as `FromStr` reads it.
#[derive(Clone, Copy)]
pub(super) struct Named<T>(pub(super) T);

impl<'de, T: FromStr> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        name.parse()
            .map(Named)
            .map_err(|_| D::Error::custom(format!("unknown name {name:?}")))
    }
}

#[derive(Deserialize)]
pub(super) struct Panel {
    pub(super) tabs: Vec<TabDef>,
}

#[derive(Deserialize)]
pub(super) struct TabDef {
    pub(super) id: Named<Tab>,
    pub(super) label: String,
    pub(super) icon: Named<Icon>,
    pub(super) items: Vec<ItemDef>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ItemDef {
    // first: a special's data may use the other kinds' keys
    Special(SpecialItem),
    Header {
        header: String,
        #[serde(default)]
        class: String,
    },
    Hint(HintDef),
    Row(RowDef),
    Group {
        items: Vec<ItemDef>,
        group: GroupDef,
    },
}

#[derive(Deserialize)]
pub(super) struct GroupDef {
    #[serde(rename = "data-sub")]
    pub(super) sub: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct HintDef {
    pub(super) hint: TextDef,
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) class: String,
    #[serde(rename = "mod")]
    pub(super) mod_tab: Option<Named<Tab>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum TextDef {
    Plain(String),
    Parts(Vec<PartDef>),
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum PartDef {
    Plain(String),
    Bold { b: String },
    TabLink { goto: Named<Tab>, text: String },
}

#[derive(Deserialize)]
pub(super) struct RowDef {
    pub(super) label: String,
    #[serde(default)]
    pub(super) title: String,
    #[serde(default)]
    pub(super) class: String,
    pub(super) jump: Option<String>,
    #[serde(default)]
    pub(super) hidden: bool,
    #[serde(flatten)]
    pub(super) control: ControlDef,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ControlDef {
    Switch {
        switch: String,
    },
    Range {
        range: String,
        min: f64,
        max: f64,
        step: f64,
    },
    Select {
        select: String,
        options: Vec<(String, String)>,
    },
    Color {
        color: String,
    },
    /// The mode select, its colour (`<key>Color`) and its gradient (`<key>Gradient`).
    Highlight {
        highlight: String,
        options: Vec<(String, String)>,
    },
}

#[derive(Deserialize)]
pub(super) struct SpecialItem {
    #[serde(flatten)]
    pub(super) def: SpecialDef,
    #[serde(default)]
    pub(super) search: String,
}

#[derive(Deserialize)]
#[serde(tag = "special", rename_all = "camelCase")]
pub(super) enum SpecialDef {
    MapViewNotes,
    MapViewFolder,
    JumpDistance {
        label: String,
        title: String,
        jump: String,
    },
    SubTabs,
    CustomModel {
        kind: Named<crate::app::custom_models::ModelKind>,
        text: String,
    },
    EnvironmentParts {
        label: String,
    },
    CinemaOffset,
    SchemeColors {
        cells: Vec<CellDef>,
    },
    ProfileColors {
        cells: Vec<CellDef>,
    },
    ResetColors,
    HsvConfigs,
    CameraModes,
    CameraButtons,
    FreeCameraPose,
    AudioVolume,
    CustomHitSound,
    AnalyzeSong,
    PhoneSpeed,
    AutoplayWarning,
    OpenReplayFiles,
    OpenInApp,
    CustomLevelsFolder,
    OpenPlaylist,
    SettingsFile,
}

#[derive(Deserialize)]
pub(super) struct CellDef {
    pub(super) key: String,
    pub(super) label: String,
    pub(super) title: String,
    #[serde(default)]
    pub(super) lights: bool,
}
