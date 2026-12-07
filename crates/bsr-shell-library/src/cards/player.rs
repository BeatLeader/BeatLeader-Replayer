//! The player chip's line and the player card: ranks, the score's statistics, when and on what it was played.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_parse_int, js_to_fixed, js_trim};

use super::format::{fixed, thousands};
use super::Facts;
use crate::js::{is_truthy, number, truthy_number, truthy_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatClass {
    Plain,
    Pp,
    Bad,
    Good,
}

impl StatClass {
    pub fn css(self) -> &'static str {
        match self {
            StatClass::Plain => "",
            StatClass::Pp => "pp",
            StatClass::Bad => "bad",
            StatClass::Good => "good",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerStat {
    pub label: String,
    pub value: String,
    pub class: StatClass,
}

/// A player card line: "Played <date>" (the date as the platform writes it: ms since the epoch), "On <headset>", the
/// game's version.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerLine {
    Played { ms: f64 },
    On { headset: String },
    Game { text: String },
}

/// The largest time a JS Date holds.
const MAX_DATE_MS: f64 = 8.64e15;

fn percent(fraction: f64) -> String {
    format!("{}%", js_to_fixed(fraction * 100.0, 2))
}

impl Facts<'_> {
    /// The player chip's line: the score's accuracy and pp, else the profile's rank.
    pub fn player_sub(&self) -> String {
        if let Some(accuracy) = self
            .score
            .and_then(|score| truthy_number(score.get("accuracy")))
        {
            let pp = self.score.and_then(|score| number(score.get("pp")));
            let pp = match pp.filter(|pp| *pp > 0.0) {
                Some(pp) => format!(" · {}pp", fixed(Some(pp), 2)),
                None => String::new(),
            };
            return format!("{}{pp}", percent(accuracy));
        }
        let rank = match (self.player, self.replay) {
            (Some(player), _) => player.get("rank"),
            _ => None,
        };
        match rank.filter(|rank| rank.truthy()) {
            Some(rank) => format!("#{}", rank.to_js_string()),
            None => String::new(),
        }
    }

    /// The card's rank line after the flag and the country: a player's (the profile, or the replay's name only).
    pub fn player_ranks(player: Option<&Json>) -> Vec<String> {
        let field = |key: &str| player.and_then(|player| player.get(key));
        let mut ranks = Vec::new();
        if let Some(rank) = truthy_number(field("rank")) {
            ranks.push(format!("#{}", thousands(rank)));
        }
        if let Some(rank) = truthy_number(field("countryRank")) {
            ranks.push(format!(
                "#{} {}",
                thousands(rank),
                truthy_text(field("country")).unwrap_or_default()
            ));
        }
        if let Some(pp) = number(field("pp")).filter(|pp| *pp > 0.0) {
            ranks.push(format!("{}pp", fixed(Some(pp), 2)));
        }
        ranks
    }

    pub fn player_stats(&self) -> Vec<PlayerStat> {
        let mut stats = Vec::new();
        let mut stat = |label: &str, value: Option<String>, class: StatClass| {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                stats.push(PlayerStat {
                    label: label.to_owned(),
                    value,
                    class,
                });
            }
        };
        if let Some(score) = self.score {
            let field = |key: &str| score.get(key);
            // a value as String() writes it; undefined and null are left out
            let raw = |key: &str| {
                field(key)
                    .filter(|value| **value != Json::Null)
                    .map(Json::to_js_string)
            };
            stat(
                "Accuracy",
                number(field("accuracy")).map(percent),
                StatClass::Plain,
            );
            let pp = number(field("pp")).filter(|pp| *pp > 0.0);
            stat(
                "PP",
                Some(pp.map_or_else(|| "-".into(), |pp| fixed(Some(pp), 2))),
                StatClass::Pp,
            );
            stat(
                "Rank",
                truthy_number(field("rank")).map(|rank| format!("#{}", thousands(rank))),
                StatClass::Plain,
            );
            let points = truthy_number(field("modifiedScore"))
                .or_else(|| truthy_number(field("baseScore")))
                .unwrap_or(0.0);
            stat("Score", Some(thousands(points)), StatClass::Plain);
            stat(
                "FC accuracy",
                truthy_number(field("fcAccuracy")).map(percent),
                StatClass::Plain,
            );
            stat(
                "Max combo",
                truthy_text(field("maxCombo")),
                StatClass::Plain,
            );
            let good_or_bad = |key: &str| {
                if is_truthy(field(key)) {
                    StatClass::Bad
                } else {
                    StatClass::Good
                }
            };
            stat("Misses", raw("missedNotes"), good_or_bad("missedNotes"));
            stat("Bad cuts", raw("badCuts"), good_or_bad("badCuts"));
            if is_truthy(field("bombCuts")) {
                stat("Bombs", raw("bombCuts"), StatClass::Bad);
            }
            if is_truthy(field("wallsHit")) {
                stat("Walls", raw("wallsHit"), StatClass::Bad);
            }
            stat("Pauses", raw("pauses"), StatClass::Plain);
        } else if let Some(replay) = self.replay {
            stat(
                "Score",
                truthy_number(replay.get("score")).map(thousands),
                StatClass::Plain,
            );
        }
        stats
    }

    pub fn player_lines(&self) -> Vec<PlayerLine> {
        let mut lines = Vec::new();
        if let Some(timeset) = self
            .score
            .and_then(|score| score.get("timeset"))
            .filter(|timeset| timeset.truthy())
        {
            let ms = js_parse_int(&timeset.to_js_string(), 10) * 1000.0;
            if ms.abs() <= MAX_DATE_MS {
                lines.push(PlayerLine::Played { ms });
            }
        }
        if let Some(replay) = self.replay {
            let headset = truthy_text(replay.get("hmd"))
                .unwrap_or_default()
                .replace("\"\"", " ")
                .replace('"', "");
            let headset = js_trim(&headset).to_owned();
            if !headset.is_empty() {
                lines.push(PlayerLine::On { headset });
            }
            if let Some(version) = truthy_text(replay.get("gameVersion")) {
                let platform = truthy_text(replay.get("platform"))
                    .map_or_else(String::new, |platform| format!(" · {platform}"));
                let version = version.split('_').next().unwrap_or("");
                lines.push(PlayerLine::Game {
                    text: format!("Beat Saber {version}{platform}"),
                });
            }
        }
        lines
    }
}
