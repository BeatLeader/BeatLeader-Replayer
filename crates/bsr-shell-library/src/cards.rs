//! What the bar's map and player chips, their cards, the document title and the media session say about a replay or a
//! map preview: BeatLeader's and BeatSaver's names, the website's map statistics, the page's title.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{format_seconds, js_number, js_parse_int, js_round, js_to_fixed};

use crate::playlist::website_url;

/// The difficulties: (name, the badge's name, its CSS color).
pub const DIFFICULTIES: [(&str, &str, &str); 5] = [
    ("Easy", "Easy", "MediumSeaGreen"),
    ("Normal", "Normal", "#59b0f4"),
    ("Hard", "Hard", "tomato"),
    ("Expert", "Expert", "#bf2a42"),
    ("ExpertPlus", "Expert+", "#8f48db"),
];

/// A difficulty's badge name and CSS color.
pub fn difficulty(name: &str) -> Option<(&'static str, &'static str)> {
    DIFFICULTIES
        .iter()
        .find(|d| d.0 == name)
        .map(|d| (d.1, d.2))
}

const MODIFIERS: [(&str, &str); 9] = [
    ("DA", "Disappearing Arrows"),
    ("FS", "\"Faster Song\" - song is 25% faster"),
    ("SS", "\"Slower Song\" - song is 25% slower"),
    ("SF", "\"Super Fast Song\" - song is 50% faster"),
    ("GN", "Ghost Notes"),
    ("NA", "No Arrows"),
    ("NB", "No Bombs"),
    ("NF", "No Fail"),
    ("NO", "No Obstacles(Walls)"),
];

pub fn modifier_title(modifier: &str) -> String {
    MODIFIERS
        .iter()
        .find(|m| m.0 == modifier)
        .map_or_else(|| format!("Modifier {modifier}"), |m| m.1.to_owned())
}

/// BeatLeader's map types as the website shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapType {
    pub bit: u32,
    pub name: &'static str,
    pub title: &'static str,
    /// CSS colors: the border, the fill.
    pub fg: &'static str,
    pub bg: &'static str,
    /// Its icon (an SVG's name).
    pub icon: &'static str,
}

const fn map_type(
    bit: u32,
    name: &'static str,
    title: &'static str,
    fg: &'static str,
    bg: &'static str,
    icon: &'static str,
) -> MapType {
    MapType {
        bit,
        name,
        title,
        fg,
        bg,
        icon,
    }
}

pub const MAP_TYPES: [MapType; 7] = [
    map_type(
        1,
        "acc",
        "Slower map suitable for high accuracy plays.",
        "purple",
        "#80008036",
        "seal",
    ),
    map_type(
        2,
        "tech",
        "Tech map with quirky patterns",
        "red",
        "#ff000036",
        "snek",
    ),
    map_type(
        4,
        "midspeed",
        "Medium speed map with regular patterns",
        "green",
        "#00800036",
        "midspeed",
    ),
    map_type(
        8,
        "speed",
        "High speed map. Please warm up before playing!",
        "orange",
        "#ffa50036",
        "speed",
    ),
    map_type(
        16,
        "fitbeat",
        "Maps that focus on moving the player with walls (mostly crouch walls, but also dodge walls)",
        "purple",
        "#80008036",
        "fitbeat",
    ),
    map_type(
        32,
        "linear",
        "Maps with low amount of repositioning and rotation required.",
        "blue",
        "#0000ff36",
        "linear",
    ),
    map_type(
        64,
        "bombReset",
        "Maps that contains bomb avoidances.",
        "red",
        "#ff000036",
        "bombavoidance",
    ),
];

fn truthy(value: Option<&Json>) -> bool {
    value.is_some_and(Json::truthy)
}

/// A number field; anything else is none (the page formats numbers only).
fn number(value: Option<&Json>) -> Option<f64> {
    value.and_then(Json::as_f64)
}

/// A truthy number field.
fn set_number(value: Option<&Json>) -> Option<f64> {
    number(value).filter(|n| *n != 0.0 && !n.is_nan())
}

fn text(value: Option<&Json>) -> String {
    value.map_or_else(String::new, Json::to_js_string)
}

/// A truthy field's text.
fn set_text(value: Option<&Json>) -> Option<String> {
    value.filter(|v| v.truthy()).map(Json::to_js_string)
}

