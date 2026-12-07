//! The bar's map and player cards from what the load knows now: bsr-shell-library's cards over the app's widgets.

use std::collections::HashMap;

use bsr_shell_core::json::Json;
use bsr_shell_library::cards::{self, BadgeClass, Facts, PlayerLine};
use egui::Color32;
use serde_json::Value;

use super::App;
use crate::net::{Cache, Reply};
use crate::ui::cards::{
    Badge, BadgeKind, Card, Cards, Link, LinkIcon, MapType, Seg, Stat, StatClass, StatIcon,
    StatLine, StatPart,
};
use crate::ui::Icon;

/// The page's host: the website's links.
const HOST: &str = "replayx.beatleader.com";

/// The CSS colors of the cards' tables: names, #rrggbb and #rrggbbaa.
fn css_color(css: &str) -> Color32 {
    let named = match css {
        "MediumSeaGreen" => Some([0x3c, 0xb3, 0x71]),
        "tomato" => Some([0xff, 0x63, 0x47]),
        "purple" => Some([0x80, 0x00, 0x80]),
        "red" => Some([0xff, 0x00, 0x00]),
        "green" => Some([0x00, 0x80, 0x00]),
        "orange" => Some([0xff, 0xa5, 0x00]),
        "blue" => Some([0x00, 0x00, 0xff]),
        _ => None,
    };
    if let Some([r, g, b]) = named {
        return Color32::from_rgb(r, g, b);
    }
    let hex = css.trim_start_matches('#');
    let byte = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .unwrap_or(0)
    };
    let alpha = if hex.len() == 8 { byte(6) } else { 255 };
    Color32::from_rgba_unmultiplied(byte(0), byte(2), byte(4), alpha)
}

/// toLocaleDateString(undefined, {year: 'numeric', month: 'short', day: 'numeric'}) as en-US writes it, in UTC.
fn date_text(unix: i64) -> String {
    let (y, m, d) = crate::applog::civil_from_days(unix.div_euclid(86_400));
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {d}, {y}", MONTHS[(m - 1) as usize])
}

/// A serde value as the shell's JSON.
fn shell_json(value: &Value) -> Json {
    bsr_shell_core::json::parse(&value.to_string()).unwrap_or(Json::Null)
}

fn text(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_f64().map(bsr_shell_core::number::js_number))
        .unwrap_or_default()
}

fn badge(b: cards::Badge) -> Badge {
    Badge {
        text: if b.star {
            format!("★ {}", b.text)
        } else {
            b.text
        },
        tip: b.title,
        kind: match (b.class, b.background.filter(|c| !c.is_empty())) {
            (_, Some(css)) => BadgeKind::Color(css_color(css)),
            (BadgeClass::Ranked, None) => BadgeKind::Ranked,
            (BadgeClass::Warn, None) => BadgeKind::Warn,
            (BadgeClass::Plain, None) => BadgeKind::Plain,
        },
    }
}

fn stat_line(line: cards::StatLine) -> StatLine {
    StatLine {
        icon: Some(match line.icon {
            cards::StatIcon::Fa(name) => match name.parse::<Icon>() {
                Ok(icon) => StatIcon::Icon(icon),
                Err(_) => StatIcon::Svg(name),
            },
            cards::StatIcon::File(file) => StatIcon::Svg(file.trim_end_matches(".svg")),
        }),
        parts: line
            .parts
            .into_iter()
            .map(|p| StatPart {
                label: p.label,
                value: p.value,
                after: p.after,
                tip: p.title,
            })
            .collect(),
    }
}

#[derive(Default)]
pub(super) struct CardState {
    /// The leaderboard whose statistics are asked for.
    stats_for: Option<String>,
    stats_request: Option<u64>,
    /// The leaderboard's {bpm, stats}.
    board: Option<Json>,
    /// hash -> (key, mapper)
    pub(super) beatsaver: HashMap<String, (Option<String>, Option<String>)>,
    pub(super) player: Option<Value>,
}

/// What the map card shows besides the facts.
struct SongFacts<'a> {
    facts: Facts<'a>,
    score: Option<&'a Value>,
    session: &'a Value,
    /// BeatSaver's (key, mapper).
    beatsaver: Option<(Option<String>, Option<String>)>,
    board_id: Option<&'a str>,
}

fn song_card(song: SongFacts) -> Option<Card> {
    let SongFacts {
        facts,
        score,
        session,
        beatsaver,
        board_id,
    } = song;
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
    let leaderboard_url = board_id.map(|id| cards::leaderboard_url(HOST, id));
    let beatsaver_url = key.as_deref().map(cards::beatsaver_url);
    let types = facts
        .map_types()
        .into_iter()
        .map(|t| MapType {
            name: t.name.to_owned(),
            tip: format!("{}: {}", t.name, t.title),
            fg: css_color(t.fg),
            bg: css_color(t.bg),
            icon: t.icon,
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
        badges: facts.song_badges().into_iter().map(badge).collect(),
        map_stats: facts.map_stats().into_iter().map(stat_line).collect(),
        stats: Vec::new(),
        lines,
        links,
    })
}

