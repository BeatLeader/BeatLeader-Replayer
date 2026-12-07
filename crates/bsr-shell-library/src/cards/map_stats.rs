//! The map card's statistics as the website's leaderboard page lists them.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::format_seconds;

use super::format::{default_jump_distance, grouped_value};
use super::Facts;
use crate::js::{is_truthy, number};

/// A line's icon: a Font Awesome icon's name, or an SVG file's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatIcon {
    Fa(&'static str),
    File(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatPart {
    pub label: String,
    pub value: String,
    pub title: String,
    /// The value before its label.
    pub after: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatLine {
    pub icon: StatIcon,
    pub parts: Vec<StatPart>,
}

fn stat_part(label: &str, value: String, title: &str, after: bool) -> Option<StatPart> {
    (!value.is_empty()).then(|| StatPart {
        label: label.to_owned(),
        value,
        title: title.to_owned(),
        after,
    })
}

/// "Label: value".
fn labelled(label: &str, value: String, title: &str) -> Option<StatPart> {
    stat_part(label, value, title, false)
}

/// "value label".
fn suffixed(value: String, label: &str, title: &str) -> Option<StatPart> {
    stat_part(label, value, title, true)
}

impl Facts<'_> {
    /// In the website's order, formats and conditions; without a BeatLeader score from the map's info.
    pub fn map_stats(&self) -> Vec<StatLine> {
        let score_difficulty = self.score_difficulty();
        let session_field = |key: &str| self.session.and_then(|session| session.get(key));
        let difficulty_field =
            |key: &str| score_difficulty.and_then(|difficulty| difficulty.get(key));
        let mut lines = Vec::new();
        let mut line = |icon: StatIcon, parts: Vec<Option<StatPart>>| {
            let parts: Vec<StatPart> = parts.into_iter().flatten().collect();
            if !parts.is_empty() {
                lines.push(StatLine { icon, parts });
            }
        };
        // `difficulty ? difficulty.key : session.key`, a JS value's truthiness
        let either = |key: &str, session_key: &str| {
            if score_difficulty.is_some() {
                difficulty_field(key)
            } else {
                session_field(session_key)
            }
        };
        let duration = if is_truthy(difficulty_field("duration")) {
            difficulty_field("duration")
        } else {
            session_field("songDuration")
        };
        if is_truthy(duration) {
            let seconds = number(duration).unwrap_or(f64::NAN);
            let text = format_seconds(seconds, false);
            line(
                StatIcon::Fa("clock"),
                vec![labelled("Duration: ", text, "")],
            );
        }
        let notes = either("notes", "notes");
        if is_truthy(notes) {
            line(
                StatIcon::File("notecount.svg"),
                vec![
                    labelled("Notes: ", grouped_value(number(notes), 0), ""),
                    is_truthy(difficulty_field("nps"))
                        .then(|| {
                            suffixed(
                                grouped_value(number(difficulty_field("nps")), 2),
                                "NPS",
                                "Notes per second",
                            )
                        })
                        .flatten(),
                ],
            );
        }
        let board_bpm = self
            .board
            .and_then(|board| board.get("bpm"))
            .filter(|bpm| bpm.truthy());
        let bpm = board_bpm.or_else(|| session_field("bpm"));
        if is_truthy(bpm) {
            line(
                StatIcon::File("metronome-solid.svg"),
                vec![
                    labelled("BPM: ", grouped_value(number(bpm), 0), ""),
                    is_truthy(difficulty_field("peakSustainedEBPM"))
                        .then(|| {
                            suffixed(
                                grouped_value(number(difficulty_field("peakSustainedEBPM")), 0),
                                "peak EBPM",
                                "Peak sustained effective BPM",
                            )
                        })
                        .flatten(),
                ],
            );
        }
        let njs = either("njs", "njs");
        if is_truthy(njs) {
            // `?? 0`: null and undefined only
            let offset = either("noteJumpStartBeatOffset", "njsOffset")
                .filter(|offset| **offset != Json::Null)
                .cloned()
                .unwrap_or(Json::Num(0.0));
            let jump_distance = match (bpm, njs) {
                (Some(Json::Num(bpm)), Some(Json::Num(njs))) => {
                    default_jump_distance(*bpm, *njs, offset.as_f64().unwrap_or(f64::NAN))
                }
                _ => None,
            };
            let offset_text = grouped_value(offset.as_f64(), 2);
            line(
                StatIcon::File("njs.svg"),
                vec![
                    labelled("NJS: ", grouped_value(number(njs), 2), ""),
                    jump_distance
                        .filter(|distance| distance.is_finite())
                        .and_then(|distance| {
                            suffixed(
                                grouped_value(Some(distance), 2),
                                "default JD",
                                &format!("Default map jump distance ({offset_text} offset)"),
                            )
                        }),
                ],
            );
        }
        if score_difficulty.is_some() {
            if is_truthy(difficulty_field("bombs")) {
                line(
                    StatIcon::Fa("bomb"),
                    vec![labelled(
                        "Bombs: ",
                        grouped_value(number(difficulty_field("bombs")), 0),
                        "",
                    )],
                );
            }
            if is_truthy(difficulty_field("chains")) {
                line(
                    StatIcon::Fa("link"),
                    vec![labelled(
                        "Chain links: ",
                        grouped_value(number(difficulty_field("chains")), 0),
                        "",
                    )],
                );
            }
            if is_truthy(difficulty_field("sliders")) {
                line(
                    StatIcon::File("arcs.svg"),
                    vec![labelled(
                        "Arcs: ",
                        grouped_value(number(difficulty_field("sliders")), 0),
                        "",
                    )],
                );
            }
            if is_truthy(difficulty_field("walls")) {
                let stats = self
                    .board
                    .and_then(|board| board.get("stats"))
                    .filter(|stats| stats.truthy());
                let stat = |key: &str| {
                    stats
                        .and_then(|stats| stats.get(key))
                        .filter(|value| value.truthy())
                };
                line(
                    StatIcon::File("obstacle.svg"),
                    vec![
                        labelled(
                            "Obstacles: ",
                            grouped_value(number(difficulty_field("walls")), 0),
                            "",
                        ),
                        stat("crouchWalls").and_then(|count| {
                            labelled(
                                "Crouch: ",
                                grouped_value(count.as_f64(), 0),
                                "How many walls that require squatting to pass in a map",
                            )
                        }),
                        stat("dodgeWalls").and_then(|count| {
                            labelled(
                                "Dodge: ",
                                grouped_value(count.as_f64(), 0),
                                "How many walls that require moving side to side to pass in a map",
                            )
                        }),
                    ],
                );
            }
            let linear = difficulty_field("linearPercentage").filter(|value| value.truthy());
            let multi = difficulty_field("multiRating").filter(|value| value.truthy());
            if linear.is_some() || multi.is_some() {
                let percent = |value: &Json| {
                    let text = grouped_value(value.as_f64().map(|fraction| fraction * 100.0), 2);
                    format!("{text}%")
                };
                line(
                    StatIcon::File("linear-solid.svg"),
                    vec![
                        linear.and_then(|value| labelled("Linearity: ", percent(value), "How linear the map is (ie. what is the fraction of the map notes on the same line)")),
                        multi.and_then(|value| labelled("Multi Hits: ", percent(value), "Percentage of multi note hits in a map")),
                    ],
                );
            }
        }
        lines
    }
}
