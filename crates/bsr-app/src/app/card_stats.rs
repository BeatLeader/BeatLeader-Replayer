//! The map card's statistics lines, as the website's leaderboard page lists them.

use bsr_shell_core::number::js_to_fixed;
use serde_json::Value;

use super::cards::{number, BoardStats};
use crate::ui::cards::{StatIcon, StatLine, StatPart};
use crate::ui::Icon;

/// The website's Value: grouped thousands (en-US), `digits` decimals; '' for a non-number.
fn grouped(v: Option<f64>, digits: usize) -> String {
    let Some(v) = v.filter(|v| v.is_finite()) else {
        return String::new();
    };
    let fixed = js_to_fixed(v.abs(), digits);
    let (int, frac) = fixed
        .split_once('.')
        .map_or((fixed.as_str(), None), |(a, b)| (a, Some(b)));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if v < 0.0 && !fixed.trim_matches(|c| c == '0' || c == '.').is_empty() {
        "-"
    } else {
        ""
    };
    format!(
        "{sign}{grouped}{}",
        frac.map_or(String::new(), |f| format!(".{f}"))
    )
}

/// The website's LeaderboardStats.svelte defaultJumpDistance.
fn default_jump_distance(bpm: f64, njs: f64, offset: f64) -> Option<f64> {
    if !(bpm != 0.0 && bpm.is_finite()) || !(njs != 0.0 && njs.is_finite()) {
        return None;
    }
    let mut half_jump = 4.0;
    let beat = 60.0 / bpm;
    let njs = if njs <= 0.01 { 10.0 } else { njs };
    while njs * beat * half_jump > 18.0 {
        half_jump /= 2.0;
    }
    half_jump += offset;
    if half_jump < 0.25 {
        half_jump = 0.25;
    }
    Some(60.0 / bpm * half_jump * njs * 2.0)
}

fn part(label: &str, value: String, tip: &str) -> Option<StatPart> {
    (!value.is_empty()).then(|| StatPart {
        label: label.to_owned(),
        value,
        after: false,
        tip: tip.to_owned(),
    })
}

fn after(value: String, label: &str, tip: &str) -> Option<StatPart> {
    (!value.is_empty()).then(|| StatPart {
        label: label.to_owned(),
        value,
        after: true,
        tip: tip.to_owned(),
    })
}