/// The profile's, else the replay's name.
fn player_card(facts: &Facts) -> Option<Card> {
    let (name, _) = facts.shown_player()?;
    let link = facts.player.map(|p| cards::player_url(HOST, p));
    let country = facts
        .player
        .and_then(|p| p.get("country"))
        .filter(|c| c.truthy())
        .map(Json::to_js_string);
    let mut sub = Vec::new();
    let mut rank = Vec::new();
    if let Some(country) = &country {
        sub.push(Seg::Flag(country.to_lowercase()));
        rank.push(country.clone());
    }
    rank.extend(Facts::player_ranks(facts.player));
    sub.push(Seg::Text(rank.join(" · ")));
    let stats = facts
        .player_stats()
        .into_iter()
        .map(|s| Stat {
            label: s.label,
            value: s.value,
            class: match s.class {
                cards::StatClass::Plain => StatClass::Plain,
                cards::StatClass::Pp => StatClass::Pp,
                cards::StatClass::Bad => StatClass::Bad,
                cards::StatClass::Good => StatClass::Good,
            },
        })
        .collect();
    let lines = facts
        .player_lines()
        .into_iter()
        .map(|line| match line {
            PlayerLine::Played { ms } => vec![
                ("Played ".to_owned(), false),
                (date_text((ms / 1000.0).floor() as i64), true),
            ],
            PlayerLine::On { headset } => vec![("On ".to_owned(), false), (headset, true)],
            PlayerLine::Game { text } => vec![(text, false)],
        })
        .collect();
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
        title: name,
        title_url: link,
        sub,
        types: Vec::new(),
        badges: facts.player_badges().into_iter().map(badge).collect(),
        map_stats: Vec::new(),
        stats,
        lines,
        links,
    })
}

impl App {
    /// The song's BPM and wall statistics: one GET the first time the map card shows.
    fn card_leaderboard(&mut self, id: &str) {
        if self.card.stats_for.as_deref() == Some(id) {
            return;
        }
        self.card.stats_for = Some(id.to_owned());
        self.card.board = None;
        let api = bsr_shell_core::sources::api_url(HOST);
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
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|text| bsr_shell_core::json::parse(text).ok())
            .filter(Json::truthy);
        if let Some(board) = board {
            let bpm = board
                .get("song")
                .and_then(|s| s.get("bpm"))
                .cloned()
                .unwrap_or(Json::Null);
            let stats = board
                .get("difficulty")
                .and_then(|d| d.get("difficultyStatistics"))
                .filter(|s| s.truthy())
                .cloned()
                .unwrap_or(Json::Null);
            self.card.board = Some(Json::Obj(vec![
                ("bpm".into(), bpm),
                ("stats".into(), stats),
            ]));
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
        let replay_hash = replay
            .as_ref()
            .map_or_else(String::new, |r| cards::replay_hash(&text(&r["hash"])));
        let outdated = cards::outdated(l.loader.zip_url.as_deref(), &replay_hash);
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
        let score_json = score.as_ref().map(shell_json);
        let replay_json = replay.as_ref().map(shell_json);
        let session_json = shell_json(&session);
        let player_json = self.card.player.as_ref().map(shell_json);
        let modifiers = score
            .as_ref()
            .map(|s| text(&s["modifiers"]))
            .or_else(|| replay.as_ref().map(|r| text(&r["modifiers"])))
            .unwrap_or_default();
        let label = text(&session["difficultyLabel"]);
        let facts = Facts {
            score: score_json.as_ref(),
            player: player_json.as_ref(),
            replay: replay_json.as_ref(),
            session: Some(&session_json),
            board: self.card.board.as_ref(),
            difficulty: Some(difficulty.as_str()),
            mode: Some(mode.as_str()),
            label: Some(label.as_str()),
            modifiers: &modifiers,
            outdated,
        };
        let song = song_card(SongFacts {
            facts,
            score: score.as_ref(),
            session: &session,
            beatsaver,
            board_id: board_id.as_deref(),
        });
        // No player card in a map preview.
        let player = if preview { None } else { player_card(&facts) };
        Cards { song, player }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_as_the_page() {
        // 2026-11-22 00:00 UTC
        assert_eq!(super::date_text(1_795_305_600), "Nov 22, 2026");
        assert_eq!(
            super::css_color("#80008036"),
            egui::Color32::from_rgba_unmultiplied(0x80, 0, 0x80, 0x36)
        );
    }
}