/// The website's LeaderboardStats calculateHalfJumpDuration: (60 / bpm) · half jump · njs · 2.
pub fn default_jump_distance(bpm: f64, njs: f64, offset: f64) -> Option<f64> {
    let set = |v: f64| v != 0.0 && !v.is_nan();
    if !set(bpm) || !set(njs) {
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
    Some((60.0 / bpm) * half_jump * njs * 2.0)
}

/// The website's Value: Number.toLocaleString('en-US') with `digits` decimals: the number's shortest decimal digits
/// rounded half away from zero, grouped thousands; '' for anything but a finite number.
pub fn grouped_value(value: Option<f64>, digits: usize) -> String {
    let Some(v) = value.filter(|v| v.is_finite()) else {
        return String::new();
    };
    // Rust's Display: the shortest round-trip digits, never exponential
    let shortest = format!("{}", v.abs());
    let (int, frac) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let mut digits_all: Vec<u8> = int.bytes().chain(frac.bytes()).map(|b| b - b'0').collect();
    let int_len = int.len();
    let keep = int_len + digits;
    let round_up = frac.len() > digits && digits_all[keep] >= 5;
    digits_all.resize(keep, 0);
    if round_up {
        let mut i = keep;
        loop {
            if i == 0 {
                digits_all.insert(0, 1);
                break;
            }
            i -= 1;
            if digits_all[i] == 9 {
                digits_all[i] = 0;
            } else {
                digits_all[i] += 1;
                break;
            }
        }
    }
    let int_digits = digits_all.len() - digits;
    let mut out = String::new();
    if v.is_sign_negative() {
        out.push('-');
    }
    for (i, d) in digits_all[..int_digits].iter().enumerate() {
        if i > 0 && (int_digits - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push((b'0' + d) as char);
    }
    if digits > 0 {
        out.push('.');
        out.extend(digits_all[int_digits..].iter().map(|d| (b'0' + d) as char));
    }
    out
}

/// toFixed of a finite number, else ''.
pub fn fixed(value: Option<f64>, digits: usize) -> String {
    value
        .filter(|v| v.is_finite())
        .map_or_else(String::new, |v| js_to_fixed(v, digits))
}

/// Rounded, groups of three digits split by spaces: "652 451".
pub fn thousands(value: f64) -> String {
    let text = js_number(js_round(value));
    let bytes: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, c) in bytes.iter().enumerate() {
        out.push(*c);
        // a digit followed by groups of three digits up to the end
        let rest = &bytes[i + 1..];
        if c.is_ascii_digit()
            && !rest.is_empty()
            && rest.len().is_multiple_of(3)
            && rest.iter().all(char::is_ascii_digit)
        {
            out.push(' ');
        }
    }
    out
}

/// "Expert+", with a characteristic other than Standard after it.
pub fn difficulty_text(difficulty_name: Option<&str>, mode: Option<&str>) -> String {
    let name = difficulty_name
        .filter(|d| !d.is_empty())
        .map_or_else(String::new, |d| {
            difficulty(d).map_or_else(|| d.to_owned(), |known| known.0.to_owned())
        });
    match mode {
        Some(mode) if !name.is_empty() && !mode.is_empty() && mode != "Standard" => {
            format!("{name} {mode}")
        }
        _ => name,
    }
}

/// The song as the cards and the title name it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub name: String,
    pub sub_name: String,
    pub author: String,
    pub mapper: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageTitle {
    pub title: String,
    pub description: String,
    /// The media session's album and artist.
    pub album: String,
    pub artist: String,
}

/// The page's title and description and the media session's album for a song with a name.
pub fn page_title(
    song: &Song,
    player_name: &str,
    difficulty_name: Option<&str>,
    mode: Option<&str>,
    preview: bool,
) -> PageTitle {
    let diff = difficulty_text(difficulty_name, mode);
    let by = if song.author.is_empty() {
        String::new()
    } else {
        format!(" by {}", song.author)
    };
    let diff_part = if diff.is_empty() {
        String::new()
    } else {
        format!(", {diff}")
    };
    let mapped = if song.mapper.is_empty() {
        String::new()
    } else {
        format!(", mapped by {}", song.mapper)
    };
    let joined = |parts: &[&str], sep: &str| {
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(sep)
    };
    if preview {
        return PageTitle {
            title: joined(&["Map preview", &song.name, &diff, &song.mapper], " | "),
            description: format!(
                "Map preview of {}{by}{diff_part}{mapped}: every note cut on its beat in Beat Saber's environment, in the browser.",
                song.name
            ),
            album: joined(&["Map preview", &diff, &song.mapper], " · "),
            artist: if song.author.is_empty() {
                song.sub_name.clone()
            } else {
                song.author.clone()
            },
        };
    }
    PageTitle {
        title: format!("Replay | {player_name} | {}", song.name),
        description: format!(
            "{} Beat Saber replay of {}{by}{diff_part}{mapped}.",
            if player_name.is_empty() {
                "A".to_owned()
            } else {
                format!("{player_name}'s")
            },
            song.name
        ),
        album: player_name.to_owned(),
        artist: song.sub_name.clone(),
    }
}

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

/// What the chips and cards are made from: a BeatLeader score, else the replay's header (+ BeatLeader /player and
/// BeatSaver), the map's info.dat; JSON as the APIs and the player give it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts<'a> {
    /// The BeatLeader score.
    pub score: Option<&'a Json>,
    /// The replay player's BeatLeader profile.
    pub player: Option<&'a Json>,
    /// The BSOR header.
    pub replay: Option<&'a Json>,
    /// The map's info.dat as the session reads it.
    pub session: Option<&'a Json>,
    /// The leaderboard's song BPM and its difficultyStatistics (`bpm`, `stats`).
    pub board: Option<&'a Json>,
    pub difficulty: Option<&'a str>,
    pub mode: Option<&'a str>,
    /// The difficulty's label (info.dat).
    pub label: Option<&'a str>,
    /// The modifiers shown ("FS,NF").
    pub modifiers: &'a str,
    /// A BeatSaver zip of another version than the replay's.
    pub outdated: bool,
}