/// `difficulty`: the score's difficulty (null for none); `session`: the player's session; `board`: the card's
/// leaderboard statistics.
pub(super) fn map_stats(
    difficulty: &Value,
    session: &Value,
    board: Option<BoardStats>,
) -> Vec<StatLine> {
    let mut out = Vec::new();
    let has_difficulty = !difficulty.is_null();
    let mut line = |icon: StatIcon, parts: Vec<Option<StatPart>>| {
        let parts: Vec<StatPart> = parts.into_iter().flatten().collect();
        if !parts.is_empty() {
            out.push(StatLine {
                icon: Some(icon),
                parts,
            });
        }
    };
    let of_difficulty = |key: &str| number(&difficulty[key]).filter(|_| has_difficulty);
    let duration = of_difficulty("duration")
        .filter(|v| *v != 0.0)
        .or_else(|| number(&session["songDuration"]));
    if let Some(t) = duration.filter(|t| *t != 0.0) {
        line(
            StatIcon::Icon(Icon::Clock),
            vec![part("Duration: ", crate::ui::format_seconds(t), "")],
        );
    }
    let notes = if has_difficulty {
        of_difficulty("notes")
    } else {
        number(&session["notes"])
    };
    if let Some(n) = notes.filter(|n| *n != 0.0) {
        line(
            StatIcon::Svg("notecount"),
            vec![
                part("Notes: ", grouped(Some(n), 0), ""),
                of_difficulty("nps")
                    .filter(|v| *v != 0.0)
                    .and_then(|v| after(grouped(Some(v), 2), "NPS", "Notes per second")),
            ],
        );
    }
    let bpm = board
        .and_then(|b| b.bpm)
        .filter(|b| *b != 0.0)
        .or_else(|| number(&session["bpm"]));
    if let Some(b) = bpm.filter(|b| *b != 0.0) {
        line(
            StatIcon::Svg("metronome-solid"),
            vec![
                part("BPM: ", grouped(Some(b), 0), ""),
                of_difficulty("peakSustainedEBPM")
                    .filter(|v| *v != 0.0)
                    .and_then(|v| {
                        after(
                            grouped(Some(v), 0),
                            "peak EBPM",
                            "Peak sustained effective BPM",
                        )
                    }),
            ],
        );
    }
    let njs = if has_difficulty {
        of_difficulty("njs")
    } else {
        number(&session["njs"])
    };
    if let Some(njs) = njs.filter(|n| *n != 0.0) {
        let offset = if has_difficulty {
            of_difficulty("noteJumpStartBeatOffset").unwrap_or(0.0)
        } else {
            number(&session["njsOffset"]).unwrap_or(0.0)
        };
        let jump_distance = bpm.and_then(|b| default_jump_distance(b, njs, offset));
        line(
            StatIcon::Svg("njs"),
            vec![
                part("NJS: ", grouped(Some(njs), 2), ""),
                jump_distance.and_then(|jd| {
                    after(
                        grouped(Some(jd), 2),
                        "default JD",
                        &format!(
                            "Default map jump distance ({} offset)",
                            grouped(Some(offset), 2)
                        ),
                    )
                }),
            ],
        );
    }
    if let Some(v) = of_difficulty("bombs").filter(|v| *v != 0.0) {
        line(
            StatIcon::Icon(Icon::Bomb),
            vec![part("Bombs: ", grouped(Some(v), 0), "")],
        );
    }
    if let Some(v) = of_difficulty("chains").filter(|v| *v != 0.0) {
        line(
            StatIcon::Icon(Icon::Link),
            vec![part("Chain links: ", grouped(Some(v), 0), "")],
        );
    }
    if let Some(v) = of_difficulty("sliders").filter(|v| *v != 0.0) {
        line(
            StatIcon::Svg("arcs"),
            vec![part("Arcs: ", grouped(Some(v), 0), "")],
        );
    }
    if let Some(v) = of_difficulty("walls").filter(|v| *v != 0.0) {
        line(
            StatIcon::Svg("obstacle"),
            vec![
                part("Obstacles: ", grouped(Some(v), 0), ""),
                board
                    .and_then(|b| b.crouch_walls)
                    .filter(|c| *c != 0.0)
                    .and_then(|c| {
                        part(
                            "Crouch: ",
                            grouped(Some(c), 0),
                            "How many walls that require squatting to pass in a map",
                        )
                    }),
                board
                    .and_then(|b| b.dodge_walls)
                    .filter(|c| *c != 0.0)
                    .and_then(|c| {
                        part(
                            "Dodge: ",
                            grouped(Some(c), 0),
                            "How many walls that require moving side to side to pass in a map",
                        )
                    }),
            ],
        );
    }
    let linear = of_difficulty("linearPercentage").filter(|v| *v != 0.0);
    let multi = of_difficulty("multiRating").filter(|v| *v != 0.0);
    if linear.is_some() || multi.is_some() {
        line(StatIcon::Svg("linear-solid"), vec![
            linear.and_then(|v| part("Linearity: ", grouped(Some(v * 100.0), 2) + "%", "How linear the map is (ie. what is the fraction of the map notes on the same line)")),
            multi.and_then(|v| part("Multi Hits: ", grouped(Some(v * 100.0), 2) + "%", "Percentage of multi note hits in a map")),
        ]);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_as_the_page() {
        assert_eq!(super::grouped(Some(1234567.0), 0), "1,234,567");
        assert_eq!(super::grouped(Some(4.159), 2), "4.16");
        assert_eq!(super::grouped(Some(727.0), 0), "727");
        // 60 / 130 x (2 + 0.1) x 17 x 2: the half jump halved once, then the offset.
        let jd = super::default_jump_distance(130.0, 17.0, 0.1).unwrap();
        assert!((jd - 32.953846154).abs() < 1e-6, "{jd}");
    }
}
