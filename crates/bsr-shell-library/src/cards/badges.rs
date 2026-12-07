//! The map card's and the player card's badges, the map types.

use super::format::fixed;
use super::tables::{difficulty, modifier_title, MapType, MAP_TYPES};
use super::Facts;
use crate::js::{is_truthy, number, truthy_number};

/// A badge's look beyond plain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeClass {
    Plain,
    Ranked,
    Warn,
}

impl BadgeClass {
    pub fn css(self) -> &'static str {
        match self {
            BadgeClass::Plain => "",
            BadgeClass::Ranked => "ranked",
            BadgeClass::Warn => "warn",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub text: String,
    pub title: String,
    pub class: BadgeClass,
    /// A difficulty's CSS color ('' for an unknown one's badge).
    pub background: Option<&'static str>,
    /// BeatLeader stars: shown with a star.
    pub star: bool,
}

impl Badge {
    fn plain(text: &str) -> Badge {
        Badge {
            text: text.to_owned(),
            title: String::new(),
            class: BadgeClass::Plain,
            background: None,
            star: false,
        }
    }
}

impl Facts<'_> {
    pub fn song_badges(&self) -> Vec<Badge> {
        let mut badges = Vec::new();
        if let Some(name) = self.difficulty.filter(|name| !name.is_empty()) {
            let known = difficulty(name);
            badges.push(Badge {
                background: Some(known.map_or("", |known| known.1)),
                ..Badge::plain(&self.difficulty_badge())
            });
        }
        if let Some(mode) = self
            .mode
            .filter(|mode| !mode.is_empty() && *mode != "Standard")
        {
            badges.push(Badge::plain(mode));
        }
        if let Some(label) = self.label.filter(|label| !label.is_empty()) {
            badges.push(Badge {
                title: label.to_owned(),
                ..Badge::plain(label)
            });
        }
        let score_difficulty = self.score_difficulty();
        let stars = score_difficulty
            .and_then(|difficulty| number(difficulty.get("stars")))
            .filter(|stars| *stars > 0.0);
        if let Some(stars) = stars {
            badges.push(Badge {
                title: "BeatLeader stars".into(),
                star: true,
                ..Badge::plain(&fixed(Some(stars), 2))
            });
        }
        let status = score_difficulty.and_then(|difficulty| number(difficulty.get("status")));
        let status = match status {
            Some(1.0) => Some(("Nominated", BadgeClass::Plain)),
            Some(2.0) => Some(("Qualified", BadgeClass::Ranked)),
            Some(3.0) => Some(("Ranked", BadgeClass::Ranked)),
            _ => None,
        };
        if let Some((text, class)) = status {
            badges.push(Badge {
                class,
                ..Badge::plain(text)
            });
        }
        if self.outdated {
            badges.push(Badge {
                title: "The map was updated and differs from the one the play was made on".into(),
                class: BadgeClass::Warn,
                ..Badge::plain("Different map version")
            });
        }
        badges
    }

    /// The score's map types (its difficulty's `type` bits).
    pub fn map_types(&self) -> Vec<MapType> {
        let bits = self
            .score_difficulty()
            .and_then(|difficulty| truthy_number(difficulty.get("type")))
            .map_or(0, bsr_shell_core::number::to_int32);
        MAP_TYPES
            .into_iter()
            .filter(|map_type| bits & map_type.bit as i32 != 0)
            .collect()
    }

    pub fn player_badges(&self) -> Vec<Badge> {
        let mut badges: Vec<Badge> = self
            .modifiers
            .split(',')
            .filter(|modifier| !modifier.is_empty())
            .map(|modifier| Badge {
                title: modifier_title(modifier),
                ..Badge::plain(modifier)
            })
            .collect();
        if is_truthy(self.score.and_then(|score| score.get("fullCombo"))) {
            badges.push(Badge {
                class: BadgeClass::Ranked,
                ..Badge::plain("FC")
            });
        }
        if is_truthy(self.replay.and_then(|replay| replay.get("leftHanded"))) {
            badges.push(Badge::plain("Left-handed"));
        }
        badges
    }
}