impl<'a> Facts<'a> {
    /// The score's difficulty (the website's statistics), when there is one.
    fn score_difficulty(&self) -> Option<&'a Json> {
        self.score
            .and_then(|s| s.get("difficulty"))
            .filter(|d| d.truthy())
    }

    /// The player shown: the profile, else the replay's name and id.
    pub fn shown_player(&self) -> Option<(String, String)> {
        if let Some(p) = self.player {
            return Some((text(p.get("name")), text(p.get("id"))));
        }
        let replay = self.replay?;
        let name = set_text(replay.get("playerName"))?;
        Some((name, set_text(replay.get("playerId")).unwrap_or_default()))
    }

    /// The difficulty's badge name: a known difficulty's, else the difficulty itself.
    pub fn difficulty_badge(&self) -> String {
        let name = self.difficulty.unwrap_or("");
        difficulty(name).map_or_else(|| name.to_owned(), |d| d.0.to_owned())
    }

    /// The player chip's line: the score's accuracy and pp, else the profile's rank.
    pub fn player_sub(&self) -> String {
        if let Some(accuracy) = self.score.and_then(|s| set_number(s.get("accuracy"))) {
            let pp = self.score.and_then(|s| number(s.get("pp")));
            let pp = match pp.filter(|pp| *pp > 0.0) {
                Some(pp) => format!(" · {}pp", fixed(Some(pp), 2)),
                None => String::new(),
            };
            return format!("{}%{pp}", js_to_fixed(accuracy * 100.0, 2));
        }
        let rank = match (self.player, self.replay) {
            (Some(p), _) => p.get("rank"),
            _ => None,
        };
        match rank.filter(|r| r.truthy()) {
            Some(rank) => format!("#{}", rank.to_js_string()),
            None => String::new(),
        }
    }

    pub fn song_badges(&self) -> Vec<Badge> {
        let mut badges = Vec::new();
        let difficulty_name = self.difficulty.filter(|d| !d.is_empty());
        if let Some(name) = difficulty_name {
            let known = difficulty(name);
            badges.push(Badge {
                background: Some(known.map_or("", |d| d.1)),
                ..Badge::plain(&self.difficulty_badge())
            });
        }
        if let Some(mode) = self.mode.filter(|m| !m.is_empty() && *m != "Standard") {
            badges.push(Badge::plain(mode));
        }
        if let Some(label) = self.label.filter(|l| !l.is_empty()) {
            badges.push(Badge {
                title: label.to_owned(),
                ..Badge::plain(label)
            });
        }
        let d = self.score_difficulty();
        if let Some(stars) = d.and_then(|d| number(d.get("stars"))).filter(|s| *s > 0.0) {
            badges.push(Badge {
                title: "BeatLeader stars".into(),
                star: true,
                ..Badge::plain(&fixed(Some(stars), 2))
            });
        }
        let status = d.and_then(|d| number(d.get("status")));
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
            .and_then(|d| set_number(d.get("type")))
            .map_or(0, bsr_shell_core::number::to_int32);
        MAP_TYPES
            .into_iter()
            .filter(|t| bits & t.bit as i32 != 0)
            .collect()
    }

    /// As the website's leaderboard page lists them (order, formats, shown when set); without a BeatLeader score from
    /// the map's info.
    pub fn map_stats(&self) -> Vec<StatLine> {
        let d = self.score_difficulty();
        let si = |key: &str| self.session.and_then(|s| s.get(key));
        let of_d = |key: &str| d.and_then(|d| d.get(key));
        let mut out = Vec::new();
        let part = |label: &str, value: String, title: &str| {
            (!value.is_empty()).then(|| StatPart {
                label: label.to_owned(),
                value,
                title: title.to_owned(),
                after: false,
            })
        };
        let after = |value: String, label: &str, title: &str| {
            (!value.is_empty()).then(|| StatPart {
                label: label.to_owned(),
                value,
                title: title.to_owned(),
                after: true,
            })
        };
        let mut line = |icon: StatIcon, parts: Vec<Option<StatPart>>| {
            let parts: Vec<StatPart> = parts.into_iter().flatten().collect();
            if !parts.is_empty() {
                out.push(StatLine { icon, parts });
            }
        };
        // `d ? d.key : si.key`, a JS value's truthiness
        let either = |key: &str, session_key: &str| {
            if d.is_some() {
                of_d(key)
            } else {
                si(session_key)
            }
        };
        let duration = if truthy(of_d("duration")) {
            of_d("duration")
        } else {
            si("songDuration")
        };
        if truthy(duration) {
            let seconds = number(duration).unwrap_or(f64::NAN);
            let text = format_seconds(seconds, false);
            line(StatIcon::Fa("clock"), vec![part("Duration: ", text, "")]);
        }
        let notes = either("notes", "notes");
        if truthy(notes) {
            line(
                StatIcon::File("notecount.svg"),
                vec![
                    part("Notes: ", grouped_value(number(notes), 0), ""),
                    truthy(of_d("nps"))
                        .then(|| {
                            after(
                                grouped_value(number(of_d("nps")), 2),
                                "NPS",
                                "Notes per second",
                            )
                        })
                        .flatten(),
                ],
            );
        }
        let board_bpm = self.board.and_then(|b| b.get("bpm")).filter(|b| b.truthy());
        let bpm = board_bpm.or_else(|| si("bpm"));
        if truthy(bpm) {
            line(
                StatIcon::File("metronome-solid.svg"),
                vec![
                    part("BPM: ", grouped_value(number(bpm), 0), ""),
                    truthy(of_d("peakSustainedEBPM"))
                        .then(|| {
                            after(
                                grouped_value(number(of_d("peakSustainedEBPM")), 0),
                                "peak EBPM",
                                "Peak sustained effective BPM",
                            )
                        })
                        .flatten(),
                ],
            );
        }
        let njs = either("njs", "njs");
        if truthy(njs) {
            // `?? 0`: null and undefined only
            let offset = either("noteJumpStartBeatOffset", "njsOffset")
                .filter(|o| **o != Json::Null)
                .cloned()
                .unwrap_or(Json::Num(0.0));
            let jd = match (bpm, njs) {
                (Some(Json::Num(b)), Some(Json::Num(n))) => {
                    default_jump_distance(*b, *n, offset.as_f64().unwrap_or(f64::NAN))
                }
                _ => None,
            };
            let offset_text = grouped_value(offset.as_f64(), 2);
            line(
                StatIcon::File("njs.svg"),
                vec![
                    part("NJS: ", grouped_value(number(njs), 2), ""),
                    jd.filter(|jd| jd.is_finite()).and_then(|jd| {
                        after(
                            grouped_value(Some(jd), 2),
                            "default JD",
                            &format!("Default map jump distance ({offset_text} offset)"),
                        )
                    }),
                ],
            );
        }
        if d.is_some() {
            if truthy(of_d("bombs")) {
                line(
                    StatIcon::Fa("bomb"),
                    vec![part("Bombs: ", grouped_value(number(of_d("bombs")), 0), "")],
                );
            }
            if truthy(of_d("chains")) {
                line(
                    StatIcon::Fa("link"),
                    vec![part(
                        "Chain links: ",
                        grouped_value(number(of_d("chains")), 0),
                        "",
                    )],
                );
            }
            if truthy(of_d("sliders")) {
                line(
                    StatIcon::File("arcs.svg"),
                    vec![part(
                        "Arcs: ",
                        grouped_value(number(of_d("sliders")), 0),
                        "",
                    )],
                );
            }
            if truthy(of_d("walls")) {
                let stats = self
                    .board
                    .and_then(|b| b.get("stats"))
                    .filter(|s| s.truthy());
                let stat = |key: &str| stats.and_then(|s| s.get(key)).filter(|v| v.truthy());
                line(
                    StatIcon::File("obstacle.svg"),
                    vec![
                        part("Obstacles: ", grouped_value(number(of_d("walls")), 0), ""),
                        stat("crouchWalls").and_then(|c| {
                            part(
                                "Crouch: ",
                                grouped_value(c.as_f64(), 0),
                                "How many walls that require squatting to pass in a map",
                            )
                        }),
                        stat("dodgeWalls").and_then(|c| {
                            part(
                                "Dodge: ",
                                grouped_value(c.as_f64(), 0),
                                "How many walls that require moving side to side to pass in a map",
                            )
                        }),
                    ],
                );
            }
            let linear = of_d("linearPercentage").filter(|v| v.truthy());
            let multi = of_d("multiRating").filter(|v| v.truthy());
            if linear.is_some() || multi.is_some() {
                let percent = |v: &Json| {
                    let value = grouped_value(v.as_f64().map(|v| v * 100.0), 2);
                    format!("{value}%")
                };
                line(
                    StatIcon::File("linear-solid.svg"),
                    vec![
                        linear.and_then(|v| part("Linearity: ", percent(v), "How linear the map is (ie. what is the fraction of the map notes on the same line)")),
                        multi.and_then(|v| part("Multi Hits: ", percent(v), "Percentage of multi note hits in a map")),
                    ],
                );
            }
        }
        out
    }

    pub fn player_badges(&self) -> Vec<Badge> {
        let mut badges: Vec<Badge> = self
            .modifiers
            .split(',')
            .filter(|m| !m.is_empty())
            .map(|m| Badge {
                title: modifier_title(m),
                ..Badge::plain(m)
            })
            .collect();
        if truthy(self.score.and_then(|s| s.get("fullCombo"))) {
            badges.push(Badge {
                class: BadgeClass::Ranked,
                ..Badge::plain("FC")
            });
        }
        if truthy(self.replay.and_then(|r| r.get("leftHanded"))) {
            badges.push(Badge::plain("Left-handed"));
        }
        badges
    }

    /// The card's rank line after the flag and the country: a player's (the profile, or the replay's name only).
    pub fn player_ranks(player: Option<&Json>) -> Vec<String> {
        let field = |key: &str| player.and_then(|p| p.get(key));
        let mut ranks = Vec::new();
        if let Some(rank) = set_number(field("rank")) {
            ranks.push(format!("#{}", thousands(rank)));
        }
        if let Some(rank) = set_number(field("countryRank")) {
            ranks.push(format!(
                "#{} {}",
                thousands(rank),
                set_text(field("country")).unwrap_or_default()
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
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                stats.push(PlayerStat {
                    label: label.to_owned(),
                    value,
                    class,
                });
            }
        };
        if let Some(sc) = self.score {
            let f = |key: &str| sc.get(key);
            // a value as String() writes it; undefined and null are left out
            let raw = |key: &str| f(key).filter(|v| **v != Json::Null).map(Json::to_js_string);
            stat(
                "Accuracy",
                number(f("accuracy")).map(|a| format!("{}%", js_to_fixed(a * 100.0, 2))),
                StatClass::Plain,
            );
            let pp = number(f("pp")).filter(|pp| *pp > 0.0);
            stat(
                "PP",
                Some(pp.map_or_else(|| "-".into(), |pp| fixed(Some(pp), 2))),
                StatClass::Pp,
            );
            stat(
                "Rank",
                set_number(f("rank")).map(|r| format!("#{}", thousands(r))),
                StatClass::Plain,
            );
            let score = set_number(f("modifiedScore"))
                .or_else(|| set_number(f("baseScore")))
                .unwrap_or(0.0);
            stat("Score", Some(thousands(score)), StatClass::Plain);
            stat(
                "FC accuracy",
                set_number(f("fcAccuracy")).map(|a| format!("{}%", js_to_fixed(a * 100.0, 2))),
                StatClass::Plain,
            );
            stat("Max combo", set_text(f("maxCombo")), StatClass::Plain);
            let good_or_bad = |key: &str| {
                if truthy(f(key)) {
                    StatClass::Bad
                } else {
                    StatClass::Good
                }
            };
            stat("Misses", raw("missedNotes"), good_or_bad("missedNotes"));
            stat("Bad cuts", raw("badCuts"), good_or_bad("badCuts"));
            if truthy(f("bombCuts")) {
                stat("Bombs", raw("bombCuts"), StatClass::Bad);
            }
            if truthy(f("wallsHit")) {
                stat("Walls", raw("wallsHit"), StatClass::Bad);
            }
            stat("Pauses", raw("pauses"), StatClass::Plain);
        } else if let Some(replay) = self.replay {
            stat(
                "Score",
                set_number(replay.get("score")).map(thousands),
                StatClass::Plain,
            );
        }
        stats
    }

    pub fn player_lines(&self) -> Vec<PlayerLine> {
        let mut lines = Vec::new();
        if let Some(timeset) = self
            .score
            .and_then(|s| s.get("timeset"))
            .filter(|t| t.truthy())
        {
            let ms = js_parse_int(&timeset.to_js_string(), 10) * 1000.0;
            // a valid Date
            if ms.abs() <= 8.64e15 {
                lines.push(PlayerLine::Played { ms });
            }
        }
        if let Some(replay) = self.replay {
            let headset = set_text(replay.get("hmd"))
                .unwrap_or_default()
                .replace("\"\"", " ")
                .replace('"', "");
            let headset = bsr_shell_core::number::js_trim(&headset).to_owned();
            if !headset.is_empty() {
                lines.push(PlayerLine::On { headset });
            }
            if let Some(version) = set_text(replay.get("gameVersion")) {
                let platform = set_text(replay.get("platform"))
                    .map_or_else(String::new, |p| format!(" · {p}"));
                let version = version.split('_').next().unwrap_or("");
                lines.push(PlayerLine::Game {
                    text: format!("Beat Saber {version}{platform}"),
                });
            }
        }
        lines
    }
}

/// The site's links: the leaderboard on the website (`host`: the page's), the map on BeatSaver, a player's profile.
pub fn leaderboard_url(host: &str, leaderboard_id: &str) -> String {
    format!("{}/leaderboard/global/{leaderboard_id}", website_url(host))
}

pub fn beatsaver_url(key: &str) -> String {
    format!("https://beatsaver.com/maps/{key}")
}

/// The profile's alias, else its id.
pub fn player_url(host: &str, player: &Json) -> String {
    let id = set_text(player.get("alias")).unwrap_or_else(|| text(player.get("id")));
    format!("{}/u/{id}", website_url(host))
}

/// A BSOR header's map hash: lowercase, without SongCore's custom_level_ prefix, 40 characters.
pub fn replay_hash(hash: &str) -> String {
    hash.to_lowercase()
        .replacen("custom_level_", "", 1)
        .chars()
        .take(40)
        .collect()
}

/// A BeatSaver zip whose URL lacks the replay's hash is another version of the map.
pub fn outdated(zip_url: Option<&str>, hash: &str) -> bool {
    zip_url.is_some_and(|zip| {
        zip.contains("beatsaver") && !hash.is_empty() && !zip.to_lowercase().contains(hash)
    })
}
