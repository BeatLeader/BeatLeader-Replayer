use std::str::FromStr;

use super::panes;
use crate::ui::View;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    MapView,
    Player,
    Notes,
    Walls,
    Sabers,
    Graphics,
    Environment,
    Cinema,
    Chroma,
    Colors,
    HitScores,
    Camera,
    Audio,
    Playback,
    Timeline,
    Files,
    Account,
    Rendering,
}

impl Tab {
    const ALL: [Tab; 18] = [
        Tab::MapView,
        Tab::Player,
        Tab::Notes,
        Tab::Walls,
        Tab::Sabers,
        Tab::Graphics,
        Tab::Environment,
        Tab::Cinema,
        Tab::Chroma,
        Tab::Colors,
        Tab::HitScores,
        Tab::Camera,
        Tab::Audio,
        Tab::Playback,
        Tab::Timeline,
        Tab::Files,
        Tab::Account,
        Tab::Rendering,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Tab::MapView => "mapview",
            Tab::Player => "player",
            Tab::Notes => "notes",
            Tab::Walls => "walls",
            Tab::Sabers => "sabers",
            Tab::Graphics => "graphics",
            Tab::Environment => "environment",
            Tab::Cinema => "cinema",
            Tab::Chroma => "chroma",
            Tab::Colors => "colors",
            Tab::HitScores => "hitscores",
            Tab::Camera => "camera",
            Tab::Audio => "audio",
            Tab::Playback => "playback",
            Tab::Timeline => "timeline",
            Tab::Files => "files",
            Tab::Account => "account",
            Tab::Rendering => "rendering",
        }
    }

    pub(in crate::ui) fn is_hand_built(self) -> bool {
        matches!(self, Tab::MapView | Tab::Camera | Tab::Audio)
    }

    fn shown_without_rows(self) -> bool {
        self.is_hand_built()
            || matches!(self, Tab::Walls | Tab::Files | Tab::Account)
            || (self == Tab::Rendering && crate::platform::NO_VIDEO_ENCODER.is_none())
    }

    pub(in crate::ui) fn shown_on_map(self, view: &View) -> bool {
        match self {
            Tab::Cinema => view.cinema_map,
            Tab::Chroma => view.chroma_map,
            _ => true,
        }
    }

    pub fn of(id: &str) -> Tab {
        match id.parse::<Tab>() {
            Ok(tab) if tab.shown_without_rows() || tabs().iter().any(|(t, _)| *t == tab) => tab,
            _ => Tab::Camera,
        }
    }
}

#[derive(Debug)]
pub struct UnknownTab;

impl FromStr for Tab {
    type Err = UnknownTab;

    fn from_str(id: &str) -> Result<Tab, UnknownTab> {
        Tab::ALL
            .iter()
            .copied()
            .find(|tab| tab.id() == id)
            .ok_or(UnknownTab)
    }
}

pub(in crate::ui) fn tabs() -> Vec<(Tab, &'static panes::Pane)> {
    panes::panes()
        .iter()
        .filter_map(|p| {
            let tab = p.tab;
            let has_rows = p.items.iter().any(|i| matches!(i, panes::Item::Row { .. }));
            (tab.shown_without_rows() || has_rows).then_some((tab, p))
        })
        .collect()
}
