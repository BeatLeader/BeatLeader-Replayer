//! The bar's map and player cards from what the load knows now.

use std::collections::HashMap;

use bsr_shell_core::number::js_to_fixed;
use egui::Color32;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::card_stats::map_stats;
use super::App;
use crate::net::{json, Cache, Reply};
use crate::ui::cards::{
    Badge, BadgeKind, Card, Cards, Link, LinkIcon, MapType, Seg, Stat, StatClass,
};
use crate::ui::Icon;

const SITE: &str = "https://beatleader.com";

/// (`type` bit, name, description, border, fill, icon)
const MAP_TYPES: [(u64, &str, &str, Color32, Color32, &str); 7] = [
    (1, "acc", "Slower map suitable for high accuracy plays.", Color32::from_rgb(0x80, 0x00, 0x80), Color32::from_rgba_premultiplied(0x1b, 0x00, 0x1b, 0x36), "seal"),
    (2, "tech", "Tech map with quirky patterns", Color32::from_rgb(0xff, 0x00, 0x00), Color32::from_rgba_premultiplied(0x36, 0x00, 0x00, 0x36), "snek"),
    (4, "midspeed", "Medium speed map with regular patterns", Color32::from_rgb(0x00, 0x80, 0x00), Color32::from_rgba_premultiplied(0x00, 0x1b, 0x00, 0x36), "midspeed"),
    (8, "speed", "High speed map. Please warm up before playing!", Color32::from_rgb(0xff, 0xa5, 0x00), Color32::from_rgba_premultiplied(0x36, 0x23, 0x00, 0x36), "speed"),
    (16, "fitbeat", "Maps that focus on moving the player with walls (mostly crouch walls, but also dodge walls)", Color32::from_rgb(0x80, 0x00, 0x80), Color32::from_rgba_premultiplied(0x1b, 0x00, 0x1b, 0x36), "fitbeat"),
    (32, "linear", "Maps with low amount of repositioning and rotation required.", Color32::from_rgb(0x00, 0x00, 0xff), Color32::from_rgba_premultiplied(0x00, 0x00, 0x36, 0x36), "linear"),
    (64, "bombReset", "Maps that contains bomb avoidances.", Color32::from_rgb(0xff, 0x00, 0x00), Color32::from_rgba_premultiplied(0x36, 0x00, 0x00, 0x36), "bombavoidance"),
];

fn modifier_tip(modifier: &str) -> String {
    match modifier {
        "DA" => "Disappearing Arrows".into(),
        "FS" => "\"Faster Song\" - song is 25% faster".into(),
        "SS" => "\"Slower Song\" - song is 25% slower".into(),
        "SF" => "\"Super Fast Song\" - song is 50% faster".into(),
        "GN" => "Ghost Notes".into(),
        "NA" => "No Arrows".into(),
        "NB" => "No Bombs".into(),
        "NF" => "No Fail".into(),
        "NO" => "No Obstacles(Walls)".into(),
        _ => format!("Modifier {modifier}"),
    }
}

/// Rounded, groups of three digits split by spaces.
fn thousands(v: f64) -> String {
    let s = format!("{}", v.round() as i64);
    let (sign, digits) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

/// toLocaleDateString(undefined, {year: 'numeric', month: 'short', day: 'numeric'}) as en-US writes it, in UTC.
fn date_text(unix: i64) -> String {
    let (y, m, d) = crate::applog::civil_from_days(unix.div_euclid(86_400));
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {d}, {y}", MONTHS[(m - 1) as usize])
}

fn text(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_f64().map(bsr_shell_core::number::js_number))
        .unwrap_or_default()
}

/// A number, or a string holding one.
pub(super) fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn difficulty_badge(difficulty: &str) -> Option<(&'static str, Color32)> {
    Some(match difficulty {
        "Easy" => ("Easy", Color32::from_rgb(0x3c, 0xb3, 0x71)),
        "Normal" => ("Normal", Color32::from_rgb(0x59, 0xb0, 0xf4)),
        "Hard" => ("Hard", Color32::from_rgb(0xff, 0x63, 0x47)),
        "Expert" => ("Expert", Color32::from_rgb(0xbf, 0x2a, 0x42)),
        "ExpertPlus" => ("Expert+", Color32::from_rgb(0x8f, 0x48, 0xdb)),
        _ => return None,
    })
}

fn badge(text: &str, kind: BadgeKind) -> Badge {
    Badge {
        text: text.to_owned(),
        tip: String::new(),
        kind,
    }
}

fn optional_number<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(number(&Value::deserialize(d)?))
}

/// The map card's leaderboard: the song's BPM and its wall statistics.
#[derive(Clone, Copy, Default)]
pub(super) struct BoardStats {
    pub(super) bpm: Option<f64>,
    pub(super) crouch_walls: Option<f64>,
    pub(super) dodge_walls: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BoardReply {
    #[serde(deserialize_with = "json::object")]
    song: BoardSong,
    #[serde(deserialize_with = "json::object")]
    difficulty: BoardDifficulty,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BoardSong {
    #[serde(deserialize_with = "optional_number")]
    bpm: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BoardDifficulty {
    #[serde(rename = "difficultyStatistics", deserialize_with = "json::object")]
    statistics: WallStatistics,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WallStatistics {
    #[serde(rename = "crouchWalls", deserialize_with = "optional_number")]
    crouch_walls: Option<f64>,
    #[serde(rename = "dodgeWalls", deserialize_with = "optional_number")]
    dodge_walls: Option<f64>,
}

#[derive(Default)]
pub(super) struct CardState {
    /// The leaderboard whose statistics are asked for.
    stats_for: Option<String>,
    stats_request: Option<u64>,
    stats: Option<BoardStats>,
    /// hash -> (key, mapper)
    pub(super) beatsaver: HashMap<String, (Option<String>, Option<String>)>,
    pub(super) player: Option<Value>,
}

/// What the map card shows.
struct SongFacts<'a> {
    score: Option<&'a Value>,
    session: &'a Value,
    /// BeatSaver's (key, mapper).
    beatsaver: Option<(Option<String>, Option<String>)>,
    board_id: Option<&'a str>,
    mode: &'a str,
    difficulty: &'a str,
    /// A BeatSaver zip of another version than the replay's.
    outdated: bool,
    board_stats: Option<BoardStats>,
}

fn song_card(facts: SongFacts) -> Option<Card> {
    let SongFacts {
        score,
        session,
        beatsaver,
        board_id,
        mode,
        difficulty,
        outdated,
        board_stats,
    } = facts;
    let of_score = |key: &str| {
        score
            .map(|s| text(&s["song"][key]))
            .filter(|t| !t.is_empty())
    };
    let of_session = |key: &str| Some(text(&session[key])).filter(|t| !t.is_empty());
    let name = of_score("name")
        .or_else(|| of_session("songName"))
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let sub_name = of_score("subName").or_else(|| of_session("songSubName"));
    let author = of_score("author").or_else(|| of_session("songAuthor"));
    let mapper = of_score("mapper")
        .or_else(|| beatsaver.as_ref().and_then(|b| b.1.clone()))
        .or_else(|| of_session("mapper"));
    let key = beatsaver.as_ref().and_then(|b| b.0.clone());
    let sub = [sub_name, author]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    let score_difficulty = score.map_or(Value::Null, |s| s["difficulty"].clone());
    let leaderboard_url = board_id.map(|id| format!("{SITE}/leaderboard/global/{id}"));
    let beatsaver_url = key.map(|k| format!("https://beatsaver.com/maps/{k}"));
    let mut badges = Vec::new();
    let known = difficulty_badge(difficulty);
    if known.is_some() || !difficulty.is_empty() {
        badges.push(Badge {
            text: known.map_or(difficulty.to_owned(), |d| d.0.to_owned()),
            tip: String::new(),
            kind: known.map_or(BadgeKind::Plain, |d| BadgeKind::Color(d.1)),
        });
    }
    if !mode.is_empty() && mode != "Standard" {
        badges.push(badge(mode, BadgeKind::Plain));
    }
    if let Some(label) = of_session("difficultyLabel") {
        badges.push(Badge {
            text: label.clone(),
            tip: label,
            kind: BadgeKind::Plain,
        });
    }
    if let Some(stars) = number(&score_difficulty["stars"]).filter(|s| *s > 0.0) {
        badges.push(Badge {
            text: format!("★ {}", js_to_fixed(stars, 2)),
            tip: "BeatLeader stars".into(),
            kind: BadgeKind::Plain,
        });
    }
    match score_difficulty["status"].as_u64() {
        Some(1) => badges.push(badge("Nominated", BadgeKind::Plain)),
        Some(2) => badges.push(badge("Qualified", BadgeKind::Ranked)),
        Some(3) => badges.push(badge("Ranked", BadgeKind::Ranked)),
        _ => {}
    }
    if outdated {
        badges.push(Badge {
            text: "Different map version".into(),
            tip: "The map was updated and differs from the one the play was made on".into(),
            kind: BadgeKind::Warn,
        });
    }
    let bits = score_difficulty["type"].as_u64().unwrap_or(0);
    let types = MAP_TYPES
        .iter()
        .filter(|t| bits & t.0 != 0)
        .map(|t| MapType {
            name: t.1.to_owned(),
            tip: format!("{}: {}", t.1, t.2),
            fg: t.3,
            bg: t.4,
            icon: t.5,
        })
        .collect();
    let title_url = leaderboard_url.clone().or_else(|| beatsaver_url.clone());
    let links = [
        (LinkIcon::BeatLeader, "Leaderboard", leaderboard_url),
        (LinkIcon::BeatSaver, "BeatSaver", beatsaver_url),
    ]
    .into_iter()
    .filter_map(|(icon, label, url)| {
        url.map(|url| Link {
            icon,
            label: label.into(),
            url,
        })
    })
    .collect();
    let mut lines = Vec::new();
    if let Some(mapper) = &mapper {
        lines.push(vec![
            ("Mapped by ".to_owned(), false),
            (mapper.clone(), true),
        ]);
    }
    Some(Card {
        round: false,
        title: name,
        title_url,
        sub: vec![Seg::Text(sub)],
        types,
        badges,
        map_stats: map_stats(&score_difficulty, session, board_stats),
        stats: Vec::new(),
        lines,
        links,
    })
}

/// The profile's, else the replay's name.
fn player_card(
    profile: Option<&Value>,
    score: Option<&Value>,
    replay: Option<&Value>,
) -> Option<Card> {
    let from_replay = || {
        replay
            .filter(|r| !text(&r["playerName"]).is_empty())
            .map(|r| serde_json::json!({"name": r["playerName"], "id": r["playerId"]}))
    };
    let shown = profile.cloned().or_else(from_replay)?;
    let link = profile.map(|p| {
        let alias = Some(text(&p["alias"])).filter(|a| !a.is_empty());
        format!("{SITE}/u/{}", alias.unwrap_or_else(|| text(&p["id"])))
    });
    let country = text(&shown["country"]);
    let mut sub = Vec::new();
    let mut rank = Vec::new();
    if !country.is_empty() {
        sub.push(Seg::Flag(country.to_lowercase()));
        rank.push(country.clone());
    }
    if let Some(r) = number(&shown["rank"]).filter(|r| *r != 0.0) {
        rank.push(format!("#{}", thousands(r)));
    }
    if let Some(r) = number(&shown["countryRank"]).filter(|r| *r != 0.0) {
        rank.push(format!("#{} {country}", thousands(r)).trim_end().to_owned());
    }
    if let Some(pp) = number(&shown["pp"]).filter(|pp| *pp > 0.0) {
        rank.push(format!("{}pp", js_to_fixed(pp, 2)));
    }
    sub.push(Seg::Text(rank.join(" · ")));
    let modifiers = score
        .map(|s| text(&s["modifiers"]))
        .or_else(|| replay.map(|r| text(&r["modifiers"])))
        .unwrap_or_default();
    let mut badges: Vec<Badge> = modifiers
        .split(',')
        .filter(|m| !m.is_empty())
        .map(|m| Badge {
            text: m.to_owned(),
            tip: modifier_tip(m),
            kind: BadgeKind::Plain,
        })
        .collect();
    if score.is_some_and(|s| s["fullCombo"].as_bool() == Some(true)) {
        badges.push(badge("FC", BadgeKind::Ranked));
    }
    if replay.is_some_and(|r| r["leftHanded"].as_bool() == Some(true)) {
        badges.push(badge("Left-handed", BadgeKind::Plain));
    }
    let stats = match (score, replay) {
        (Some(score), _) => score_stats(score),
        (None, Some(replay)) => {
            let total = number(&replay["score"])
                .filter(|v| *v != 0.0)
                .map_or(String::new(), thousands);
            stat_list([("Score", total, StatClass::Plain)])
        }
        (None, None) => Vec::new(),
    };
    let mut lines = Vec::new();
    if let Some(t) = score.and_then(|s| number(&s["timeset"])) {
        lines.push(vec![
            ("Played ".to_owned(), false),
            (date_text(t as i64), true),
        ]);
    }
    if let Some(r) = replay {
        let headset = text(&r["hmd"])
            .replace("\"\"", " ")
            .replace('"', "")
            .trim()
            .to_owned();
        if !headset.is_empty() {
            lines.push(vec![("On ".to_owned(), false), (headset, true)]);
        }
        let game_version = text(&r["gameVersion"]);
        if !game_version.is_empty() {
            let platform = text(&r["platform"]);
            let platform = if platform.is_empty() {
                String::new()
            } else {
                format!(" · {platform}")
            };
            let version = game_version.split('_').next().unwrap_or("");
            lines.push(vec![(format!("Beat Saber {version}{platform}"), false)]);
        }
    }
    let links = link
        .iter()
        .map(|url| Link {
            icon: LinkIcon::Icon(Icon::User),
            label: "Profile".into(),
            url: url.clone(),
        })
        .collect();
    Some(Card {
        round: true,
        title: text(&shown["name"]),
        title_url: link,
        sub,
        types: Vec::new(),
        badges,
        map_stats: Vec::new(),
        stats,
        lines,
        links,
    })
}

/// Empty values are left out.
fn stat_list<const N: usize>(entries: [(&str, String, StatClass); N]) -> Vec<Stat> {
    entries
        .into_iter()
        .filter(|(_, value, _)| !value.is_empty())
        .map(|(label, value, class)| Stat {
            label: label.to_owned(),
            value,
            class,
        })
        .collect()
}

fn score_stats(score: &Value) -> Vec<Stat> {
    let n = |key: &str| number(&score[key]);
    let good_or_bad = |key: &str| {
        if n(key).unwrap_or(0.0) != 0.0 {
            StatClass::Bad
        } else {
            StatClass::Good
        }
    };
    let mut stats = stat_list([
        (
            "Accuracy",
            format!("{}%", js_to_fixed(n("accuracy").unwrap_or(0.0) * 100.0, 2)),
            StatClass::Plain,
        ),
        (
            "PP",
            n("pp")
                .filter(|p| *p > 0.0)
                .map_or("-".into(), |p| js_to_fixed(p, 2)),
            StatClass::Pp,
        ),
        (
            "Rank",
            n("rank")
                .filter(|r| *r != 0.0)
                .map_or(String::new(), |r| format!("#{}", thousands(r))),
            StatClass::Plain,
        ),
        (
            "Score",
            thousands(
                n("modifiedScore")
                    .filter(|v| *v != 0.0)
                    .or(n("baseScore"))
                    .unwrap_or(0.0),
            ),
            StatClass::Plain,
        ),
        (
            "FC accuracy",
            n("fcAccuracy")
                .filter(|v| *v != 0.0)
                .map_or(String::new(), |v| format!("{}%", js_to_fixed(v * 100.0, 2))),
            StatClass::Plain,
        ),
        (
            "Max combo",
            n("maxCombo")
                .filter(|v| *v != 0.0)
                .map_or(String::new(), |v| text(&serde_json::json!(v))),
            StatClass::Plain,
        ),
        (
            "Misses",
            text(&score["missedNotes"]),
            good_or_bad("missedNotes"),
        ),
        ("Bad cuts", text(&score["badCuts"]), good_or_bad("badCuts")),
    ]);
    if n("bombCuts").is_some_and(|v| v != 0.0) {
        stats.extend(stat_list([(
            "Bombs",
            text(&score["bombCuts"]),
            StatClass::Bad,
        )]));
    }
    if n("wallsHit").is_some_and(|v| v != 0.0) {
        stats.extend(stat_list([(
            "Walls",
            text(&score["wallsHit"]),
            StatClass::Bad,
        )]));
    }
    stats.extend(stat_list([(
        "Pauses",
        text(&score["pauses"]),
        StatClass::Plain,
    )]));
    stats
}

impl App {
    /// The song's BPM and wall statistics: one GET the first time the map card shows.
    fn card_leaderboard(&mut self, id: &str) {
        if self.card.stats_for.as_deref() == Some(id) {
            return;
        }
        self.card.stats_for = Some(id.to_owned());
        self.card.stats = None;
        let api = bsr_shell_core::sources::api_url("replayx.beatleader.com");
        let request = self.net.get(
            &format!("{api}/leaderboard/{id}?page=1&count=1"),
            Cache::Mutable,
            false,
        );
        self.card.stats_request = Some(request);
    }

    pub(super) fn card_reply(&mut self, reply: &Reply) -> bool {
        if self.card.stats_request != Some(reply.id) {
            return false;
        }
        self.card.stats_request = None;
        let board = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| json::parse::<BoardReply>(b));
        if let Some(board) = board {
            let walls = board.difficulty.statistics;
            self.card.stats = Some(BoardStats {
                bpm: board.song.bpm,
                crouch_walls: walls.crouch_walls,
                dodge_walls: walls.dodge_walls,
            });
        }
        true
    }

    /// `want_song`: the map card shows, so its leaderboard is fetched.
    pub(super) fn cards(&mut self, want_song: bool) -> Cards {
        let Some(l) = self.load.as_ref() else {
            return Cards::default();
        };
        let score = l.loader.score.clone();
        let replay = l.loader.replay_info.clone();
        let session = l.loader.session.clone().unwrap_or(Value::Null);
        let preview = l.loader.is_preview();
        let hash = l
            .loader
            .map_hash
            .clone()
            .filter(|h| h.len() == 40)
            .map(|h| h.to_lowercase());
        let (mode, difficulty) = (l.loader.mode.clone(), l.loader.difficulty.clone());
        // A BeatSaver zip whose URL lacks the replay's hash is another version of the map.
        let replay_hash = replay
            .as_ref()
            .map(|r| {
                text(&r["hash"])
                    .to_lowercase()
                    .replace("custom_level_", "")
                    .chars()
                    .take(40)
                    .collect::<String>()
            })
            .unwrap_or_default();
        let outdated = l.loader.zip_url.as_ref().is_some_and(|z| {
            z.contains("beatsaver")
                && !replay_hash.is_empty()
                && !z.to_lowercase().contains(&replay_hash)
        });
        let score_board = score
            .as_ref()
            .map(|s| text(&s["leaderboardId"]))
            .filter(|s| !s.is_empty());
        // A preview's card shows the map's own BPM: no statistics request.
        if want_song {
            if let Some(id) = &score_board {
                self.card_leaderboard(id);
            }
        }
        let board_id = match (&score_board, &hash) {
            (None, Some(hash)) if preview && !difficulty.is_empty() && !mode.is_empty() => {
                self.board_id(hash, &difficulty, &mode)
            }
            _ => score_board,
        };
        let beatsaver = hash.as_ref().and_then(|h| self.beatsaver_entry(h));
        let song = song_card(SongFacts {
            score: score.as_ref(),
            session: &session,
            beatsaver,
            board_id: board_id.as_deref(),
            mode: &mode,
            difficulty: &difficulty,
            outdated,
            board_stats: self.card.stats,
        });
        // No player card in a map preview.
        let player = if preview {
            None
        } else {
            player_card(self.card.player.as_ref(), score.as_ref(), replay.as_ref())
        };
        Cards { song, player }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_as_the_page() {
        assert_eq!(super::thousands(652451.0), "652 451");
        assert_eq!(super::thousands(12.0), "12");
        // 2026-11-22 00:00 UTC
        assert_eq!(super::date_text(1_795_305_600), "Nov 22, 2026");
    }
}
